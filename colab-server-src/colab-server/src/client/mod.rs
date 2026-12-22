pub mod api;
pub mod config;
pub mod fmt;
pub mod save;
mod sync;
mod tail;
pub mod transfer;

use crate::cli::Cmd;
use crate::common::*;
use anyhow::{Context, Result, bail};
use api::Api;
use bytes::Bytes;
use fmt::{fmt_time, human_bytes};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use transfer::{Uploaded, bar, spinner};

const EDIT_MAX: u64 = 20 * 1024 * 1024;

/// Normalize a user-typed remote path (Windows users may type backslashes).
fn rpath(s: &str) -> String {
    let s = s.replace('\\', "/");
    if s.starts_with('/') { s } else { format!("/{s}") }
}

fn rjoin(dir: &str, name: &str) -> String {
    format!("{}/{}", dir.trim_end_matches('/'), name)
}

fn rbase(p: &str) -> &str {
    p.trim_end_matches('/').rsplit('/').next().unwrap_or("")
}

/// `cp`-style destination: an existing directory or a trailing `/` means "put it inside".
async fn dest_for(api: &Api, dest: Option<&str>, name: &str) -> Result<String> {
    let Some(d) = dest else { return Ok(rjoin("/", name)) };
    let d = rpath(d);
    if d.ends_with('/') {
        return Ok(rjoin(&d, name));
    }
    match api.stat(&d).await? {
        Some(s) if s.is_dir => Ok(rjoin(&d, name)),
        _ => Ok(d),
    }
}

/// Add a hint when a network failure probably means the runtime is gone.
fn annotate(e: anyhow::Error) -> anyhow::Error {
    let network = e.chain().any(|c| {
        c.downcast_ref::<reqwest::Error>().is_some_and(|r| r.is_connect() || r.is_timeout())
            || c.downcast_ref::<api::HttpError>().is_some_and(|h| matches!(h.status, 502 | 503 | 504 | 522 | 524 | 530))
    });
    match (network, api::ENDPOINT.get()) {
        (true, Some(ep)) => {
            let ago = fmt::age(fmt::now_secs().saturating_sub(ep.updated));
            e.context(format!(
                "cannot reach the server (it published this address {ago} ago from {}). The runtime may have been recycled: start your notebook again and `cs` will find the new address",
                ep.platform
            ))
        }
        _ => e,
    }
}

pub async fn run(cmd: Cmd) -> Result<()> {
    run_inner(cmd).await.map_err(annotate)
}

async fn run_inner(cmd: Cmd) -> Result<()> {
    match cmd {
        Cmd::Serve(_) => unreachable!("handled in main"),
        Cmd::Connect { url, token } => connect(&url, &token).await,
        Cmd::Setup { github_token, token, gist_id } => setup(&github_token, token, gist_id).await,
        Cmd::Info => info().await,
        Cmd::Ls { path, long } => ls(&rpath(&path), long).await,
        Cmd::Cat { path } => cat(&rpath(&path)).await,
        Cmd::Edit { path } => edit(&rpath(&path)).await,
        Cmd::Write { path, text } => write(&rpath(&path), text).await,
        Cmd::Put { local, remote, force, no_clobber } => put(&local, remote.as_deref(), force, no_clobber).await,
        Cmd::Get { remote, local, force, archive } => get(&rpath(&remote), local.as_deref(), force, archive).await,
        Cmd::Mkdir { path } => {
            Api::from_config().await?.mkdir(&rpath(&path)).await?;
            Ok(())
        }
        Cmd::Rm { path, recursive } => {
            let p = rpath(&path);
            Api::from_config().await?.rm(&p, recursive).await.with_context(|| format!("cannot remove {p}"))
        }
        Cmd::Mv { from, to, force } => transfer_cmd(true, &from, &to, force).await,
        Cmd::Cp { from, to, force } => transfer_cmd(false, &from, &to, force).await,
        Cmd::Dl { url, dest, sha256, extract, connections, headers, force, detach } => {
            dl(url, dest, sha256, extract, connections, headers, force, detach).await
        }
        Cmd::Sync { local, remote, pull, delete, dry_run, force, exclude } => {
            sync::run(&Api::from_config().await?, &local, &remote, sync::Opts { pull, delete, dry_run, force, exclude }).await
        }
        Cmd::Tail { path, follow, lines } => tail::run(&Api::from_config().await?, &rpath(&path), follow, lines).await,
        Cmd::Save { remote, out, format, force } => save::save(&Api::from_config().await?, &rpath(&remote), out.as_deref(), &format, force).await,
        Cmd::Restore { archive, dest, keep } => save::restore(&Api::from_config().await?, &archive, &dest, keep).await,
        Cmd::Jobs { id } => jobs(id).await,
        Cmd::Wait { id } => follow_job(&Api::from_config().await?, id).await,
        Cmd::Cancel { id } => {
            let j = Api::from_config().await?.cancel(id).await?;
            println!("job {} is now {}", j.id, format!("{:?}", j.state).to_lowercase());
            Ok(())
        }
    }
}

