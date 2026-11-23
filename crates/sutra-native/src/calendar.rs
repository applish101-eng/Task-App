//! Dual BS/AD month calendar view, built on the verified sutra-core engine.

use eframe::egui;
use std::collections::HashSet;
use std::time::{SystemTime, UNIX_EPOCH};
use sutra_core::calendar::{ad_to_bs, bs_to_ad, bs_weekday, days_in_bs_month, AdDate, BsDate};

pub const BS_MONTHS: [&str; 12] = [
    "Baisakh", "Jestha", "Ashadh", "Shrawan", "Bhadra", "Ashwin", "Kartik", "Mangsir", "Poush",
    "Magh", "Falgun", "Chaitra",
];
const AD_MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// Today's Gregorian date from the system clock (civil-from-days algorithm).
pub fn today_ad() -> AdDate {
    let days = (SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
        / 86_400) as i64;
    // Howard Hinnant's civil_from_days
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    AdDate {
        year: (if m <= 2 { y + 1 } else { y }) as i32,
        month: m,
        day: d,
    }
}

pub struct CalState {
    pub year: i32,
    pub month: u32,
}

impl CalState {
    pub fn current() -> Self {
        match ad_to_bs(today_ad()) {
            Ok(bs) => CalState { year: bs.year, month: bs.month },
            Err(_) => CalState { year: 2082, month: 1 },
        }
    }
    pub fn step(&mut self, delta: i32) {
        let mut m = self.month as i32 + delta;
        let mut y = self.year;
        while m < 1 {
            m += 12;
            y -= 1;
        }
        while m > 12 {
            m -= 12;
            y += 1;
        }
        self.month = m as u32;
        self.year = y;
    }
}

/// Render the month grid. `event_days` holds BS dates (year, month, day) that have events.
pub fn show(ui: &mut egui::Ui, state: &mut CalState, event_days: &HashSet<(i32, u32, u32)>) {
    let today_bs = ad_to_bs(today_ad()).ok();
    ui.horizontal(|ui| {
        if ui.button("◀ Prev").clicked() {
            state.step(-1);
        }
        let first_ad = bs_to_ad(BsDate { year: state.year, month: state.month, day: 1 }).ok();
        let range = match first_ad {
            Some(ad) => format!(
                "{}–{} {}",
                AD_MONTHS[(ad.month - 1) as usize],
                AD_MONTHS[(ad.month - 1) as usize],
                ad.year
            ),
            None => String::new(),
        };
        ui.heading(format!(
            "{} {}  ·  AD {}",
            BS_MONTHS[(state.month - 1) as usize],
            state.year,
            range
        ));
        if ui.button("Next ▶").clicked() {
            state.step(1);
        }
        if ui.button("Today").clicked() {
            *state = CalState::current();
        }
    });
    ui.separator();

    let days = match days_in_bs_month(state.year, state.month) {
        Ok(d) => d,
        Err(_) => {
            ui.label("Calendar data unavailable for this year.");
            return;
        }
    };
    let first_weekday = bs_weekday(BsDate { year: state.year, month: state.month, day: 1 })
        .unwrap_or(0);

    egui::Grid::new("bs_month_grid")
        .spacing([6.0, 6.0])
        .min_col_width(64.0)
        .show(ui, |ui| {
            for wd in ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"] {
                ui.strong(wd);
            }
            ui.end_row();
            let mut col = 0;
            for _ in 0..first_weekday {
                ui.label("");
                col += 1;
            }
            for day in 1..=days {
                let bs = BsDate { year: state.year, month: state.month, day };
                let ad = bs_to_ad(bs).ok();
                let is_today = today_bs == Some(bs);
                let has_event = event_days.contains(&(state.year, state.month, day));
                let ad_txt = ad.map(|a| a.day.to_string()).unwrap_or_default();
                let mut txt = egui::RichText::new(format!("{}\n{}", day, ad_txt));
                if is_today {
                    txt = txt.strong().color(egui::Color32::from_rgb(0, 114, 206));
                }
                if has_event {
                    txt = txt.underline();
                }
                ui.label(txt);
                col += 1;
                if col == 7 {
                    ui.end_row();
                    col = 0;
                }
            }
            if col != 0 {
                ui.end_row();
            }
        });
    ui.label("Big number: Bikram Sambat day · small number: Gregorian day · underlined: has an event");
}

