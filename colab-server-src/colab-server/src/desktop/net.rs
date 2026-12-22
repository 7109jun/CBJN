//! Async bridge between the egui thread and the Colab Server API, plus the trash logic.
//! Deleting from the desktop moves things into a hidden `.cs-trash` folder so they can be restored.

use eframe::egui;
use super::shared::AppKind;
use crate::client::api::Api;
use crate::client::fmt::now_secs;
use crate::common::*;
use anyhow::{Context, Result, bail};
use bytes::Bytes;
use serde::{Deserialize, Serialize};
use std::future::Future;
use std::sync::{Arc, mpsc};
use std::time::Duration;

/// `YYYY-MM-DD HH:MM` in the PC's local time zone.
pub fn local_time(secs: u64) -> String {
    use chrono::TimeZone;
    chrono::Local.timestamp_opt(secs as i64, 0).single().map(|t| t.format("%Y-%m-%d %H:%M").to_string()).unwrap_or_default()
}

pub type Res<T> = std::result::Result<T, String>;

pub fn es<E: std::fmt::Display>(e: E) -> String {
    format!("{e:#}")
}

pub enum Msg {
    Connected(Res<(Arc<Api>, SystemInfo)>),
    System(Res<SystemInfo>),
    Jobs(Res<Vec<JobInfo>>),
    Listed { win: u64, path: String, seq: u64, res: Res<ListResp> },
    Loaded { win: u64, path: String, res: Res<(Vec<u8>, String)> },
    Saved { win: u64, path: String, res: Res<String> },
    /// A mutating operation finished. `job` is a background job the server started for it.
    Done { what: String, res: Res<Option<u64>>, files: bool, trash: bool },
    Trash(u64, Res<Vec<TrashItem>>),
    Shot(Arc<egui::ColorImage>),
    ScriptShot(Res<std::path::PathBuf>),
}

pub struct Net {
    rt: Arc<tokio::runtime::Runtime>,
    tx: mpsc::Sender<Msg>,
    pub rx: mpsc::Receiver<Msg>,
    ctx: egui::Context,
}

impl Net {
    pub fn new(rt: Arc<tokio::runtime::Runtime>, ctx: egui::Context) -> Self {
        let (tx, rx) = mpsc::channel();
        Self { rt, tx, rx, ctx }
    }

    pub fn spawn<F: Future<Output = Msg> + Send + 'static>(&self, f: F) {
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        self.rt.spawn(async move {
            let m = f.await;
            let _ = tx.send(m);
            ctx.request_repaint();
        });
    }

    /// For callbacks that run on other threads (screenshots).
    pub fn sender(&self) -> (mpsc::Sender<Msg>, egui::Context) {
        (self.tx.clone(), self.ctx.clone())
    }

    pub fn block_on<F: Future>(&self, f: F) -> F::Output {
        self.rt.block_on(f)
    }
}

// ---------------------------------------------------------------- paths

pub fn join(dir: &str, name: &str) -> String {
    format!("{}/{}", dir.trim_end_matches('/'), name)
}

pub fn base(p: &str) -> &str {
    p.trim_end_matches('/').rsplit('/').next().unwrap_or("")
}

pub fn parent(p: &str) -> String {
    let t = p.trim_end_matches('/');
    match t.rfind('/') {
        Some(0) | None => "/".into(),
        Some(i) => t[..i].to_string(),
    }
}

/// `name` -> `name copy`, `name copy 2`, ... keeping the extension.
pub fn copy_name(name: &str, n: u32) -> String {
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    if n <= 1 { format!("{stem} copy{ext}") } else { format!("{stem} copy {n}{ext}") }
}

pub async fn free_name(api: &Api, dir: &str, name: &str) -> Result<String> {
    for n in 1..200 {
        let cand = if n == 1 { join(dir, &copy_name(name, 1)) } else { join(dir, &copy_name(name, n)) };
        if api.stat(&cand).await?.is_none() {
            return Ok(cand);
        }
    }
    bail!("could not find a free name for {name}")
}

pub async fn wait_job(api: &Api, id: u64) -> Result<()> {
    loop {
        let j = api.job(id).await?;
        match j.state {
            JobState::Done => return Ok(()),
            JobState::Failed => bail!(j.error.unwrap_or_else(|| "job failed".into())),
            JobState::Cancelled => bail!("cancelled"),
            JobState::Running => tokio::time::sleep(Duration::from_millis(400)).await,
        }
    }
}

// ---------------------------------------------------------------- trash

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct TrashMeta {
    pub orig: String,
    pub name: String,
    pub deleted_at: u64,
    pub is_dir: bool,
    pub size: u64,
}

#[derive(Clone, Debug)]
pub struct TrashItem {
    pub base: String,
    pub id: String,
    pub meta: TrashMeta,
}

impl TrashItem {
    pub fn dir(&self) -> String {
        join(&self.base, &self.id)
    }
}

const BASES: [&str; 2] = ["/.cs-trash", "/drive/MyDrive/.cs-trash"];

/// Items on Google Drive get their own trash on Drive, so deleting never copies gigabytes across
/// filesystems.
pub fn trash_base(path: &str) -> &'static str {
    if path.starts_with("/drive/MyDrive/") { BASES[1] } else { BASES[0] }
}