async fn connect(url: &str, token: &str) -> Result<()> {
    let url = url.trim().trim_end_matches('/');
    if !url.starts_with("http://") && !url.starts_with("https://") {
        bail!("URL must start with http:// or https://");
    }
    let api = Api::new(url, token.trim())?;
    let sys = api.system().await.context("could not reach the server with that URL/token")?;
    config::save(&config::Profile { url: url.into(), token: token.trim().into(), gist_id: None, github_token: None })?;
    println!("connected: {} server, root {}, {} free", sys.platform, sys.root, human_bytes(sys.disk_free));
    if let Some(d) = &sys.drive {
        if !d.mounted {
            println!("note: Google Drive is not mounted yet (run drive.mount('/content/drive') in a notebook cell)");
        }
    }
    Ok(())
}

async fn setup(github_token: &str, token: Option<String>, gist_id: Option<String>) -> Result<()> {
    let token = match token {
        Some(t) if t.trim().len() >= 16 => t.trim().to_string(),
        Some(_) => bail!("the access token must be at least 16 characters"),
        None => config::random_token()?,
    };
    let gh = crate::gist::Gist::new(reqwest::Client::new(), github_token);
    let id = match gist_id {
        Some(id) => {
            gh.read(&id).await.context("cannot read the given gist (is it yours, and does the token have the 'gist' scope?)")?;
            id.trim().to_string()
        }
        None => {
            let placeholder = Endpoint { url: String::new(), state: "stopped".into(), updated: fmt::now_secs(), platform: "none".into(), version: env!("CARGO_PKG_VERSION").into() };
            gh.create(&placeholder).await?
        }
    };
    config::save(&config::Profile { url: String::new(), token: token.clone(), gist_id: Some(id.clone()), github_token: Some(github_token.trim().to_string()) })?;
    println!("automatic reconnect is set up (secret gist {id}).\n");
    println!("Add these three secrets to your notebook runtime, then run the notebook cell:");
    println!("  Colab : the key icon in the left sidebar -> Secrets (enable 'Notebook access')");
    println!("  Kaggle: Add-ons -> Secrets\n");
    println!("  CS_TOKEN         {token}");
    println!("  CS_GITHUB_TOKEN  (the GitHub token you just used)");
    println!("  CS_GIST_ID       {id}\n");
    println!("From now on `cs ls`, `cs put` ... find the server by themselves, also after the runtime restarts.");
    Ok(())
}

async fn info() -> Result<()> {
    let s = Api::from_config().await?.system().await?;
    println!("server    cs {} ({})", s.version, s.platform);
    println!("root      {}", s.root);
    println!("disk      {} free of {}", human_bytes(s.disk_free), human_bytes(s.disk_total));
    match s.drive {
        Some(d) if d.mounted => println!("drive     mounted at {} (use /drive/MyDrive/... in cs paths)", d.path),
        Some(d) => println!("drive     NOT mounted ({}); run drive.mount('/content/drive') in a notebook cell", d.path),
        None => println!("drive     n/a on this platform"),
    }
    let up = s.uptime_secs;
    println!("uptime    {}h {:02}m", up / 3600, up % 3600 / 60);
    if let Some(ep) = api::ENDPOINT.get() {
        println!("auto      address published {} ago by {} ({})", fmt::age(fmt::now_secs().saturating_sub(ep.updated)), ep.platform, ep.state);
    }
    Ok(())
}

