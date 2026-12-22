//! Firefox app: opens pages and server files in the Firefox installed on *your PC*.
//!
//! Nothing is rendered on the Colab/Kaggle runtime and nothing is streamed from it: a remote browser
//! would break the Colab terms of use. Server files are downloaded first, then shown locally.

use eframe::egui;
use super::shared::{Action, View};
use super::theme;
use anyhow::{Context, Result, bail};
use egui::Ui;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Default)]
pub struct FirefoxWin {
    url: String,
    server_path: String,
    found: Option<Option<PathBuf>>,
}

impl FirefoxWin {
    pub fn ui(&mut self, ui: &mut Ui, v: &View, out: &mut Vec<Action>) {
        let found = self.found.get_or_insert_with(find_firefox).clone();
        match &found {
            Some(p) => ui.colored_label(theme::MUTED, format!("{} {}", v.t("Firefox found:", "Firefox 위치:"), p.display())),
            None => ui.colored_label(theme::DANGER, v.t("Firefox was not found; your default browser is used instead.", "Firefox를 찾지 못해서 기본 브라우저로 열어요.")),
        };
        ui.separator();
        ui.label(egui::RichText::new(v.t("Open a web page", "웹 페이지 열기")).strong());
        let mut go = false;
        ui.horizontal(|ui| {
            let r = ui.add(egui::TextEdit::singleline(&mut self.url).desired_width((ui.available_width() - 90.0).max(100.0)).hint_text("https://…"));
            go |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            go |= ui.add_enabled(!self.url.trim().is_empty(), egui::Button::new(v.t("Open", "열기"))).clicked();
        });
        if go {
            out.push(Action::Browse(self.url.trim().to_string()));
        }
        ui.add_space(10.0);
        ui.label(egui::RichText::new(v.t("Preview a server file", "서버 파일 미리 보기")).strong());
        ui.colored_label(theme::MUTED, v.t("The file is downloaded to a temporary folder on this PC, then opened here.", "파일을 이 PC의 임시 폴더로 받은 뒤 여기서 열어요."));
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.server_path).desired_width((ui.available_width() - 90.0).max(100.0)).hint_text("/content/report.html"));
            let ok = v.online && !self.server_path.trim().is_empty();
            if ui.add_enabled(ok, egui::Button::new(v.t("Preview", "미리 보기"))).clicked() {
                out.push(Action::BrowseServerFile(self.server_path.trim().to_string()));
            }
        });
        ui.add_space(10.0);
        ui.colored_label(theme::MUTED, v.t("You can also right-click a file in File Explorer and choose 'Open in Firefox'.", "파일 탐색기에서 파일을 오른쪽 클릭해 'Firefox로 열기'를 고를 수도 있어요."));
    }
}

/// Turn what the user typed into a URL that is safe to hand to a browser: only http, https and file
/// are allowed, and the result never starts with `-` (so it can't be read as a command-line flag).
pub fn normalize_url(input: &str) -> Result<String> {
    let s = input.trim();
    if s.is_empty() {
        bail!("empty address");
    }
    if let Some((scheme, _)) = s.split_once("://") {
        let sc = scheme.to_ascii_lowercase();
        if matches!(sc.as_str(), "http" | "https" | "file") && scheme.chars().all(|c| c.is_ascii_alphabetic()) {
            return Ok(s.to_string());
        }
        bail!("only http, https and file addresses can be opened");
    }
    if s.starts_with('-') || s.contains(':') && !looks_like_host_port(s) {
        bail!("not a web address: {s}");
    }
    if s.contains(char::is_whitespace) || !s.contains('.') && !s.starts_with("localhost") {
        return Ok(format!("https://duckduckgo.com/?q={}", urlencoding::encode(s)));
    }
    Ok(format!("https://{s}"))
}

fn looks_like_host_port(s: &str) -> bool {
    let host_port = s.split('/').next().unwrap_or("");
    match host_port.rsplit_once(':') {
        Some((h, p)) => !h.is_empty() && !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()),
        None => false,
    }
}

