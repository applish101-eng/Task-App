//! Dual BS/AD month calendar view, built on the verified sutra-core engine.

use eframe::egui;
use std::collections::HashSet;
use std::time::{SystemTime, UNIX_EPOCH};
use sutra_core::calendar::{ad_to_bs, bs_to_ad, bs_weekday, days_in_bs_month, AdDate, BsDate};

use crate::tokens::{self, color};

pub const BS_MONTHS: [&str; 12] = [
    "Baisakh", "Jestha", "Ashadh", "Shrawan", "Bhadra", "Ashwin", "Kartik", "Mangsir", "Poush",
    "Magh", "Falgun", "Chaitra",
];
pub const AD_MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const AD_MONTHS_FULL: [&str; 12] = [
    "January", "February", "March", "April", "May", "June", "July", "August", "September",
    "October", "November", "December",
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
    /// AD month shown by the right-panel calendar in AD display mode.
    pub ad_year: i32,
    pub ad_month: u32,
}

impl CalState {
    pub fn current() -> Self {
        let today = today_ad();
        match ad_to_bs(today) {
            Ok(bs) => CalState {
                year: bs.year,
                month: bs.month,
                ad_year: today.year,
                ad_month: today.month,
            },
            Err(_) => CalState {
                year: 2082,
                month: 1,
                ad_year: today.year,
                ad_month: today.month,
            },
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
    pub fn step_ad(&mut self, delta: i32) {
        let mut m = self.ad_month as i32 + delta;
        let mut y = self.ad_year;
        while m < 1 {
            m += 12;
            y -= 1;
        }
        while m > 12 {
            m -= 12;
            y += 1;
        }
        self.ad_month = m as u32;
        self.ad_year = y;
    }
}

pub fn days_in_ad_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

/// Full-width month calendar for the central workspace: seven equal columns
/// spanning the whole available width, hairline grid, BS day large with the
/// AD date small beneath it, event/task annotations as quiet pills, and
/// click-to-select (returns the clicked BS date).
pub fn show(
    ui: &mut egui::Ui,
    state: &mut CalState,
    selected: BsDate,
    annotations: &std::collections::HashMap<(i32, u32, u32), Vec<String>>,
    toolbar: bool,
) -> Option<BsDate> {
    let pal = crate::theme::palette_of(ui.ctx());
    let today_bs = ad_to_bs(today_ad()).ok();
    let mut clicked = None;
    let mut go_today = false;

    // ---- toolbar (the calendar workspace draws its own header and
    // passes toolbar = false) ----
    if toolbar {
    let days_in_month = days_in_bs_month(state.year, state.month).unwrap_or(30);
    let first_ad = bs_to_ad(BsDate { year: state.year, month: state.month, day: 1 }).ok();
    let last_ad = bs_to_ad(BsDate { year: state.year, month: state.month, day: days_in_month }).ok();
    let ad_range = match (first_ad, last_ad) {
        (Some(a), Some(b)) if a.month == b.month => {
            format!("{} {}", AD_MONTHS_FULL[(a.month - 1) as usize], a.year)
        }
        (Some(a), Some(b)) => format!(
            "{} {} – {} {}",
            AD_MONTHS_FULL[(a.month - 1) as usize],
            a.year,
            AD_MONTHS_FULL[(b.month - 1) as usize],
            b.year
        ),
        _ => String::new(),
    };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = tokens::CONTROL_GAP;
        if crate::components::icon_button(ui, &pal, crate::icons::Icon::ChevronLeft, "Previous month")
            .clicked()
        {
            state.step(-1);
        }
        if crate::components::icon_button(ui, &pal, crate::icons::Icon::ChevronRight, "Next month")
            .clicked()
        {
            state.step(1);
        }
        ui.add_space(tokens::S2);
        ui.label(
            egui::RichText::new(format!(
                "{} {}",
                BS_MONTHS[(state.month - 1) as usize],
                state.year
            ))
            .size(tokens::TYPE_H2.size)
            .strong()
            .color(pal.text),
        );
        ui.label(
            egui::RichText::new(ad_range)
                .size(tokens::TYPE_UI.size)
                .color(pal.meta),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if crate::components::secondary_button(ui, &pal, "Today").clicked() {
                go_today = true;
            }
        });
    });
    }
    if go_today {
        *state = CalState::current();
        if let Some(t) = today_bs {
            clicked = Some(t);
        }
    }
    if toolbar {
        ui.add_space(tokens::S3);
    }

    let days = match days_in_bs_month(state.year, state.month) {
        Ok(d) => d,
        Err(_) => {
            ui.label("Calendar data unavailable for this year.");
            return clicked;
        }
    };
    let first_weekday =
        bs_weekday(BsDate { year: state.year, month: state.month, day: 1 }).unwrap_or(0) as usize;

    // ---- grid geometry: exactly 7 equal columns across the full width ----
    let total_w = ui.available_width();
    let col_w = total_w / 7.0;
    let total_cells = first_weekday + days as usize;
    let weeks = total_cells.div_ceil(7);
    // Fit exactly: kill the parent layout's vertical item spacing first —
    // the default 6 px gap between week rows (~30 px over a month) is what
    // pushed the last row past the panel bottom at short window heights.
    // Then reserve only the weekday header (s6) in the height budget.
    ui.spacing_mut().item_spacing.y = 0.0;
    let cell_h = ((ui.available_height() - tokens::S6) / weeks as f32).clamp(52.0, 160.0);
    let meta = pal.meta;

    // Weekday header
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
        for wd in ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"] {
            let (rect, _) =
                ui.allocate_exact_size(egui::vec2(col_w, tokens::S6), egui::Sense::hover());
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                wd,
                tokens::TYPE_CAPTION.font_id(),
                meta,
            );
        }
    });

    let grid_min = ui.cursor().min;
    for week in 0..weeks {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
            for col in 0..7 {
                let idx = week * 7 + col;
                let (rect, resp) =
                    ui.allocate_exact_size(egui::vec2(col_w, cell_h), egui::Sense::click());
                if idx < first_weekday || idx >= total_cells {
                    continue;
                }
                let day = (idx - first_weekday + 1) as u32;
                let bs = BsDate { year: state.year, month: state.month, day };
                let is_today = today_bs == Some(bs);
                let is_selected = bs == selected;
                let p = ui.painter();
                if is_selected {
                    p.rect_filled(rect, 0.0, pal.accent_bg);
                } else {
                    let t = crate::motion::hover_t(ui, resp.id, resp.hovered());
                    if t > 0.0 {
                        p.rect_filled(
                            rect,
                            0.0,
                            crate::motion::lerp(egui::Color32::TRANSPARENT, pal.hover, t),
                        );
                    }
                }
                // BS day number (H3); today gets a disc in the
                // measured today colours (cream on clay was
                // 2.94:1). Selected is carried by the cell fill;
                // accent-coloured number text on it measured
                // under 4.5:1, so the number stays text colour.
                let num_pos = rect.min + egui::vec2(tokens::S2, tokens::S2);
                if is_today {
                    let (disc_fill, disc_text) = color::today_disc(pal.dark);
                    let disc = egui::Rect::from_min_size(
                        rect.min + egui::vec2(tokens::S1, tokens::S1),
                        egui::vec2(tokens::HIT_MIN, tokens::HIT_MIN),
                    );
                    p.circle_filled(disc.center(), tokens::HIT_MIN / 2.0, disc_fill);
                    p.text(
                        disc.center(),
                        egui::Align2::CENTER_CENTER,
                        day.to_string(),
                        tokens::TYPE_SOURCE.font_id(),
                        disc_text,
                    );
                } else {
                    p.text(
                        num_pos,
                        egui::Align2::LEFT_TOP,
                        day.to_string(),
                        tokens::TYPE_H3.font_id(),
                        pal.text,
                    );
                }
                // AD date (caption, meta) under the BS number.
                if let Some(ad) = bs_to_ad(bs).ok() {
                    p.text(
                        rect.min
                            + egui::vec2(
                                tokens::S2,
                                tokens::S2 + tokens::TYPE_H3.line_height,
                            ),
                        egui::Align2::LEFT_TOP,
                        format!("{} {}", AD_MONTHS[(ad.month - 1) as usize], ad.day),
                        tokens::TYPE_CAPTION.font_id(),
                        meta,
                    );
                }
                // Annotations: up to two quiet pills, then "+n more".
                if let Some(notes) = annotations.get(&(state.year, state.month, day)) {
                    let mut y = rect.top()
                        + tokens::S2
                        + tokens::TYPE_H3.line_height
                        + tokens::TYPE_CAPTION.line_height
                        + tokens::S1;
                    for (i, note) in notes.iter().enumerate() {
                        if i == 2 {
                            p.text(
                                egui::pos2(rect.left() + tokens::S2, y),
                                egui::Align2::LEFT_TOP,
                                format!("+{} more", notes.len() - 2),
                                tokens::TYPE_CAPTION.font_id(),
                                meta,
                            );
                            break;
                        }
                        if y + tokens::S5 > rect.bottom() - tokens::S1 {
                            break;
                        }
                        let pill = egui::Rect::from_min_size(
                            egui::pos2(rect.left() + tokens::S1, y),
                            egui::vec2(rect.width() - 2.0 * tokens::S1, tokens::S5),
                        );
                        p.rect_filled(pill, tokens::RADIUS_CHIP, pal.faint);
                        let mut job = egui::text::LayoutJob::default();
                        job.append(
                            note,
                            0.0,
                            egui::TextFormat {
                                font_id: tokens::TYPE_CAPTION.font_id(),
                                line_height: Some(tokens::TYPE_CAPTION.line_height),
                                color: pal.secondary,
                                ..Default::default()
                            },
                        );
                        job.wrap.max_width = pill.width() - 2.0 * tokens::S2;
                        job.wrap.max_rows = 1;
                        let galley = ui.fonts(|f| f.layout_job(job));
                        p.galley(
                            egui::pos2(
                                pill.left() + tokens::S2,
                                pill.center().y - galley.size().y / 2.0,
                            ),
                            galley,
                            pal.secondary,
                        );
                        y += tokens::S5 + tokens::S1;
                    }
                }
                if resp.clicked() {
                    clicked = Some(bs);
                }
            }
        });
    }
    // Hairline grid over the whole month block.
    let grid_rect = egui::Rect::from_min_size(
        grid_min,
        egui::vec2(total_w, cell_h * weeks as f32),
    );
    let p = ui.painter();
    let stroke = egui::Stroke::new(1.0, pal.border);
    for w in 0..=weeks {
        let y = grid_rect.top() + cell_h * w as f32;
        p.hline(grid_rect.left()..=grid_rect.right(), y, stroke);
    }
    for c in 0..=7 {
        let x = grid_rect.left() + col_w * c as f32;
        p.vline(x, grid_rect.top()..=grid_rect.bottom(), stroke);
    }
    clicked
}


