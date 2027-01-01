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

/// Gregorian date for a Unix timestamp (UTC day, same
/// convention as `today_ad`; used for file last-edited).
pub fn ad_from_unix_secs(secs: u64) -> AdDate {
    ad_from_days((secs / 86_400) as i64)
}

/// Today's Gregorian date from the system clock (civil-from-days algorithm).
pub fn today_ad() -> AdDate {
    let days = (SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
        / 86_400) as i64;
    ad_from_days(days)
}

fn ad_from_days(days: i64) -> AdDate {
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

/// How many annotation pills a month cell shows, and how
/// many hide behind "+N more" (v0.1.7 item 5). Pills use
/// the full cell width under a one-line BS + AD header;
/// every pill that fits the cell height shows, and the
/// "+N more" row is reserved only when items overflow.
pub fn month_pill_rows(cell_h: f32, count: usize) -> (usize, usize) {
    // Header (S1 + H3 line) + S1, then 20px pills stepping
    // 24px, S1 clear of the cell bottom.
    let top = tokens::S1 + tokens::TYPE_H3.line_height + tokens::S1;
    let avail = cell_h - top - tokens::S1;
    let capacity = if avail < tokens::S5 {
        0
    } else {
        ((avail + tokens::S1) / (tokens::S5 + tokens::S1)) as usize
    };
    if count <= capacity {
        (count, 0)
    } else if capacity == 0 {
        (0, count)
    } else {
        (capacity - 1, count - (capacity - 1))
    }
}

/// Full-width month calendar for the central workspace: seven equal columns
/// spanning the whole available width, tonal checker cells (no grid
/// lines, v0.1.12), BS day large with the
/// AD date small beneath it, event/task annotations as quiet pills, and
/// click-to-select. Returns (clicked day, "+N more" click
/// with its rect for the day-items popup).
pub fn show(
    ui: &mut egui::Ui,
    state: &mut CalState,
    selected: BsDate,
    annotations: &std::collections::HashMap<(i32, u32, u32), Vec<String>>,
    toolbar: bool,
) -> (Option<BsDate>, Option<(BsDate, egui::Rect)>) {
    let pal = crate::theme::palette_of(ui.ctx());
    let today_bs = ad_to_bs(today_ad()).ok();
    let mut clicked = None;
    let mut more_clicked: Option<(BsDate, egui::Rect)> = None;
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
            return (clicked, more_clicked);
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

    // Weekday header on a tonal band (no rule under it).
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
        for wd in ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"] {
            let (rect, _) =
                ui.allocate_exact_size(egui::vec2(col_w, tokens::S6), egui::Sense::hover());
            ui.painter().rect_filled(rect.shrink(1.0), tokens::RADIUS_CONTROL, pal.faint);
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
                    // Empty cells keep the checker tone so the
                    // month block reads as one tonal surface.
                    if (week + col) % 2 == 0 {
                        ui.painter()
                            .rect_filled(rect.shrink(1.0), tokens::RADIUS_CONTROL, pal.faint);
                    }
                    continue;
                }
                let day = (idx - first_weekday + 1) as u32;
                let bs = BsDate { year: state.year, month: state.month, day };
                let is_today = today_bs == Some(bs);
                let is_selected = bs == selected;
                let p = ui.painter();
                // Tonal checker instead of a grid: alternate
                // cells one tone up, 2px of canvas showing
                // between cells; selected a full tone above
                // that plus glow, hover the hover tone.
                let cell = rect.shrink(1.0);
                if is_selected {
                    crate::components::paint_focus_glow(
                        p,
                        cell,
                        tokens::RADIUS_CONTROL,
                        pal.accent,
                    );
                    p.rect_filled(cell, tokens::RADIUS_CONTROL, pal.accent_bg);
                } else if resp.hovered() {
                    let t = crate::motion::hover_t(ui, resp.id, true);
                    p.rect_filled(
                        cell,
                        tokens::RADIUS_CONTROL,
                        crate::motion::lerp(pal.faint, pal.hover, t),
                    );
                } else {
                    let _ = crate::motion::hover_t(ui, resp.id, false);
                    if (week + col) % 2 == 0 {
                        p.rect_filled(cell, tokens::RADIUS_CONTROL, pal.faint);
                    }
                }
                // BS day number (H3); today gets a disc in the
                // measured today colours (cream on clay was
                // 2.94:1). Selected is carried by the cell fill;
                // accent-coloured number text on it measured
                // under 4.5:1, so the number stays text colour.
                let num_pos = rect.min + egui::vec2(tokens::S2, tokens::S1);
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
                // AD date (caption, meta) on the same line as
                // the BS number, right-aligned (item 5): the
                // old second header line starved the pills.
                if let Some(ad) = bs_to_ad(bs).ok() {
                    p.text(
                        egui::pos2(
                            rect.right() - tokens::S2,
                            rect.top() + tokens::S1 + tokens::S1,
                        ),
                        egui::Align2::RIGHT_TOP,
                        format!("{} {}", AD_MONTHS[(ad.month - 1) as usize], ad.day),
                        tokens::TYPE_CAPTION.font_id(),
                        meta,
                    );
                }
                // Annotations: quiet pills at the full cell
                // width, as many as fit, then a clickable
                // "+N more" opening everything (item 5).
                // Full title in each pill's tooltip.
                if let Some(notes) = annotations.get(&(state.year, state.month, day)) {
                    let (shown, more) = month_pill_rows(cell_h, notes.len());
                    let mut y = rect.top()
                        + tokens::S1
                        + tokens::TYPE_H3.line_height
                        + tokens::S1;
                    for note in notes.iter().take(shown) {
                        let pill = egui::Rect::from_min_size(
                            egui::pos2(rect.left() + 2.0, y),
                            egui::vec2(rect.width() - 4.0, tokens::S5),
                        );
                        // Pill tone steps above both checker tones.
                        p.rect_filled(pill, tokens::RADIUS_CHIP, pal.surface);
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
                        job.wrap.max_width = pill.width() - 2.0 * tokens::S1;
                        job.wrap.max_rows = 1;
                        job.wrap.overflow_character = Some('…');
                        job.wrap.break_anywhere = false;
                        let galley = ui.fonts(|f| f.layout_job(job));
                        p.galley(
                            egui::pos2(
                                pill.left() + tokens::S1,
                                pill.center().y - galley.size().y / 2.0,
                            ),
                            galley,
                            pal.secondary,
                        );
                        let pill_resp = ui.interact(
                            pill,
                            egui::Id::new(("month_pill", state.year, state.month, day, y as i32)),
                            egui::Sense::hover(),
                        );
                        pill_resp.on_hover_text(note.clone());
                        y += tokens::S5 + tokens::S1;
                    }
                    if more > 0 {
                        let more_rect = egui::Rect::from_min_size(
                            egui::pos2(rect.left() + 2.0, y),
                            egui::vec2(rect.width() - 4.0, tokens::S5),
                        );
                        let more_resp = ui.interact(
                            more_rect,
                            egui::Id::new(("month_more", state.year, state.month, day)),
                            egui::Sense::click(),
                        );
                        if more_resp.hovered() {
                            p.rect_filled(more_rect, tokens::RADIUS_CHIP, pal.hover);
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        p.text(
                            egui::pos2(more_rect.left() + tokens::S1, more_rect.center().y),
                            egui::Align2::LEFT_CENTER,
                            format!("+{more} more"),
                            tokens::TYPE_CAPTION.font_id(),
                            meta,
                        );
                        more_resp.clone().on_hover_text(notes.join("\n"));
                        if more_resp.clicked() {
                            more_clicked = Some((bs, more_rect));
                        }
                        // QA hook: SUTRA_QA_CAL_POPUP=month opens
                        // the first "+N more" popup once, for
                        // screenshot verification.
                        if more_clicked.is_none()
                            && std::env::var("SUTRA_QA_CAL_POPUP").as_deref() == Ok("month")
                        {
                            let done_id = egui::Id::new("qa_cal_popup_opened");
                            if !ui.ctx().data(|d| d.get_temp::<bool>(done_id).unwrap_or(false)) {
                                ui.ctx().data_mut(|d| d.insert_temp(done_id, true));
                                more_clicked = Some((bs, more_rect));
                            }
                        }
                    }
                }
                if resp.clicked() {
                    clicked = Some(bs);
                }
            }
        });
    }
    // No grid lines (v0.1.12): the tonal checker cells
    // above are the separation.
    let _ = grid_min;
    // A "+N more" click opens the popup; it must not also
    // jump to Day view through the cell underneath.
    if more_clicked.is_some() {
        clicked = None;
    }
    (clicked, more_clicked)
}