async fn ls(path: &str, long: bool) -> Result<()> {
    let api = Api::from_config().await?;
    let l = api.list(path).await?;
    for e in &l.entries {
        let suffix = if e.is_dir { "/" } else { "" };
        if long {
            let kind = if e.is_symlink { 'l' } else if e.is_dir { 'd' } else { '-' };
            let size = if e.is_dir { "-".to_string() } else { human_bytes(e.size) };
            let when = e.modified.map(fmt_time).unwrap_or_else(|| "-".into());
            println!("{kind} {size:>10}  {when}  {}{suffix}", e.name);
        } else {
            println!("{}{suffix}", e.name);
        }
    }
    Ok(())
}

async fn cat(path: &str) -> Result<()> {
    let api = Api::from_config().await?;
    let st = api.stat(path).await?.with_context(|| format!("{path}: no such file"))?;
    if st.is_dir {
        bail!("{path} is a directory");
    }
    let mut out = tokio::io::stdout();
    let mut written = 0u64;
    let mut fails = 0;
    while written < st.size {
        let mut resp = match api.get_range(path, written).await {
            Ok(r) => r,
            Err(e) if api::is_retryable(&e) && fails < 5 => {
                fails += 1;
                tokio::time::sleep(Duration::from_millis(500 * fails)).await;
                continue;
            }
            Err(e) => return Err(e),
        };
        loop {
            match resp.chunk().await {
                Ok(Some(c)) => {
                    out.write_all(&c).await?;
                    written += c.len() as u64;
                }
                Ok(None) => break,
                Err(_) => break, // outer loop resumes from `written`
            }
        }
        fails += 1;
        if fails > 5 && written < st.size {
            bail!("transfer interrupted after {written} of {} bytes", st.size);
        }
    }
    out.flush().await?;
    Ok(())
}

fn find_in_path(name: &str) -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    std::env::split_paths(&paths).flat_map(|d| [d.join(name), d.join(format!("{name}.exe"))]).find(|p| p.is_file())
}

fn editor_command() -> Vec<String> {
    for var in ["VISUAL", "EDITOR"] {
        if let Ok(v) = std::env::var(var) {
            let parts: Vec<String> = v.split_whitespace().map(String::from).collect();
            if !parts.is_empty() {
                return parts;
            }
        }
    }
    if cfg!(windows) {
        vec!["notepad".into()]
    } else if find_in_path("nano").is_some() {
        vec!["nano".into()]
    } else {
        vec!["vi".into()]
    }
}

async fn edit(path: &str) -> Result<()> {
    let api = Api::from_config().await?;
    let st = api.stat(path).await?.with_context(|| format!("{path}: no such file (use `cs write` to create it)"))?;
    if st.is_dir {
        bail!("{path} is a directory");
    }
    if st.size > EDIT_MAX {
        bail!("{path} is {} - too large to edit (limit {})", human_bytes(st.size), human_bytes(EDIT_MAX));
    }
    let original = api.read_all(path).await?;
    let dir = std::env::temp_dir().join(format!("cs-edit-{}", std::process::id()));
    tokio::fs::create_dir_all(&dir).await?;
    let local = dir.join(rbase(path));
    tokio::fs::write(&local, &original).await?;

    let mut cmd = editor_command();
    let program = cmd.remove(0);
    let local2 = local.clone();
    let status = tokio::task::spawn_blocking(move || std::process::Command::new(&program).args(&cmd).arg(&local2).status())
        .await?
        .context("could not start the editor (set $EDITOR)")?;
    if !status.success() {
        bail!("editor exited with {status}; your copy is kept at {}", local.display());
    }
    let edited = tokio::fs::read(&local).await?;
    if edited == original {
        println!("no changes");
    } else {
        let size = edited.len() as u64;
        if size > CHUNK_SIZE {
            bail!("edited file is too large to save in one request; kept at {}", local.display());
        }
        api.put_chunk(path, 0, true, size, true, Some(&st.etag), None, Bytes::from(edited))
            .await
            .with_context(|| format!("could not save; your edited copy is kept at {}", local.display()))?;
        println!("saved {path} ({})", human_bytes(size));
    }
    let _ = tokio::fs::remove_dir_all(&dir).await;
    Ok(())
}

