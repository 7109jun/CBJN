#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
use clap::Parser;
use std::path::PathBuf;

/// Colab Server Desktop: a native desktop for your Colab/Kaggle runtime.
/// Connects like `cs` does (saved profile / `cs setup`, or CS_URL + CS_TOKEN).
#[derive(Parser)]
#[command(name = "cs-desktop", version)]
struct Args {
    /// Open a window at start (explorer[:/path], notepad[:/path], trash, clock, calendar, capture, jobs)
    #[arg(long, value_name = "APP")]
    open: Vec<String>,
    /// Save a screenshot as PNG and exit (for testing)
    #[arg(long, hide = true, value_name = "PNG")]
    shot: Option<PathBuf>,
}

fn main() {
    let a = Args::parse();
    let mut open = a.open;
    if open.is_empty() {
        open.push("explorer".into());
    }
    if let Err(e) = colab_server::desktop::run(colab_server::desktop::Options { open, shot: a.shot }) {
        eprintln!("error: {e:#}");
        std::process::exit(1);
    }
}