/// Right-panel month calendar (Part 3): month title in the
/// panel header (see `compact_title`), weekday single
/// letters, ONE large day number per cell in 32px rows
/// (BS by default, following Settings > Calendar dates:
/// 0 = BS, 1 = AD, 2 = Full), today as a filled rounded
/// block, one dot under the number for days with items.
/// "Full" (Polish Part 6) shows the BS number with only
/// the AD day under it ("16", not "16/12" — the months are
/// in the header), and only in 44px rows tall enough that
/// the two numbers and today's box never touch; a tight
/// height budget drops it back to the single BS number at
/// 32px. No selected-date line under the grid. Always the
/// full month — no Week/Month switch and no Today button.
/// Returns the BS date the user clicked, if any; `marked`
/// days (tasks due or events) get the dot.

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

/// Height of one day cell at natural size: 30px single
/// number (compact density), 40px in Full display (BS +
/// AD day — the two-number exception to the 30px row).
pub fn compact_cell_h(display: u8) -> f32 {
    if display == 2 {
        tokens::CAL_CELL_FULL_H
    } else {
        tokens::CAL_CELL_H
    }
}

/// Whether the grid shows the small AD day: Full display
/// only, and only at 40px rows or taller.
pub fn compact_shows_secondary(display: u8, cell_h: f32) -> bool {
    display == 2 && cell_h >= tokens::CAL_CELL_FULL_H
}

