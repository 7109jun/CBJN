//! The desktop shell: wallpaper, icons, taskbar, window manager and the action dispatcher.

use eframe::egui;
use super::capture::{self, Capture};
use super::clock::{self, Calendar};
use super::explorer::{Explorer, is_archive};
use super::firefox::{self, FirefoxWin};
use super::jobs::JobsWin;
use super::net::*;
use super::notepad::Notepad;
use super::shared::*;
use super::trash::TrashWin;
use super::{Options, fonts, icons, theme};
use crate::client::api::Api;
use crate::client::config;
use crate::client::fmt::{human_bytes, now_secs, stamp};
use crate::client::{save, transfer};
use crate::common::*;
use anyhow::{Result, bail};
use bytes::Bytes;
use egui::{Align, Align2, Color32, CornerRadius, FontId, Id, Layout, Margin, Pos2, Rect, RichText, Sense, Stroke, Vec2, pos2, vec2};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub enum Content {
    Explorer(Explorer),
    Notepad(Notepad),
    Trash(TrashWin),
    Clock,
    Calendar(Calendar),
    Capture(Capture),
    Jobs(JobsWin),
    Firefox(FirefoxWin),
}

pub struct Win {
    pub id: u64,
    pub kind: AppKind,
    pub content: Content,
    pub minimized: bool,
    pub maximized: bool,
    epoch: u32,
    pos: Pos2,
    size: Vec2,
    restore: Option<(Pos2, Vec2)>,
    last: Rect,
}

impl Win {
    fn title(&self, ko: bool) -> String {
        match &self.content {
            Content::Notepad(n) => n.title(ko),
            _ => app_title(self.kind, ko).to_string(),
        }
    }
}

#[derive(Default)]
struct Connect {
    url: String,
    token: String,
    busy: bool,
}

pub struct Desktop {
    net: Net,
    api: Option<Arc<Api>>,
    sys: Option<SystemInfo>,
    jobs: Vec<JobInfo>,
    pub wins: Vec<Win>,
    next_id: u64,
    focus: Option<u64>,
    clip: Option<Clip>,
    trash: TrashState,
    /// Answers to older requests must not overwrite newer ones: only the latest sequence number counts.
    trash_seq: u64,
    list_seq: std::collections::HashMap<u64, u64>,
    seq: u64,
    toasts: Vec<(String, Instant)>,
    pub ko: bool,
    online: bool,
    conn_err: Option<String>,
    connect: Connect,
    start_open: bool,
    sel_icon: Option<AppKind>,
    last_jobs: Instant,
    last_sys: Instant,
    last_reconnect: Instant,
    reconnecting: bool,
    desk: Rect,
    opts: Options,
    started: Instant,
    shot_sent: bool,
    quit: bool,
    pub frames: u64,
}

const APPS: [AppKind; 8] = [AppKind::Explorer, AppKind::Firefox, AppKind::Notepad, AppKind::Trash, AppKind::Clock, AppKind::Calendar, AppKind::Capture, AppKind::Jobs];

fn downloads_dir() -> PathBuf {
    dirs::download_dir().or_else(|| dirs::home_dir().map(|h| h.join("Downloads"))).unwrap_or_else(|| PathBuf::from("."))
}

