//! HTTP handlers for file operations.

use super::Shared;
use super::archive::{self, ChanWriter};
use super::error::{ApiError, ApiResult};
use crate::common::*;
use axum::{
    Json,
    body::Body,
    extract::{Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::Response,
};
use futures_util::StreamExt;
use serde::Deserialize;
use std::fs::Metadata;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio_util::io::ReaderStream;

#[derive(Deserialize)]
pub struct PathQ {
    pub path: String,
}

#[derive(Deserialize)]
pub struct PutQ {
    pub path: String,
    pub offset: Option<u64>,
    #[serde(rename = "final")]
    pub fin: Option<bool>,
    pub total: Option<u64>,
    pub overwrite: Option<bool>,
    /// Modification time (unix seconds) to stamp on the finished file.
    pub mtime: Option<u64>,
}

#[derive(Deserialize)]
pub struct TreeQ {
    pub path: String,
    pub limit: Option<usize>,
}

#[derive(Deserialize)]
pub struct RmQ {
    pub path: String,
    pub recursive: Option<bool>,
}

fn mtime_secs(m: &Metadata) -> Option<u64> {
    m.modified().ok()?.duration_since(UNIX_EPOCH).ok().map(|d| d.as_secs())
}

pub fn etag(m: &Metadata) -> String {
    let ns = m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_nanos()).unwrap_or(0);
    format!("{}-{}", m.len(), ns)
}

pub fn part_path(p: &Path) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(PART_SUFFIX);
    PathBuf::from(s)
}

pub async fn system(State(s): State<Shared>) -> Json<SystemInfo> {
    let root = s.sb.root().to_path_buf();
    let platform = s.platform;
    let up = s.started.elapsed().as_secs();
    let info = tokio::task::spawn_blocking(move || super::platform::system_info(platform, &root, up)).await.unwrap();
    Json(info)
}

pub async fn list(State(s): State<Shared>, Query(q): Query<PathQ>) -> ApiResult<Json<ListResp>> {
    let dir = s.sb.resolve_existing(&q.path)?;
    let mut rd = tokio::fs::read_dir(&dir).await?;
    let mut entries = Vec::new();
    while let Some(e) = rd.next_entry().await? {
        let name = e.file_name().to_string_lossy().into_owned();
        let Ok(lmeta) = e.metadata().await else { continue };
        let is_symlink = lmeta.file_type().is_symlink();
        let meta = if is_symlink { tokio::fs::metadata(e.path()).await.unwrap_or(lmeta) } else { lmeta };
        entries.push(Entry {
            name,
            is_dir: meta.is_dir(),
            is_symlink,
            size: if meta.is_dir() { 0 } else { meta.len() },
            modified: mtime_secs(&meta),
        });
    }
    entries.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    Ok(Json(ListResp { path: s.sb.to_virtual(&dir), entries }))
}

pub async fn stat(State(s): State<Shared>, Query(q): Query<PathQ>) -> ApiResult<Json<Stat>> {
    let p = s.sb.resolve_existing(&q.path)?;
    let m = tokio::fs::metadata(&p).await?;
    Ok(Json(Stat {
        path: s.sb.to_virtual(&p),
        is_dir: m.is_dir(),
        size: if m.is_dir() { 0 } else { m.len() },
        modified: mtime_secs(&m),
        etag: etag(&m),
    }))
}

/// Parse a single `bytes=` range. Returns (start, end_inclusive).
fn parse_range(spec: &str, size: u64) -> ApiResult<(u64, u64)> {
    let bad = || ApiError::BadRequest("malformed Range header".into());
    let spec = spec.strip_prefix("bytes=").ok_or_else(bad)?;
    if spec.contains(',') {
        return Err(ApiError::BadRequest("multiple ranges are not supported".into()));
    }
    let (a, b) = spec.split_once('-').ok_or_else(bad)?;
    if size == 0 {
        return Err(ApiError::RangeNotSatisfiable(size));
    }
    if a.is_empty() {
        let n: u64 = b.parse().map_err(|_| bad())?;
        if n == 0 {
            return Err(ApiError::RangeNotSatisfiable(size));
        }
        return Ok((size.saturating_sub(n), size - 1));
    }
    let start: u64 = a.parse().map_err(|_| bad())?;
    let end = if b.is_empty() { size - 1 } else { b.parse::<u64>().map_err(|_| bad())?.min(size - 1) };
    if start >= size || start > end {
        return Err(ApiError::RangeNotSatisfiable(size));
    }
    Ok((start, end))
}