/// `file://` URL for a local path, with everything outside the unreserved set percent-encoded.
pub fn file_url(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    let mut out = String::from("file://");
    if !s.starts_with('/') {
        out.push('/'); // Windows drive letter: file:///C:/…
    }
    for (i, seg) in s.split('/').enumerate() {
        if i > 0 {
            out.push('/');
        }
        if i == 0 && seg.len() == 2 && seg.ends_with(':') {
            out.push_str(seg);
        } else {
            out.push_str(&urlencoding::encode(seg));
        }
    }
    out
}

pub fn find_firefox() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("CS_BROWSER").map(PathBuf::from).filter(|p| p.is_file()) {
        return Some(p);
    }
    let exe = if cfg!(windows) { "firefox.exe" } else { "firefox" };
    let mut cands: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).map(|d| d.join(exe)).collect()).unwrap_or_default();
    if cfg!(windows) {
        for var in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
            if let Some(base) = std::env::var_os(var) {
                cands.push(PathBuf::from(base).join("Mozilla Firefox").join(exe));
            }
        }
    } else {
        cands.extend(["/usr/bin/firefox", "/snap/bin/firefox", "/usr/local/bin/firefox", "/Applications/Firefox.app/Contents/MacOS/firefox"].map(PathBuf::from));
    }
    cands.into_iter().find(|p| p.is_file())
}

/// Open `url` in Firefox (or the default browser when Firefox is missing). Returns the browser used.
pub fn launch(url: &str) -> Result<&'static str> {
    if let Some(ff) = find_firefox() {
        Command::new(ff).arg(url).spawn().context("could not start Firefox")?;
        return Ok("Firefox");
    }
    let mut cmd;
    if cfg!(windows) {
        cmd = Command::new("rundll32");
        cmd.args(["url.dll,FileProtocolHandler", url]);
    } else if cfg!(target_os = "macos") {
        cmd = Command::new("open");
        cmd.arg(url);
    } else {
        cmd = Command::new("xdg-open");
        cmd.arg(url);
    }
    cmd.spawn().context("no browser could be started")?;
    Ok("default browser")
}

/// Temporary folder that holds previewed server files.
pub fn preview_dir() -> PathBuf {
    std::env::temp_dir().join("cs-preview")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls() {
        assert_eq!(normalize_url("example.com/a").unwrap(), "https://example.com/a");
        assert_eq!(normalize_url(" http://x.y ").unwrap(), "http://x.y");
        assert_eq!(normalize_url("localhost:8080/x").unwrap(), "https://localhost:8080/x");
        assert!(normalize_url("hello world").unwrap().starts_with("https://duckduckgo.com/?q=hello%20world"));
        for bad in ["", "-profile", "--new-instance", "javascript:alert(1)", "data://x", "about:config", "ftp://x"] {
            assert!(normalize_url(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn file_urls() {
        assert_eq!(file_url(Path::new("/tmp/cs-preview/a b#1.html")), "file:///tmp/cs-preview/a%20b%231.html");
        assert_eq!(file_url(Path::new("C:\\Users\\me\\a.html")), "file:///C:/Users/me/a.html");
    }

    #[cfg(unix)]
    #[test]
    fn launches_the_configured_browser() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("cs-ff-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("args.txt");
        let script = dir.join("fake-firefox");
        std::fs::write(&script, format!("#!/bin/sh\nprintf '%s' \"$1\" > '{}'\n", out.display())).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        // Safe: this is the only test that touches CS_BROWSER.
        unsafe { std::env::set_var("CS_BROWSER", &script) };
        assert_eq!(launch("https://example.com/").unwrap(), "Firefox");
        for _ in 0..50 {
            if out.exists() && std::fs::metadata(&out).map(|m| m.len() > 0).unwrap_or(false) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert_eq!(std::fs::read_to_string(&out).unwrap(), "https://example.com/");
        unsafe { std::env::remove_var("CS_BROWSER") };
        let _ = std::fs::remove_dir_all(&dir);
    }
}
