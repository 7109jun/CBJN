mod archive;
mod download;
mod error;
mod fsops;
mod jobs;
mod platform;
mod sandbox;
mod tunnel;

use crate::cli::ServeArgs;
use crate::common::JobInfo;
use anyhow::{Context, Result, bail};
use axum::{
    Json, Router,
    extract::{Path as AxPath, Request, State},
    http::header,
    middleware::{self, Next},
    response::Response,
    routing::{delete, get, post},
};
use error::{ApiError, ApiResult};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use subtle::ConstantTimeEq;

pub struct AppState {
    pub sb: sandbox::Sandbox,
    pub token_hash: [u8; 32],
    pub jobs: jobs::Jobs,
    pub platform: platform::Platform,
    pub started: Instant,
    pub http: reqwest::Client,
}

pub type Shared = Arc<AppState>;

fn sha(s: &str) -> [u8; 32] {
    Sha256::digest(s.as_bytes()).into()
}

async fn auth(State(s): State<Shared>, req: Request, next: Next) -> Result<Response, ApiError> {
    let given = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .unwrap_or("");
    // Compare fixed-length digests in constant time.
    if bool::from(sha(given).ct_eq(&s.token_hash)) {
        Ok(next.run(req).await)
    } else {
        Err(ApiError::Unauthorized)
    }
}

async fn list_jobs(State(s): State<Shared>) -> Json<Vec<JobInfo>> {
    Json(s.jobs.list())
}

async fn get_job(State(s): State<Shared>, AxPath(id): AxPath<u64>) -> ApiResult<Json<JobInfo>> {
    s.jobs.get(id).map(|j| Json(j.snapshot())).ok_or_else(|| ApiError::NotFound(format!("no job {id}")))
}

async fn cancel_job(State(s): State<Shared>, AxPath(id): AxPath<u64>) -> ApiResult<Json<JobInfo>> {
    let job = s.jobs.get(id).ok_or_else(|| ApiError::NotFound(format!("no job {id}")))?;
    job.cancel.cancel();
    // Give the job a moment to observe the cancellation so the reply shows the final state.
    for _ in 0..20 {
        if job.snapshot().state.is_finished() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    Ok(Json(job.snapshot()))
}

fn random_token() -> Result<String> {
    let mut buf = [0u8; 32];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut buf)?;
    Ok(hex::encode(buf))
}

pub fn router(state: Shared) -> Router {
    let api = Router::new()
        .route("/api/system", get(fsops::system))
        .route("/api/list", get(fsops::list))
        .route("/api/stat", get(fsops::stat))
        .route("/api/file", get(fsops::read_file).put(fsops::write_file))
        .route("/api/archive", get(fsops::archive))
        .route("/api/mkdir", post(fsops::mkdir))
        .route("/api/move", post(fsops::mv))
        .route("/api/copy", post(fsops::cp))
        .route("/api/path", delete(fsops::rm))
        .route("/api/jobs", get(list_jobs))
        .route("/api/jobs/download", post(download::start))
        .route("/api/jobs/{id}", get(get_job).delete(cancel_job))
        .layer(middleware::from_fn_with_state(state.clone(), auth));
    Router::new().route("/healthz", get(|| async { "ok" })).merge(api).with_state(state)
}

pub async fn serve(args: ServeArgs) -> Result<()> {
    let platform = platform::Platform::parse(&args.platform)?;
    let root = args.root.as_deref().map(PathBuf::from).unwrap_or_else(|| platform.default_root());
    let sb = sandbox::Sandbox::new(&root).with_context(|| format!("cannot use root {}", root.display()))?;
    let token = match &args.token {
        Some(t) if t.len() >= 16 => t.clone(),
        Some(_) => bail!("--token must be at least 16 characters"),
        None => random_token()?,
    };
    let http = reqwest::Client::builder()
        .user_agent(concat!("cs/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(20))
        .read_timeout(Duration::from_secs(60))
        .build()?;
    let state = Arc::new(AppState {
        sb,
        token_hash: sha(&token),
        jobs: jobs::Jobs::default(),
        platform,
        started: Instant::now(),
        http: http.clone(),
    });

    let listener = tokio::net::TcpListener::bind((args.bind.as_str(), args.port))
        .await
        .with_context(|| format!("cannot listen on {}:{}", args.bind, args.port))?;
    let port = listener.local_addr()?.port();
    let loopback = args.bind == "127.0.0.1" || args.bind == "::1" || args.bind == "localhost";

    eprintln!("cs server {} | platform: {} | root: {}", env!("CARGO_PKG_VERSION"), platform.name(), state.sb.root().display());
    if let Some(d) = platform.drive() {
        if d.mounted {
            eprintln!("google drive: mounted at {} (reachable as /drive/...)", d.path);
        } else {
            eprintln!("google drive: NOT mounted. In a notebook cell run:  from google.colab import drive; drive.mount('/content/drive')");
        }
    }
    if !loopback {
        eprintln!("warning: listening on {} without TLS; only do this on a trusted network", args.bind);
    }

    let tunnel_mode = args.tunnel.as_str();
    match tunnel_mode {
        "none" => {
            eprintln!("listening on http://{}:{}", args.bind, port);
            println!("CONNECT cs connect http://127.0.0.1:{port} --token {token}");
        }
        "cloudflared" => {
            let bin = tunnel::locate_or_download(args.cloudflared.as_deref(), &http).await?;
            let token = token.clone();
            tokio::spawn(tunnel::supervise(bin, port, http, move |url| {
                println!("CONNECT cs connect {url} --token {token}");
            }));
            eprintln!("starting cloudflared tunnel ...");
        }
        other => bail!("unknown tunnel '{other}' (cloudflared|none)"),
    }

    axum::serve(listener, router(state)).with_graceful_shutdown(shutdown_signal()).await?;
    Ok(())
}

async fn shutdown_signal() {
    use tokio::signal::unix::{SignalKind, signal};
    let mut term = signal(SignalKind::terminate()).expect("install SIGTERM handler");
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        _ = term.recv() => {}
    }
    eprintln!("shutting down");
}
