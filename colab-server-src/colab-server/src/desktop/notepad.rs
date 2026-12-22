//! Notepad window: edits text files on the server with conflict detection (ETag).

use eframe::egui;
use super::net::base;
use super::shared::{Action, View};
use super::theme;
use egui::{Key, Modifiers, Ui};

#[derive(Default)]
pub struct Notepad {
    pub path: Option<String>,
    pub text: String,
    orig: String,
    pub etag: Option<String>,
    pub status: String,
    pub loading: bool,
    pub saving: bool,
    pub readonly: bool,
    pub conflict: bool,
    save_as: Option<String>,
}

impl Notepad {
    pub fn blank() -> Self {
        Self::default()
    }

    pub fn open(path: &str) -> Self {
        Self { path: Some(path.to_string()), loading: true, ..Default::default() }
    }

    pub fn title(&self, ko: bool) -> String {
        let name = self.path.as_deref().map(base).unwrap_or(if ko { "제목 없음" } else { "Untitled" });
        format!("{}{} - {}", if self.dirty() { "*" } else { "" }, name, if ko { "메모장" } else { "Notepad" })
    }

    pub fn dirty(&self) -> bool {
        self.text != self.orig
    }

    pub fn loaded(&mut self, bytes: Vec<u8>, etag: String) {
        self.loading = false;
        match String::from_utf8(bytes) {
            Ok(t) => {
                self.orig = t.clone();
                self.text = t;
                self.etag = Some(etag);
                self.readonly = false;
                self.conflict = false;
                self.status.clear();
            }
            Err(_) => {
                self.readonly = true;
                self.status = "binary".into();
            }
        }
    }

    pub fn load_failed(&mut self, e: String) {
        self.loading = false;
        self.readonly = true;
        self.status = e;
    }

    pub fn saved(&mut self, path: &str, etag: String) {
        self.saving = false;
        self.path = Some(path.to_string());
        self.orig = self.text.clone();
        self.etag = Some(etag);
        self.conflict = false;
        self.status = "saved".into();
    }

    pub fn save_failed(&mut self, e: String) {
        self.saving = false;
        self.conflict = e.contains("412") || e.to_lowercase().contains("changed");
        self.status = e;
    }

    pub fn ui(&mut self, ui: &mut Ui, id: u64, v: &View, out: &mut Vec<Action>) {
        let ctrl_s = ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::S));
        let mut want_save = ctrl_s;
        ui.horizontal(|ui| {
            if ui.add_enabled(!self.readonly && !self.saving, egui::Button::new(v.t("Save", "저장"))).clicked() {
                want_save = true;
            }
            if self.conflict && ui.button(v.t("Overwrite anyway", "그래도 덮어쓰기")).clicked() {
                self.etag = None;
                want_save = true;
            }
            if self.path.is_some() && ui.button(v.t("Reload", "다시 불러오기")).clicked() {
                if let Some(p) = &self.path {
                    self.loading = true;
                    out.push(Action::Load { win: id, path: p.clone() });
                }
            }
            if self.loading {
                ui.spinner();
            }
            let (txt, bad) = status_text(&self.status, v);
            if !txt.is_empty() {
                ui.colored_label(if bad { theme::DANGER } else { theme::MUTED }, txt);
            }
        });
        if want_save && !self.readonly {
            match &self.path {
                Some(p) => {
                    self.saving = true;
                    out.push(Action::Save { win: id, path: p.clone(), text: self.text.clone(), etag: self.etag.clone(), create: false });
                }
                None => self.save_as = Some("/untitled.txt".into()),
            }
        }
        if let Some(p) = &mut self.save_as {
            let mut done = None;
            ui.horizontal(|ui| {
                ui.label(v.t("Save as:", "저장 경로:"));
                ui.add(egui::TextEdit::singleline(p).desired_width(260.0));
                if ui.button("OK").clicked() {
                    done = Some(true);
                }
                if ui.button(v.t("Cancel", "취소")).clicked() {
                    done = Some(false);
                }
            });
            match done {
                Some(true) => {
                    let path = super::explorer::normalize(p);
                    self.saving = true;
                    out.push(Action::Save { win: id, path, text: self.text.clone(), etag: None, create: true });
                    self.save_as = None;
                }
                Some(false) => self.save_as = None,
                None => {}
            }
        }
        ui.separator();
        egui::ScrollArea::both().id_salt(("np", id)).auto_shrink([false, false]).show(ui, |ui| {
            let size = ui.available_size();
            ui.add_enabled(
                !self.readonly,
                egui::TextEdit::multiline(&mut self.text).font(egui::TextStyle::Monospace).desired_width(f32::INFINITY).min_size(size).frame(egui::Frame::NONE),
            );
        });
    }
}

fn status_text(s: &str, v: &View) -> (String, bool) {
    match s {
        "" => (String::new(), false),
        "saved" => (v.t("Saved", "저장됨").to_string(), false),
        "binary" => (v.t("Not a text file; opened read-only.", "텍스트 파일이 아니라 읽기 전용이에요.").to_string(), true),
        other => (other.to_string(), true),
    }
}