pub async fn read_file(State(s): State<Shared>, Query(q): Query<PathQ>, headers: HeaderMap) -> ApiResult<Response> {
    let p = s.sb.resolve_existing(&q.path)?;
    let meta = tokio::fs::metadata(&p).await?;
    if !meta.is_file() {
        return Err(ApiError::BadRequest("not a regular file (use the archive endpoint for directories)".into()));
    }
    let size = meta.len();
    let range = match headers.get(header::RANGE).and_then(|v| v.to_str().ok()) {
        Some(r) => Some(parse_range(r, size)?),
        None => None,
    };
    let (start, len) = match range {
        Some((a, b)) => (a, b - a + 1),
        None => (0, size),
    };
    let mut f = tokio::fs::File::open(&p).await?;
    if start > 0 {
        f.seek(io::SeekFrom::Start(start)).await?;
    }
    let body = Body::from_stream(ReaderStream::with_capacity(f.take(len), 256 * 1024));
    let mut resp = Response::new(body);
    let h = resp.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/octet-stream"));
    h.insert(header::CONTENT_LENGTH, HeaderValue::from(len));
    h.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    if let Ok(v) = HeaderValue::from_str(&format!("\"{}\"", etag(&meta))) {
        h.insert(header::ETAG, v);
    }
    if let Some((a, b)) = range {
        *resp.status_mut() = StatusCode::PARTIAL_CONTENT;
        if let Ok(v) = HeaderValue::from_str(&format!("bytes {a}-{b}/{size}")) {
            resp.headers_mut().insert(header::CONTENT_RANGE, v);
        }
    }
    Ok(resp)
}

/// Chunked / resumable upload. Data is appended to `<target>.cs-part`; the last chunk
/// (`final=true`) verifies the size and atomically renames it into place.
pub async fn write_file(State(s): State<Shared>, Query(q): Query<PutQ>, headers: HeaderMap, body: Body) -> ApiResult<Json<PutResp>> {
    let mut stream = body.into_data_stream();
    let result = write_file_inner(&s, &q, &headers, &mut stream).await;
    if result.is_err() {
        // Reply only after discarding the rest of the body. Answering (and closing) while the
        // client is still sending makes it fail with "Broken pipe" instead of seeing our error.
        drain(&mut stream).await;
    }
    result
}

async fn drain(stream: &mut axum::body::BodyDataStream) {
    let limit = 2 * CHUNK_SIZE;
    let _ = tokio::time::timeout(std::time::Duration::from_secs(30), async {
        let mut n = 0u64;
        while let Some(Ok(chunk)) = stream.next().await {
            n += chunk.len() as u64;
            if n > limit {
                break;
            }
        }
    })
    .await;
}

