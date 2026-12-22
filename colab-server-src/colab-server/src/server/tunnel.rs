//! cloudflared quick-tunnel supervisor: finds/downloads the binary, starts it, parses the
//! public URL from its log, waits until the URL answers, and restarts it if it dies.

use anyhow::{Context, Result, bail};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};

/// Extract the `https://<name>.trycloudflare.com` URL from a cloudflared log line.
pub fn find_url(line: &str) -> Option<String> {
    let i = line.find("https://")?;
    let rest = &line[i..];
    let end = rest.find(|c: char| c.is_whitespace() || c == '|' || c == '"').unwrap_or(rest.len());
    let url = rest[..end].trim_end_matches('/');
    (url.ends_with(".trycloudflare.com") && !url.contains("://api.trycloudflare.com")).then(|| url.to_string())
}

fn find_in_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(name)).find(|p| p.is_file())
}

pub async fn locate_or_download(explicit: Option<&str>, http: &reqwest::Client) -> Result<PathBuf> {
    if let Some(p) = explicit {
        let p = PathBuf::from(p);
        if p.is_file() {
            return Ok(p);
        }
        bail!("cloudflared not found at {}", p.display());
    }
    if let Some(p) = find_in_path("cloudflared") {
        return Ok(p);
    }
    let cache = dirs::cache_dir().unwrap_or_else(|| PathBuf::from("/tmp")).join("cs");
    let bin = cache.join("cloudflared");
    if bin.is_file() {
        return Ok(bin);
    }
    let asset = match std::env::consts::ARCH {
        "x86_64" => "cloudflared-linux-amd64",
        "aarch64" => "cloudflared-linux-arm64",
        other => bail!("no cloudflared build known for architecture '{other}'; install it and pass --cloudflared"),
    };
    let url = format!("https://github.com/cloudflare/cloudflared/releases/latest/download/{asset}");
    eprintln!("cloudflared not found; downloading {asset} ...");
    tokio::fs::create_dir_all(&cache).await?;
    let tmp = cache.join("cloudflared.download");
    let mut resp = http.get(&url).send().await.context("downloading cloudflared")?;
    if !resp.status().is_success() {
        bail!("downloading cloudflared failed: {}", resp.status());
    }
    let mut f = tokio::fs::File::create(&tmp).await?;
    while let Some(chunk) = resp.chunk().await? {
        f.write_all(&chunk).await?;
    }
    f.flush().await?;
    drop(f);
    use std::os::unix::fs::PermissionsExt;
    tokio::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755)).await?;
    tokio::fs::rename(&tmp, &bin).await?;
    Ok(bin)
}

struct Tunnel {
    child: Child,
    url: String,
}

async fn launch(bin: &Path, port: u16) -> Result<Tunnel> {
    let mut child = Command::new(bin)
        .args(["tunnel", "--no-autoupdate", "--url", &format!("http://127.0.0.1:{port}")])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .with_context(|| format!("failed to start {}", bin.display()))?;
    let stderr = child.stderr.take().context("no stderr from cloudflared")?;
    let (tx, rx) = tokio::sync::oneshot::channel::<String>();
    let tail: Arc<Mutex<Vec<String>>> = Arc::default();
    let tail2 = tail.clone();
    let debug = std::env::var_os("CS_DEBUG").is_some();
    tokio::spawn(async move {
        let mut lines = BufReader::new(stderr).lines();
        let mut tx = Some(tx);
        while let Ok(Some(line)) = lines.next_line().await {
            if debug {
                eprintln!("[cloudflared] {line}");
            }
            {
                let mut t = tail2.lock().unwrap();
                t.push(line.clone());
                if t.len() > 6 {
                    t.remove(0);
                }
            }
            if tx.is_some() {
                if let Some(u) = find_url(&line) {
                    if let Some(tx) = tx.take() {
                        let _ = tx.send(u);
                    }
                }
            }
        }
    });
    match tokio::time::timeout(Duration::from_secs(60), rx).await {
        Ok(Ok(url)) => Ok(Tunnel { child, url }),
        Ok(Err(_)) => bail!("cloudflared exited before publishing a URL:\n{}", tail.lock().unwrap().join("\n")),
        Err(_) => bail!("timed out waiting for cloudflared to publish a URL:\n{}", tail.lock().unwrap().join("\n")),
    }
}

async fn wait_reachable(http: &reqwest::Client, url: &str) -> bool {
    if std::env::var_os("CS_SKIP_TUNNEL_CHECK").is_some() {
        return true; // used by the test-suite, whose fake tunnel URL is not routable
    }
    for _ in 0..30 {
        if let Ok(r) = http.get(format!("{url}/healthz")).send().await {
            if r.status().is_success() {
                return true;
            }
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    false
}

/// Runs forever: (re)starts the tunnel and calls `announce(url)` for every new public URL.
pub async fn supervise(bin: PathBuf, port: u16, http: reqwest::Client, hint: Option<&'static str>, announce: impl Fn(&str) + Send + 'static) {
    loop {
        match launch(&bin, port).await {
            Ok(mut t) => {
                if !wait_reachable(&http, &t.url).await {
                    eprintln!("warning: {} is not answering yet (DNS may still be propagating)", t.url);
                }
                announce(&t.url);
                let status = t.child.wait().await;
                eprintln!("tunnel stopped ({status:?}); restarting - a NEW url will be printed");
            }
            Err(e) => {
                eprintln!("tunnel error: {e:#}");
                if let Some(h) = hint {
                    eprintln!("hint: {h}");
                }
            }
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::find_url;

    #[test]
    fn parses_quick_tunnel_banner() {
        let l = "2026-12-20T07:00:00Z INF |  https://quiet-river-abcd.trycloudflare.com                      |";
        assert_eq!(find_url(l).as_deref(), Some("https://quiet-river-abcd.trycloudflare.com"));
    }

    #[test]
    fn ignores_api_host_and_noise() {
        assert_eq!(find_url(r#"ERR Post "https://api.trycloudflare.com/tunnel": dial tcp: lookup failed"#), None);
        assert_eq!(find_url("INF Requesting new quick Tunnel on trycloudflare.com..."), None);
        assert_eq!(find_url("INF Registered tunnel connection https://example.com"), None);
    }
}
