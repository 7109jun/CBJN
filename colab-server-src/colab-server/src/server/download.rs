//! "Download this URL onto the runtime" jobs: multi-connection, resumable, checksum, extract.
//!
//! Every request goes to the *original* URL (redirects are followed each time). That keeps
//! short-lived signed CDN URLs (Hugging Face, S3, ...) fresh on retries, and lets reqwest strip
//! `Authorization` on cross-origin redirects.

use super::archive;
use super::error::{ApiError, ApiResult};
use super::fsops::part_path;
use super::jobs::Job;
use super::Shared;
use crate::common::*;
use anyhow::{Context, Result, anyhow, bail};
use axum::{Json, extract::State};
use reqwest::header::{CONTENT_DISPOSITION, CONTENT_RANGE, HeaderMap, HeaderName, HeaderValue, RANGE};
use reqwest::{Client, Response, StatusCode};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio::io::{AsyncSeekExt, AsyncWriteExt};

const MAX_RETRIES: u32 = 5;
const MULTI_MIN_SIZE: u64 = 16 * 1024 * 1024;

/// A failure that retrying cannot fix (4xx other than 408/429).
#[derive(Debug)]
struct Fatal(String);
impl std::fmt::Display for Fatal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Fatal {}

fn retryable(e: &anyhow::Error) -> bool {
    e.downcast_ref::<Fatal>().is_none()
}

fn status_error(status: StatusCode) -> anyhow::Error {
    let msg = format!("server returned {status}");
    if status.is_client_error() && status != StatusCode::REQUEST_TIMEOUT && status != StatusCode::TOO_MANY_REQUESTS {
        Fatal(msg).into()
    } else {
        anyhow!(msg)
    }
}

async fn backoff(attempt: u32) {
    tokio::time::sleep(Duration::from_millis(500 * 2u64.pow(attempt.min(5)))).await;
}

pub async fn start(State(s): State<Shared>, Json(req): Json<DownloadRequest>) -> ApiResult<Json<OpResult>> {
    let url = reqwest::Url::parse(&req.url).map_err(|e| ApiError::BadRequest(format!("invalid URL: {e}")))?;
    if url.scheme() != "http" && url.scheme() != "https" {
        return Err(ApiError::BadRequest("only http/https URLs are supported".into()));
    }
    s.sb.resolve_new(&req.dest)?; // fail fast on sandbox violations
    parse_headers(&req.headers).map_err(|e| ApiError::BadRequest(e.to_string()))?;
    let job = s.jobs.create("download", &req.url, &req.dest);
    let s2 = s.clone();
    s.jobs.spawn_async(job.clone(), move |job| run(s2, job, req));
    Ok(Json(OpResult { job: Some(job.id) }))
}

fn parse_headers(list: &[String]) -> Result<HeaderMap> {
    let mut map = HeaderMap::new();
    for h in list {
        let (k, v) = h.split_once(':').with_context(|| format!("bad header '{h}' (expected 'Name: value')"))?;
        map.append(
            HeaderName::from_bytes(k.trim().as_bytes()).with_context(|| format!("bad header name '{}'", k.trim()))?,
            HeaderValue::from_str(v.trim()).with_context(|| format!("bad header value for '{}'", k.trim()))?,
        );
    }
    Ok(map)
}

fn sanitize_filename(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("").trim();
    let cleaned: String = base.chars().filter(|c| !c.is_control()).collect();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." { "download".into() } else { cleaned }
}

fn filename_from(orig: &str, resp: &Response) -> String {
    if let Some(cd) = resp.headers().get(CONTENT_DISPOSITION).and_then(|v| v.to_str().ok()) {
        let lower = cd.to_ascii_lowercase();
        if let Some(i) = lower.find("filename*=") {
            let v = cd[i + 10..].split(';').next().unwrap_or("").trim();
            if let Some((_, enc)) = v.split_once("''") {
                if let Ok(d) = urlencoding::decode(enc) {
                    return sanitize_filename(&d);
                }
            }
        }
        if let Some(i) = lower.find("filename=") {
            let v = cd[i + 9..].split(';').next().unwrap_or("").trim().trim_matches('"');
            if !v.is_empty() {
                return sanitize_filename(v);
            }
        }
    }
    let from_url = |u: &reqwest::Url| {
        u.path_segments().and_then(|mut s| s.next_back()).filter(|s| !s.is_empty()).map(|s| {
            urlencoding::decode(s).map(|d| d.into_owned()).unwrap_or_else(|_| s.to_string())
        })
    };
    reqwest::Url::parse(orig)
        .ok()
        .and_then(|u| from_url(&u))
        .or_else(|| from_url(resp.url()))
        .map(|n| sanitize_filename(&n))
        .unwrap_or_else(|| "download".into())
}

fn archive_stem(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    for ext in [".tar.gz", ".tgz", ".tar", ".zip"] {
        if lower.ends_with(ext) {
            return name[..name.len() - ext.len()].to_string();
        }
    }
    format!("{name}.extracted")
}

