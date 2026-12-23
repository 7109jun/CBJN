//! File Explorer window.

use eframe::egui;
use super::net::{base, join, parent};
use super::shared::{Action, View};
use super::{icons, theme};
use crate::client::fmt::human_bytes;
use crate::common::Entry;
use egui::{Align2, FontId, Sense, Ui, vec2};
use std::collections::BTreeSet;

#[derive(Default)]
pub struct Explorer {
    pub path: String,
    hist: Vec<String>,
    pos: usize,
    pub entries: Vec<Entry>,
    pub loading: bool,
    pub error: Option<String>,
    pub sel: BTreeSet<String>,
    anchor: Option<String>,
    rename: Option<(String, String)>,
    create: Option<(bool, String)>,
    upload: Option<String>,
    pub hidden: bool,
    addr: String,
    editing_addr: bool,
}

pub fn sorted(mut v: Vec<Entry>) -> Vec<Entry> {
    v.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    v
}

impl Explorer {
    pub fn new(path: &str) -> Self {
        Self { path: path.to_string(), hist: vec![path.to_string()], addr: path.to_string(), loading: true, ..Default::default() }
    }

    /// Move to `path`; `record` adds a history step (false for back/forward/refresh).
    pub fn navigate(&mut self, path: &str, record: bool) {
        if record && self.path != path {
            self.hist.truncate(self.pos + 1);
            self.hist.push(path.to_string());
            self.pos = self.hist.len() - 1;
        }
        if self.path != path {
            self.sel.clear();
            self.anchor = None;
            self.entries.clear();
        }
        self.path = path.to_string();
        self.addr = path.to_string();
        self.loading = true;
        self.error = None;
        self.rename = None;
    }

    pub fn back(&mut self) -> Option<String> {
        if self.pos == 0 {
            return None;
        }
        self.pos -= 1;
        Some(self.hist[self.pos].clone())
    }

    pub fn forward(&mut self) -> Option<String> {
        if self.pos + 1 >= self.hist.len() {
            return None;
        }
        self.pos += 1;
        Some(self.hist[self.pos].clone())
    }

    pub fn set_entries(&mut self, path: &str, entries: Vec<Entry>) {
        if path != self.path {
            return;
        }
        self.entries = sorted(entries);
        self.loading = false;
        self.error = None;
        let names: BTreeSet<_> = self.entries.iter().map(|e| e.name.clone()).collect();
        self.sel.retain(|n| names.contains(n));
    }

    pub fn set_error(&mut self, path: &str, e: String) {
        if path == self.path {
            self.loading = false;
            self.error = Some(e);
            self.entries.clear();
        }
    }

    fn visible(&self) -> Vec<&Entry> {
        self.entries.iter().filter(|e| self.hidden || !e.name.starts_with('.')).collect()
    }

