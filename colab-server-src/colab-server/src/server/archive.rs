//! Streaming tar.gz creation (folder downloads) and archive extraction.

use bytes::Bytes;
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use tokio::sync::mpsc;

/// `Write` adapter that ships buffered chunks into an async channel (backpressure included).
pub struct ChanWriter {
    tx: mpsc::Sender<io::Result<Bytes>>,
    buf: Vec<u8>,
}

const FLUSH_AT: usize = 256 * 1024;

impl ChanWriter {
    pub fn new(tx: mpsc::Sender<io::Result<Bytes>>) -> Self {
        Self { tx, buf: Vec::with_capacity(FLUSH_AT + 16 * 1024) }
    }

    fn send_buf(&mut self) -> io::Result<()> {
        if self.buf.is_empty() {
            return Ok(());
        }
        let chunk = Bytes::from(std::mem::replace(&mut self.buf, Vec::with_capacity(FLUSH_AT + 16 * 1024)));
        self.tx.blocking_send(Ok(chunk)).map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "client disconnected"))
    }
}

impl Write for ChanWriter {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.buf.extend_from_slice(data);
        if self.buf.len() >= FLUSH_AT {
            self.send_buf()?;
        }
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.send_buf()
    }
}

/// Build a tar.gz of `src` (file or directory) under the top-level name `name`.
/// Symlinks are stored as links and never followed, so nothing outside the root leaks.
pub fn write_targz(src: &Path, name: &str, out: ChanWriter) -> io::Result<()> {
    let gz = flate2::write::GzEncoder::new(out, flate2::Compression::fast());
    let mut builder = tar::Builder::new(gz);
    builder.follow_symlinks(false);
    let meta = std::fs::symlink_metadata(src)?;
    if meta.is_dir() {
        builder.append_dir_all(name, src)?;
    } else {
        builder.append_path_with_name(src, name)?;
    }
    let gz = builder.into_inner()?;
    let mut out = gz.finish()?;
    out.flush()
}

/// Extract .zip / .tar / .tar.gz / .tgz into `dest`. Symlinks and hard links are skipped and
/// every entry path is confined to `dest`. Returns the number of files written.
pub fn extract(archive: &Path, dest: &Path, cancelled: &dyn Fn() -> bool) -> io::Result<u64> {
    let name = archive.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    std::fs::create_dir_all(dest)?;
    if name.ends_with(".zip") {
        extract_zip(archive, dest, cancelled)
    } else if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
        let f = File::open(archive)?;
        extract_tar(flate2::read::GzDecoder::new(f), dest, cancelled)
    } else if name.ends_with(".tar") {
        extract_tar(File::open(archive)?, dest, cancelled)
    } else {
        Err(io::Error::new(io::ErrorKind::InvalidInput, "unsupported archive type (use .zip, .tar, .tar.gz, .tgz)"))
    }
}

/// Join an entry path onto `dest`, accepting only plain components (no `..`, no absolute roots).
fn safe_join(dest: &Path, entry: &Path) -> Option<PathBuf> {
    let mut out = dest.to_path_buf();
    let mut any = false;
    for c in entry.components() {
        match c {
            Component::Normal(p) => {
                out.push(p);
                any = true;
            }
            Component::CurDir => {}
            _ => return None,
        }
    }
    any.then_some(out)
}

fn extract_tar<R: Read>(reader: R, dest: &Path, cancelled: &dyn Fn() -> bool) -> io::Result<u64> {
    let mut ar = tar::Archive::new(reader);
    let mut files = 0;
    for entry in ar.entries()? {
        if cancelled() {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
        }
        let mut entry = entry?;
        let ty = entry.header().entry_type();
        let path = entry.path()?.into_owned();
        let Some(target) = safe_join(dest, &path) else { continue };
        if ty.is_dir() {
            std::fs::create_dir_all(&target)?;
        } else if ty.is_file() {
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)?;
            }
            entry.unpack(&target)?;
            files += 1;
        }
        // symlinks, hard links, devices, etc. are intentionally skipped
    }
    Ok(files)
}

fn extract_zip(archive: &Path, dest: &Path, cancelled: &dyn Fn() -> bool) -> io::Result<u64> {
    let mut zip = zip::ZipArchive::new(File::open(archive)?).map_err(io::Error::other)?;
    let mut files = 0;
    for i in 0..zip.len() {
        if cancelled() {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
        }
        let mut f = zip.by_index(i).map_err(io::Error::other)?;
        let Some(rel) = f.enclosed_name() else { continue };
        let Some(target) = safe_join(dest, &rel) else { continue };
        let mode = f.unix_mode();
        if mode.is_some_and(|m| m & 0o170000 == 0o120000) {
            continue; // symlink
        }
        if f.is_dir() {
            std::fs::create_dir_all(&target)?;
            continue;
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut out = File::create(&target)?;
        io::copy(&mut f, &mut out)?;
        if let Some(m) = mode {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&target, std::fs::Permissions::from_mode(m & 0o777));
        }
        files += 1;
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_join_rejects_escapes() {
        let d = Path::new("/r/dest");
        assert!(safe_join(d, Path::new("../x")).is_none());
        assert!(safe_join(d, Path::new("/etc/passwd")).is_none());
        assert!(safe_join(d, Path::new("a/../../x")).is_none());
        assert_eq!(safe_join(d, Path::new("./a/b.txt")).unwrap(), Path::new("/r/dest/a/b.txt"));
        assert!(safe_join(d, Path::new("")).is_none());
    }
}
