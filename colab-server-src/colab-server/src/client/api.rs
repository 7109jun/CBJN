use super::config;
use crate::common::*;
use anyhow::Result;
use bytes::Bytes;
use reqwest::{Client, RequestBuilder, Response, StatusCode};
use serde::de::DeserializeOwned;
use std::future::Future;
use std::sync::OnceLock;
use std::time::Duration;

/// The endpoint record last read from the gist during this run (for error hints and `cs info`).
pub static ENDPOINT: OnceLock<Endpoint> = OnceLock::new();

#[derive(Debug)]
pub struct HttpError {
    pub status: u16,
    pub msg: String,
}

impl std::fmt::Display for HttpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.status {
            401 => write!(f, "unauthorized: wrong or missing token (run `cs connect` again)"),
            502 | 503 | 504 | 522 | 524 | 530 => write!(f, "server unreachable through the tunnel (HTTP {}). Is the runtime still alive?", self.status),
            _ => write!(f, "{} (HTTP {})", self.msg, self.status),
        }
    }
}

impl std::error::Error for HttpError {}

pub fn http_status(e: &anyhow::Error) -> Option<u16> {
    e.downcast_ref::<HttpError>().map(|h| h.status)
}

pub fn is_retryable(e: &anyhow::Error) -> bool {
    if let Some(h) = e.downcast_ref::<HttpError>() {
        return h.status >= 500 || h.status == 429 || h.status == 408;
    }
    if e.downcast_ref::<reqwest::Error>().is_some() {
        return true;
    }
    if let Some(io) = e.downcast_ref::<std::io::Error>() {
        use std::io::ErrorKind::*;
        return matches!(io.kind(), ConnectionReset | ConnectionAborted | TimedOut | UnexpectedEof | BrokenPipe | Interrupted);
    }
    false
}

/// Retry transient failures with exponential backoff.
pub async fn retry<T, F, Fut>(mut f: F) -> Result<T>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<T>>,
{
    let mut attempt = 0u32;
    loop {
        match f().await {
            Ok(v) => return Ok(v),
            Err(e) if is_retryable(&e) && attempt < 5 => {
                attempt += 1;
                tokio::time::sleep(Duration::from_millis(500 * 2u64.pow(attempt.min(5)))).await;
            }
            Err(e) => return Err(e),
        }
    }
}

pub struct Api {
    pub http: Client,
    base: String,
    token: String,
}