    pub fn ui(&mut self, ui: &mut Ui, id: u64, v: &View, out: &mut Vec<Action>) {
        let can_back = self.pos > 0;
        let can_fwd = self.pos + 1 < self.hist.len();
        ui.horizontal(|ui| {
            if ui.add_enabled(can_back, egui::Button::new("◀")).on_hover_text(v.t("Back", "뒤로")).clicked() {
                out.push(Action::Back(id));
            }
            if ui.add_enabled(can_fwd, egui::Button::new("▶")).on_hover_text(v.t("Forward", "앞으로")).clicked() {
                out.push(Action::Forward(id));
            }
            if ui.add_enabled(self.path != "/", egui::Button::new("▲")).on_hover_text(v.t("Up", "위로")).clicked() {
                out.push(Action::Up(id));
            }
            if ui.button(v.t("Reload", "새로고침")).on_hover_text(v.t("Refresh", "새로 고침")).clicked() {
                out.push(Action::Refresh(id));
            }
            let w = (ui.available_width() - 90.0).max(80.0);
            let r = ui.add_sized([w, 24.0], egui::TextEdit::singleline(&mut self.addr));
            if r.gained_focus() {
                self.editing_addr = true;
            }
            if r.lost_focus() {
                self.editing_addr = false;
                if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    let p = normalize(&self.addr);
                    out.push(Action::Navigate { win: id, path: p, record: true });
                } else {
                    self.addr = self.path.clone();
                }
            }
            ui.checkbox(&mut self.hidden, v.t("Hidden", "숨김"));
        });
        ui.horizontal(|ui| {
            if ui.button(v.t("New folder", "새 폴더")).clicked() {
                self.create = Some((true, String::new()));
            }
            if ui.button(v.t("New file", "새 파일")).clicked() {
                self.create = Some((false, String::new()));
            }
            if ui.button(v.t("Upload", "업로드")).clicked() {
                self.upload = Some(String::new());
            }
            let one = (self.sel.len() == 1).then(|| self.sel.iter().next().cloned()).flatten();
            let any = !self.sel.is_empty();
            if ui.add_enabled(any, egui::Button::new(v.t("Delete", "삭제"))).clicked() {
                out.push(Action::Trash(self.sel.iter().map(|n| join(&self.path, n)).collect()));
            }
            if ui.add_enabled(one.is_some(), egui::Button::new(v.t("Rename", "이름 바꾸기"))).clicked() {
                if let Some(n) = &one {
                    self.rename = Some((n.clone(), n.clone()));
                }
            }
            if ui.add_enabled(any, egui::Button::new(v.t("Copy", "복사"))).clicked() {
                if let Some(n) = &one {
                    out.push(Action::Copy(join(&self.path, n)));
                }
            }
            if ui.add_enabled(any, egui::Button::new(v.t("Cut", "잘라내기"))).clicked() {
                if let Some(n) = &one {
                    out.push(Action::Cut(join(&self.path, n)));
                }
            }
            if ui.add_enabled(v.clip.is_some(), egui::Button::new(v.t("Paste", "붙여넣기"))).clicked() {
                out.push(Action::Paste(self.path.clone()));
            }
        });
        self.dialogs(ui, id, v, out);
        ui.separator();

        let rows = self.visible().into_iter().cloned().collect::<Vec<_>>();
        if let Some(e) = &self.error {
            ui.colored_label(theme::DANGER, e);
        } else if self.loading && rows.is_empty() {
            ui.label(v.t("Loading…", "불러오는 중…"));
        } else if rows.is_empty() {
            ui.colored_label(theme::MUTED, v.t("This folder is empty.", "비어 있는 폴더예요."));
        }