/// Compact month widget for the right sidebar. Returns the BS date the user
/// clicked, if any. `marked` days get a dot (tasks due or events that day).
pub fn compact(
    ui: &mut egui::Ui,
    state: &mut CalState,
    selected: BsDate,
    marked: &HashSet<(i32, u32, u32)>,
) -> Option<BsDate> {
    let pal = crate::theme::palette(ui.ctx().style().visuals.dark_mode);
    let mut clicked = None;
    let today_bs = ad_to_bs(today_ad()).ok();
    ui.horizontal(|ui| {
        let (r, resp) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(r, 5.0, pal.hover);
        }
        crate::icons::chevron_left(ui.painter(), r, pal.secondary);
        if resp.clicked() {
            state.step(-1);
        }
        ui.label(
            egui::RichText::new(format!(
                "{} {}",
                BS_MONTHS[(state.month - 1) as usize],
                state.year
            ))
            .size(13.0)
            .strong()
            .color(pal.text),
        );
        let (r, resp) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(r, 5.0, pal.hover);
        }
        crate::icons::chevron(ui.painter(), r, pal.secondary, false);
        if resp.clicked() {
            state.step(1);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .add(
                    egui::Button::new(egui::RichText::new("Today").size(12.0).color(pal.secondary))
                        .fill(egui::Color32::TRANSPARENT)
                        .stroke(egui::Stroke::new(1.0, pal.border))
                        .rounding(6.0),
                )
                .clicked()
            {
                *state = CalState::current();
                if let Some(t) = today_bs {
                    clicked = Some(t);
                }
            }
        });
    });
    ui.add_space(2.0);
    let days = days_in_bs_month(state.year, state.month).unwrap_or(30);
    let first_weekday =
        bs_weekday(BsDate { year: state.year, month: state.month, day: 1 }).unwrap_or(0) as usize;
    // Custom-painted cells: exact widths, centered text, no button padding
    // surprises (global button padding made two-digit days wrap).
    let cell_w = ((ui.available_width() - 12.0) / 7.0).clamp(24.0, 36.0);
    let cell = egui::vec2(cell_w, 26.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(2.0, 2.0);
        for wd in ["S", "M", "T", "W", "T", "F", "S"] {
            let (rect, _) = ui.allocate_exact_size(cell, egui::Sense::hover());
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                wd,
                egui::FontId::proportional(10.5),
                pal.muted,
            );
        }
    });
    let total_cells = first_weekday + days as usize;
    let weeks = total_cells.div_ceil(7);
    for week in 0..weeks {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(2.0, 2.0);
            for col in 0..7 {
                let idx = week * 7 + col;
                if idx < first_weekday || idx >= total_cells {
                    ui.allocate_exact_size(cell, egui::Sense::hover());
                    continue;
                }
                let day = (idx - first_weekday + 1) as u32;
                let bs = BsDate { year: state.year, month: state.month, day };
                let is_selected = bs == selected;
                let is_today = today_bs == Some(bs);
                let (rect, resp) = ui.allocate_exact_size(cell, egui::Sense::click());
                if is_selected {
                    ui.painter().rect_filled(rect, 6.0, pal.accent);
                } else if resp.hovered() {
                    ui.painter().rect_filled(rect, 6.0, pal.hover);
                }
                let color = if is_selected {
                    egui::Color32::WHITE
                } else if is_today {
                    pal.accent
                } else {
                    pal.text
                };
                ui.painter().text(
                    rect.center() + egui::vec2(0.0, -1.0),
                    egui::Align2::CENTER_CENTER,
                    day.to_string(),
                    egui::FontId::proportional(12.5),
                    color,
                );
                if marked.contains(&(state.year, state.month, day)) {
                    ui.painter().circle_filled(
                        egui::pos2(rect.center().x, rect.bottom() - 3.5),
                        1.8,
                        if is_selected { egui::Color32::WHITE } else { pal.accent },
                    );
                }
                if resp.clicked() {
                    clicked = Some(bs);
                }
            }
        });
    }
    clicked
}