/// Compact month widget for the right sidebar. Returns the BS date the
/// user clicked, if any. `marked` days get a dot (tasks due or events
/// that day). `display`: 0 = BS primary, 1 = AD primary, 2 = Full
/// (BS big + AD small in every cell). Today keeps its clay marker.
/// Week rows the compact grid needs for the displayed month.
pub fn compact_weeks(state: &CalState, display: u8) -> usize {
    let (days, first_weekday) = compact_grid(state, display);
    (first_weekday + days as usize).div_ceil(7)
}

/// (days in displayed month, weekday of the 1st, Sunday = 0).
fn compact_grid(state: &CalState, display: u8) -> (u32, usize) {
    if display == 1 {
        let first = AdDate { year: state.ad_year, month: state.ad_month, day: 1 };
        let wd = ad_to_bs(first)
            .ok()
            .and_then(|bs| bs_weekday(bs).ok())
            .unwrap_or(0) as usize;
        (days_in_ad_month(state.ad_year, state.ad_month), wd)
    } else {
        let d = days_in_bs_month(state.year, state.month).unwrap_or(30);
        let wd = bs_weekday(BsDate { year: state.year, month: state.month, day: 1 })
            .unwrap_or(0) as usize;
        (d, wd)
    }
}

/// Height of one compact day cell (Full mode stacks BS + AD).
pub fn compact_cell_h(display: u8) -> f32 {
    if display == 2 { 36.0 } else { tokens::S6 }
}