async fn write(path: &str, text: Option<String>) -> Result<()> {
    let api = Api::from_config().await?;
    let data = match text {
        Some(t) => t.into_bytes(),
        None => {
            let mut buf = Vec::new();
            tokio::io::stdin().read_to_end(&mut buf).await?;
            buf
        }
    };
    let size = data.len() as u64;
    if size > CHUNK_SIZE {
        bail!("input is larger than {}; use `cs put` for big files", human_bytes(CHUNK_SIZE));
    }
    api.put_chunk(path, 0, true, size, true, None, None, Bytes::from(data)).await?;
    println!("wrote {path} ({})", human_bytes(size));
    Ok(())
}

struct Plan {
    dirs: Vec<String>,
    files: Vec<(PathBuf, String, u64)>,
    skipped_links: u64,
}

fn walk(local: &Path, remote: &str, plan: &mut Plan) -> Result<()> {
    plan.dirs.push(remote.to_string());
    let mut entries: Vec<_> = std::fs::read_dir(local)?.collect::<std::io::Result<_>>()?;
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let name = e.file_name().to_string_lossy().into_owned();
        let ft = e.file_type()?;
        let target = rjoin(remote, &name);
        if ft.is_dir() {
            walk(&e.path(), &target, plan)?;
        } else if ft.is_file() {
            plan.files.push((e.path(), target, e.metadata()?.len()));
        } else {
            plan.skipped_links += 1;
        }
    }
    Ok(())
}

