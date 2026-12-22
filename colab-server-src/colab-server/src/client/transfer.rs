//! Resumable uploads/downloads and directory unpacking.

use super::api::{Api, http_status, is_retryable};
use crate::common::{CHUNK_SIZE, PART_SUFFIX};
use anyhow::{Context, Result, bail};
use bytes::Bytes;
use futures_util::StreamExt;
use indicatif::{ProgressBar, ProgressStyle};
use std::io;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio_util::io::{StreamReader, SyncIoBridge};

pub fn bar(total: u64, msg: &str) -> ProgressBar {
    let pb = ProgressBar::new(total);
    pb.set_style(
        ProgressStyle::with_template("{msg:<24.24} [{bar:28.cyan/blue}] {bytes}/{total_bytes} {bytes_per_sec} ETA {eta}")
            .unwrap()
            .progress_chars("=> "),
    );
    pb.set_message(msg.to_string());
    pb
}

pub fn spinner(msg: &str) -> ProgressBar {
    let pb = ProgressBar::new_spinner();
    pb.set_style(ProgressStyle::with_template("{spinner} {msg:<24.24} {bytes} {bytes_per_sec}").unwrap());
    pb.set_message(msg.to_string());
    pb.enable_steady_tick(Duration::from_millis(120));
    pb
}

async fn pause(attempt: u32) {
    tokio::time::sleep(Duration::from_millis(500 * 2u64.pow(attempt.min(5)))).await;
}

#[derive(Debug, PartialEq, Eq)]
pub enum Uploaded {
    Sent,
    Skipped,
}

/// Upload one local file in 32 MiB chunks. Interrupted uploads resume from the server's
/// `.cs-part` file, both within this call (after a transient error) and on a later run.
pub async fn upload_file(api: &Api, local: &Path, remote: &str, overwrite: bool, no_clobber: bool, if_match: Option<&str>, pb: &ProgressBar) -> Result<Uploaded> {
    let meta = tokio::fs::metadata(local).await?;
    let size = meta.len();
    let mtime = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs());
    let part = format!("{remote}{PART_SUFFIX}");
    let mut offset = 0u64;
    if size > CHUNK_SIZE {
        if let Some(st) = api.stat(&part).await? {
            if !st.is_dir && st.size <= size {
                offset = st.size;
                pb.inc(offset);
            }
        }
    }
    if offset == 0 && !overwrite {
        // Don't stream a body the server is going to reject: it may reply and hang up mid-upload,
        // which would surface as a confusing "Broken pipe" instead of "already exists".
        if api.stat(remote).await?.is_some() {
            if no_clobber {
                pb.inc(size);
                return Ok(Uploaded::Skipped);
            }
            bail!("{remote} already exists (use -f to overwrite, or -n to skip)");
        }
    }
    let mut file = tokio::fs::File::open(local).await.with_context(|| format!("cannot open {}", local.display()))?;
    let mut fails = 0u32;
    loop {
        let len = (size - offset).min(CHUNK_SIZE);
        let mut buf = vec![0u8; len as usize];
        file.seek(io::SeekFrom::Start(offset)).await?;
        file.read_exact(&mut buf).await?;
        let fin = offset + len == size;
        match api.put_chunk(remote, offset, fin, size, overwrite, if_match, mtime, Bytes::from(buf)).await {
            Ok(_) => {
                pb.inc(len);
                offset += len;
                fails = 0;
                if fin {
                    return Ok(Uploaded::Sent);
                }
            }
            Err(e) if no_clobber && http_status(&e) == Some(409) && e.to_string().contains("already exists") => {
                pb.inc(size.saturating_sub(offset));
                return Ok(Uploaded::Skipped);
            }
            Err(e) if is_retryable(&e) && fails < 5 => {
                fails += 1;
                pause(fails).await;
                // The failed request may have appended part of its body: ask the server where it is.
                match api.stat(&part).await {
                    Ok(Some(st)) if !st.is_dir && st.size <= size => {
                        pb.inc(st.size.saturating_sub(offset));
                        offset = st.size;
                    }
                    Ok(Some(_)) => offset = 0,
                    Ok(None) if offset == 0 => {}
                    Ok(None) => bail!("the partial upload disappeared on the server (it may have completed); check with `cs ls`"),
                    Err(_) => {} // still unreachable; the next attempt will retry
                }
            }
            Err(e) if http_status(&e) == Some(409) && e.to_string().contains("already exists") => {
                bail!("{remote} already exists (use -f to overwrite, or -n to skip)")
            }
            Err(e) => return Err(e),
        }
    }
}

/// Download one file with resume (`<local>.cs-part`) and retries.
/// Stamp a modification time (unix seconds) on a local file; best effort.
pub fn set_local_mtime(path: &Path, secs: u64) {
    if let Ok(f) = std::fs::OpenOptions::new().write(true).open(path) {
        let _ = f.set_modified(std::time::UNIX_EPOCH + Duration::from_secs(secs));
    }
}