/// Which week row stays visible when the calendar folds to
/// one week in a short window (Round 3 §2.1): the row holding
/// today when today is in the displayed month, else the row
/// holding the selected day, else the first row.
pub fn compact_current_week(
    state: &CalState,
    selected: BsDate,
    display: u8,
) -> usize {
    let (days, first_weekday) = compact_grid(state, display);
    let row_of = |day: u32| (first_weekday + day as usize - 1) / 7;
    let today = today_ad();
    let today_day = if display == 1 {
        if today.year == state.ad_year && today.month == state.ad_month {
            Some(today.day)
        } else {
            None
        }
    } else {
        ad_to_bs(today).ok().and_then(|bs| {
            if bs.year == state.year && bs.month == state.month {
                Some(bs.day)
            } else {
                None
            }
        })
    };
    if let Some(day) = today_day {
        return row_of(day);
    }
    let selected_day = if display == 1 {
        bs_to_ad(selected).ok().and_then(|ad| {
            if ad.year == state.ad_year && ad.month == state.ad_month {
                Some(ad.day)
            } else {
                None
            }
        })
    } else if selected.year == state.year && selected.month == state.month {
        Some(selected.day)
    } else {
        None
    };
    match selected_day {
        Some(day) if day >= 1 && day <= days => row_of(day),
        _ => 0,
    }
}