fn unique_local(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let (stem, ext) = match name.find('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    (1..1000).map(|n| dir.join(format!("{stem} ({n}){ext}"))).find(|p| !p.exists()).unwrap_or(first)
}

/// All regular files below `root` as (local path, path relative to root). Symlinks are skipped.
fn walk_local(root: &Path) -> Vec<(PathBuf, String)> {
    let mut out = Vec::new();
    fn rec(dir: &Path, rel: &str, out: &mut Vec<(PathBuf, String)>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        let mut items: Vec<_> = rd.flatten().collect();
        items.sort_by_key(|e| e.file_name());
        for e in items {
            let Ok(ft) = e.file_type() else { continue };
            let name = e.file_name().to_string_lossy().to_string();
            let r = if rel.is_empty() { name } else { format!("{rel}/{name}") };
            if ft.is_dir() {
                rec(&e.path(), &r, out);
            } else if ft.is_file() {
                out.push((e.path(), r));
            }
        }
    }
    rec(root, "", &mut out);
    out
}

impl Desktop {
    pub fn new(ctx: &egui::Context, rt: Arc<tokio::runtime::Runtime>, opts: Options) -> Self {
        crate::init_tls();
        theme::apply(ctx);
        let ko = fonts::install(ctx);
        let mut d = Self {
            net: Net::new(rt, ctx.clone()),
            api: None,
            sys: None,
            jobs: vec![],
            wins: vec![],
            next_id: 1,
            focus: None,
            clip: None,
            trash: TrashState::default(),
            trash_seq: 0,
            list_seq: Default::default(),
            seq: 0,
            toasts: vec![],
            ko,
            online: false,
            conn_err: None,
            connect: Connect::default(),
            start_open: false,
            sel_icon: None,
            last_jobs: Instant::now(),
            last_sys: Instant::now(),
            last_reconnect: Instant::now(),
            reconnecting: true,
            desk: Rect::from_min_size(pos2(0.0, 0.0), vec2(1200.0, 700.0)),
            opts,
            started: Instant::now(),
            shot_sent: false,
            quit: false,
            frames: 0,
        };
        if let Ok(p) = config::load() {
            d.connect.url = p.url;
        }
        d.spawn_reconnect();
        let open = d.opts.open.clone();
        for spec in open {
            d.open_spec(&spec);
        }
        d
    }

    // ---------------------------------------------------------------- windows

    fn open_spec(&mut self, spec: &str) {
        let (name, arg) = spec.split_once(':').map(|(a, b)| (a, Some(b))).unwrap_or((spec, None));
        match name {
            "explorer" => self.open_explorer(arg.unwrap_or("/")),
            "notepad" => match arg {
                Some(p) => self.act(Action::OpenFile(p.to_string())),
                None => self.act(Action::Open(AppKind::Notepad)),
            },
            "trash" => self.act(Action::Open(AppKind::Trash)),
            "clock" => self.act(Action::Open(AppKind::Clock)),
            "calendar" => self.act(Action::Open(AppKind::Calendar)),
            "capture" => {
                self.act(Action::Open(AppKind::Capture));
                if arg == Some("run") {
                    // test hook: start a capture right away
                    for w in &mut self.wins {
                        if let Content::Capture(c) = &mut w.content {
                            c.start();
                        }
                    }
                }
            }
            "jobs" => self.act(Action::Open(AppKind::Jobs)),
            "firefox" => match arg {
                Some(u) => self.act(Action::Browse(u.to_string())),
                None => self.act(Action::Open(AppKind::Firefox)),
            },
            _ => {}
        }
    }

    fn default_size(kind: AppKind) -> Vec2 {
        match kind {
            AppKind::Explorer => vec2(760.0, 480.0),
            AppKind::Notepad => vec2(620.0, 420.0),
            AppKind::Trash => vec2(560.0, 380.0),
            AppKind::Clock => vec2(340.0, 460.0),
            AppKind::Calendar => vec2(400.0, 440.0),
            AppKind::Capture => vec2(620.0, 460.0),
            AppKind::Jobs => vec2(560.0, 420.0),
            AppKind::Firefox => vec2(560.0, 300.0),
        }
    }

    fn add_window(&mut self, kind: AppKind, content: Content) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        let n = self.wins.len() as f32;
        let size = Self::default_size(kind);
        let pos = self.desk.min + vec2(60.0 + (n * 28.0) % 220.0, 20.0 + (n * 28.0) % 140.0);
        self.wins.push(Win { id, kind, content, minimized: false, maximized: false, epoch: 0, pos, size, restore: None, last: Rect::from_min_size(pos, size) });
        self.focus = Some(id);
        id
    }

    fn open_explorer(&mut self, path: &str) {
        let id = self.add_window(AppKind::Explorer, Content::Explorer(Explorer::new(path)));
        self.list(id, path);
    }

    fn focus_win(&mut self, id: u64) {
        self.focus = Some(id);
        if let Some(i) = self.wins.iter().position(|w| w.id == id) {
            self.wins[i].minimized = false;
            let w = self.wins.remove(i);
            self.wins.push(w);
        }
    }

    fn explorer_mut(&mut self, id: u64) -> Option<&mut Explorer> {
        self.wins.iter_mut().find(|w| w.id == id).and_then(|w| match &mut w.content {
            Content::Explorer(e) => Some(e),
            _ => None,
        })
    }

    fn focused_dir(&self) -> String {
        let pick = |w: &Win| match &w.content {
            Content::Explorer(e) => Some(e.path.clone()),
            _ => None,
        };
        self.focus.and_then(|f| self.wins.iter().find(|w| w.id == f).and_then(pick)).or_else(|| self.wins.iter().rev().find_map(pick)).unwrap_or_else(|| "/".into())
    }

    // ---------------------------------------------------------------- network helpers

    fn toast(&mut self, s: impl Into<String>) {
        self.toasts.push((s.into(), Instant::now() + Duration::from_secs(5)));
        if self.toasts.len() > 5 {
            self.toasts.remove(0);
        }
    }

    fn need_api(&mut self) -> Option<Arc<Api>> {
        if self.api.is_none() {
            let m = self.t("Not connected to a server yet.", "아직 서버에 연결되지 않았어요.");
            self.toast(m);
        }
        self.api.clone()
    }

    fn t(&self, en: &'static str, ko: &'static str) -> &'static str {
        if self.ko { ko } else { en }
    }

    fn spawn_reconnect(&mut self) {
        self.reconnecting = true;
        self.last_reconnect = Instant::now();
        self.net.spawn(async {
            let res = async {
                let api = Arc::new(Api::from_config().await?);
                let sys = api.system().await?;
                anyhow::Ok((api, sys))
            }
            .await
            .map_err(es);
            Msg::Connected(res)
        });
    }

    fn list(&mut self, win: u64, path: &str) {
        let Some(api) = self.api.clone() else { return };
        self.seq += 1;
        let seq = self.seq;
        self.list_seq.insert(win, seq);
        let path = path.to_string();
        self.net.spawn(async move {
            let res = api.list(&path).await.map_err(es);
            Msg::Listed { win, path, seq, res }
        });
    }

    fn refresh_explorers(&mut self) {
        let targets: Vec<(u64, String)> = self
            .wins
            .iter_mut()
            .filter_map(|w| match &mut w.content {
                Content::Explorer(e) => {
                    e.loading = true;
                    Some((w.id, e.path.clone()))
                }
                _ => None,
            })
            .collect();
        for (id, p) in targets {
            self.list(id, &p);
        }
    }

    fn refresh_trash(&mut self) {
        let Some(api) = self.api.clone() else { return };
        self.trash.loading = true;
        self.trash_seq += 1;
        let seq = self.trash_seq;
        self.net.spawn(async move { Msg::Trash(seq, trash_list(&api).await.map_err(es)) });
    }

    fn poll(&mut self) {
        let Some(api) = self.api.clone() else { return };
        self.last_jobs = Instant::now();
        let a2 = api.clone();
        self.net.spawn(async move { Msg::Jobs(a2.jobs().await.map_err(es)) });
        if self.last_sys.elapsed() > Duration::from_secs(15) || self.sys.is_none() {
            self.last_sys = Instant::now();
            self.net.spawn(async move { Msg::System(api.system().await.map_err(es)) });
        }
    }

    /// Run a mutating operation in the background and report back with `Msg::Done`.
    fn op<F>(&mut self, what: String, files: bool, trash: bool, f: F)
    where
        F: std::future::Future<Output = Result<Option<u64>>> + Send + 'static,
    {
        self.net.spawn(async move {
            // `note(..)` is a success that carries its own message.
            let (what, res) = match f.await {
                Ok(job) => (what, Ok(job)),
                Err(e) => match e.downcast::<Notice>() {
                    Ok(n) => (n.0, Ok(None)),
                    Err(e) => (what, Err(es(e))),
                },
            };
            Msg::Done { what, res, files, trash }
        });
    }

    // ---------------------------------------------------------------- messages

    fn on_msg(&mut self, m: Msg) {
        match m {
            Msg::Connected(res) => {
                self.reconnecting = false;
                self.connect.busy = false;
                match res {
                    Ok((api, sys)) => {
                        self.api = Some(api);
                        self.sys = Some(sys);
                        self.online = true;
                        self.conn_err = None;
                        self.last_jobs = Instant::now() - Duration::from_secs(60);
                        self.refresh_explorers();
                        self.refresh_trash();
                        // files opened before the connection was up
                        let pending: Vec<(u64, String)> = self.wins.iter().filter_map(|w| match &w.content {
                            Content::Notepad(n) if n.loading => n.path.clone().map(|p| (w.id, p)),
                            _ => None,
                        }).collect();
                        for (win, path) in pending {
                            self.act(Action::Load { win, path });
                        }
                    }
                    Err(e) => {
                        self.online = false;
                        self.conn_err = Some(e);
                    }
                }
            }
            Msg::System(r) => match r {
                Ok(s) => {
                    self.sys = Some(s);
                    self.online = true;
                }
                Err(_) => self.online = false,
            },
            Msg::Jobs(r) => match r {
                Ok(j) => {
                    self.online = true;
                    self.jobs = j;
                }
                Err(_) => self.online = false,
            },
            Msg::Listed { win, path, seq, res } => {
                if self.list_seq.get(&win) != Some(&seq) {
                    return; // a newer listing is on its way
                }
                if let Some(e) = self.explorer_mut(win) {
                    match res {
                        Ok(l) => e.set_entries(&path, l.entries),
                        Err(er) => e.set_error(&path, er),
                    }
                }
            }
            Msg::Loaded { win, path, res } => {
                if let Some(w) = self.wins.iter_mut().find(|w| w.id == win) {
                    if let Content::Notepad(n) = &mut w.content {
                        if n.path.as_deref() == Some(path.as_str()) {
                            match res {
                                Ok((b, etag)) => n.loaded(b, etag),
                                Err(e) => n.load_failed(e),
                            }
                        }
                    }
                }
            }
            Msg::Saved { win, path, res } => {
                let ok = res.is_ok();
                if let Some(w) = self.wins.iter_mut().find(|w| w.id == win) {
                    if let Content::Notepad(n) = &mut w.content {
                        match res {
                            Ok(etag) => n.saved(&path, etag),
                            Err(e) => n.save_failed(e),
                        }
                    }
                }
                if ok {
                    self.refresh_explorers();
                }
            }
            Msg::Done { what, res, files, trash } => {
                match res {
                    Ok(job) => {
                        if !what.is_empty() {
                            self.toast(what);
                        }
                        if job.is_some() {
                            self.last_jobs = Instant::now() - Duration::from_secs(60);
                        }
                    }
                    Err(e) => self.toast(format!("{}: {e}", self.t("Failed", "실패"))),
                }
                if files {
                    self.refresh_explorers();
                }
                if trash {
                    self.refresh_trash();
                }
            }
            Msg::Trash(seq, r) => {
                if seq != self.trash_seq {
                    return;
                }
                self.trash.loading = false;
                match r {
                    Ok(i) => {
                        self.trash.items = i;
                        self.trash.error = None;
                    }
                    Err(e) => self.trash.error = Some(e),
                }
            }
            Msg::Shot(img) => {
                let id = self.wins.iter().find(|w| matches!(w.content, Content::Capture(_))).map(|w| w.id);
                for w in &mut self.wins {
                    if let Content::Capture(c) = &mut w.content {
                        c.got(img.clone());
                    }
                }
                if let Some(id) = id {
                    self.focus_win(id);
                }
            }
            Msg::ScriptShot(r) => {
                if let Err(e) = r {
                    eprintln!("screenshot failed: {e}");
                }
                self.quit = true;
            }
        }
    }

    // ---------------------------------------------------------------- actions

    pub fn act(&mut self, a: Action) {
        match a {
            Action::Open(kind) => {
                if let Some(w) = self.wins.iter().find(|w| w.kind == kind && kind != AppKind::Explorer && kind != AppKind::Notepad).map(|w| w.id) {
                    self.focus_win(w);
                    return;
                }
                match kind {
                    AppKind::Explorer => self.open_explorer("/"),
                    AppKind::Notepad => {
                        self.add_window(kind, Content::Notepad(Notepad::blank()));
                    }
                    AppKind::Trash => {
                        self.add_window(kind, Content::Trash(TrashWin::default()));
                        self.refresh_trash();
                    }
                    AppKind::Clock => {
                        self.add_window(kind, Content::Clock);
                    }
                    AppKind::Calendar => {
                        self.add_window(kind, Content::Calendar(Calendar::default()));
                    }
                    AppKind::Capture => {
                        self.add_window(kind, Content::Capture(Capture::default()));
                    }
                    AppKind::Jobs => {
                        self.add_window(kind, Content::Jobs(JobsWin::default()));
                    }
                    AppKind::Firefox => {
                        self.add_window(kind, Content::Firefox(FirefoxWin::default()));
                    }
                }
            }
            Action::Browse(input) => match firefox::normalize_url(&input).and_then(|u| firefox::launch(&u)) {
                Ok(b) => {
                    let m = if self.ko { format!("{b}로 열었어요") } else { format!("Opened in {b}") };
                    self.toast(m);
                }
                Err(e) => self.toast(es(e)),
            },
            Action::BrowseServerFile(path) => {
                let Some(api) = self.need_api() else { return };
                let ko = self.ko;
                self.op(String::new(), false, false, async move {
                    const MAX: u64 = 200 * 1024 * 1024;
                    let st = api.stat(&path).await?.ok_or_else(|| anyhow::anyhow!("{path}: no such file"))?;
                    if st.is_dir {
                        bail!("{path} is a folder");
                    }
                    if st.size > MAX {
                        bail!("{path} is larger than 200 MiB; download it instead");
                    }
                    let dir = firefox::preview_dir().join(format!("{}-{}", now_secs(), std::process::id()));
                    std::fs::create_dir_all(&dir)?;
                    let local = dir.join(base(&path));
                    let pb = indicatif::ProgressBar::hidden();
                    transfer::download_file(&api, &path, &local, st.size, true, st.modified, &pb).await?;
                    let b = firefox::launch(&firefox::file_url(&local))?;
                    note(if ko { format!("{b}로 열었어요: {}", base(&path)) } else { format!("Opened {} in {b}", base(&path)) })
                });
            }
            Action::OpenExplorerAt(p) => self.open_explorer(&p),
            Action::OpenFile(path) => {
                let existing = self.wins.iter().find(|w| matches!(&w.content, Content::Notepad(n) if n.path.as_deref() == Some(path.as_str()))).map(|w| w.id);
                if let Some(id) = existing {
                    self.focus_win(id);
                    return;
                }
                let id = self.add_window(AppKind::Notepad, Content::Notepad(Notepad::open(&path)));
                self.act(Action::Load { win: id, path });
            }
            Action::Navigate { win, path, record } => {
                if let Some(e) = self.explorer_mut(win) {
                    e.navigate(&path, record);
                }
                self.list(win, &path);
            }
            Action::Back(win) => {
                if let Some(p) = self.explorer_mut(win).and_then(|e| e.back()) {
                    self.act(Action::Navigate { win, path: p, record: false });
                }
            }
            Action::Forward(win) => {
                if let Some(p) = self.explorer_mut(win).and_then(|e| e.forward()) {
                    self.act(Action::Navigate { win, path: p, record: false });
                }
            }
            Action::Up(win) => {
                if let Some(p) = self.explorer_mut(win).map(|e| parent(&e.path)) {
                    self.act(Action::Navigate { win, path: p, record: true });
                }
            }
            Action::Refresh(win) => {
                if let Some(p) = self.explorer_mut(win).map(|e| e.path.clone()) {
                    self.act(Action::Navigate { win, path: p, record: false });
                }
                self.refresh_trash();
            }
            Action::NewFolder { dir, name } => {
                let Some(api) = self.need_api() else { return };
                let p = join(&dir, &name);
                self.op(String::new(), true, false, async move {
                    if api.stat(&p).await?.is_some() {
                        bail!("{p} already exists");
                    }
                    api.mkdir(&p).await?;
                    Ok(None)
                });
            }
            Action::NewFile { dir, name } => {
                let Some(api) = self.need_api() else { return };
                let p = join(&dir, &name);
                self.op(String::new(), true, false, async move {
                    if api.stat(&p).await?.is_some() {
                        bail!("{p} already exists");
                    }
                    api.put_chunk(&p, 0, true, 0, false, None, None, Bytes::new()).await?;
                    Ok(None)
                });
            }
            Action::Rename { from, to } => {
                let Some(api) = self.need_api() else { return };
                self.op(String::new(), true, false, async move {
                    let r = api.mv(&from, &to, false).await?;
                    if let Some(j) = r.job {
                        wait_job(&api, j).await?;
                    }
                    Ok(None)
                });
            }
            Action::Trash(paths) => {
                let Some(api) = self.need_api() else { return };
                let n = paths.len();
                let msg = if self.ko { format!("휴지통으로 이동: {n}개") } else { format!("Moved {n} item(s) to the Recycle Bin") };
                self.op(msg, true, true, async move {
                    for p in paths {
                        if p.starts_with("/.cs-trash") || p.contains("/.cs-trash/") {
                            api.rm(&p, true).await?;
                        } else {
                            trash_delete(&api, &p).await?;
                        }
                    }
                    Ok(None)
                });
            }
            Action::DeleteForever(paths) => {
                let Some(api) = self.need_api() else { return };
                self.op(String::new(), true, false, async move {
                    for p in paths {
                        api.rm(&p, true).await?;
                    }
                    Ok(None)
                });
            }
            Action::Copy(p) => {
                self.clip = Some(Clip { path: p, cut: false });
                let m = self.t("Copied", "복사했어요");
                self.toast(m);
            }
            Action::Cut(p) => {
                self.clip = Some(Clip { path: p, cut: true });
                let m = self.t("Cut", "잘라냈어요");
                self.toast(m);
            }
            Action::Paste(dir) => {
                let (Some(api), Some(clip)) = (self.need_api(), self.clip.clone()) else { return };
                if clip.cut {
                    self.clip = None;
                }
                self.op(String::new(), true, false, async move {
                    let name = base(&clip.path).to_string();
                    let mut dest = join(&dir, &name);
                    if clip.cut && dest == clip.path {
                        return Ok(None);
                    }
                    if api.stat(&dest).await?.is_some() {
                        dest = free_name(&api, &dir, &name).await?;
                    }
                    let r = if clip.cut { api.mv(&clip.path, &dest, false).await? } else { api.cp(&clip.path, &dest, false).await? };
                    if let Some(j) = r.job {
                        wait_job(&api, j).await?;
                    }
                    Ok(None)
                });
            }
            Action::Download { path, archive } => {
                let Some(api) = self.need_api() else { return };
                let dir = downloads_dir();
                let ko = self.ko;
                self.op(String::new(), false, false, async move {
                    let pb = indicatif::ProgressBar::hidden();
                    let target = match archive {
                        Some(fmt) => save::save_quiet(&api, &path, Some(&format!("{}/", dir.display())), fmt, false, &pb).await?,
                        None => {
                            let st = api.stat(&path).await?.ok_or_else(|| anyhow::anyhow!("{path}: no such file"))?;
                            if st.is_dir {
                                bail!("choose 'Save as .tar.gz / .zip' for folders");
                            }
                            let local = unique_local(&dir, base(&path));
                            transfer::download_file(&api, &path, &local, st.size, false, st.modified, &pb).await?;
                            local
                        }
                    };
                    let _ = ko;
                    note(format!("{} {}", if ko { "저장됨:" } else { "Saved to" }, target.display()))
                });
            }
            Action::Extract(path) => {
                let Some(api) = self.need_api() else { return };
                let dest = parent(&path);
                let m = self.t("Extracted", "압축을 풀었어요");
                self.op(m.to_string(), true, false, async move {
                    let id = api.start_extract(&ExtractRequest { path, dest, remove_archive: false }).await?;
                    wait_job(&api, id).await?;
                    Ok(None)
                });
            }
            Action::UrlDownload { url, dest } => {
                let Some(api) = self.need_api() else { return };
                let m = self.t("Download started (see Tasks)", "다운로드를 시작했어요 (작업 창 참고)");
                self.op(m.to_string(), false, false, async move {
                    let req = DownloadRequest { url, dest, sha256: None, extract: false, connections: None, headers: vec![], overwrite: false };
                    Ok(Some(api.start_download(&req).await?))
                });
            }
            Action::Upload { files, dir } => {
                let Some(api) = self.need_api() else { return };
                let ko = self.ko;
                self.op(String::new(), true, false, async move {
                    let pb = indicatif::ProgressBar::hidden();
                    let (mut sent, mut skipped) = (0u32, 0u32);
                    for f in files {
                        let name = f.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "upload".into());
                        let items: Vec<(PathBuf, String)> = if f.is_dir() {
                            walk_local(&f).into_iter().map(|(p, rel)| (p, join(&join(&dir, &name), &rel))).collect()
                        } else if f.is_file() {
                            vec![(f.clone(), join(&dir, &name))]
                        } else {
                            bail!("{}: not found", f.display());
                        };
                        if f.is_dir() {
                            api.mkdir(&join(&dir, &name)).await?;
                        }
                        for (local, remote) in items {
                            match transfer::upload_file(&api, &local, &remote, false, true, None, &pb).await? {
                                transfer::Uploaded::Sent => sent += 1,
                                transfer::Uploaded::Skipped => skipped += 1,
                            }
                        }
                    }
                    note(if ko { format!("업로드 {sent}개, 건너뜀 {skipped}개 (이미 있음)") } else { format!("Uploaded {sent}, skipped {skipped} (already exist)") })
                });
            }
            Action::Load { win, path } => {
                let Some(api) = self.api.clone() else { return }; // retried once connected
                self.net.spawn(async move {
                    let res = async {
                        let st = api.stat(&path).await?.ok_or_else(|| anyhow::anyhow!("{path}: no such file"))?;
                        if st.is_dir {
                            bail!("{path} is a folder");
                        }
                        if st.size > 5 * 1024 * 1024 {
                            bail!("too large for Notepad ({}); download it instead", human_bytes(st.size));
                        }
                        let bytes = api.read_all(&path).await?;
                        anyhow::Ok((bytes, st.etag))
                    }
                    .await
                    .map_err(es);
                    Msg::Loaded { win, path, res }
                });
            }
            Action::Save { win, path, text, etag, create } => {
                let Some(api) = self.need_api() else { return };
                self.net.spawn(async move {
                    let res = async {
                        let data = Bytes::from(text.into_bytes());
                        let total = data.len() as u64;
                        if create && api.stat(&path).await?.is_some() {
                            bail!("{path} already exists");
                        }
                        api.put_chunk(&path, 0, true, total, !create, if create { None } else { etag.as_deref() }, None, data).await?;
                        let st = api.stat(&path).await?.ok_or_else(|| anyhow::anyhow!("saved file vanished"))?;
                        anyhow::Ok(st.etag)
                    }
                    .await
                    .map_err(es);
                    Msg::Saved { win, path, res }
                });
            }
            Action::TrashRefresh => self.refresh_trash(),
            Action::TrashRestore(id) => {
                let (Some(api), Some(item)) = (self.need_api(), self.trash.items.iter().find(|i| i.id == id).cloned()) else { return };
                let ko = self.ko;
                self.op(String::new(), true, true, async move {
                    let dest = trash_restore(&api, &item).await?;
                    note(if ko { format!("복원됨: {dest}") } else { format!("Restored to {dest}") })
                });
            }
            Action::TrashPurge(id) => {
                let (Some(api), Some(item)) = (self.need_api(), self.trash.items.iter().find(|i| i.id == id).cloned()) else { return };
                self.op(String::new(), false, true, async move {
                    trash_purge(&api, &item).await?;
                    Ok(None)
                });
            }
            Action::TrashEmpty => {
                let Some(api) = self.need_api() else { return };
                let m = self.t("Recycle Bin emptied", "휴지통을 비웠어요");
                self.op(m.to_string(), false, true, async move {
                    trash_empty(&api).await?;
                    Ok(None)
                });
            }
            Action::CancelJob(id) => {
                let Some(api) = self.need_api() else { return };
                self.op(String::new(), false, false, async move {
                    api.cancel(id).await?;
                    Ok(Some(id))
                });
            }
            Action::Connect { url, token } => {
                self.connect.busy = true;
                self.conn_err = None;
                self.net.spawn(async move {
                    let res = async {
                        let api = Arc::new(Api::new(url.trim(), token.trim())?);
                        let sys = api.system().await?;
                        if let Ok(mut p) = config::load() {
                            p.url = url.trim().to_string();
                            p.token = token.trim().to_string();
                            p.gist_id = None;
                            p.github_token = None;
                            let _ = config::save(&p);
                        }
                        anyhow::Ok((api, sys))
                    }
                    .await
                    .map_err(es);
                    Msg::Connected(res)
                });
            }
            Action::Reconnect => self.spawn_reconnect(),
            Action::Close(id) => self.wins.retain(|w| w.id != id),
            Action::Focus(id) => self.focus_win(id),
            Action::Toast(s) => self.toast(s),
            Action::SaveShot { image, crop, to_server } => {
                let api = if to_server { self.need_api() } else { None };
                if to_server && api.is_none() {
                    return;
                }
                let ko = self.ko;
                self.op(String::new(), to_server, false, async move {
                    let png = capture::encode_png(&image, crop)?;
                    let name = format!("capture-{}.png", stamp(now_secs()));
                    if let Some(api) = api {
                        let dest = format!("/Screenshots/{name}");
                        api.mkdir("/Screenshots").await?;
                        let total = png.len() as u64;
                        api.put_chunk(&dest, 0, true, total, false, None, None, Bytes::from(png)).await?;
                        return note(if ko { format!("서버에 저장됨: {dest}") } else { format!("Saved on the server: {dest}") });
                    }
                    let dir = dirs::picture_dir().or_else(|| dirs::home_dir().map(|h| h.join("Pictures"))).unwrap_or_else(|| PathBuf::from(".")).join("ColabServer");
                    tokio::fs::create_dir_all(&dir).await?;
                    let path = dir.join(&name);
                    tokio::fs::write(&path, png).await?;
                    note(format!("{} {}", if ko { "저장됨:" } else { "Saved to" }, path.display()))
                });
            }
            Action::Quit => self.quit = true,
        }
    }

    // ---------------------------------------------------------------- UI

    pub fn show(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.frames += 1;
        while let Ok(m) = self.net.rx.try_recv() {
            self.on_msg(m);
        }
        if self.quit {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if self.api.is_some() && self.last_jobs.elapsed() > Duration::from_millis(if self.jobs.iter().any(|j| j.state == JobState::Running) { 1000 } else { 3000 }) {
            self.poll();
        }
        if !self.online && !self.reconnecting && self.api.is_some() && self.last_reconnect.elapsed() > Duration::from_secs(15) {
            self.spawn_reconnect();
        }
        ctx.request_repaint_after(Duration::from_millis(500));

        let mut acts: Vec<Action> = Vec::new();
        self.taskbar(ui, &mut acts);
        self.tray(&ctx, &mut acts);
        self.desktop_surface(ui, &mut acts);
        self.windows(&ctx, &mut acts);
        self.start_menu(&ctx, &mut acts);
        self.connect_dialog(&ctx, &mut acts);
        self.toasts_ui(&ctx);
        self.drop_files(&ctx, &mut acts);
        self.script_shot(&ctx);
        for a in acts {
            self.act(a);
        }
    }

    fn drop_files(&self, ctx: &egui::Context, acts: &mut Vec<Action>) {
        let files: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        if !files.is_empty() {
            acts.push(Action::Upload { files, dir: self.focused_dir() });
        }
    }

    fn script_shot(&mut self, ctx: &egui::Context) {
        let Some(path) = self.opts.shot.clone() else { return };
        if self.shot_sent {
            return;
        }
        let ready = self.started.elapsed() > Duration::from_secs(if self.api.is_some() { 3 } else { 6 }) && !self.wins.iter().any(|w| matches!(&w.content, Content::Explorer(e) if e.loading));
        if !ready && self.started.elapsed() < Duration::from_secs(15) {
            return;
        }
        self.shot_sent = true;
        let (tx, c2) = self.net.sender();
        ctx.request_screenshot(move |img| {
            let res = capture::encode_png(&img, None).and_then(|p| Ok(std::fs::write(&path, p)?)).map(|_| path.clone()).map_err(es);
            let _ = tx.send(Msg::ScriptShot(res));
            c2.request_repaint();
        });
    }

    fn taskbar(&mut self, ui: &mut egui::Ui, acts: &mut Vec<Action>) {
        let ko = self.ko;
        let frame = egui::Frame::NONE.fill(theme::TASKBAR).stroke(Stroke::new(1.0, theme::BORDER)).inner_margin(Margin::symmetric(8, 4));
        egui::Panel::bottom("taskbar").exact_size(44.0).frame(frame).show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                let start = egui::Button::new(RichText::new(if ko { "시작" } else { "Start" }).strong().color(Color32::WHITE)).fill(theme::ACCENT).min_size(vec2(84.0, 32.0));
                if ui.add(start).clicked() {
                    self.start_open = !self.start_open;
                }
                ui.add_space(6.0);
                let items: Vec<(u64, AppKind, String, bool)> = self.wins.iter().map(|w| (w.id, w.kind, w.title(ko), Some(w.id) == self.focus && !w.minimized)).collect();
                for (id, kind, title, active) in items {
                    let (rect, resp) = ui.allocate_exact_size(vec2(150.0, 32.0), Sense::click());
                    let fill = if active { theme::ACCENT_SOFT } else if resp.hovered() { Color32::from_rgb(0xe6, 0xeb, 0xf3) } else { Color32::from_rgb(0xfa, 0xfb, 0xfd) };
                    ui.painter().rect_filled(rect, 6.0, fill);
                    ui.painter().rect_stroke(rect, 6.0, Stroke::new(1.0, if active { theme::ACCENT } else { theme::BORDER }), egui::StrokeKind::Inside);
                    icons::app(ui.painter(), Rect::from_min_size(rect.min + vec2(6.0, 6.0), vec2(20.0, 20.0)), kind, false);
                    let mut t = title;
                    if t.chars().count() > 14 {
                        t = t.chars().take(13).collect::<String>() + "…";
                    }
                    ui.painter().text(rect.min + vec2(32.0, 16.0), Align2::LEFT_CENTER, t, FontId::proportional(13.0), theme::TEXT);
                    if resp.clicked() {
                        if active {
                            if let Some(w) = self.wins.iter_mut().find(|w| w.id == id) {
                                w.minimized = true;
                            }
                        } else {
                            acts.push(Action::Focus(id));
                        }
                    }
                }
            });
        });
    }

    /// Status, free disk space and clock at the right end of the taskbar.
    fn tray(&mut self, ctx: &egui::Context, acts: &mut Vec<Action>) {
        egui::Area::new(Id::unique("tray")).order(egui::Order::Foreground).anchor(Align2::RIGHT_BOTTOM, vec2(-12.0, -6.0)).show(ctx, |ui| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            ui.horizontal(|ui| {
                let now = chrono::Local::now();
                if let (Some(s), true) = (&self.sys, self.online) {
                    ui.colored_label(theme::MUTED, format!("{} · {} {}", s.platform, human_bytes(s.disk_free), self.t("free", "여유")));
                }
                let (txt, col) = if self.online {
                    (self.t("● Online", "● 연결됨"), Color32::from_rgb(0x2e, 0x8b, 0x57))
                } else if self.reconnecting {
                    (self.t("● Connecting…", "● 연결 중…"), theme::MUTED)
                } else {
                    (self.t("● Offline", "● 연결 끊김"), theme::DANGER)
                };
                let r = ui.add(egui::Label::new(RichText::new(txt).color(col)).sense(Sense::click()));
                if !self.online && r.on_hover_text(self.t("Click to reconnect", "눌러서 다시 연결")).clicked() {
                    acts.push(Action::Reconnect);
                }
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.label(RichText::new(now.format("%H:%M").to_string()).size(14.0).strong());
                    ui.label(RichText::new(now.format("%Y-%m-%d").to_string()).size(11.0).color(theme::MUTED));
                });
            });
        });
    }

    fn desktop_surface(&mut self, ui: &mut egui::Ui, acts: &mut Vec<Action>) {
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
            let rect = ui.max_rect();
            self.desk = rect;
            // soft vertical gradient wallpaper
            let (top, bot) = (Color32::from_rgb(0xcf, 0xe3, 0xfa), Color32::from_rgb(0xf4, 0xf8, 0xfd));
            let mut mesh = egui::Mesh::default();
            mesh.colored_vertex(rect.left_top(), top);
            mesh.colored_vertex(rect.right_top(), top);
            mesh.colored_vertex(rect.right_bottom(), bot);
            mesh.colored_vertex(rect.left_bottom(), bot);
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            ui.painter().add(egui::Shape::mesh(mesh));
            let bg = ui.interact(rect, Id::unique("desk-bg"), Sense::click());
            if bg.clicked() {
                self.sel_icon = None;
                self.start_open = false;
            }
            let full = self.trash.items.len();
            for (i, kind) in APPS.iter().enumerate() {
                let r = Rect::from_min_size(rect.min + vec2(14.0, 14.0 + i as f32 * 92.0), vec2(84.0, 86.0));
                let resp = ui.interact(r, Id::unique(("icon", i)), Sense::click());
                if self.sel_icon == Some(*kind) {
                    ui.painter().rect_filled(r, 8.0, Color32::from_rgba_unmultiplied(0x2b, 0x6c, 0xd9, 48));
                } else if resp.hovered() {
                    ui.painter().rect_filled(r, 8.0, Color32::from_rgba_unmultiplied(255, 255, 255, 110));
                }
                icons::app(ui.painter(), Rect::from_min_size(r.min + vec2(20.0, 8.0), vec2(44.0, 44.0)), *kind, full > 0);
                ui.painter().text(pos2(r.center().x, r.min.y + 66.0), Align2::CENTER_CENTER, app_title(*kind, self.ko), FontId::proportional(13.0), theme::TEXT);
                if resp.clicked() {
                    self.sel_icon = Some(*kind);
                    self.start_open = false;
                }
                if resp.double_clicked() {
                    acts.push(Action::Open(*kind));
                }
            }
        });
    }

    fn start_menu(&mut self, ctx: &egui::Context, acts: &mut Vec<Action>) {
        if !self.start_open {
            return;
        }
        let ko = self.ko;
        let pos = pos2(self.desk.min.x + 8.0, self.desk.max.y - 8.0);
        let area = egui::Area::new(Id::unique("start-menu")).order(egui::Order::Foreground).pivot(Align2::LEFT_BOTTOM).fixed_pos(pos).show(ctx, |ui| {
            egui::Frame::popup(&ctx.global_style()).show(ui, |ui| {
                ui.set_width(220.0);
                ui.label(RichText::new("Colab Server").strong().color(theme::ACCENT));
                ui.separator();
                for kind in APPS {
                    let resp = ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
                        icons::app(ui.painter(), r, kind, false);
                        ui.add(egui::Button::new(app_title(kind, ko)).frame(false)).clicked()
                    });
                    if resp.inner {
                        acts.push(Action::Open(kind));
                        self.start_open = false;
                    }
                }
                ui.separator();
                if ui.button(self.t("Connect to a server…", "서버에 연결…")).clicked() {
                    self.api = None;
                    self.online = false;
                    self.start_open = false;
                }
                if ui.button(self.t("Exit", "종료")).clicked() {
                    acts.push(Action::Quit);
                }
            });
        });
        if ctx.input(|i| i.pointer.any_pressed()) {
            let over = ctx.pointer_interact_pos().is_some_and(|p| area.response.rect.contains(p) || Rect::from_min_size(self.desk.left_bottom() + vec2(0.0, 0.0), vec2(110.0, 44.0)).contains(p));
            if !over {
                self.start_open = false;
            }
        }
    }

    fn connect_dialog(&mut self, ctx: &egui::Context, acts: &mut Vec<Action>) {
        if self.api.is_some() {
            return;
        }
        let ko = self.ko;
        egui::Window::new(self.t("Connect to Colab Server", "Colab Server에 연결")).id(Id::unique("connect")).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0)).show(ctx, |ui| {
            ui.set_width(380.0);
            if self.reconnecting {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(if ko { "저장된 서버를 찾는 중…" } else { "Looking for your saved server…" });
                });
            }
            if let Some(e) = &self.conn_err {
                ui.colored_label(theme::DANGER, e);
            }
            ui.label("URL");
            ui.add(egui::TextEdit::singleline(&mut self.connect.url).desired_width(f32::INFINITY).hint_text("https://xxxx.trycloudflare.com"));
            ui.label(if ko { "토큰" } else { "Token" });
            ui.add(egui::TextEdit::singleline(&mut self.connect.token).password(true).desired_width(f32::INFINITY));
            ui.horizontal(|ui| {
                let ok = !self.connect.url.trim().is_empty() && !self.connect.token.trim().is_empty() && !self.connect.busy;
                if ui.add_enabled(ok, egui::Button::new(if ko { "연결" } else { "Connect" })).clicked() {
                    acts.push(Action::Connect { url: self.connect.url.clone(), token: self.connect.token.clone() });
                }
                if ui.add_enabled(!self.reconnecting, egui::Button::new(if ko { "자동으로 다시 찾기" } else { "Find automatically" })).clicked() {
                    acts.push(Action::Reconnect);
                }
                if self.connect.busy {
                    ui.spinner();
                }
            });
            ui.colored_label(theme::MUTED, if ko { "`cs setup`을 해 두면 런타임이 재시작돼도 자동으로 다시 연결돼요." } else { "After `cs setup`, restarts of the runtime reconnect on their own." });
        });
    }

    fn toasts_ui(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        self.toasts.retain(|(_, t)| *t > now);
        if self.toasts.is_empty() {
            return;
        }
        egui::Area::new(Id::unique("toasts")).order(egui::Order::Tooltip).anchor(Align2::RIGHT_BOTTOM, vec2(-14.0, -58.0)).show(ctx, |ui| {
            for (msg, _) in &self.toasts {
                egui::Frame::popup(&ctx.global_style()).show(ui, |ui| {
                    ui.set_max_width(380.0);
                    ui.label(msg);
                });
            }
        });
    }

    fn windows(&mut self, ctx: &egui::Context, acts: &mut Vec<Action>) {
        let mut wins = std::mem::take(&mut self.wins);
        let ko = self.ko;
        let desk = self.desk;
        let mut raise: Option<u64> = None;
        for w in &mut wins {
            if let Content::Capture(c) = &mut w.content {
                if c.tick(ctx) {
                    let (tx, c2) = self.net.sender();
                    ctx.request_screenshot(move |img| {
                        let _ = tx.send(Msg::Shot(img));
                        c2.request_repaint();
                    });
                }
                if c.hidden {
                    continue;
                }
            }
            if w.minimized {
                continue;
            }
            let title = w.title(ko);
            let view = View { ko, online: self.online, focus: self.focus, clip: &self.clip, trash: &self.trash, jobs: &self.jobs, sys: self.sys.as_ref(), desk, conn_err: self.conn_err.as_deref() };
            let active = self.focus == Some(w.id);
            let id = w.id;
            let kind = w.kind;
            let (mut do_close, mut do_min, mut do_max) = (false, false, false);
            let style = ctx.global_style();
            let frame = egui::Frame::window(&style).inner_margin(Margin::ZERO).stroke(Stroke::new(if active { 1.5 } else { 1.0 }, if active { theme::ACCENT } else { theme::BORDER }));
            let mut win = egui::Window::new(title.clone()).id(Id::unique(("win", w.id, w.epoch))).title_bar(false).collapsible(false).frame(frame);
            if w.maximized {
                win = win.fixed_pos(desk.min).fixed_size(desk.size() - vec2(2.0, 2.0)).movable(false);
            } else {
                win = win.default_pos(w.pos).default_size(w.size).min_size(vec2(260.0, 160.0)).resizable(true).constrain_to(desk);
            }
            let content = &mut w.content;
            let resp = win.show(ctx, |ui| {
                let head = egui::Frame::NONE.fill(if active { theme::TITLE } else { theme::TITLE_INACTIVE }).corner_radius(CornerRadius { nw: 8, ne: 8, sw: 0, se: 0 }).inner_margin(Margin::symmetric(10, 5));
                let hr = head.show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                        icons::app(ui.painter(), r, kind, false);
                        ui.label(RichText::new(&title).strong());
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            for (kind, tip) in [(0u8, if ko { "닫기" } else { "Close" }), (1, if ko { "최대화/복원" } else { "Maximize / restore" }), (2, if ko { "최소화" } else { "Minimize" })] {
                                let (r, resp) = ui.allocate_exact_size(vec2(28.0, 22.0), Sense::click());
                                if resp.hovered() {
                                    ui.painter().rect_filled(r, 4.0, if kind == 0 { Color32::from_rgb(0xf6, 0xd5, 0xd5) } else { Color32::from_rgb(0xdb, 0xe2, 0xee) });
                                }
                                let (c, st) = (r.center(), Stroke::new(1.5, if kind == 0 { theme::DANGER } else { theme::TEXT }));
                                match kind {
                                    0 => {
                                        ui.painter().line_segment([c + vec2(-5.0, -5.0), c + vec2(5.0, 5.0)], st);
                                        ui.painter().line_segment([c + vec2(-5.0, 5.0), c + vec2(5.0, -5.0)], st);
                                    }
                                    1 => {
                                        ui.painter().rect_stroke(Rect::from_center_size(c, vec2(10.0, 10.0)), 1.0, st, egui::StrokeKind::Inside);
                                    }
                                    _ => {
                                        ui.painter().line_segment([c + vec2(-5.0, 4.0), c + vec2(5.0, 4.0)], st);
                                    }
                                }
                                if resp.on_hover_text(tip).clicked() {
                                    match kind {
                                        0 => do_close = true,
                                        1 => do_max = true,
                                        _ => do_min = true,
                                    }
                                }
                            }
                        });
                    });
                });
                if ui.interact(hr.response.rect, Id::unique(("hdr", id)), Sense::click()).double_clicked() {
                    do_max = true;
                }
                egui::Frame::NONE.inner_margin(Margin::same(10)).show(ui, |ui| match content {
                    Content::Explorer(e) => e.ui(ui, id, &view, acts),
                    Content::Notepad(n) => n.ui(ui, id, &view, acts),
                    Content::Trash(t) => t.ui(ui, &view, acts),
                    Content::Clock => clock::clock_ui(ui, &view),
                    Content::Calendar(c) => c.ui(ui, &view),
                    Content::Capture(c) => c.ui(ui, &view, acts),
                    Content::Jobs(j) => j.ui(ui, &view, acts),
                    Content::Firefox(f) => f.ui(ui, &view, acts),
                });
            });
            if let Some(r) = resp {
                w.last = r.response.rect;
                if !w.maximized {
                    w.pos = r.response.rect.min;
                    w.size = r.response.rect.size();
                }
                if r.response.contains_pointer() && ctx.input(|i| i.pointer.any_pressed()) {
                    raise = Some(w.id);
                    ctx.move_to_top(r.response.layer_id);
                }
            }
            if do_close {
                acts.push(Action::Close(w.id));
            }
            if do_min {
                w.minimized = true;
            }
            if do_max {
                if w.maximized {
                    if let Some((p, s)) = w.restore.take() {
                        w.pos = p;
                        w.size = s;
                    }
                } else {
                    w.restore = Some((w.pos, w.size));
                }
                w.maximized = !w.maximized;
                w.epoch += 1; // new window id => egui forgets the old position and size
            }
        }
        self.wins = wins;
        if let Some(id) = raise {
            self.focus = Some(id);
        }
    }
}