async fn put(local: &str, remote: Option<&str>, force: bool, no_clobber: bool) -> Result<()> {
    let api = Api::from_config().await?;
    let local = PathBuf::from(local);
    let meta = std::fs::metadata(&local).with_context(|| format!("cannot read {}", local.display()))?;
    let name = local.file_name().map(|n| n.to_string_lossy().into_owned()).context("cannot determine the file name; give an explicit path")?;
    let target = dest_for(&api, remote, &name).await?;

    let mut plan = Plan { dirs: vec![], files: vec![], skipped_links: 0 };
    if meta.is_dir() {
        walk(&local, &target, &mut plan)?;
    } else {
        plan.files.push((local.clone(), target.clone(), meta.len()));
    }
    let total: u64 = plan.files.iter().map(|f| f.2).sum();
    for d in &plan.dirs {
        api.mkdir(d).await?;
    }
    let pb = bar(total, if plan.files.len() == 1 { &name } else { "uploading" });
    let (mut sent, mut skipped) = (0u64, 0u64);
    for (path, remote_path, _) in &plan.files {
        if plan.files.len() > 1 {
            pb.set_message(path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
        }
        match transfer::upload_file(&api, path, remote_path, force, no_clobber, None, &pb).await {
            Ok(Uploaded::Sent) => sent += 1,
            Ok(Uploaded::Skipped) => skipped += 1,
            Err(e) => {
                pb.abandon();
                return Err(e.context(format!("uploading {}", path.display())));
            }
        }
    }
    pb.finish_and_clear();
    println!("uploaded {sent} file(s) ({}) to {target}", human_bytes(total));
    if skipped > 0 {
        println!("skipped {skipped} existing file(s)");
    }
    if plan.skipped_links > 0 {
        println!("skipped {} symlink/special file(s)", plan.skipped_links);
    }
    Ok(())
}

async fn get(remote: &str, local: Option<&str>, force: bool, archive: bool) -> Result<()> {
    let api = Api::from_config().await?;
    let st = api.stat(remote).await?.with_context(|| format!("{remote}: no such file or directory"))?;
    let name = match rbase(remote) {
        "" => "root",
        n => n,
    };
    if !st.is_dir {
        let mut dest = PathBuf::from(local.unwrap_or(name));
        if dest.is_dir() || local.is_some_and(|l| l.ends_with('/') || l.ends_with('\\')) {
            dest = dest.join(name);
        }
        let pb = bar(st.size, name);
        transfer::download_file(&api, remote, &dest, st.size, force, st.modified, &pb).await?;
        pb.finish_and_clear();
        println!("saved {} ({})", dest.display(), human_bytes(st.size));
        return Ok(());
    }
    if archive {
        let dest = PathBuf::from(local.map(String::from).unwrap_or_else(|| format!("{name}.tar.gz")));
        if dest.exists() && !force {
            bail!("{} already exists (use -f)", dest.display());
        }
        let pb = spinner(name);
        transfer::download_archive(&api, remote, &dest, &pb).await?;
        pb.finish_and_clear();
        println!("saved {}", dest.display());
        return Ok(());
    }
    let dest = PathBuf::from(local.unwrap_or(name));
    if dest.exists() && !dest.is_dir() {
        bail!("{} exists and is not a directory", dest.display());
    }
    let pb = spinner(name);
    let (files, skipped) = transfer::download_dir(&api, remote, &dest, &pb).await?;
    pb.finish_and_clear();
    println!("unpacked {files} file(s) into {}", dest.display());
    if skipped > 0 {
        println!("skipped {skipped} entr(ies) (symlinks or unsupported names)");
    }
    Ok(())
}

async fn transfer_cmd(is_move: bool, from: &str, to: &str, force: bool) -> Result<()> {
    let api = Api::from_config().await?;
    let from = rpath(from);
    let dest = dest_for(&api, Some(to), rbase(&from)).await?;
    let res = if is_move { api.mv(&from, &dest, force).await? } else { api.cp(&from, &dest, force).await? };
    match res.job {
        Some(id) => follow_job(&api, id).await,
        None => {
            println!("{from} -> {dest}");
            Ok(())
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn dl(url: String, dest: String, sha256: Option<String>, extract: bool, connections: Option<usize>, headers: Vec<String>, force: bool, detach: bool) -> Result<()> {
    let api = Api::from_config().await?;
    let req = DownloadRequest { url, dest: rpath(&dest), sha256, extract, connections, headers, overwrite: force };
    let id = api.start_download(&req).await?;
    if detach {
        println!("started job {id} (follow with `cs wait {id}`)");
        return Ok(());
    }
    follow_job(&api, id).await
}

async fn follow_job(api: &Api, id: u64) -> Result<()> {
    let pb = bar(0, "starting");
    let mut known_total = u64::MAX;
    loop {
        let j = api.job(id).await?;
        if j.total != known_total {
            known_total = j.total;
            if j.total > 0 {
                pb.set_length(j.total);
            } else {
                pb.set_length(0);
            }
        }
        pb.set_position(j.done);
        pb.set_message(j.message.clone().unwrap_or_else(|| format!("{:?}", j.state).to_lowercase()));
        match j.state {
            JobState::Done => {
                pb.finish_and_clear();
                println!("job {id} {} done: {} ({})", j.kind, j.message.as_deref().unwrap_or(""), human_bytes(j.done));
                return Ok(());
            }
            JobState::Failed => {
                pb.abandon();
                bail!("job {id} failed: {}", j.error.unwrap_or_else(|| "unknown error".into()));
            }
            JobState::Cancelled => {
                pb.abandon();
                bail!("job {id} was cancelled");
            }
            JobState::Running => {}
        }
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_millis(500)) => {}
            _ = tokio::signal::ctrl_c() => {
                pb.abandon();
                eprintln!("detached - job {id} keeps running on the server (`cs wait {id}` to follow, `cs cancel {id}` to stop)");
                return Ok(());
            }
        }
    }
}

async fn jobs(id: Option<u64>) -> Result<()> {
    let api = Api::from_config().await?;
    let list = match id {
        Some(id) => vec![api.job(id).await?],
        None => api.jobs().await?,
    };
    if list.is_empty() {
        println!("no jobs");
        return Ok(());
    }
    for j in list {
        let progress = if j.total > 0 { format!("{:>3}%", j.done * 100 / j.total) } else { human_bytes(j.done) };
        let state = format!("{:?}", j.state).to_lowercase();
        println!("#{:<3} {:<9} {:<9} {:>9} {:>10}/s  {} -> {}", j.id, j.kind, state, progress, human_bytes(j.speed_bps), j.label, j.dest);
        if let Some(e) = &j.error {
            println!("      error: {e}");
        } else if id.is_some() {
            if let Some(m) = &j.message {
                println!("      {m}");
            }
        }
    }
    Ok(())
}