async fn run(s: Shared, job: Arc<Job>, req: DownloadRequest) -> Result<()> {
    let headers = parse_headers(&req.headers)?;
    job.set_message("connecting");

    // Probe with a 1-byte range: tells us size + range support in one round trip.
    let mut probe = s.http.get(&req.url).headers(headers.clone()).header(RANGE, "bytes=0-0").send().await.context("request failed")?;
    if probe.status() == StatusCode::RANGE_NOT_SATISFIABLE {
        // Empty file: ask again without a range.
        probe = s.http.get(&req.url).headers(headers.clone()).send().await.context("request failed")?;
    }
    if !probe.status().is_success() {
        bail!("server returned {}", probe.status());
    }
    let total_from_range = (probe.status() == StatusCode::PARTIAL_CONTENT)
        .then(|| {
            probe
                .headers()
                .get(CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.rsplit_once('/'))
                .and_then(|(_, t)| t.trim().parse::<u64>().ok())
        })
        .flatten();
    let range_ok = total_from_range.is_some();
    let total = total_from_range.or_else(|| probe.content_length());
    let filename = filename_from(&req.url, &probe);

    // Work out the destination file.
    let dest_is_dir = req.dest.ends_with('/') || s.sb.resolve_existing(&req.dest).map(|p| p.is_dir()).unwrap_or(false);
    let target: PathBuf = if dest_is_dir {
        s.sb.resolve_new(&format!("{}/{}", req.dest.trim_end_matches('/'), filename))?
    } else {
        s.sb.resolve_new(&req.dest)?
    };
    if target == s.sb.root() {
        bail!("destination is the server root");
    }
    match tokio::fs::symlink_metadata(&target).await {
        Ok(m) if m.is_dir() => bail!("destination is a directory"),
        Ok(_) if !req.overwrite => bail!("{} already exists (use overwrite)", s.sb.to_virtual(&target)),
        _ => {}
    }
    if let Some(parent) = target.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let part = part_path(&target);
    job.total.store(total.unwrap_or(0), Ordering::Relaxed);
    job.set_message(format!("downloading {}", s.sb.to_virtual(&target)));

    let conns = req.connections.unwrap_or(8).clamp(1, 16);
    match (range_ok, total) {
        (true, Some(t)) if conns > 1 && t >= MULTI_MIN_SIZE => {
            drop(probe);
            download_multi(&s.http, &req.url, &headers, &part, t, conns, &job).await?;
        }
        (true, t) => {
            drop(probe);
            download_single(&s.http, &req.url, &headers, &part, t, true, None, &job).await?;
        }
        (false, t) => {
            download_single(&s.http, &req.url, &headers, &part, t, false, Some(probe), &job).await?;
        }
    }

    // Finalize: size check, fsync (matters on Drive), checksum, atomic rename.
    let len = tokio::fs::metadata(&part).await?.len();
    if let Some(t) = total {
        if len != t {
            bail!("incomplete download: {len} of {t} bytes");
        }
    }
    tokio::fs::File::open(&part).await?.sync_all().await?;
    if let Some(expected) = &req.sha256 {
        job.set_message("verifying checksum");
        let got = sha256_file(&part).await?;
        if !got.eq_ignore_ascii_case(expected.trim()) {
            let _ = tokio::fs::remove_file(&part).await;
            bail!("sha256 mismatch: expected {}, got {got}", expected.trim());
        }
    }
    tokio::fs::rename(&part, &target).await?;

    if req.extract {
        job.set_message("extracting");
        let name = target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let out_dir = target.parent().unwrap_or(Path::new("/")).join(archive_stem(&name));
        let archive_path = target.clone();
        let j = job.clone();
        let n = tokio::task::spawn_blocking(move || archive::extract(&archive_path, &out_dir, &|| j.is_cancelled()))
            .await
            .map_err(|e| anyhow!("extract task failed: {e}"))?
            .context("extraction failed")?;
        job.set_message(format!("extracted {n} files"));
    } else {
        job.set_message("saved");
    }
    Ok(())
}

async fn sha256_file(path: &Path) -> Result<String> {
    let path = path.to_path_buf();
    tokio::task::spawn_blocking(move || -> std::io::Result<String> {
        use std::io::Read;
        let mut f = std::fs::File::open(path)?;
        let mut h = Sha256::new();
        let mut buf = vec![0u8; 1 << 20];
        loop {
            let n = f.read(&mut buf)?;
            if n == 0 {
                break;
            }
            h.update(&buf[..n]);
        }
        Ok(hex::encode(h.finalize()))
    })
    .await?
    .map_err(Into::into)
}

