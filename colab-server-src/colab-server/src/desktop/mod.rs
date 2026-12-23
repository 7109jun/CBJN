//! Colab Server Desktop: a small native "operating system" window for your Colab/Kaggle runtime.
//! A light-themed desktop with a File Explorer, Firefox (opens your PC's browser), Notepad, Recycle Bin, Clock, Calendar, Capture Tool
//! and a Tasks window, all driven with the mouse and keyboard.

mod app;
mod capture;
mod clock;
mod explorer;
mod firefox;
mod fonts;
mod icons;
mod jobs;
pub mod net;
mod notepad;
pub mod shared;
mod theme;
mod trash;

use eframe::egui;
pub use app::Desktop;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Default, Clone, Debug)]
pub struct Options {
    /// Windows to open at start: `explorer[:/path]`, `notepad[:/path]`, `trash`, `clock`, `calendar`, `capture`, `jobs`, `firefox`.
    pub open: Vec<String>,
    /// Take a screenshot of the desktop, save it as PNG and exit (used for testing).
    pub shot: Option<PathBuf>,
}

struct App {
    desktop: Desktop,
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.desktop.show(ui);
    }
}

pub fn run(opts: Options) -> anyhow::Result<()> {
    crate::init_tls();
    let rt = Arc::new(tokio::runtime::Builder::new_multi_thread().enable_all().worker_threads(4).build()?);
    let native = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1280.0, 800.0]).with_min_inner_size([760.0, 480.0]).with_title("Colab Server Desktop").with_drag_and_drop(true),
        ..Default::default()
    };
    eframe::run_native("Colab Server Desktop", native, Box::new(move |cc| Ok(Box::new(App { desktop: Desktop::new(&cc.egui_ctx, rt, opts) })))).map_err(|e| anyhow::anyhow!("{e}"))
}

/// Re-exports used by the integration tests.
#[doc(hidden)]
pub mod testing {
    pub use super::shared::{Action, AppKind};
}