async fn write_file_inner(s: &Shared, q: &PutQ, headers: &HeaderMap, stream: &mut axum::body::BodyDataStream) -> ApiResult<Json<PutResp>> {
    let target = s.sb.resolve_new(&q.path)?;
    if target == s.sb.root() {
        return Err(ApiError::BadRequest("path is the server root".into()));
    }
    let overwrite = q.overwrite.unwrap_or(false);
    let fin = q.fin.unwrap_or(true);
    let offset = q.offset.unwrap_or(0);

    match tokio::fs::symlink_metadata(&target).await {
        Ok(m) => {
            if m.is_dir() {
                return Err(ApiError::Conflict("destination is a directory".into()));
            }
            if !overwrite {
                return Err(ApiError::Conflict("already exists".into()));
            }
            if let Some(want) = headers.get("x-cs-if-match").and_then(|v| v.to_str().ok()) {
                if want != etag(&m) {
                    return Err(ApiError::Conflict("remote file changed since it was read".into()));
                }
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    if let Some(parent) = target.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }

    let part = part_path(&target);
    let mut opts = tokio::fs::OpenOptions::new();
    opts.write(true).custom_flags(libc::O_NOFOLLOW);
    let mut f = if offset == 0 {
        opts.create(true).truncate(true).open(&part).await?
    } else {
        let f = opts
            .open(&part)
            .await
            .map_err(|_| ApiError::Conflict("no partial upload to resume; restart at offset 0".into()))?;
        let len = f.metadata().await?.len();
        if len != offset {
            return Err(ApiError::Conflict(format!("offset mismatch: partial file has {len} bytes")));
        }
        f
    };
    f.seek(io::SeekFrom::End(0)).await?;

    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| ApiError::BadRequest(format!("upload interrupted: {e}")))?;
        f.write_all(&chunk).await?;
    }
    f.flush().await?;
    let len = f.metadata().await?.len();
    if fin {
        if let Some(t) = q.total {
            if t != len {
                return Err(ApiError::Conflict(format!("size mismatch: expected {t} bytes, have {len}")));
            }
        }
        f.sync_all().await?;
        drop(f);
        if let Some(m) = q.mtime {
            set_mtime(&part, m).await;
        }
        tokio::fs::rename(&part, &target).await?;
    }
    Ok(Json(PutResp { size: len, done: fin }))
}

pub async fn mkdir(State(s): State<Shared>, Json(req): Json<MkdirReq>) -> ApiResult<Json<OpResult>> {
    let p = s.sb.resolve_new(&req.path)?;
    if req.parents {
        tokio::fs::create_dir_all(&p).await?;
    } else {
        tokio::fs::create_dir(&p).await?;
    }
    Ok(Json(OpResult { job: None }))
}

pub async fn rm(State(s): State<Shared>, Query(q): Query<RmQ>) -> ApiResult<Json<OpResult>> {
    let p = s.sb.resolve_nofollow(&q.path)?;
    if p == s.sb.root() {
        return Err(ApiError::Forbidden("refusing to delete the server root".into()));
    }
    let meta = tokio::fs::symlink_metadata(&p).await?;
    let recursive = q.recursive.unwrap_or(false);
    tokio::task::spawn_blocking(move || -> io::Result<()> {
        if meta.is_dir() {
            if recursive { std::fs::remove_dir_all(&p) } else { std::fs::remove_dir(&p) }
        } else {
            std::fs::remove_file(&p)
        }
    })
    .await
    .map_err(|e| ApiError::Internal(e.to_string()))??;
    Ok(Json(OpResult { job: None }))
}

/// Validate source/destination for copy and move. Returns (src, dst, dst_exists).
async fn plan_transfer(s: &Shared, req: &MoveCopyReq, follow_src: bool) -> ApiResult<(PathBuf, PathBuf, bool)> {
    let src = if follow_src { s.sb.resolve_existing(&req.from)? } else { s.sb.resolve_nofollow(&req.from)? };
    let dst = s.sb.resolve_new(&req.to)?;
    if src == s.sb.root() || dst == s.sb.root() {
        return Err(ApiError::BadRequest("cannot use the server root as source or destination".into()));
    }
    if dst == src || dst.starts_with(&src) {
        return Err(ApiError::BadRequest("destination is inside the source".into()));
    }
    let exists = match tokio::fs::symlink_metadata(&dst).await {
        Ok(_) => true,
        Err(e) if e.kind() == io::ErrorKind::NotFound => false,
        Err(e) => return Err(e.into()),
    };
    if exists && !req.overwrite {
        return Err(ApiError::Conflict("destination already exists".into()));
    }
    Ok((src, dst, exists))
}