impl Api {
    pub fn new(url: &str, token: &str) -> Result<Self> {
        let http = Client::builder()
            .user_agent(concat!("cs/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(120))
            .build()?;
        Ok(Self { http, base: url.trim_end_matches('/').to_string(), token: token.to_string() })
    }

    /// Build the client from `CS_URL`/`CS_TOKEN`, or from the saved profile. With automatic
    /// reconnect set up (`cs setup`), the current address is looked up from the gist first.
    pub async fn from_config() -> Result<Self> {
        if let (Ok(url), Ok(token)) = (std::env::var("CS_URL"), std::env::var("CS_TOKEN")) {
            return Self::new(&url, &token);
        }
        let mut p = config::load()?;
        if let (Some(id), Some(gt)) = (p.gist_id.clone(), p.github_token.clone()) {
            match crate::gist::Gist::new(Client::new(), &gt).read(&id).await {
                Ok(ep) => {
                    let _ = ENDPOINT.set(ep.clone());
                    if ep.state == "stopped" {
                        anyhow::bail!(
                            "the server shut down {} ago. Start it again in your Colab/Kaggle notebook (it publishes its new address by itself)",
                            super::fmt::age(super::fmt::now_secs().saturating_sub(ep.updated))
                        );
                    }
                    if ep.url != p.url {
                        p.url = ep.url;
                        let _ = config::save(&p);
                    }
                }
                Err(e) if !p.url.is_empty() => eprintln!("warning: {e:#}; using the last known address"),
                Err(e) => return Err(e.context("cannot look up the server address")),
            }
        }
        if p.url.is_empty() {
            anyhow::bail!("the server address is not known yet. Start the server in your notebook; once it publishes its address `cs` finds it by itself");
        }
        Self::new(&p.url, &p.token)
    }

    pub fn url(&self, route: &str, params: &[(&str, &str)]) -> String {
        let mut u = format!("{}{}", self.base, route);
        for (i, (k, v)) in params.iter().enumerate() {
            u.push(if i == 0 { '?' } else { '&' });
            u.push_str(k);
            u.push('=');
            u.push_str(&urlencoding::encode(v));
        }
        u
    }

    pub fn get(&self, url: &str) -> RequestBuilder {
        self.http.get(url).bearer_auth(&self.token)
    }

    fn put(&self, url: &str) -> RequestBuilder {
        self.http.put(url).bearer_auth(&self.token)
    }

    fn post(&self, url: &str) -> RequestBuilder {
        self.http.post(url).bearer_auth(&self.token)
    }

    fn delete(&self, url: &str) -> RequestBuilder {
        self.http.delete(url).bearer_auth(&self.token)
    }

    pub async fn check(resp: Response) -> Result<Response> {
        if resp.status().is_success() {
            return Ok(resp);
        }
        let status = resp.status().as_u16();
        let body = resp.text().await.unwrap_or_default();
        let msg = serde_json::from_str::<ErrorBody>(&body).map(|e| e.error).unwrap_or_else(|_| {
            let t = body.trim();
            if t.len() > 200 { format!("{}...", &t[..200]) } else { t.to_string() }
        });
        Err(HttpError { status, msg }.into())
    }

    async fn json<T: DeserializeOwned>(rb: RequestBuilder) -> Result<T> {
        let resp = Self::check(rb.send().await?).await?;
        Ok(resp.json().await?)
    }

    pub async fn system(&self) -> Result<SystemInfo> {
        retry(|| async { Self::json(self.get(&self.url("/api/system", &[]))).await }).await
    }

    pub async fn list(&self, path: &str) -> Result<ListResp> {
        retry(|| async { Self::json(self.get(&self.url("/api/list", &[("path", path)]))).await }).await
    }

    /// `None` if the path does not exist.
    pub async fn stat(&self, path: &str) -> Result<Option<Stat>> {
        let r = retry(|| async { Self::json::<Stat>(self.get(&self.url("/api/stat", &[("path", path)]))).await }).await;
        match r {
            Ok(s) => Ok(Some(s)),
            Err(e) if http_status(&e) == Some(404) => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub async fn mkdir(&self, path: &str) -> Result<()> {
        let body = MkdirReq { path: path.into(), parents: true };
        retry(|| async { Self::json::<OpResult>(self.post(&self.url("/api/mkdir", &[])).json(&body)).await.map(|_| ()) }).await
    }

    pub async fn rm(&self, path: &str, recursive: bool) -> Result<()> {
        let rec = if recursive { "true" } else { "false" };
        Self::json::<OpResult>(self.delete(&self.url("/api/path", &[("path", path), ("recursive", rec)]))).await.map(|_| ())
    }

    pub async fn mv(&self, from: &str, to: &str, overwrite: bool) -> Result<OpResult> {
        let body = MoveCopyReq { from: from.into(), to: to.into(), overwrite };
        Self::json(self.post(&self.url("/api/move", &[])).json(&body)).await
    }

    pub async fn cp(&self, from: &str, to: &str, overwrite: bool) -> Result<OpResult> {
        let body = MoveCopyReq { from: from.into(), to: to.into(), overwrite };
        Self::json(self.post(&self.url("/api/copy", &[])).json(&body)).await
    }

    pub async fn start_download(&self, req: &DownloadRequest) -> Result<u64> {
        let r: OpResult = Self::json(self.post(&self.url("/api/jobs/download", &[])).json(req)).await?;
        r.job.ok_or_else(|| anyhow::anyhow!("server did not return a job id"))
    }

    pub async fn job(&self, id: u64) -> Result<JobInfo> {
        retry(|| async { Self::json(self.get(&self.url(&format!("/api/jobs/{id}"), &[]))).await }).await
    }

    pub async fn jobs(&self) -> Result<Vec<JobInfo>> {
        retry(|| async { Self::json(self.get(&self.url("/api/jobs", &[]))).await }).await
    }

    pub async fn cancel(&self, id: u64) -> Result<JobInfo> {
        Self::json(self.delete(&self.url(&format!("/api/jobs/{id}"), &[]))).await
    }

    /// One chunk of a (resumable) upload. See the server's `write_file`.
    #[allow(clippy::too_many_arguments)]
    pub async fn put_chunk(&self, remote: &str, offset: u64, fin: bool, total: u64, overwrite: bool, if_match: Option<&str>, mtime: Option<u64>, data: Bytes) -> Result<PutResp> {
        let b = |v: bool| if v { "true" } else { "false" };
        let mut params = vec![
            ("path", remote.to_string()),
            ("offset", offset.to_string()),
            ("final", b(fin).to_string()),
            ("total", total.to_string()),
            ("overwrite", b(overwrite).to_string()),
        ];
        if let (true, Some(m)) = (fin, mtime) {
            params.push(("mtime", m.to_string()));
        }
        let borrowed: Vec<(&str, &str)> = params.iter().map(|(k, v)| (*k, v.as_str())).collect();
        let url = self.url("/api/file", &borrowed);
        let mut rb = self.put(&url).body(data);
        if let Some(m) = if_match {
            rb = rb.header("x-cs-if-match", m);
        }
        Self::json(rb).await
    }

    /// Fetch a whole (small) file into memory.
    pub async fn read_all(&self, path: &str) -> Result<Vec<u8>> {
        retry(|| async {
            let resp = Self::check(self.get(&self.url("/api/file", &[("path", path)])).send().await?).await?;
            Ok(resp.bytes().await?.to_vec())
        })
        .await
    }

    pub async fn get_range(&self, path: &str, start: u64) -> Result<Response> {
        let url = self.url("/api/file", &[("path", path)]);
        let mut rb = self.get(&url);
        if start > 0 {
            rb = rb.header(reqwest::header::RANGE, format!("bytes={start}-"));
        }
        let resp = Self::check(rb.send().await?).await?;
        if start > 0 && resp.status() != StatusCode::PARTIAL_CONTENT {
            return Err(HttpError { status: 400, msg: "server ignored the Range header; cannot resume".into() }.into());
        }
        Ok(resp)
    }

    /// Recursive listing. `None` if the directory does not exist.
    pub async fn tree(&self, path: &str) -> Result<Option<TreeResp>> {
        let r = retry(|| async { Self::json::<TreeResp>(self.get(&self.url("/api/tree", &[("path", path)]))).await }).await;
        match r {
            Ok(t) => Ok(Some(t)),
            Err(e) if http_status(&e) == Some(404) => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub async fn start_extract(&self, req: &ExtractRequest) -> Result<u64> {
        let r: OpResult = Self::json(self.post(&self.url("/api/jobs/extract", &[])).json(req)).await?;
        r.job.ok_or_else(|| anyhow::anyhow!("server did not return a job id"))
    }

    pub async fn archive(&self, path: &str) -> Result<Response> {
        Self::check(self.get(&self.url("/api/archive", &[("path", path)])).send().await?).await
    }
}