/// The small number under the BS day in Full display
/// (Polish Part 6): the AD day only, never "16/12".
pub fn compact_secondary_label(ad_day: u32) -> String {
    ad_day.to_string()
}

/// Centre offsets of the two numbers in a Full row, from
/// the cell top (Polish Part 6). At 44px the BS line box
/// (16px) and AD line box (13px) keep clear space between
/// them and inside today's filled box (1px inset), so
/// nothing touches.
pub fn compact_full_number_ys(cell_h: f32) -> (f32, f32) {
    (cell_h * 0.27, cell_h * 0.73)
}

/// The widest secondary (other-calendar range) string this
/// display mode can show in the state's year, so the panel
/// header can reserve room for it and stepping months never
/// changes the header form (layout-shift rule).
pub fn compact_range_widest(state: &CalState, display: u8) -> String {
    (1..=12)
        .map(|month| {
            let probe = CalState {
                year: state.year,
                month,
                ad_year: state.ad_year,
                ad_month: month,
            };
            compact_title(&probe, display).1
        })
        .max_by_key(|range| range.chars().count())
        .unwrap_or_default()
}

/// The widest primary month title this display mode can
/// show, for the same reserve-space reason.
pub fn compact_title_widest(state: &CalState, display: u8) -> String {
    (1..=12)
        .map(|month| {
            let probe = CalState {
                year: state.year,
                month,
                ad_year: state.ad_year,
                ad_month: month,
            };
            compact_title(&probe, display).0
        })
        .max_by_key(|title| title.chars().count())
        .unwrap_or_default()
}