/// `cell_h` is the caller's height budget for day cells
/// (Part A A1: expanded month shrinks cells before it may
/// starve the To Do list); `max_grid_h` caps the grid area
/// itself, scrolling inside as a backstop so the list below
/// never drops under its row floor.
#[allow(clippy::too_many_arguments)]
pub fn compact(
    ui: &mut egui::Ui,
    state: &mut CalState,
    selected: BsDate,
    marked: &HashSet<(i32, u32, u32)>,
    display: u8,
    one_week: bool,
    cell_h: f32,
    max_grid_h: Option<f32>,
) -> Option<BsDate> {
    let pal = crate::theme::palette_of(ui.ctx());
    let mut clicked = None;
    let today_ad_date = today_ad();
    let today_bs = ad_to_bs(today_ad_date).ok();
    let ad_mode = display == 1;
    let full_mode = display == 2;

    let meta = pal.meta;
    // ---- header: prev / month name / next / Today ----
    // One row of 32px controls (Phase 5); Today drops to its
    // own right-aligned row when the panel is too narrow for
    // chevrons + month + Today on one centre line.
    let title = if ad_mode {
        format!(
            "{} {}",
            AD_MONTHS_FULL[(state.ad_month - 1) as usize], state.ad_year
        )
    } else {
        format!("{} {}", BS_MONTHS[(state.month - 1) as usize], state.year)
    };
    let title_w = ui
        .fonts(|f| {
            f.layout_no_wrap(
                title.clone(),
                egui::FontId::proportional(tokens::TYPE_UI.size),
                pal.text,
            )
            .size()
            .x
        })
        + tokens::S2;
    let today_w = ui
        .fonts(|f| {
            f.layout_no_wrap(
                "Today".to_string(),
                tokens::TYPE_UI.font_id(),
                pal.text,
            )
            .size()
            .x
        })
        + 2.0 * tokens::CONTROL_PAD_X;
    let header_fits = ui.available_width()
        >= 2.0 * tokens::ICON_BTN + title_w + today_w + 3.0 * tokens::CONTROL_GAP;
    let mut go_today = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = tokens::CONTROL_GAP;
        if crate::components::icon_button(ui, &pal, crate::icons::Icon::ChevronLeft, "Previous month")
            .clicked()
        {
            if ad_mode {
                state.step_ad(-1);
            } else {
                state.step(-1);
            }
        }
        ui.label(
            egui::RichText::new(&title)
                .size(tokens::TYPE_UI.size)
                .strong()
                .color(pal.text),
        );
        if crate::components::icon_button(ui, &pal, crate::icons::Icon::ChevronRight, "Next month")
            .clicked()
        {
            if ad_mode {
                state.step_ad(1);
            } else {
                state.step(1);
            }
        }
        if header_fits {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if crate::components::secondary_button(ui, &pal, "Today").clicked() {
                    go_today = true;
                }
            });
        }
    });
    if !header_fits {
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if crate::components::secondary_button(ui, &pal, "Today").clicked() {
                    go_today = true;
                }
            });
        });
    }
    if go_today {
        *state = CalState::current();
        if let Some(t) = today_bs {
            clicked = Some(t);
        }
    }
    ui.add_space(tokens::S1);

    // ---- grid geometry ----
    // Cells are (primary label, secondary label, BS date) so all three
    // display modes share one painter.
    let (days, first_weekday) = compact_grid(state, display);
    // Seven equal columns spanning the FULL panel content width
    // (round 13): no max clamp — a clamp stranded dead space on
    // the right whenever the panel was wider than ~290px. Cells
    // only shrink below the 28px hit minimum in a very narrow
    // detached panel, where equal columns still beat a gap.
    let cell_w = (ui.available_width() - 6.0 * tokens::S1) / 7.0;
    let cell_h = cell_h.min(compact_cell_h(display));
    let cell = egui::vec2(cell_w, cell_h);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(tokens::S1, tokens::S1);
        for wd in ["S", "M", "T", "W", "T", "F", "S"] {
            let (rect, _) = ui.allocate_exact_size(
                egui::vec2(cell_w, tokens::TYPE_CAPTION.line_height),
                egui::Sense::hover(),
            );
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                wd,
                tokens::TYPE_CAPTION.font_id(),
                meta,
            );
        }
    });
    let total_cells = first_weekday + days as usize;
    let weeks = total_cells.div_ceil(7);
    // Short window (Round 3 §2.1): only the current week row
    // renders, so nothing below the calendar gets clipped.
    let week_range = if one_week {
        let w = compact_current_week(state, selected, display).min(weeks - 1);
        w..w + 1
    } else {
        0..weeks
    };
    let grid_ui = |ui: &mut egui::Ui, clicked: &mut Option<BsDate>| {
    ui.spacing_mut().item_spacing.y = 2.0;
    for week in week_range.clone() {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(tokens::S1, tokens::S1);
            for col in 0..7 {
                let idx = week * 7 + col;
                if idx < first_weekday || idx >= total_cells {
                    ui.allocate_exact_size(cell, egui::Sense::hover());
                    continue;
                }
                let day = (idx - first_weekday + 1) as u32;
                // Resolve this cell to a BS date in every mode.
                let bs: Option<BsDate> = if ad_mode {
                    ad_to_bs(AdDate { year: state.ad_year, month: state.ad_month, day }).ok()
                } else {
                    Some(BsDate { year: state.year, month: state.month, day })
                };
                let is_selected = bs == Some(selected);
                let is_today = bs.is_some() && bs == today_bs;
                let (rect, resp) = ui.allocate_exact_size(cell, egui::Sense::click());
                // Today / selected highlight: a perfect square with
                // border radius, centred in the cell (cells are wider
                // than tall in BS/AD mode, taller in Full mode).
                let side = rect.width().min(rect.height());
                let square = egui::Rect::from_center_size(
                    rect.center(),
                    egui::vec2(side, side),
                );
                // Today square in the measured disc colours
                // (cream on clay was 2.94:1).
                let (disc_fill, disc_text) = color::today_disc(pal.dark);
                if is_today {
                    ui.painter().rect_filled(square, tokens::RADIUS_CONTROL, disc_fill);
                } else if is_selected {
                    ui.painter().rect_filled(square, tokens::RADIUS_CONTROL, pal.accent_bg);
                    ui.painter().rect_stroke(
                        square,
                        tokens::RADIUS_CONTROL,
                        egui::Stroke::new(1.0, pal.accent),
                    );
                } else {
                    let t = crate::motion::hover_t(ui, resp.id, resp.hovered());
                    if t > 0.0 {
                        ui.painter().rect_filled(
                            square,
                            tokens::RADIUS_CONTROL,
                            crate::motion::lerp(egui::Color32::TRANSPARENT, pal.hover, t),
                        );
                    }
                }
                let color = if is_today { disc_text } else { pal.text };
                if full_mode {
                    // BS big, AD small beneath.
                    ui.painter().text(
                        egui::pos2(rect.center().x, rect.top() + 11.0),
                        egui::Align2::CENTER_CENTER,
                        day.to_string(),
                        tokens::TYPE_UI.font_id(),
                        color,
                    );
                    if let Some(ad) = bs.and_then(|b| bs_to_ad(b).ok()) {
                        ui.painter().text(
                            egui::pos2(rect.center().x, rect.bottom() - tokens::S2),
                            egui::Align2::CENTER_CENTER,
                            format!("{} {}", AD_MONTHS[(ad.month - 1) as usize], ad.day),
                            tokens::TYPE_CAPTION.font_id(),
                            if is_today { disc_text } else { meta },
                        );
                    }
                } else {
                    ui.painter().text(
                        rect.center() + egui::vec2(0.0, -1.0),
                        egui::Align2::CENTER_CENTER,
                        day.to_string(),
                        tokens::TYPE_UI.font_id(),
                        color,
                    );
                }
                if let Some(b) = bs {
                    if marked.contains(&(b.year, b.month, b.day)) && !full_mode {
                        ui.painter().circle_filled(
                            egui::pos2(rect.center().x, rect.bottom() - 3.5),
                            1.8,
                            if is_today { disc_text } else { pal.accent },
                        );
                    }
                    if resp.clicked() {
                        *clicked = Some(b);
                    }
                }
            }
        });
    }
    };
    match max_grid_h {
        Some(max_h) => {
            egui::ScrollArea::vertical()
                .id_salt("compact_cal_grid")
                .max_height(max_h.max(0.0))
                .auto_shrink([false, true])
                .scroll_bar_visibility(
                    egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded,
                )
                .show(ui, |ui| grid_ui(ui, &mut clicked));
        }
        None => grid_ui(ui, &mut clicked),
    }
    clicked
}