pub async fn mv(State(s): State<Shared>, Json(req): Json<MoveCopyReq>) -> ApiResult<Json<OpResult>> {
    let (src, dst, exists) = plan_transfer(&s, &req, false).await?;
    if exists && tokio::fs::symlink_metadata(&dst).await?.is_dir() {
        return Err(ApiError::Conflict("cannot overwrite a directory".into()));
    }
    if let Some(parent) = dst.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    match tokio::fs::rename(&src, &dst).await {
        Ok(()) => Ok(Json(OpResult { job: None })),
        Err(e) if e.kind() == io::ErrorKind::CrossesDevices => {
            // e.g. /content -> Google Drive mount: copy then delete, as a job.
            let job = s.jobs.create("move", &req.from, &req.to);
            s.jobs.spawn_blocking(job.clone(), move |job| {
                transfer(&src, &dst, job)?;
                if job.is_cancelled() {
                    return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
                }
                let meta = std::fs::symlink_metadata(&src)?;
                if meta.is_dir() { std::fs::remove_dir_all(&src) } else { std::fs::remove_file(&src) }
            });
            Ok(Json(OpResult { job: Some(job.id) }))
        }
        Err(e) => Err(e.into()),
    }
}

pub async fn cp(State(s): State<Shared>, Json(req): Json<MoveCopyReq>) -> ApiResult<Json<OpResult>> {
    let (src, dst, exists) = plan_transfer(&s, &req, true).await?;
    let src_is_dir = tokio::fs::metadata(&src).await?.is_dir();
    if exists {
        let dst_is_dir = tokio::fs::symlink_metadata(&dst).await?.is_dir();
        if src_is_dir != dst_is_dir {
            return Err(ApiError::Conflict("cannot overwrite a file with a directory or vice versa".into()));
        }
    }
    let job = s.jobs.create("copy", &req.from, &req.to);
    s.jobs.spawn_blocking(job.clone(), move |job| transfer(&src, &dst, job));
    Ok(Json(OpResult { job: Some(job.id) }))
}

/// Copy a file or directory tree with progress and cancellation. Symlinks are skipped.
fn transfer(src: &Path, dst: &Path, job: &std::sync::Arc<super::jobs::Job>) -> io::Result<()> {
    job.set_message("scanning");
    let total = tree_size(src)?;
    job.total.store(total, std::sync::atomic::Ordering::Relaxed);
    job.set_message("copying");
    copy_tree(src, dst, job)
}

fn tree_size(p: &Path) -> io::Result<u64> {
    let m = std::fs::symlink_metadata(p)?;
    if m.is_dir() {
        let mut sum = 0;
        for e in std::fs::read_dir(p)? {
            sum += tree_size(&e?.path())?;
        }
        Ok(sum)
    } else if m.is_file() {
        Ok(m.len())
    } else {
        Ok(0)
    }
}

fn copy_tree(src: &Path, dst: &Path, job: &super::jobs::Job) -> io::Result<()> {
    if job.is_cancelled() {
        return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
    }
    let meta = std::fs::symlink_metadata(src)?;
    let ft = meta.file_type();
    if ft.is_dir() {
        std::fs::create_dir_all(dst)?;
        for e in std::fs::read_dir(src)? {
            let e = e?;
            copy_tree(&e.path(), &dst.join(e.file_name()), job)?;
        }
        Ok(())
    } else if ft.is_file() {
        copy_file(src, dst, &meta, job)
    } else {
        Ok(()) // symlinks and special files are skipped
    }
}