#[allow(clippy::too_many_arguments)]
async fn download_single(
    client: &Client,
    url: &str,
    headers: &HeaderMap,
    part: &Path,
    total: Option<u64>,
    range_ok: bool,
    mut first: Option<Response>,
    job: &Arc<Job>,
) -> Result<()> {
    let mut attempt = 0;
    loop {
        match single_once(client, url, headers, part, total, range_ok, &mut first, job).await {
            Ok(()) => return Ok(()),
            Err(e) if retryable(&e) && attempt < MAX_RETRIES => {
                attempt += 1;
                job.set_message(format!("retrying ({attempt}/{MAX_RETRIES}): {e:#}"));
                backoff(attempt).await;
            }
            Err(e) => return Err(e),
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn single_once(
    client: &Client,
    url: &str,
    headers: &HeaderMap,
    part: &Path,
    total: Option<u64>,
    range_ok: bool,
    first: &mut Option<Response>,
    job: &Arc<Job>,
) -> Result<()> {
    let existing = tokio::fs::metadata(part).await.map(|m| m.len()).unwrap_or(0);
    let mut start = if range_ok { existing } else { 0 };
    if let Some(t) = total {
        if start > t {
            start = 0;
        }
        if start == t && t > 0 {
            job.done.store(t, Ordering::Relaxed);
            return Ok(());
        }
    }
    let mut resp = match first.take() {
        Some(r) if start == 0 => r,
        _ => {
            let mut rb = client.get(url).headers(headers.clone());
            if start > 0 {
                rb = rb.header(RANGE, format!("bytes={start}-"));
            }
            rb.send().await?
        }
    };
    if start > 0 && resp.status() != StatusCode::PARTIAL_CONTENT {
        // Server ignored the range: discard the partial file and restart from byte 0.
        let _ = tokio::fs::remove_file(part).await;
        bail!("server did not honor resume; restarting");
    }
    if !resp.status().is_success() {
        return Err(status_error(resp.status()));
    }
    let mut f = if start == 0 {
        tokio::fs::File::create(part).await?
    } else {
        tokio::fs::OpenOptions::new().append(true).open(part).await?
    };
    job.done.store(start, Ordering::Relaxed);
    while let Some(chunk) = resp.chunk().await? {
        f.write_all(&chunk).await?;
        job.add_done(chunk.len() as u64);
    }
    f.flush().await?;
    let len = f.metadata().await?.len();
    if let Some(t) = total {
        if len != t {
            bail!("connection closed early ({len} of {t} bytes)");
        }
    }
    Ok(())
}

async fn download_multi(client: &Client, url: &str, headers: &HeaderMap, part: &Path, total: u64, conns: usize, job: &Arc<Job>) -> Result<()> {
    {
        let f = tokio::fs::File::create(part).await?;
        f.set_len(total).await?;
    }
    job.done.store(0, Ordering::Relaxed);
    let piece = (total / (conns as u64 * 4)).clamp(4 << 20, 64 << 20);
    let pieces = total.div_ceil(piece);
    let next = Arc::new(AtomicU64::new(0));
    let mut set = tokio::task::JoinSet::new();
    for _ in 0..conns.min(pieces as usize) {
        let (client, url, headers, part, job, next) =
            (client.clone(), url.to_string(), headers.clone(), part.to_path_buf(), job.clone(), next.clone());
        set.spawn(async move { worker(client, url, headers, part, total, piece, pieces, next, job).await });
    }
    while let Some(r) = set.join_next().await {
        let err = match r {
            Ok(Ok(())) => continue,
            Ok(Err(e)) => e,
            Err(e) => anyhow!("download worker failed: {e}"),
        };
        set.abort_all();
        return Err(err);
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn worker(
    client: Client,
    url: String,
    headers: HeaderMap,
    part: PathBuf,
    total: u64,
    piece: u64,
    pieces: u64,
    next: Arc<AtomicU64>,
    job: Arc<Job>,
) -> Result<()> {
    let mut f = tokio::fs::OpenOptions::new().write(true).open(&part).await?;
    loop {
        let i = next.fetch_add(1, Ordering::SeqCst);
        if i >= pieces {
            return Ok(());
        }
        let start = i * piece;
        let end = (start + piece).min(total) - 1;
        let mut pos = start;
        let mut attempt = 0;
        while pos <= end {
            if let Err(e) = fetch_range(&client, &url, &headers, &mut f, &mut pos, end, &job).await {
                if !retryable(&e) || attempt >= MAX_RETRIES {
                    return Err(e);
                }
                attempt += 1;
                backoff(attempt).await;
            }
        }
    }
}

/// Fetch `pos..=end`, advancing `pos` as bytes land on disk so a retry resumes mid-piece.
async fn fetch_range(client: &Client, url: &str, headers: &HeaderMap, f: &mut tokio::fs::File, pos: &mut u64, end: u64, job: &Arc<Job>) -> Result<()> {
    let mut resp = client.get(url).headers(headers.clone()).header(RANGE, format!("bytes={}-{}", *pos, end)).send().await?;
    if resp.status() != StatusCode::PARTIAL_CONTENT {
        return Err(status_error(resp.status()));
    }
    f.seek(std::io::SeekFrom::Start(*pos)).await?;
    while let Some(chunk) = resp.chunk().await? {
        let remaining = end + 1 - *pos;
        let take = (chunk.len() as u64).min(remaining) as usize;
        f.write_all(&chunk[..take]).await?;
        *pos += take as u64;
        job.add_done(take as u64);
        if *pos > end {
            break;
        }
    }
    if *pos <= end {
        bail!("connection closed early");
    }
    Ok(())
}
