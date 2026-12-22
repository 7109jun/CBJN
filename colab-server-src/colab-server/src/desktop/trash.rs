//! Recycle Bin window.

use eframe::egui;
use super::shared::{Action, View};
use super::{icons, theme};
use crate::client::fmt::human_bytes;
use egui::{Align2, FontId, Sense, Ui, vec2};

#[derive(Default)]
pub struct TrashWin {
    sel: Option<String>,
    confirm_empty: bool,
}

impl TrashWin {
    pub fn ui(&mut self, ui: &mut Ui, v: &View, out: &mut Vec<Action>) {
        let items = &v.trash.items;
        ui.horizontal(|ui| {
            if ui.button(v.t("Refresh", "새로 고침")).clicked() {
                out.push(Action::TrashRefresh);
            }
            let sel = self.sel.as_ref().and_then(|s| items.iter().find(|i| &i.id == s));
            if ui.add_enabled(sel.is_some(), egui::Button::new(v.t("Restore", "복원"))).clicked() {
                if let Some(i) = sel {
                    out.push(Action::TrashRestore(i.id.clone()));
                }
            }
            if ui.add_enabled(sel.is_some(), egui::Button::new(v.t("Delete forever", "완전히 삭제"))).clicked() {
                if let Some(i) = sel {
                    out.push(Action::TrashPurge(i.id.clone()));
                    self.sel = None;
                }
            }
            if self.confirm_empty {
                ui.colored_label(theme::DANGER, v.t("Delete everything?", "모두 삭제할까요?"));
                if ui.button(v.t("Yes, empty", "비우기")).clicked() {
                    out.push(Action::TrashEmpty);
                    self.confirm_empty = false;
                    self.sel = None;
                }
                if ui.button(v.t("No", "아니요")).clicked() {
                    self.confirm_empty = false;
                }
            } else if ui.add_enabled(!items.is_empty(), egui::Button::new(v.t("Empty Recycle Bin", "휴지통 비우기"))).clicked() {
                self.confirm_empty = true;
            }
            if v.trash.loading {
                ui.spinner();
            }
        });
        ui.separator();
        if let Some(e) = &v.trash.error {
            ui.colored_label(theme::DANGER, e);
        } else if items.is_empty() && !v.trash.loading {
            ui.colored_label(theme::MUTED, v.t("The Recycle Bin is empty.", "휴지통이 비어 있어요."));
        }
        egui::ScrollArea::vertical().id_salt("trash").auto_shrink([false, false]).show(ui, |ui| {
            for it in items {
                let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
                let selected = self.sel.as_deref() == Some(it.id.as_str());
                if selected {
                    ui.painter().rect_filled(rect, 4.0, theme::ACCENT_SOFT);
                } else if resp.hovered() {
                    ui.painter().rect_filled(rect, 4.0, egui::Color32::from_rgb(0xee, 0xf2, 0xf8));
                }
                icons::entry(ui.painter(), egui::Rect::from_min_size(rect.min + vec2(6.0, 5.0), vec2(24.0, 24.0)), &it.meta.name, it.meta.is_dir);
                ui.painter().text(rect.min + vec2(38.0, 3.0), Align2::LEFT_TOP, &it.meta.name, FontId::proportional(14.0), theme::TEXT);
                let parent = super::net::parent(&it.meta.orig);
                ui.painter().text(rect.min + vec2(38.0, 19.0), Align2::LEFT_TOP, format!("{parent}  ·  {}", super::net::local_time(it.meta.deleted_at)), FontId::proportional(11.0), theme::MUTED);
                if !it.meta.is_dir {
                    ui.painter().text(rect.right_center() - vec2(8.0, 0.0), Align2::RIGHT_CENTER, human_bytes(it.meta.size), FontId::proportional(13.0), theme::MUTED);
                }
                if resp.clicked() {
                    self.sel = Some(it.id.clone());
                }
            }
        });
    }
}