/// Finish an operation successfully with a message for the user.
fn note(msg: String) -> Result<Option<u64>> {
    Err(anyhow::Error::new(Notice(msg)))
}

#[derive(Debug)]
struct Notice(String);
impl std::fmt::Display for Notice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Notice {}

#[allow(dead_code)]
fn _unused(_: &Path, _: bool) {
    let _ = is_archive("x");
}

/// Read-only views and small hooks for the headless tests in `tests/desktop.rs`.
#[doc(hidden)]
impl Desktop {
    pub fn t_online(&self) -> bool {
        self.online
    }

    pub fn t_toasts(&self) -> Vec<String> {
        self.toasts.iter().map(|(m, _)| m.clone()).collect()
    }

    pub fn t_jobs(&self) -> &[JobInfo] {
        &self.jobs
    }

    /// (window id, path, visible entry names, loading) of the first explorer window.
    pub fn t_explorer(&self) -> Option<(u64, String, Vec<String>, bool)> {
        self.wins.iter().find_map(|w| match &w.content {
            Content::Explorer(e) => Some((w.id, e.path.clone(), e.entries.iter().map(|x| x.name.clone()).collect(), e.loading)),
            _ => None,
        })
    }

    /// (id, original path) of everything in the Recycle Bin, newest first.
    pub fn t_trash(&self) -> Vec<(String, String)> {
        self.trash.items.iter().map(|i| (i.id.clone(), i.meta.orig.clone())).collect()
    }

    /// (window id, text, dirty, status, etag) of the notepad showing `path`.
    pub fn t_notepad(&self, path: &str) -> Option<(u64, String, bool, String, Option<String>)> {
        self.wins.iter().find_map(|w| match &w.content {
            Content::Notepad(n) if n.path.as_deref() == Some(path) => Some((w.id, n.text.clone(), n.dirty(), n.status.clone(), n.etag.clone())),
            _ => None,
        })
    }

    pub fn t_set_text(&mut self, win: u64, text: &str) {
        for w in &mut self.wins {
            if w.id == win {
                if let Content::Notepad(n) = &mut w.content {
                    n.text = text.to_string();
                }
            }
        }
    }

    pub fn t_window_count(&self) -> usize {
        self.wins.len()
    }
}