pub async fn trash_delete(api: &Api, path: &str) -> Result<()> {
    let st = api.stat(path).await?.with_context(|| format!("{path}: no such file or directory"))?;
    let name = base(path).to_string();
    if name.is_empty() {
        bail!("cannot delete the root");
    }
    let mut rnd = [0u8; 3];
    getrandom::fill(&mut rnd).map_err(|e| anyhow::anyhow!("{e}"))?;
    let id = format!("{}-{}", now_secs(), hex::encode(rnd));
    let dir = join(trash_base(path), &id);
    api.mkdir(&dir).await?;
    let meta = TrashMeta { orig: path.to_string(), name: name.clone(), deleted_at: now_secs(), is_dir: st.is_dir, size: st.size };
    let json = serde_json::to_vec(&meta)?;
    api.put_chunk(&join(&dir, ".meta.json"), 0, true, json.len() as u64, true, None, None, Bytes::from(json)).await?;
    let moved = async {
        let r = api.mv(path, &join(&dir, &name), false).await?;
        if let Some(job) = r.job {
            wait_job(api, job).await?;
        }
        anyhow::Ok(())
    }
    .await;
    if let Err(e) = moved {
        let _ = api.rm(&dir, true).await; // do not leave an empty trash entry behind
        return Err(e);
    }
    Ok(())
}

pub async fn trash_list(api: &Api) -> Result<Vec<TrashItem>> {
    let mut items = Vec::new();
    for base_dir in BASES {
        let Ok(list) = api.list(base_dir).await else { continue };
        let reads = list.entries.iter().filter(|e| e.is_dir).map(|e| async move {
            let raw = api.read_all(&join(&join(base_dir, &e.name), ".meta.json")).await.ok()?;
            let meta: TrashMeta = serde_json::from_slice(&raw).ok()?;
            Some(TrashItem { base: base_dir.to_string(), id: e.name.clone(), meta })
        });
        items.extend(futures_util::future::join_all(reads).await.into_iter().flatten());
    }
    items.sort_by(|a, b| b.meta.deleted_at.cmp(&a.meta.deleted_at).then_with(|| a.id.cmp(&b.id)));
    Ok(items)
}

pub async fn trash_restore(api: &Api, item: &TrashItem) -> Result<String> {
    let src = join(&item.dir(), &item.meta.name);
    let dest = item.meta.orig.clone();
    if api.stat(&dest).await?.is_some() {
        bail!("{dest} already exists; rename or move it first");
    }
    api.mkdir(&parent(&dest)).await?;
    let r = api.mv(&src, &dest, false).await?;
    if let Some(job) = r.job {
        wait_job(api, job).await?;
    }
    api.rm(&item.dir(), true).await?;
    Ok(dest)
}

pub async fn trash_purge(api: &Api, item: &TrashItem) -> Result<()> {
    api.rm(&item.dir(), true).await
}

pub async fn trash_empty(api: &Api) -> Result<()> {
    for b in BASES {
        if api.stat(b).await?.is_some() {
            api.rm(b, true).await?;
        }
    }
    Ok(())
}

pub fn app_title(kind: AppKind, ko: bool) -> &'static str {
    match (kind, ko) {
        (AppKind::Explorer, false) => "File Explorer",
        (AppKind::Explorer, true) => "파일 탐색기",
        (AppKind::Notepad, false) => "Notepad",
        (AppKind::Notepad, true) => "메모장",
        (AppKind::Trash, false) => "Recycle Bin",
        (AppKind::Trash, true) => "휴지통",
        (AppKind::Clock, false) => "Clock",
        (AppKind::Clock, true) => "시계",
        (AppKind::Calendar, false) => "Calendar",
        (AppKind::Calendar, true) => "날짜",
        (AppKind::Capture, false) => "Capture Tool",
        (AppKind::Capture, true) => "캡처 도구",
        (AppKind::Jobs, false) => "Tasks",
        (AppKind::Jobs, true) => "작업",
        (AppKind::Firefox, _) => "Firefox",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_helpers() {
        assert_eq!(join("/", "a"), "/a");
        assert_eq!(join("/x/", "a"), "/x/a");
        assert_eq!(base("/x/y.txt"), "y.txt");
        assert_eq!(parent("/x/y.txt"), "/x");
        assert_eq!(parent("/x"), "/");
        assert_eq!(parent("/"), "/");
        assert_eq!(copy_name("a.txt", 1), "a copy.txt");
        assert_eq!(copy_name("a.tar.gz", 2), "a.tar copy 2.gz");
        assert_eq!(copy_name(".bashrc", 1), ".bashrc copy");
        assert_eq!(copy_name("dir", 3), "dir copy 3");
    }

    #[test]
    fn trash_goes_where_the_data_lives() {
        assert_eq!(trash_base("/work/a.txt"), "/.cs-trash");
        assert_eq!(trash_base("/drive/MyDrive/x/a.txt"), "/drive/MyDrive/.cs-trash");
        assert_eq!(trash_base("/drive/other"), "/.cs-trash");
    }
}