/// Panel-header title for the right calendar: primary month
/// name (large) + the other calendar's range (secondary
/// line). BS first unless Settings > Calendar dates is AD.
pub fn compact_title(state: &CalState, display: u8) -> (String, String) {
    if display == 1 {
        let primary = format!(
            "{} {}",
            AD_MONTHS_FULL[(state.ad_month - 1) as usize], state.ad_year
        );
        let days = days_in_ad_month(state.ad_year, state.ad_month);
        let first_bs = ad_to_bs(AdDate {
            year: state.ad_year,
            month: state.ad_month,
            day: 1,
        })
        .ok();
        let last_bs = ad_to_bs(AdDate {
            year: state.ad_year,
            month: state.ad_month,
            day: days,
        })
        .ok();
        let secondary = match (first_bs, last_bs) {
            (Some(a), Some(b)) if a.month == b.month && a.year == b.year => {
                format!("{} {}", BS_MONTHS[(a.month - 1) as usize], a.year)
            }
            (Some(a), Some(b)) if a.year == b.year => format!(
                "{}–{} {}",
                BS_MONTHS[(a.month - 1) as usize],
                BS_MONTHS[(b.month - 1) as usize],
                a.year
            ),
            (Some(a), Some(b)) => format!(
                "{} {} – {} {}",
                BS_MONTHS[(a.month - 1) as usize],
                a.year,
                BS_MONTHS[(b.month - 1) as usize],
                b.year
            ),
            _ => String::new(),
        };
        (primary, secondary)
    } else {
        let primary = format!(
            "{} {}",
            BS_MONTHS[(state.month - 1) as usize], state.year
        );
        let days = days_in_bs_month(state.year, state.month).unwrap_or(30);
        let first_ad = bs_to_ad(BsDate {
            year: state.year,
            month: state.month,
            day: 1,
        })
        .ok();
        let last_ad = bs_to_ad(BsDate {
            year: state.year,
            month: state.month,
            day: days,
        })
        .ok();
        let secondary = match (first_ad, last_ad) {
            (Some(a), Some(b)) if a.month == b.month && a.year == b.year => {
                format!("{} {}", AD_MONTHS_FULL[(a.month - 1) as usize], a.year)
            }
            (Some(a), Some(b)) if a.year == b.year => format!(
                "{} – {} {}",
                AD_MONTHS[(a.month - 1) as usize],
                AD_MONTHS[(b.month - 1) as usize],
                a.year
            ),
            (Some(a), Some(b)) => format!(
                "{} {} – {} {}",
                AD_MONTHS[(a.month - 1) as usize],
                a.year,
                AD_MONTHS[(b.month - 1) as usize],
                b.year
            ),
            _ => String::new(),
        };
        (primary, secondary)
    }
}

/// Step the displayed month (prev/next chevrons in the
/// panel header): AD months in AD display, BS otherwise.
pub fn compact_step(state: &mut CalState, display: u8, delta: i32) {
    if display == 1 {
        state.step_ad(delta);
    } else {
        state.step(delta);
    }
}

