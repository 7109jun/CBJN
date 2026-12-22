//! Tasks window: server jobs (URL downloads, archive extraction, cross-device moves) and a URL download form.

use eframe::egui;
use super::net::base;
use super::shared::{Action, View};
use super::theme;
use crate::client::fmt::human_bytes;
use crate::common::JobState;
use egui::Ui;

#[derive(Default)]
pub struct JobsWin {
    url: String,
    dest: String,
}

impl JobsWin {
    pub fn ui(&mut self, ui: &mut Ui, v: &View, out: &mut Vec<Action>) {
        ui.label(egui::RichText::new(v.t("Download from the internet to the server", "인터넷에서 서버로 바로 다운로드")).strong());
        ui.horizontal(|ui| {
            ui.label("URL");
            ui.add(egui::TextEdit::singleline(&mut self.url).desired_width((ui.available_width() - 20.0).max(100.0)).hint_text("https://…"));
        });
        ui.horizontal(|ui| {
            ui.label(v.t("Save to", "저장 위치"));
            ui.add(egui::TextEdit::singleline(&mut self.dest).desired_width((ui.available_width() - 130.0).max(100.0)).hint_text("/downloads/"));
            let ok = !self.url.trim().is_empty() && v.online;
            if ui.add_enabled(ok, egui::Button::new(v.t("Download", "다운로드"))).clicked() {
                let dest = if self.dest.trim().is_empty() { "/".to_string() } else { self.dest.trim().to_string() };
                out.push(Action::UrlDownload { url: self.url.trim().to_string(), dest });
                self.url.clear();
            }
        });
        ui.separator();
        if v.jobs.is_empty() {
            ui.colored_label(theme::MUTED, v.t("No tasks yet.", "아직 작업이 없어요."));
        }
        egui::ScrollArea::vertical().id_salt("jobs").auto_shrink([false, false]).show(ui, |ui| {
            for j in v.jobs.iter().rev() {
                ui.group(|ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(format!("#{} {}", j.id, if j.label.is_empty() { base(&j.dest) } else { &j.label })).strong());
                        let (txt, col) = match j.state {
                            JobState::Running => (v.t("running", "진행 중"), theme::ACCENT),
                            JobState::Done => (v.t("done", "완료"), egui::Color32::from_rgb(0x2e, 0x8b, 0x57)),
                            JobState::Failed => (v.t("failed", "실패"), theme::DANGER),
                            JobState::Cancelled => (v.t("cancelled", "취소됨"), theme::MUTED),
                        };
                        ui.colored_label(col, txt);
                        if j.state == JobState::Running && ui.small_button(v.t("Cancel", "취소")).clicked() {
                            out.push(Action::CancelJob(j.id));
                        }
                    });
                    if j.total > 0 {
                        ui.add(egui::ProgressBar::new((j.done as f32 / j.total as f32).clamp(0.0, 1.0)).show_percentage());
                    } else if j.state == JobState::Running {
                        ui.add(egui::ProgressBar::new(0.0).animate(true));
                    }
                    let mut info = format!("{} → {}", j.kind, j.dest);
                    if j.done > 0 {
                        info += &format!("  ·  {}", human_bytes(j.done));
                    }
                    if j.total > 0 {
                        info += &format!(" / {}", human_bytes(j.total));
                    }
                    if j.speed_bps > 0 && j.state == JobState::Running {
                        info += &format!("  ·  {}/s", human_bytes(j.speed_bps));
                    }
                    ui.colored_label(theme::MUTED, info);
                    if let Some(e) = &j.error {
                        ui.colored_label(theme::DANGER, e);
                    }
                });
            }
        });
    }
}
