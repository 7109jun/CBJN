//! Clock and Calendar windows.

use eframe::egui;
use super::shared::View;
use super::theme;
use chrono::{Datelike, Local, NaiveDate, Timelike};
use egui::{Align2, Color32, FontId, Sense, Stroke, Ui, pos2, vec2};

pub fn clock_ui(ui: &mut Ui, v: &View) {
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
    let now = Local::now();
    let size = ui.available_width().min(ui.available_height() - 70.0).clamp(120.0, 320.0);
    ui.vertical_centered(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
        let p = ui.painter();
        let c = rect.center();
        let r = size / 2.0 - 4.0;
        p.circle_filled(c, r, Color32::WHITE);
        p.circle_stroke(c, r, Stroke::new(3.0, theme::ACCENT));
        for i in 0..60 {
            let a = i as f32 / 60.0 * std::f32::consts::TAU;
            let (s, co) = a.sin_cos();
            let (len, w) = if i % 5 == 0 { (0.12, 2.0) } else { (0.05, 1.0) };
            p.line_segment([c + vec2(s, -co) * r * (0.94 - len), c + vec2(s, -co) * r * 0.94], Stroke::new(w, theme::MUTED));
        }
        let hand = |frac: f32, len: f32, w: f32, col: Color32| {
            let a = frac * std::f32::consts::TAU;
            p.line_segment([c, c + vec2(a.sin(), -a.cos()) * r * len], Stroke::new(w, col));
        };
        let (h, m, s) = (now.hour() % 12, now.minute(), now.second());
        hand((h as f32 + m as f32 / 60.0) / 12.0, 0.5, 4.0, theme::TEXT);
        hand((m as f32 + s as f32 / 60.0) / 60.0, 0.75, 3.0, theme::TEXT);
        hand(s as f32 / 60.0, 0.85, 1.5, theme::DANGER);
        p.circle_filled(c, 4.0, theme::ACCENT);
        ui.add_space(6.0);
        ui.label(egui::RichText::new(now.format("%H:%M:%S").to_string()).size(26.0).monospace());
        ui.colored_label(theme::MUTED, date_text(now.date_naive(), v.ko));
    });
}

pub fn date_text(d: NaiveDate, ko: bool) -> String {
    const KO: [&str; 7] = ["월", "화", "수", "목", "금", "토", "일"];
    const EN: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    let wd = d.weekday().num_days_from_monday() as usize;
    if ko {
        format!("{}년 {}월 {}일 {}요일", d.year(), d.month(), d.day(), KO[wd])
    } else {
        format!("{} {}-{:02}-{:02}", EN[wd], d.year(), d.month(), d.day())
    }
}

pub struct Calendar {
    year: i32,
    month: u32,
    selected: NaiveDate,
}

impl Default for Calendar {
    fn default() -> Self {
        let t = Local::now().date_naive();
        Self { year: t.year(), month: t.month(), selected: t }
    }
}

pub fn month_len(y: i32, m: u32) -> u32 {
    let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    NaiveDate::from_ymd_opt(ny, nm, 1).and_then(|n| n.pred_opt()).map(|d| d.day()).unwrap_or(30)
}

impl Calendar {
    fn shift(&mut self, delta: i32) {
        let idx = self.year * 12 + self.month as i32 - 1 + delta;
        self.year = idx.div_euclid(12);
        self.month = idx.rem_euclid(12) as u32 + 1;
    }

    pub fn ui(&mut self, ui: &mut Ui, v: &View) {
        let today = Local::now().date_naive();
        ui.horizontal(|ui| {
            if ui.button("◀").clicked() {
                self.shift(-1);
            }
            ui.label(egui::RichText::new(if v.ko { format!("{}년 {}월", self.year, self.month) } else { format!("{}-{:02}", self.year, self.month) }).size(18.0).strong());
            if ui.button("▶").clicked() {
                self.shift(1);
            }
            if ui.button(v.t("Today", "오늘")).clicked() {
                *self = Self::default();
            }
        });
        ui.add_space(4.0);
        let names: [&str; 7] = if v.ko { ["월", "화", "수", "목", "금", "토", "일"] } else { ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"] };
        let cell = ((ui.available_width() - 6.0 * 4.0) / 7.0).clamp(30.0, 64.0);
        let first = NaiveDate::from_ymd_opt(self.year, self.month, 1).unwrap_or(today);
        let offset = first.weekday().num_days_from_monday();
        let days = month_len(self.year, self.month);
        egui::Grid::new("cal").spacing([4.0, 4.0]).show(ui, |ui| {
            for (i, n) in names.iter().enumerate() {
                let col = if i == 6 { theme::DANGER } else if i == 5 { theme::ACCENT } else { theme::MUTED };
                let (r, _) = ui.allocate_exact_size(vec2(cell, 22.0), Sense::hover());
                ui.painter().text(r.center(), Align2::CENTER_CENTER, n, FontId::proportional(13.0), col);
            }
            ui.end_row();
            let mut day = 1u32;
            for slot in 0..42 {
                if slot >= offset && day <= days {
                    let date = NaiveDate::from_ymd_opt(self.year, self.month, day).unwrap_or(today);
                    let (r, resp) = ui.allocate_exact_size(vec2(cell, cell * 0.8), Sense::click());
                    if date == self.selected {
                        ui.painter().rect_filled(r, 6.0, theme::ACCENT_SOFT);
                    } else if resp.hovered() {
                        ui.painter().rect_filled(r, 6.0, Color32::from_rgb(0xee, 0xf2, 0xf8));
                    }
                    if date == today {
                        ui.painter().rect_stroke(r, 6.0, Stroke::new(2.0, theme::ACCENT), egui::StrokeKind::Inside);
                    }
                    let col = match slot % 7 {
                        6 => theme::DANGER,
                        5 => theme::ACCENT,
                        _ => theme::TEXT,
                    };
                    ui.painter().text(r.center(), Align2::CENTER_CENTER, day.to_string(), FontId::proportional(15.0), col);
                    if resp.clicked() {
                        self.selected = date;
                    }
                    day += 1;
                } else {
                    ui.allocate_exact_size(vec2(cell, cell * 0.8), Sense::hover());
                }
                if slot % 7 == 6 {
                    ui.end_row();
                    if day > days {
                        break;
                    }
                }
            }
        });
        ui.add_space(6.0);
        ui.colored_label(theme::MUTED, date_text(self.selected, v.ko));
        let diff = (self.selected - today).num_days();
        let rel = match diff {
            0 => v.t("Today", "오늘").to_string(),
            d if d > 0 => format!("D-{d}"),
            d => format!("D+{}", -d),
        };
        ui.label(rel);
        let _ = pos2(0.0, 0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn month_lengths() {
        assert_eq!(month_len(2024, 2), 29);
        assert_eq!(month_len(2026, 2), 28);
        assert_eq!(month_len(2026, 12), 31);
        assert_eq!(month_len(2026, 4), 30);
    }

    #[test]
    fn month_shift_wraps() {
        let mut c = Calendar { year: 2026, month: 1, selected: NaiveDate::from_ymd_opt(2026, 1, 1).unwrap() };
        c.shift(-1);
        assert_eq!((c.year, c.month), (2025, 12));
        c.shift(13);
        assert_eq!((c.year, c.month), (2027, 1));
    }

    #[test]
    fn date_strings() {
        let d = NaiveDate::from_ymd_opt(2026, 12, 21).unwrap();
        assert_eq!(date_text(d, true), "2026년 12월 21일 월요일");
        assert_eq!(date_text(d, false), "Mon 2026-12-21");
    }
}