pub async fn download_file(api: &Api, remote: &str, local: &Path, size: u64, force: bool, mtime: Option<u64>, pb: &ProgressBar) -> Result<()> {
    if local.exists() && !force {
        bail!("{} already exists (use -f to overwrite)", local.display());
    }
    if let Some(parent) = local.parent().filter(|p| !p.as_os_str().is_empty()) {
        tokio::fs::create_dir_all(parent).await?;
    }
    if size == 0 {
        tokio::fs::File::create(local).await?;
        if let Some(m) = mtime {
            set_local_mtime(local, m);
        }
        return Ok(());
    }
    let tmp = PathBuf::from(format!("{}{}", local.display(), PART_SUFFIX));
    let mut have = tokio::fs::metadata(&tmp).await.map(|m| m.len()).unwrap_or(0);
    if have > size {
        tokio::fs::remove_file(&tmp).await?;
        have = 0;
    }
    pb.set_position(have);
    let mut fails = 0u32;
    while have < size {
        let result = async {
            let mut resp = api.get_range(remote, have).await?;
            let mut f = if have == 0 {
                tokio::fs::File::create(&tmp).await?
            } else {
                tokio::fs::OpenOptions::new().append(true).open(&tmp).await?
            };
            while let Some(chunk) = resp.chunk().await? {
                f.write_all(&chunk).await?;
                pb.inc(chunk.len() as u64);
            }
            f.flush().await?;
            anyhow::Ok(())
        }
        .await;
        let now = tokio::fs::metadata(&tmp).await.map(|m| m.len()).unwrap_or(0);
        let progressed = now > have;
        have = now;
        match result {
            Ok(()) if have >= size => break,
            Ok(()) | Err(_) if progressed => fails = 0,
            Ok(()) => {
                fails += 1;
                if fails > 5 {
                    bail!("download stalled at {have} of {size} bytes");
                }
                pause(fails).await;
            }
            Err(e) if is_retryable(&e) && fails < 5 => {
                fails += 1;
                pause(fails).await;
            }
            Err(e) => return Err(e),
        }
    }
    tokio::fs::rename(&tmp, local).await?;
    if let Some(m) = mtime {
        set_local_mtime(local, m);
    }
    Ok(())
}

/// Save a directory archive (.tar.gz) as-is.
pub async fn download_archive(api: &Api, remote: &str, local: &Path, pb: &ProgressBar) -> Result<()> {
    let mut resp = api.archive(remote).await?;
    let mut f = tokio::fs::File::create(local).await?;
    while let Some(chunk) = resp.chunk().await? {
        f.write_all(&chunk).await?;
        pb.inc(chunk.len() as u64);
    }
    f.flush().await?;
    Ok(())
}

/// Stream a remote directory and unpack it into `dest` (the top-level folder name is dropped).
/// Returns (files written, entries skipped).
pub async fn download_dir(api: &Api, remote: &str, dest: &Path, pb: &ProgressBar) -> Result<(u64, u64)> {
    let resp = api.archive(remote).await?;
    let counter = pb.clone();
    let stream = resp.bytes_stream().map(move |r| match r {
        Ok(b) => {
            counter.inc(b.len() as u64);
            Ok(b)
        }
        Err(e) => Err(io::Error::other(e)),
    });
    let reader = SyncIoBridge::new(StreamReader::new(stream));
    let dest = dest.to_path_buf();
    let pb = pb.clone();
    tokio::task::spawn_blocking(move || untar(reader, &dest, &pb)).await?
}

fn untar<R: io::Read>(reader: R, dest: &Path, pb: &ProgressBar) -> Result<(u64, u64)> {
    std::fs::create_dir_all(dest)?;
    let mut ar = tar::Archive::new(flate2::read::GzDecoder::new(reader));
    let (mut files, mut skipped) = (0u64, 0u64);
    for entry in ar.entries().context("not a valid archive (is the server reachable?)")? {
        let mut entry = entry.context("archive stream interrupted")?;
        let ty = entry.header().entry_type();
        let path = entry.path()?.into_owned();
        // Drop the top-level directory name; accept only plain components.
        let mut target = dest.to_path_buf();
        let mut depth = 0;
        let mut ok = true;
        for c in path.components().skip(1) {
            match c {
                Component::Normal(p) => {
                    target.push(p);
                    depth += 1;
                }
                Component::CurDir => {}
                _ => ok = false,
            }
        }
        if !ok {
            skipped += 1;
            continue;
        }
        if ty.is_dir() {
            std::fs::create_dir_all(&target)?;
        } else if ty.is_file() && depth > 0 {
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)?;
            }
            match entry.unpack(&target) {
                Ok(_) => files += 1,
                Err(e) => {
                    skipped += 1;
                    pb.println(format!("warning: skipped {}: {e}", path.display()));
                }
            }
        } else {
            skipped += 1; // symlinks, hard links, special files
        }
    }
    Ok((files, skipped))
}