        let bottom = 22.0;
        let h = (ui.available_height() - bottom).max(60.0);
        egui::ScrollArea::vertical().id_salt(("exp", id)).max_height(h).auto_shrink([false, false]).show(ui, |ui| {
            for e in &rows {
                self.row(ui, id, e, v, out);
            }
        });
        ui.separator();
        ui.horizontal(|ui| {
            let sel = self.sel.len();
            let txt = if sel > 0 {
                format!("{} {}", sel, v.t("selected", "개 선택됨"))
            } else {
                format!("{} {}", rows.len(), v.t("items", "개 항목"))
            };
            ui.colored_label(theme::MUTED, txt);
            if !v.online {
                ui.colored_label(theme::DANGER, v.t("offline", "연결 끊김"));
            }
        });
    }

    fn row(&mut self, ui: &mut Ui, id: u64, e: &Entry, v: &View, out: &mut Vec<Action>) {
        let full = ui.available_width();
        let (rect, resp) = ui.allocate_exact_size(vec2(full, 26.0), Sense::click());
        let selected = self.sel.contains(&e.name);
        if selected {
            ui.painter().rect_filled(rect, 4.0, theme::ACCENT_SOFT);
        } else if resp.hovered() {
            ui.painter().rect_filled(rect, 4.0, egui::Color32::from_rgb(0xee, 0xf2, 0xf8));
        }
        let icon_rect = egui::Rect::from_min_size(rect.min + vec2(6.0, 3.0), vec2(20.0, 20.0));
        icons::entry(ui.painter(), icon_rect, &e.name, e.is_dir);
        let font = FontId::proportional(14.0);
        let name_w = (full - 250.0).max(80.0);
        let mut name = e.name.clone();
        while name.chars().count() > 3 && ui.painter().layout_no_wrap(name.clone(), font.clone(), theme::TEXT).size().x > name_w {
            name.pop();
            name.pop();
            name.push('…');
            if name.chars().count() < 4 {
                break;
            }
        }
        ui.painter().text(rect.min + vec2(32.0, 13.0), Align2::LEFT_CENTER, name, font.clone(), theme::TEXT);
        if !e.is_dir {
            ui.painter().text(rect.right_center() - vec2(150.0, 0.0), Align2::RIGHT_CENTER, human_bytes(e.size), font.clone(), theme::MUTED);
        }
        if let Some(m) = e.modified {
            ui.painter().text(rect.right_center() - vec2(8.0, 0.0), Align2::RIGHT_CENTER, super::net::local_time(m), font, theme::MUTED);
        }

        if resp.clicked() {
            let m = ui.input(|i| i.modifiers);
            if m.command {
                if !self.sel.remove(&e.name) {
                    self.sel.insert(e.name.clone());
                }
            } else if m.shift && self.anchor.is_some() {
                let names: Vec<String> = self.visible().iter().map(|x| x.name.clone()).collect();
                let a = names.iter().position(|n| Some(n) == self.anchor.as_ref()).unwrap_or(0);
                let b = names.iter().position(|n| *n == e.name).unwrap_or(0);
                self.sel = names[a.min(b)..=a.max(b)].iter().cloned().collect();
            } else {
                self.sel.clear();
                self.sel.insert(e.name.clone());
                self.anchor = Some(e.name.clone());
            }
        }
        if resp.double_clicked() {
            let p = join(&self.path, &e.name);
            if e.is_dir {
                out.push(Action::Navigate { win: id, path: p, record: true });
            } else {
                out.push(Action::OpenFile(p));
            }
        }
        if resp.secondary_clicked() && !self.sel.contains(&e.name) {
            self.sel.clear();
            self.sel.insert(e.name.clone());
        }
        let path = join(&self.path, &e.name);
        resp.context_menu(|ui| {
            if e.is_dir {
                if ui.button(v.t("Open", "열기")).clicked() {
                    out.push(Action::Navigate { win: id, path: path.clone(), record: true });
                    ui.close();
                }
                if ui.button(v.t("Save as .tar.gz", ".tar.gz로 저장")).clicked() {
                    out.push(Action::Download { path: path.clone(), archive: Some("tar.gz") });
                    ui.close();
                }
                if ui.button(v.t("Save as .zip", ".zip으로 저장")).clicked() {
                    out.push(Action::Download { path: path.clone(), archive: Some("zip") });
                    ui.close();
                }
            } else {
                if ui.button(v.t("Open in Notepad", "메모장으로 열기")).clicked() {
                    out.push(Action::OpenFile(path.clone()));
                    ui.close();
                }
                if ui.button(v.t("Open in Firefox", "Firefox로 열기")).clicked() {
                    out.push(Action::BrowseServerFile(path.clone()));
                    ui.close();
                }
                if ui.button(v.t("Download", "다운로드")).clicked() {
                    out.push(Action::Download { path: path.clone(), archive: None });
                    ui.close();
                }
                if is_archive(&e.name) && ui.button(v.t("Extract here", "여기에 압축 풀기")).clicked() {
                    out.push(Action::Extract(path.clone()));
                    ui.close();
                }
            }
            ui.separator();
            if ui.button(v.t("Copy", "복사")).clicked() {
                out.push(Action::Copy(path.clone()));
                ui.close();
            }
            if ui.button(v.t("Cut", "잘라내기")).clicked() {
                out.push(Action::Cut(path.clone()));
                ui.close();
            }
            if ui.button(v.t("Rename", "이름 바꾸기")).clicked() {
                self.rename = Some((e.name.clone(), e.name.clone()));
                ui.close();
            }
            if ui.button(v.t("Delete", "삭제")).clicked() {
                let all: Vec<String> = if self.sel.contains(&e.name) { self.sel.iter().map(|n| join(&self.path, n)).collect() } else { vec![path.clone()] };
                out.push(Action::Trash(all));
                ui.close();
            }
        });
    }

    fn dialogs(&mut self, ui: &mut Ui, id: u64, v: &View, out: &mut Vec<Action>) {
        if let Some((old, new)) = &mut self.rename {
            let mut done = None;
            ui.horizontal(|ui| {
                ui.label(v.t("Rename:", "이름:"));
                let r = ui.add(egui::TextEdit::singleline(new).desired_width(220.0));
                r.request_focus();
                if ui.button("OK").clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    done = Some(true);
                }
                if ui.button(v.t("Cancel", "취소")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    done = Some(false);
                }
            });
            match done {
                Some(true) => {
                    let (from, to) = (join(&self.path, old), join(&self.path, new.trim()));
                    if !new.trim().is_empty() && from != to {
                        out.push(Action::Rename { from, to });
                    }
                    self.rename = None;
                }
                Some(false) => self.rename = None,
                None => {}
            }
        }
        if let Some((is_dir, name)) = &mut self.create {
            let mut done = None;
            ui.horizontal(|ui| {
                ui.label(if *is_dir { v.t("New folder:", "새 폴더:") } else { v.t("New file:", "새 파일:") });
                let r = ui.add(egui::TextEdit::singleline(name).desired_width(220.0));
                r.request_focus();
                if ui.button("OK").clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    done = Some(true);
                }
                if ui.button(v.t("Cancel", "취소")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    done = Some(false);
                }
            });
            match done {
                Some(true) if !name.trim().is_empty() => {
                    let (dir, n) = (self.path.clone(), name.trim().to_string());
                    out.push(if *is_dir { Action::NewFolder { dir, name: n } } else { Action::NewFile { dir, name: n } });
                    self.create = None;
                }
                Some(_) => self.create = None,
                None => {}
            }
        }
        if let Some(p) = &mut self.upload {
            let mut done = None;
            ui.horizontal(|ui| {
                ui.label(v.t("Local path:", "내 PC 경로:"));
                ui.add(egui::TextEdit::singleline(p).desired_width(280.0).hint_text(v.t("file or folder (or drop files here)", "파일/폴더 (또는 여기에 끌어다 놓기)")));
                if ui.button(v.t("Upload", "업로드")).clicked() {
                    done = Some(true);
                }
                if ui.button(v.t("Cancel", "취소")).clicked() {
                    done = Some(false);
                }
            });
            match done {
                Some(true) if !p.trim().is_empty() => {
                    let files = vec![std::path::PathBuf::from(p.trim().trim_matches('"'))];
                    out.push(Action::Upload { files, dir: self.path.clone() });
                    self.upload = None;
                }
                Some(_) => self.upload = None,
                None => {}
            }
        }
        let _ = id;
    }
}