fn copy_file(src: &Path, dst: &Path, meta: &Metadata, job: &super::jobs::Job) -> io::Result<()> {
    let tmp = part_path(dst);
    let result = (|| -> io::Result<()> {
        let mut r = std::fs::File::open(src)?;
        let mut w = std::fs::File::create(&tmp)?;
        let mut buf = vec![0u8; 1 << 20];
        loop {
            if job.is_cancelled() {
                return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
            }
            let n = r.read(&mut buf)?;
            if n == 0 {
                break;
            }
            w.write_all(&buf[..n])?;
            job.add_done(n as u64);
        }
        let _ = std::fs::set_permissions(&tmp, meta.permissions());
        w.sync_all()?;
        if let Ok(m) = meta.modified() {
            let _ = w.set_modified(m); // keep mtimes so `cs sync` sees copies as identical
        }
        std::fs::rename(&tmp, dst)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// Stream a directory (or file) as tar.gz. The client unpacks it directly.
pub async fn archive(State(s): State<Shared>, Query(q): Query<PathQ>) -> ApiResult<Response> {
    let p = s.sb.resolve_existing(&q.path)?;
    let name = if p == s.sb.root() {
        "root".to_string()
    } else {
        p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "root".into())
    };
    let (tx, rx) = tokio::sync::mpsc::channel::<io::Result<bytes::Bytes>>(8);
    let tx_err = tx.clone();
    let tar_name = name.clone();
    tokio::task::spawn_blocking(move || {
        if let Err(e) = archive::write_targz(&p, &tar_name, ChanWriter::new(tx)) {
            // Make the HTTP body fail so the client sees an error instead of a clean-looking EOF.
            let _ = tx_err.blocking_send(Err(e));
        }
    });
    let mut resp = Response::new(Body::from_stream(tokio_stream_from(rx)));
    let h = resp.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/gzip"));
    let safe: String = name.chars().filter(|c| c.is_ascii_alphanumeric() || "._-".contains(*c)).collect();
    if let Ok(v) = HeaderValue::from_str(&format!("attachment; filename=\"{}.tar.gz\"", if safe.is_empty() { "archive" } else { &safe })) {
        h.insert(header::CONTENT_DISPOSITION, v);
    }
    Ok(resp)
}

fn tokio_stream_from(
    mut rx: tokio::sync::mpsc::Receiver<io::Result<bytes::Bytes>>,
) -> impl futures_util::Stream<Item = io::Result<bytes::Bytes>> {
    futures_util::stream::poll_fn(move |cx| rx.poll_recv(cx))
}

/// Best-effort: some filesystems (FUSE mounts such as Drive) refuse to change times.
async fn set_mtime(path: &Path, secs: u64) {
    use std::os::unix::fs::OpenOptionsExt;
    let path = path.to_path_buf();
    let _ = tokio::task::spawn_blocking(move || {
        let f = std::fs::OpenOptions::new().write(true).custom_flags(libc::O_NOFOLLOW).open(path)?;
        f.set_modified(UNIX_EPOCH + std::time::Duration::from_secs(secs))
    })
    .await;
}

/// Recursive flat listing for sync and the desktop app. Symlinks and `.cs-part` files are hidden.
pub async fn tree(State(s): State<Shared>, Query(q): Query<TreeQ>) -> ApiResult<Json<TreeResp>> {
    let root = s.sb.resolve_existing(&q.path)?;
    if !tokio::fs::metadata(&root).await?.is_dir() {
        return Err(ApiError::BadRequest("not a directory".into()));
    }
    let limit = q.limit.unwrap_or(500_000).clamp(1, 1_000_000);
    let resp = tokio::task::spawn_blocking(move || walk_tree(&root, limit)).await.map_err(|e| ApiError::Internal(e.to_string()))?;
    Ok(Json(resp))
}

fn walk_tree(root: &Path, limit: usize) -> TreeResp {
    let mut entries = Vec::new();
    let mut truncated = false;
    let mut stack = vec![(root.to_path_buf(), String::new())];
    'outer: while let Some((dir, rel)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.ends_with(PART_SUFFIX) {
                continue;
            }
            let (Ok(ft), Ok(meta)) = (e.file_type(), e.metadata()) else { continue };
            if ft.is_symlink() || !(ft.is_dir() || ft.is_file()) {
                continue;
            }
            if entries.len() >= limit {
                truncated = true;
                break 'outer;
            }
            let path = if rel.is_empty() { name } else { format!("{rel}/{name}") };
            if ft.is_dir() {
                stack.push((e.path(), path.clone()));
            }
            entries.push(TreeEntry { path, is_dir: ft.is_dir(), size: if ft.is_dir() { 0 } else { meta.len() }, modified: mtime_secs(&meta) });
        }
    }
    entries.sort_by(|a, b| a.path.cmp(&b.path));
    TreeResp { entries, truncated }
}
