//! Types shared by the desktop modules: what windows may ask for (`Action`) and what they may see (`View`).

use eframe::egui;
use super::net::TrashItem;
use crate::common::*;
use egui::Rect;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppKind {
    Explorer,
    Notepad,
    Trash,
    Clock,
    Calendar,
    Capture,
    Jobs,
    Firefox,
}

/// Everything the UI can ask the desktop to do. The UI never touches the network itself.
pub enum Action {
    Open(AppKind),
    OpenExplorerAt(String),
    OpenFile(String),
    Browse(String),
    BrowseServerFile(String),
    Navigate { win: u64, path: String, record: bool },
    Back(u64),
    Forward(u64),
    Up(u64),
    Refresh(u64),
    NewFolder { dir: String, name: String },
    NewFile { dir: String, name: String },
    Rename { from: String, to: String },
    Trash(Vec<String>),
    DeleteForever(Vec<String>),
    Copy(String),
    Cut(String),
    Paste(String),
    Download { path: String, archive: Option<&'static str> },
    Extract(String),
    UrlDownload { url: String, dest: String },
    Upload { files: Vec<PathBuf>, dir: String },
    Load { win: u64, path: String },
    Save { win: u64, path: String, text: String, etag: Option<String>, create: bool },
    TrashRefresh,
    TrashRestore(String),
    TrashPurge(String),
    TrashEmpty,
    CancelJob(u64),
    Connect { url: String, token: String },
    Reconnect,
    Close(u64),
    Focus(u64),
    Toast(String),
    SaveShot { image: Arc<egui::ColorImage>, crop: Option<[usize; 4]>, to_server: bool },
    Quit,
}

#[derive(Clone, Debug)]
pub struct Clip {
    pub path: String,
    pub cut: bool,
}

#[derive(Default)]
pub struct TrashState {
    pub items: Vec<TrashItem>,
    pub loading: bool,
    pub error: Option<String>,
}

/// Read-only snapshot of desktop state handed to the window UIs each frame.
pub struct View<'a> {
    pub ko: bool,
    pub online: bool,
    pub focus: Option<u64>,
    pub clip: &'a Option<Clip>,
    pub trash: &'a TrashState,
    pub jobs: &'a [JobInfo],
    pub sys: Option<&'a SystemInfo>,
    pub desk: Rect,
    pub conn_err: Option<&'a str>,
}

impl View<'_> {
    /// Pick the Korean text when a Korean-capable font is installed.
    pub fn t(&self, en: &'static str, ko: &'static str) -> &'static str {
        if self.ko { ko } else { en }
    }
}
