//! `cs save` / `cs restore`: take a whole folder home as one archive, and put it back later.

use super::api::Api;
use super::fmt::{human_bytes, now_secs, stamp};
use super::transfer::{self, bar, spinner};
use crate::common::*;
use anyhow::{Context, Result, bail};
use futures_util::StreamExt;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use tokio_util::io::{StreamReader, SyncIoBridge};

const STAGING: &str = "/.cs-restore";

fn base(p: &str) -> &str {
    match p.trim_end_matches('/').rsplit('/').next().unwrap_or("") {
        "" => "root",
        n => n,
    }
}

/// Convert the server's tar.gz stream into a zip file on the fly.
fn tar_to_zip<R: Read>(reader: R, out: &Path) -> Result<u64> {
    use zip::write::SimpleFileOptions;
    let mut zw = zip::ZipWriter::new(std::fs::File::create(out)?);
    let mut files = 0;
    let mut ar = tar::Archive::new(flate2::read::GzDecoder::new(reader));
    for entry in ar.entries().context("not a valid archive from the server")? {
        let mut e = entry.context("archive stream interrupted")?;
        let name = e.path()?.to_string_lossy().replace('\\', "/");
        let mode = e.header().mode().unwrap_or(0o644);
        let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).unix_permissions(mode & 0o777).large_file(true);
        let ty = e.header().entry_type();
        if ty.is_dir() {
            zw.add_directory(name, opts)?;
        } else if ty.is_file() {
            zw.start_file(name, opts)?;
            io::copy(&mut e, &mut zw)?;
            files += 1;
        } // links and special files are not saved
    }
    zw.finish()?;
    Ok(files)
}

pub async fn save(api: &Api, remote: &str, out: Option<&str>, format: &str, force: bool) -> Result<()> {
    let target = save_quiet(api, remote, out, format, force, &spinner(base(remote))).await?;
    let size = std::fs::metadata(&target)?.len();
    println!("saved {} ({})", target.display(), human_bytes(size));
    println!("continue later with:  cs restore {}", target.display());
    Ok(())
}

/// Like [`save`] but prints nothing; progress goes to `pb`. Returns the written file.
pub async fn save_quiet(api: &Api, remote: &str, out: Option<&str>, format: &str, force: bool, pb: &indicatif::ProgressBar) -> Result<PathBuf> {
    let ext = match format {
        "tar.gz" | "tgz" => "tar.gz",
        "zip" => "zip",
        other => bail!("unknown format '{other}' (tar.gz | zip)"),
    };
    api.stat(remote).await?.with_context(|| format!("{remote}: no such file or directory"))?;
    let default_name = format!("{}-{}.{ext}", base(remote), stamp(now_secs()));
    let target: PathBuf = match out {
        Some(o) if Path::new(o).is_dir() || o.ends_with('/') || o.ends_with('\\') => Path::new(o).join(&default_name),
        Some(o) => PathBuf::from(o),
        None => PathBuf::from(&default_name),
    };
    if target.exists() && !force {
        bail!("{} already exists (use -f)", target.display());
    }
    if let Some(parent) = target.parent().filter(|p| !p.as_os_str().is_empty()) {
        tokio::fs::create_dir_all(parent).await?;
    }
    let tmp = PathBuf::from(format!("{}{PART_SUFFIX}", target.display()));
    let resp = api.archive(remote).await?;
    let result: Result<()> = if ext == "zip" {
        let counter = pb.clone();
        let stream = resp.bytes_stream().map(move |r| match r {
            Ok(b) => {
                counter.inc(b.len() as u64);
                Ok(b)
            }
            Err(e) => Err(io::Error::other(e)),
        });
        let reader = SyncIoBridge::new(StreamReader::new(stream));
        let tmp2 = tmp.clone();
        tokio::task::spawn_blocking(move || tar_to_zip(reader, &tmp2).map(|_| ())).await?
    } else {
        transfer::download_archive(api, remote, &tmp, pb).await
    };
    pb.finish_and_clear();
    if let Err(e) = result {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    if force {
        let _ = std::fs::remove_file(&target);
    }
    std::fs::rename(&tmp, &target)?;
    Ok(target)
}

pub async fn restore(api: &Api, archive: &str, dest: &str, keep: bool) -> Result<()> {
    let path = PathBuf::from(archive);
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).context("bad archive path")?;
    let lower = name.to_lowercase();
    if !(lower.ends_with(".tar.gz") || lower.ends_with(".tgz") || lower.ends_with(".tar") || lower.ends_with(".zip")) {
        bail!("unsupported archive '{name}' (use .tar.gz, .tgz, .tar or .zip)");
    }
    let size = std::fs::metadata(&path).with_context(|| format!("cannot read {archive}"))?.len();
    let staged = format!("{STAGING}/{name}");
    let pb = bar(size, "uploading");
    transfer::upload_file(api, &path, &staged, true, false, None, &pb).await.context("uploading the archive failed")?;
    pb.finish_and_clear();
    let dest = {
        let d = dest.replace('\\', "/");
        if d.starts_with('/') { d } else { format!("/{d}") }
    };
    let id = api.start_extract(&ExtractRequest { path: staged, dest: dest.clone(), remove_archive: !keep }).await?;
    super::follow_job(api, id).await?;
    if !keep {
        let _ = api.rm(STAGING, false).await; // only succeeds when empty
    }
    println!("restored into {dest}");
    Ok(())
}