pub fn is_archive(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    [".zip", ".tar", ".tar.gz", ".tgz"].iter().any(|e| n.ends_with(e))
}

/// Turn what the user typed in the address bar into a clean absolute path.
pub fn normalize(s: &str) -> String {
    let s = s.trim().replace('\\', "/");
    let mut parts: Vec<&str> = Vec::new();
    for c in s.split('/') {
        match c {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            c => parts.push(c),
        }
    }
    format!("/{}", parts.join("/"))
}

#[allow(dead_code)]
fn _keep(p: &str) -> (String, &str) {
    (parent(p), base(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_paths() {
        assert_eq!(normalize(" /a/b/../c/ "), "/a/c");
        assert_eq!(normalize("a\\b"), "/a/b");
        assert_eq!(normalize(""), "/");
        assert_eq!(normalize("/../.."), "/");
    }

    #[test]
    fn history() {
        let mut e = Explorer::new("/");
        e.navigate("/a", true);
        e.navigate("/a/b", true);
        assert_eq!(e.back().as_deref(), Some("/a"));
        e.navigate("/a", false);
        assert_eq!(e.forward().as_deref(), Some("/a/b"));
        e.navigate("/x", true); // new branch drops forward history
        assert!(e.forward().is_none());
    }

    #[test]
    fn dirs_first_case_insensitive() {
        let mk = |n: &str, d: bool| Entry { name: n.into(), is_dir: d, is_symlink: false, size: 0, modified: None };
        let v = sorted(vec![mk("b.txt", false), mk("Zed", true), mk("a.txt", false), mk("alpha", true)]);
        let names: Vec<_> = v.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["alpha", "Zed", "a.txt", "b.txt"]);
    }
}