/// `cell_h` is the caller's height budget for day cells
/// (Full rows shrink from 44px toward the 32px single-
/// number row before the To Do list loses rows; BS/AD rows
/// are always 32px); `max_grid_h` caps the grid area itself
/// in a very short window, scrolling inside as a backstop.
/// At normal heights the caller passes no cap: the full
/// month always shows whole.
pub fn compact(
    ui: &mut egui::Ui,
    state: &mut CalState,
    selected: BsDate,
    marked: &HashSet<(i32, u32, u32)>,
    display: u8,
    cell_h: f32,
    max_grid_h: Option<f32>,
) -> Option<BsDate> {
    let pal = crate::theme::palette_of(ui.ctx());
    let mut clicked = None;
    let today_bs = ad_to_bs(today_ad()).ok();
    let ad_mode = display == 1;
    let meta = pal.meta;

    // ---- grid geometry: seven equal columns across the
    // full panel content width, no clamp stranding space. ----
    let (days, first_weekday) = compact_grid(state, display);
    let cell_w = (ui.available_width() - 6.0 * tokens::S1) / 7.0;
    let cell_h = cell_h.clamp(tokens::CAL_CELL_MIN_H, compact_cell_h(display));
    let cell = egui::vec2(cell_w, cell_h);
    // Weekday single letters.
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(tokens::S1, tokens::S1);
        for wd in ["S", "M", "T", "W", "T", "F", "S"] {
            let (rect, _) = ui.allocate_exact_size(
                egui::vec2(cell_w, tokens::TYPE_C_META.line_height),
                egui::Sense::hover(),
            );
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                wd,
                tokens::TYPE_C_META.font_id(),
                meta,
            );
        }
    });
    let total_cells = first_weekday + days as usize;
    let weeks = total_cells.div_ceil(7);
    let grid_top = ui.cursor().min.y;
    crate::layout_debug::record(
        ui.ctx(),
        format!(
            "cal grid rows {}h dot-in-cell today-inset {}",
            cell_h as i32,
            tokens::CAL_TODAY_INSET as i32
        ),
        egui::Rect::from_min_size(
            egui::pos2(ui.cursor().min.x, grid_top),
            egui::vec2(ui.available_width(), weeks as f32 * cell_h),
        ),
    );
    let grid_ui = |ui: &mut egui::Ui, clicked: &mut Option<BsDate>| {
        // No row spacing: 32px rows with the block inset
        // already keep a clear gap, and the height goes to
        // to-do rows below instead.
        ui.spacing_mut().item_spacing.y = 0.0;
        for week in 0..weeks {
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
                        ad_to_bs(AdDate {
                            year: state.ad_year,
                            month: state.ad_month,
                            day,
                        })
                        .ok()
                    } else {
                        Some(BsDate { year: state.year, month: state.month, day })
                    };
                    let ad = bs.and_then(|b| bs_to_ad(b).ok());
                    let is_selected = bs == Some(selected);
                    let is_today = bs.is_some() && bs == today_bs;
                    let (rect, resp) = ui.allocate_exact_size(cell, egui::Sense::click());
                    // Filled rounded block, inset so neighbouring
                    // days keep their gap: clay for today (the
                    // measured today colours), selected tone +
                    // accent glow for the selected day, faint
                    // rest tone / hover tone else. No outline.
                    let block = rect.shrink(tokens::CAL_TODAY_INSET);
                    let (disc_fill, disc_text) = color::today_disc(pal.dark);
                    if is_today {
                        ui.painter()
                            .rect_filled(block, tokens::COMPACT_RADIUS, disc_fill);
                    } else if is_selected {
                        crate::components::paint_focus_glow(
                            ui.painter(),
                            block,
                            tokens::COMPACT_RADIUS,
                            pal.accent,
                        );
                        ui.painter()
                            .rect_filled(block, tokens::COMPACT_RADIUS, pal.accent_bg);
                    } else {
                        let t = crate::motion::hover_t(ui, resp.id, resp.hovered());
                        ui.painter().rect_filled(
                            block,
                            tokens::COMPACT_RADIUS,
                            crate::motion::lerp(pal.faint, pal.hover, t),
                        );
                    }
                    let primary_color = if is_today { disc_text } else { pal.text };
                    let secondary_color = if is_today { disc_text } else { meta };
                    // One large number (Part 3): BS by
                    // default, AD in AD display. Full display
                    // (Polish Part 6) adds only the AD day
                    // under the BS number, in 44px rows.
                    let show_secondary =
                        compact_shows_secondary(display, cell_h);
                    let (primary, secondary) = if ad_mode {
                        (day.to_string(), String::new())
                    } else if show_secondary {
                        (
                            day.to_string(),
                            ad.map(|a| compact_secondary_label(a.day))
                                .unwrap_or_default(),
                        )
                    } else {
                        (day.to_string(), String::new())
                    };
                    let (full_primary_y, full_secondary_y) =
                        compact_full_number_ys(cell_h);
                    let number_y = if show_secondary {
                        rect.top() + full_primary_y
                    } else {
                        // 30px row: number centred above the
                        // dot, both inside the same cell.
                        rect.top() + 11.0
                    };
                    ui.painter().text(
                        egui::pos2(rect.center().x, number_y),
                        egui::Align2::CENTER_CENTER,
                        primary,
                        egui::FontId::new(
                            tokens::TYPE_CAL_DAY.size,
                            egui::FontFamily::Name("Inter-Bold".into()),
                        ),
                        primary_color,
                    );
                    let marked_day = bs
                        .is_some_and(|b| marked.contains(&(b.year, b.month, b.day)));
                    if show_secondary && !secondary.is_empty() {
                        let sec_rect = ui.painter().text(
                            egui::pos2(
                                rect.center().x,
                                rect.top() + full_secondary_y,
                            ),
                            egui::Align2::CENTER_CENTER,
                            secondary,
                            tokens::TYPE_CAL_SECONDARY.font_id(),
                            secondary_color,
                        );
                        // Dot in the top-right corner in
                        // Full rows (no room under the
                        // number, and beside the secondary
                        // date it crowds the neighbours).
                        let _ = sec_rect;
                        if marked_day {
                            let dot_pos = egui::pos2(
                                rect.right() - tokens::S2,
                                rect.top() + tokens::S2,
                            );
                            ui.painter().circle_filled(
                                dot_pos,
                                tokens::CAL_DOT_R,
                                if is_today { disc_text } else { pal.accent },
                            );
                        }
                    } else if marked_day {
                        // One dot under the number.
                        ui.painter().circle_filled(
                            egui::pos2(
                                rect.center().x,
                                rect.bottom() - 5.0,
                            ),
                            tokens::CAL_DOT_R,
                            if is_today { disc_text } else { pal.accent },
                        );
                    }
                    if let Some(b) = bs {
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

#[cfg(test)]
mod month_rows_tests {
    use super::month_pill_rows;

    #[test]
    fn pills_fill_the_cell_before_more_appears() {
        // Tall cell (~114px at 1365x768): 3 pills fit.
        assert_eq!(month_pill_rows(114.0, 0), (0, 0));
        assert_eq!(month_pill_rows(114.0, 2), (2, 0));
        assert_eq!(month_pill_rows(114.0, 3), (3, 0));
        // Overflow reserves the last row for "+N more".
        assert_eq!(month_pill_rows(114.0, 6), (2, 4));
        // Short cell: everything behind "+N more".
        assert_eq!(month_pill_rows(52.0, 4), (0, 4));
        // Very tall cell shows more, no artificial cap of 2.
        assert_eq!(month_pill_rows(160.0, 5), (5, 0));
    }
}

#[cfg(test)]
mod compact_tests {
    use super::{
        compact_cell_h, compact_full_number_ys, compact_secondary_label,
        compact_shows_secondary,
    };
    use crate::tokens;

    #[test]
    fn part3_single_number_rows_and_full_gate() {
        // BS / AD: 30px rows (compact density), never a
        // second number.
        assert_eq!(compact_cell_h(0), 30.0);
        assert_eq!(compact_cell_h(1), 30.0);
        assert!(!compact_shows_secondary(0, 40.0));
        assert!(!compact_shows_secondary(1, 40.0));
        // Full: AD day only at 40px rows or taller.
        assert_eq!(compact_cell_h(2), tokens::CAL_CELL_FULL_H);
        assert_eq!(tokens::CAL_CELL_FULL_H, 40.0);
        assert!(compact_shows_secondary(2, 40.0));
        assert!(!compact_shows_secondary(2, 39.0));
        assert!(!compact_shows_secondary(2, 30.0));
        // Day number is 13px (Part 3).
        assert_eq!(tokens::TYPE_CAL_DAY.size, 13.0);
    }

    #[test]
    fn full_shows_ad_day_only_and_numbers_never_touch() {
        // Polish Part 6: "16", not "16/12".
        assert_eq!(compact_secondary_label(16), "16");
        assert_eq!(compact_secondary_label(2), "2");
        // At the 40px Full row, the BS line box (16px) and
        // AD line box (13px) clear each other and today's
        // filled box (CAL_TODAY_INSET) with space to spare.
        let h = tokens::CAL_CELL_FULL_H;
        let (bs_y, ad_y) = compact_full_number_ys(h);
        let bs_top = bs_y - tokens::TYPE_CAL_DAY.line_height / 2.0;
        let bs_bottom = bs_y + tokens::TYPE_CAL_DAY.line_height / 2.0;
        let ad_top = ad_y - tokens::TYPE_CAL_SECONDARY.line_height / 2.0;
        let ad_bottom = ad_y + tokens::TYPE_CAL_SECONDARY.line_height / 2.0;
        assert!(bs_top > tokens::CAL_TODAY_INSET, "BS clears today's box top: {bs_top}");
        assert!(ad_top - bs_bottom >= 3.5, "clear gap between numbers");
        assert!(
            ad_bottom < h - tokens::CAL_TODAY_INSET,
            "AD clears today's box bottom: {ad_bottom}"
        );
    }
}
