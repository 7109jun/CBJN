//! Tiny GitHub Gist client. A *secret* gist is the rendezvous point between the runtime
//! (which publishes its current tunnel URL) and the PC (which looks it up). The access token is
//! never stored there: it is a fixed secret the user configures on both sides.

use crate::common::Endpoint;
use anyhow::{Context, Result, bail};
use reqwest::{Client, RequestBuilder, Response, StatusCode};
use serde_json::json;
use std::time::Duration;

pub const FILE: &str = "cs-endpoint.json";

fn api_base() -> String {
    // Overridable for tests / GitHub Enterprise.
    std::env::var("CS_GITHUB_API").unwrap_or_else(|_| "https://api.github.com".into()).trim_end_matches('/').to_string()
}

#[derive(Clone)]
pub struct Gist {
    http: Client,
    token: String,
}

fn explain(status: StatusCode, what: &str) -> anyhow::Error {
    match status.as_u16() {
        401 => anyhow::anyhow!("{what}: GitHub rejected the token (401). Create a token with the 'gist' scope"),
        403 => anyhow::anyhow!("{what}: GitHub refused (403): wrong token scope or rate limit"),
        404 => anyhow::anyhow!("{what}: gist not found (404). Check the gist id, and that the token belongs to its owner"),
        s => anyhow::anyhow!("{what}: GitHub returned HTTP {s}"),
    }
}

impl Gist {
    pub fn new(http: Client, token: &str) -> Self {
        Self { http, token: token.trim().to_string() }
    }

    fn req(&self, rb: RequestBuilder) -> RequestBuilder {
        rb.bearer_auth(&self.token)
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .header("User-Agent", concat!("cs/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(20))
    }

    async fn check(r: Response, what: &str) -> Result<Response> {
        if r.status().is_success() { Ok(r) } else { Err(explain(r.status(), what)) }
    }

    /// Create a new *secret* gist holding a placeholder endpoint. Returns its id.
    pub async fn create(&self, ep: &Endpoint) -> Result<String> {
        let body = json!({
            "description": "cs endpoint (Colab Server). Contains only the current tunnel URL, never a token.",
            "public": false,
            "files": { FILE: { "content": serde_json::to_string_pretty(ep)? } }
        });
        let r = self.req(self.http.post(format!("{}/gists", api_base()))).json(&body).send().await.context("contacting GitHub")?;
        let v: serde_json::Value = Self::check(r, "creating the gist").await?.json().await?;
        v["id"].as_str().map(String::from).context("GitHub did not return a gist id")
    }

    pub async fn update(&self, id: &str, ep: &Endpoint) -> Result<()> {
        let body = json!({ "files": { FILE: { "content": serde_json::to_string_pretty(ep)? } } });
        let r = self.req(self.http.patch(format!("{}/gists/{id}", api_base()))).json(&body).send().await.context("contacting GitHub")?;
        Self::check(r, "publishing the endpoint").await?;
        Ok(())
    }

    /// `update` with retries for transient failures (bad auth/404 fail immediately).
    pub async fn update_retry(&self, id: &str, ep: &Endpoint) -> Result<()> {
        let mut last = None;
        for attempt in 0..4u32 {
            match self.update(id, ep).await {
                Ok(()) => return Ok(()),
                Err(e) => {
                    let msg = format!("{e:#}");
                    let permanent = msg.contains("(401)") || msg.contains("(403)") || msg.contains("(404)");
                    last = Some(e);
                    if permanent {
                        break;
                    }
                    tokio::time::sleep(Duration::from_secs(2u64.pow(attempt))).await;
                }
            }
        }
        bail!("{:#}", last.unwrap())
    }

    pub async fn read(&self, id: &str) -> Result<Endpoint> {
        let r = self.req(self.http.get(format!("{}/gists/{id}", api_base()))).send().await.context("contacting GitHub")?;
        let v: serde_json::Value = Self::check(r, "reading the endpoint gist").await?.json().await?;
        let content = v["files"][FILE]["content"].as_str().with_context(|| format!("gist has no {FILE} file"))?;
        serde_json::from_str(content).context("the endpoint file is not valid JSON")
    }
}
