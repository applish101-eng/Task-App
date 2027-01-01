//! Calendar workspace: Week (the signature view), Month and Day over
//! the same events and tasks the rest of the app uses. Dual BS/AD
//! throughout via the verified sutra-core engine — BS is the primary
//! label, AD the secondary one. All views read `cal_events` (full
//! EventRows) and `tasks`; nothing here keeps a second copy of the
//! data, and moving an event or task writes the real record.

use eframe::egui::{self, RichText};
use std::time::{SystemTime, UNIX_EPOCH};
use sutra_core::calendar::{ad_to_bs, bs_to_ad, bs_weekday, days_in_bs_month, AdDate, BsDate};
use sutra_db::EventRow;

use crate::app::SutraApp;
use crate::board::parse_ad;
use crate::calendar::{self, today_ad, BS_MONTHS};
use crate::components;
use crate::schedule::{add_days, iso_of};
use crate::theme::Palette;
use crate::tokens::{self, color};

pub const HOUR_H: f32 = 40.0;
const GUTTER_W: f32 = 46.0;
const WEEKDAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const AD_MONTHS_FULL: [&str; 12] = [
    "January", "February", "March", "April", "May", "June", "July", "August", "September",
    "October", "November", "December",
];
pub const CATEGORIES: [(&str, &str); 6] = [
    ("work", "Work"),
    ("personal", "Personal"),
    ("important", "Important"),
    ("study", "Study"),
    ("health", "Health"),
    ("general", "General"),
];

/// In-flight event drag on the timeline: accumulated pointer delta is
/// snapped to whole days / 30-minute steps at render and commit time.
#[derive(Clone)]
pub struct CalDrag {
    pub id: String,
    pub acc: egui::Vec2,
}

pub fn fmt_minutes(m: i64) -> String {
    let m = m.rem_euclid(1440);
    let h24 = m / 60;
    let mm = m % 60;
    let suffix = if h24 < 12 { "AM" } else { "PM" };
    let h12 = if h24 % 12 == 0 { 12 } else { h24 % 12 };
    format!("{h12}:{mm:02} {suffix}")
}

/// Accepts "9", "9:30", "09:30", "9:30 AM", "21:15".
pub fn parse_time(s: &str) -> Option<i64> {
    let t = s.trim().to_lowercase();
    let (t, pm) = if let Some(x) = t.strip_suffix("pm") {
        (x.trim().to_string(), Some(true))
    } else if let Some(x) = t.strip_suffix("am") {
        (x.trim().to_string(), Some(false))
    } else {
        (t, None)
    };
    let mut parts = t.split(':');
    let h: i64 = parts.next()?.parse().ok()?;
    let m: i64 = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
    if !(0..=59).contains(&m) {
        return None;
    }
    let h = match pm {
        Some(true) => if h == 12 { 12 } else { h + 12 },
        Some(false) => if h == 12 { 0 } else { h },
        None => h,
    };
    if !(0..=23).contains(&h) {
        return None;
    }
    Some(h * 60 + m)
}

fn bs_of(ad: AdDate) -> Option<BsDate> {
    ad_to_bs(ad).ok()
}

fn bs_iso(bs: BsDate) -> String {
    format!("{:04}-{:02}-{:02}", bs.year, bs.month, bs.day)
}

fn weekday_name(ad: AdDate) -> &'static str {
    match bs_of(ad) {
        Some(bs) => WEEKDAYS[(bs_weekday(bs).unwrap_or(0) as usize).min(6)],
        None => "",
    }
}

/// 0 = Sunday for an AD date, via the BS engine.
fn weekday_idx(ad: AdDate) -> usize {
    bs_of(ad).map(|bs| bs_weekday(bs).unwrap_or(0) as usize).unwrap_or(0)
}

fn cat_tint(pal: &Palette, category: &str, color: Option<&str>) -> egui::Color32 {
    match color.unwrap_or(category) {
        "work" => pal.sky,
        "personal" => pal.mint,
        "important" => pal.peach,
        "study" => pal.aqua,
        "health" => pal.pink,
        "general" => pal.yellow,
        _ => pal.sky,
    }
}

#[derive(Clone)]
enum CalAction {
    OpenEvent(EventRow),
    OpenTask(String),
    DeleteTask(String, String),
    /// Dragging a to-do bar to another day changes its due date.
    RescheduleTask { id: String, day_delta: i64 },
    CreateAt(AdDate, i64),
    CommitDrag { id: String, day_delta: i64, min_delta: i64 },
    /// Lower-edge resize committed (Part A item 7).
    ResizeCommit { id: String, new_end: i64 },
}

/// One row of the day-items popup: full title (never
/// truncated), a small state/time line, and what opening
/// it does.
#[derive(Clone)]
pub struct CalPopupItem {
    pub label: String,
    pub sub: Option<String>,
    pub action: CalAction,
}

/// Day-items popup state (Part A items 3 and 5): opened by
/// a week all-day count chip, a week "+N more", or a month
/// "+N more"; lists everything for that day with full
/// titles. Anchored to the chip/row that opened it.
#[derive(Clone)]
pub struct CalDayPopup {
    pub title: String,
    pub anchor: egui::Rect,
    pub items: Vec<CalPopupItem>,
}

/// Week columns narrower than this cannot show all-day
/// titles usefully (at 1365px with both panels a column is
/// ~101px and chips read "Finish ..."), so the all-day row
/// shows one count chip per day instead (item 3).
pub const ALLDAY_NARROW_COL_W: f32 = 128.0;

pub fn allday_narrow(col_w: f32, day_count: usize) -> bool {
    day_count > 1 && col_w < ALLDAY_NARROW_COL_W
}

/// Count-chip label: "4 to-dos", "1 event", "4 items" mixed.
pub fn allday_count_label(tasks: usize, events: usize) -> String {
    match (tasks, events) {
        (1, 0) => "1 to-do".to_string(),
        (n, 0) => format!("{n} to-dos"),
        (0, 1) => "1 event".to_string(),
        (0, n) => format!("{n} events"),
        (t, e) => format!("{} items", t + e),
    }
}

/// New end minute for a lower-edge resize drag: snapped to
/// 15 minutes, at least 15 minutes long, inside the day.
pub fn resize_end(start: i64, end: i64, dy_px: f32) -> i64 {
    let raw = end as f32 + dy_px / HOUR_H * 60.0;
    let snapped = (raw / 15.0).round() as i64 * 15;
    snapped.clamp(start + 15, 1440)
}

#[cfg(test)]
mod part_a_tests {
    use super::{allday_count_label, allday_narrow, resize_end};

    #[test]
    fn narrow_week_columns_use_count_chips() {
        // 1365px window, both panels open: ~101px columns.
        assert!(allday_narrow(101.0, 7));
        assert!(allday_narrow(62.0, 7)); // 800px window
        assert!(!allday_narrow(140.0, 7));
        // Day view is always wide enough for titles.
        assert!(!allday_narrow(101.0, 1));
        assert_eq!(allday_count_label(4, 0), "4 to-dos");
        assert_eq!(allday_count_label(1, 0), "1 to-do");
        assert_eq!(allday_count_label(0, 2), "2 events");
        assert_eq!(allday_count_label(3, 1), "4 items");
    }

    #[test]
    fn resize_snaps_and_clamps() {
        // +40px = +60 minutes at HOUR_H 40.
        assert_eq!(resize_end(540, 600, 40.0), 660);
        // Small drags snap to 15 minutes.
        assert_eq!(resize_end(540, 600, 6.0), 615);
        assert_eq!(resize_end(540, 600, 3.0), 600);
        // Never shorter than 15, never past midnight.
        assert_eq!(resize_end(540, 600, -400.0), 555);
        assert_eq!(resize_end(540, 600, 4000.0), 1440);
    }
}

/// Scroll offset that puts the now-line about one third from
/// the top of the time-grid viewport (B6), clamped to the
/// scrollable range so the label is never cut at either end.
/// `now_min` is minutes after midnight; the grid is 24*HOUR_H.
/// Blank space under midnight in the time grid, so the
/// now-line can sit one third down even in the evening
/// (without it the scroll clamps at the bottom and 5 PM
/// lands mid-viewport).
pub const TIMELINE_BOTTOM_PAD: f32 = 240.0;

pub fn now_scroll_offset(now_min: f32, viewport_h: f32) -> f32 {
    let now_y = now_min / 60.0 * HOUR_H;
    let max = (24.0 * HOUR_H + TIMELINE_BOTTOM_PAD - viewport_h).max(0.0);
    (now_y - viewport_h / 3.0).clamp(0.0, max)
}

#[cfg(test)]
mod now_scroll_tests {
    use super::{now_scroll_offset, HOUR_H};

    #[test]
    fn now_sits_one_third_from_top() {
        let viewport = 420.0;
        for now_min in [360.0, 600.0, 780.0, 900.0] {
            let off = now_scroll_offset(now_min, viewport);
            let y_in_view = now_min / 60.0 * HOUR_H - off;
            assert!(
                (y_in_view - viewport / 3.0).abs() < 0.5,
                "now {now_min}: y {y_in_view} vs {}",
                viewport / 3.0
            );
        }
    }

    #[test]
    fn early_and_late_now_never_cut_the_label() {
        let viewport = 420.0;
        // 00:30: cannot scroll above 0; label fully visible.
        assert_eq!(now_scroll_offset(30.0, viewport), 0.0);
        // 23:30: clamped to the bottom; label above the fold.
        let off = now_scroll_offset(1410.0, viewport);
        let y = 1410.0 / 60.0 * HOUR_H - off;
        // Pill is 20 high centred on the line: fully inside.
        assert!(y > 10.0 && y < viewport - 10.0, "y {y}");
    }
}

impl SutraApp {
    fn week_days(&self) -> [AdDate; 7] {
        let start = add_days(self.cal_anchor, -(weekday_idx(self.cal_anchor) as i64));
        let mut out = [start; 7];
        for (i, d) in out.iter_mut().enumerate() {
            *d = add_days(start, i as i64);
        }
        out
    }

    fn cal_step(&mut self, dir: i64) {
        match self.cal_mode {
            0 => self.cal_anchor = add_days(self.cal_anchor, dir * 7),
            2 => self.cal_anchor = add_days(self.cal_anchor, dir),
            _ => {
                // Month: step the BS month, keep the anchor on its 1st.
                self.full_cal.step(dir as i32);
                if let Ok(ad) = bs_to_ad(BsDate {
                    year: self.full_cal.year,
                    month: self.full_cal.month,
                    day: 1,
                }) {
                    self.cal_anchor = ad;
                }
            }
        }
        self.reload_cal_events(false);
    }

    fn cal_primary_line(&self) -> String {
        match self.cal_mode {
            0 => {
                let days = self.week_days();
                let (a, b) = (bs_of(days[0]), bs_of(days[6]));
                match (a, b) {
                    (Some(a), Some(b)) if a.year == b.year && a.month == b.month => format!(
                        "{} – {} {} {}",
                        a.day, b.day, BS_MONTHS[(a.month - 1) as usize], a.year
                    ),
                    (Some(a), Some(b)) if a.year == b.year => format!(
                        "{} {} – {} {} {}",
                        a.day, BS_MONTHS[(a.month - 1) as usize],
                        b.day, BS_MONTHS[(b.month - 1) as usize], a.year
                    ),
                    (Some(a), Some(b)) => format!(
                        "{} {} {} – {} {} {}",
                        a.day, BS_MONTHS[(a.month - 1) as usize], a.year,
                        b.day, BS_MONTHS[(b.month - 1) as usize], b.year
                    ),
                    _ => String::new(),
                }
            }
            1 => match bs_of(self.cal_anchor) {
                Some(bs) => format!("{} {}", BS_MONTHS[(bs.month - 1) as usize], bs.year),
                None => String::new(),
            },
            _ => match bs_of(self.cal_anchor) {
                Some(bs) => format!(
                    "{} {} {} · {}",
                    bs.day, BS_MONTHS[(bs.month - 1) as usize], bs.year,
                    weekday_name(self.cal_anchor)
                ),
                None => String::new(),
            },
        }
    }

    fn cal_secondary_line(&self) -> String {
        let fmt = |ad: AdDate| {
            format!("{} {} {}", ad.day, AD_MONTHS_FULL[(ad.month - 1) as usize], ad.year)
        };
        match self.cal_mode {
            0 => {
                let days = self.week_days();
                format!("{} – {}", fmt(days[0]), fmt(days[6]))
            }
            1 => match bs_of(self.cal_anchor) {
                Some(bs) => {
                    let dim = days_in_bs_month(bs.year, bs.month).unwrap_or(30);
                    let a = bs_to_ad(BsDate { day: 1, ..bs }).ok();
                    let b = bs_to_ad(BsDate { day: dim, ..bs }).ok();
                    match (a, b) {
                        (Some(a), Some(b)) => format!("{} – {}", fmt(a), fmt(b)),
                        _ => String::new(),
                    }
                }
                None => String::new(),
            },
            _ => fmt(self.cal_anchor),
        }
    }

    /// View selector + Today + step chevrons, right-aligned in the
    /// current row. Extracted so narrow windows can give the controls
    /// their own row instead of crushing the title lines.
    fn cal_header_controls(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal();
        // One row, one height, one centre line (Phase 5):
        // chevrons (32x32 icon buttons), Today (secondary) and
        // Week/Month/Day (segmented) all CONTROL_H with
        // CONTROL_GAP between them, right edge shared with the
        // Add event row above.
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = tokens::CONTROL_GAP;
            let seg = ui.allocate_ui(egui::vec2(228.0, tokens::CONTROL_H), |ui| {
                components::segmented(ui, &pal, &["Week", "Month", "Day"], self.cal_mode as usize)
            });
            if let Some(m) = seg.inner {
                self.cal_mode = m as u8;
                self.layout_dirty = true;
                if self.cal_mode != 1 {
                    self.cal_scroll_pending = true;
                }
                if self.cal_mode == 1 {
                    if let Some(bs) = bs_of(self.cal_anchor) {
                        self.full_cal.year = bs.year;
                        self.full_cal.month = bs.month;
                    }
                }
            }
            if components::secondary_button(ui, &pal, "Today").clicked() {
                self.cal_anchor = today_ad();
                self.full_cal = calendar::CalState::current();
                self.cal_scroll_pending = true;
                self.reload_cal_events(false);
            }
            if components::icon_button(ui, &pal, crate::icons::Icon::ChevronRight, "Next")
                .clicked()
            {
                self.cal_step(1);
            }
            if components::icon_button(ui, &pal, crate::icons::Icon::ChevronLeft, "Previous")
                .clicked()
            {
                self.cal_step(-1);
            }
        });
    }

    pub fn calendar_view(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal();
        self.reload_cal_events(false);

        // ---- header (compact: top 12, title 20) ----
        ui.add_space(tokens::PAGE_TOP);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Calendar").size(tokens::TYPE_TITLE.size).strong().color(pal.text));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = tokens::S2;
                if components::primary_button(ui, &pal, "Add event").clicked() {
                    let day = if self.cal_mode == 2 { self.cal_anchor } else { today_ad() };
                    self.open_event_new(day, Some(540));
                }
                // Creating a to-do in Calendar (Final Phase 4): same
                // record, due the day being viewed, in Kanban's
                // "To Do" column.
                if components::secondary_button(ui, &pal, "Add to-do").clicked() {
                    let day = if self.cal_mode == 2 { self.cal_anchor } else { today_ad() };
                    self.open_card_create_due(&iso_of(day));
                }
            });
        });
        ui.add_space(tokens::S1);
        let narrow = ui.available_width() < 660.0;
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(self.cal_primary_line())
                        .size(tokens::TYPE_H3.size)
                        .strong()
                        .color(pal.text),
                );
                if !narrow {
                    ui.label(
                        RichText::new(self.cal_secondary_line())
                            .size(tokens::TYPE_CAPTION.size)
                            .color(pal.meta),
                    );
                }
            });
            if !narrow {
                self.cal_header_controls(ui);
            }
        });
        if narrow {
            ui.add_space(tokens::S1);
            ui.horizontal(|ui| {
                self.cal_header_controls(ui);
            });
        }
        // S2 between toolbar and day headers / month grid.
        ui.add_space(tokens::S2);
        // Week/Month/Day switch fades in (§3 view switch).
        let cal_fade = crate::motion::enter_t(
            ui.ctx(),
            egui::Id::new(("cal_mode_anim", self.cal_mode)),
            tokens::MOTION_VIEW_SECS,
        );
        ui.set_opacity(cal_fade);
        match self.cal_mode {
            0 => {
                let days = self.week_days();
                self.timeline(ui, &days);
            }
            1 => self.month_view(ui),
            _ => {
                let days = [self.cal_anchor];
                self.timeline(ui, &days);
            }
        }

        if self.ev_open {
            self.event_editor_window(ui.ctx());
        }
        // Event-editor date picker (item 6): the shared
        // picker, rendered here because the to-do drawer
        // (its other home) may be closed.
        if matches!(
            self.card_picker.map(|p| p.field),
            Some(crate::app::DateField::EventStart | crate::app::DateField::EventEnd)
        ) {
            let ctx = ui.ctx().clone();
            self.date_picker_popup(&ctx, &pal);
        }
        self.cal_day_popup_ui(ui.ctx());
    }

    /// Day-items popup (items 3 and 5): everything for one
    /// day, full titles wrapping, click opens the item.
    /// Esc or an outside click closes it.
    fn cal_day_popup_ui(&mut self, ctx: &egui::Context) {
        let Some(popup) = self.cal_popup.clone() else {
            return;
        };
        let pal = self.pal();
        let screen = ctx.screen_rect();
        let width = 320.0_f32.min(screen.width() - 2.0 * tokens::S2);
        let est_h = (tokens::S3 * 2.0
            + tokens::TYPE_CAPTION.line_height
            + tokens::S2
            + popup.items.len() as f32 * 40.0)
            .min(360.0);
        let x = popup
            .anchor
            .left()
            .clamp(screen.left() + tokens::S2, (screen.right() - width - tokens::S2).max(screen.left() + tokens::S2));
        let mut y = popup.anchor.bottom() + tokens::S1;
        if y + est_h > screen.bottom() - tokens::S2 {
            y = (popup.anchor.top() - est_h - tokens::S1).max(screen.top() + tokens::S2);
        }
        let rect = egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(width, est_h));
        let mut chosen: Option<CalAction> = None;
        let mut close = false;
        egui::Area::new(egui::Id::new("cal_day_popup"))
            .order(egui::Order::Foreground)
            .fixed_pos(rect.min)
            .show(ctx, |ui| {
                crate::popup::popup_frame(ui, &pal, egui::Margin::same(tokens::S3), |ui, pal| {
                        ui.set_width(width - tokens::S3 * 2.0);
                        ui.horizontal(|ui| {
                            ui.allocate_ui_with_layout(
                                egui::vec2(
                                    (width - tokens::S3 * 2.0 - tokens::ICON_BTN - tokens::S2)
                                        .max(60.0),
                                    tokens::TYPE_CAPTION.line_height,
                                ),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    components::truncated_label(
                                        ui,
                                        &popup.title,
                                        tokens::TYPE_CAPTION.font_id(),
                                        pal.secondary,
                                    );
                                },
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if components::icon_button(
                                        ui,
                                        &pal,
                                        crate::icons::Icon::X,
                                        "Close",
                                    )
                                    .clicked()
                                    {
                                        close = true;
                                    }
                                },
                            );
                        });
                        ui.add_space(tokens::S2);
                        egui::ScrollArea::vertical()
                            .id_salt("cal_day_popup_list")
                            .max_height(300.0)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                for item in &popup.items {
                                    let resp = ui
                                        .horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = tokens::S2;
                                            let (icon_rect, _) = ui
                                                .allocate_exact_size(
                                                    egui::vec2(
                                                        tokens::ICON_MD,
                                                        tokens::ICON_MD,
                                                    ),
                                                    egui::Sense::hover(),
                                                );
                                            crate::icons::paint(
                                                ui.painter(),
                                                match item.action {
                                                    CalAction::OpenEvent(_) => {
                                                        crate::icons::Icon::Calendar
                                                    }
                                                    _ => crate::icons::Icon::ListTodo,
                                                },
                                                icon_rect,
                                                pal.secondary,
                                            );
                                            ui.vertical(|ui| {
                                                ui.spacing_mut().item_spacing.y = 0.0;
                                                ui.label(
                                                    RichText::new(&item.label)
                                                        .size(tokens::TYPE_UI.size)
                                                        .color(pal.text),
                                                );
                                                if let Some(sub) = &item.sub {
                                                    ui.label(
                                                        RichText::new(sub)
                                                            .size(tokens::TYPE_CAPTION.size)
                                                            .color(pal.secondary),
                                                    );
                                                }
                                            });
                                        })
                                        .response;
                                    let click = ui.interact(
                                        resp.rect,
                                        egui::Id::new(("cal_popup_item", &item.label, resp.rect.top() as i32)),
                                        egui::Sense::click(),
                                    );
                                    if click.hovered() {
                                        // Hover fill only, in the
                                        // row's reserved rect.
                                        ui.painter().rect_filled(
                                            resp.rect.expand2(egui::vec2(tokens::S1, 2.0)),
                                            tokens::RADIUS_CONTROL,
                                            pal.hover,
                                        );
                                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                    }
                                    if click.clicked() {
                                        chosen = Some(item.action.clone());
                                    }
                                    ui.add_space(tokens::S1);
                                }
                                if popup.items.is_empty() {
                                    ui.label(
                                        RichText::new("Nothing on this day.")
                                            .size(tokens::TYPE_UI.size)
                                            .color(pal.secondary),
                                    );
                                }
                            });
                    });
            });
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            close = true;
        }
        if ctx.input(|i| i.pointer.any_pressed()) {
            if let Some(pos) = ctx.input(|i| i.pointer.interact_pos()) {
                if !rect.contains(pos) && !popup.anchor.contains(pos) {
                    close = true;
                }
            }
        }
        if let Some(action) = chosen {
            self.cal_popup = None;
            match action {
                CalAction::OpenEvent(ev) => self.open_event_edit(&ev),
                CalAction::OpenTask(id) => self.open_card_detail(&id),
                _ => {}
            }
        } else if close {
            self.cal_popup = None;
        }
    }

    /// Popup title for a day: weekday, BS date, AD date.
    fn cal_day_title(&self, day: AdDate) -> String {
        match bs_of(day) {
            Some(bs) => format!(
                "{} · {} {} {} BS · {} {} {} AD",
                weekday_name(day),
                bs.day,
                BS_MONTHS[(bs.month - 1) as usize],
                bs.year,
                day.day,
                crate::calendar::AD_MONTHS[(day.month - 1) as usize],
                day.year
            ),
            None => format!("{} {} {}", day.day, crate::calendar::AD_MONTHS[(day.month - 1) as usize], day.year),
        }
    }

    fn month_view(&mut self, ui: &mut egui::Ui) {
        // Keep the month grid's state in step with the anchor.
        if let Some(bs) = bs_of(self.cal_anchor) {
            if self.full_cal.year != bs.year || self.full_cal.month != bs.month {
                self.full_cal.year = bs.year;
                self.full_cal.month = bs.month;
            }
        }
        // Annotations from full event rows (multi-day events mark every
        // covered day) plus non-done tasks on their due date.
        let mut annotations: std::collections::HashMap<(i32, u32, u32), Vec<String>> =
            std::collections::HashMap::new();
        for ev in &self.cal_events {
            if let (Some(mut cur), Some(end)) = (parse_ad(&ev.start_date), parse_ad(&ev.end_date)) {
                let end_days = crate::schedule::days_from_civil(end.year, end.month, end.day);
                for _ in 0..40 {
                    if let Some(bs) = bs_of(cur) {
                        annotations.entry((bs.year, bs.month, bs.day)).or_default().push(ev.title.clone());
                    }
                    if crate::schedule::days_from_civil(cur.year, cur.month, cur.day) >= end_days {
                        break;
                    }
                    cur = add_days(cur, 1);
                }
            }
        }
        for t in &self.tasks {
            if let Some(due) = &t.due_date {
                if let Some(bs) = parse_ad(due).and_then(|ad| bs_of(ad)) {
                    annotations.entry((bs.year, bs.month, bs.day)).or_default().push(t.title.clone());
                }
            }
        }
        let (clicked, more) =
            calendar::show(ui, &mut self.full_cal, self.selected_bs, &annotations, false);
        if let Some((bs, anchor)) = more {
            // "+N more" popup: everything that day (item 5).
            if let Ok(ad) = bs_to_ad(bs) {
                let iso = iso_of(ad);
                let mut popup_items: Vec<CalPopupItem> = Vec::new();
                for ev in &self.cal_events {
                    if ev.start_date.as_str() <= iso.as_str()
                        && iso.as_str() <= ev.end_date.as_str()
                    {
                        let sub = match (ev.start_minutes, ev.end_minutes) {
                            (Some(sm), Some(em)) => {
                                Some(format!("{} – {}", fmt_minutes(sm), fmt_minutes(em)))
                            }
                            _ => Some("All-day event".to_string()),
                        };
                        popup_items.push(CalPopupItem {
                            label: ev.title.clone(),
                            sub,
                            action: CalAction::OpenEvent(ev.clone()),
                        });
                    }
                }
                for t in &self.tasks {
                    if t.due_date.as_deref() == Some(iso.as_str()) {
                        popup_items.push(CalPopupItem {
                            label: t.title.clone(),
                            sub: Some(
                                if t.status == "done" { "To-do · done" } else { "To-do" }
                                    .to_string(),
                            ),
                            action: CalAction::OpenTask(t.id.clone()),
                        });
                    }
                }
                self.cal_popup = Some(CalDayPopup {
                    title: self.cal_day_title(ad),
                    anchor,
                    items: popup_items,
                });
            }
        }
        if let Some(d) = clicked {
            self.selected_bs = d;
            self.right_cal.year = d.year;
            self.right_cal.month = d.month;
            if let Ok(ad) = bs_to_ad(d) {
                self.cal_anchor = ad;
                self.cal_mode = 2;
                self.cal_scroll_pending = true;
                self.reload_cal_events(false);
            }
        }
    }
}

fn hour_label(h: i64) -> String {
    let s = fmt_minutes(h * 60);
    s.replace(":00 ", " ")
}

/// Part A (A3): the now-time pill in the gutter hides the
/// hour label it overlaps (it used to cover "11 AM"). The
/// pill is S5 tall centred on the now line; an hour label
/// sits S1 under its hour line, one caption line tall.
/// Coordinates are grid-relative (hour 0 at y = 0).
pub fn hour_label_hidden_by_now(now_min: f32, hour: i64) -> bool {
    let pill_top = now_min / 60.0 * HOUR_H - tokens::S5 / 2.0;
    let pill_bottom = pill_top + tokens::S5;
    let label_top = hour as f32 * HOUR_H + tokens::S1;
    let label_bottom = label_top + tokens::TYPE_CAPTION.line_height;
    pill_top < label_bottom && label_top < pill_bottom
}

#[cfg(test)]
mod now_label_tests {
    use super::hour_label_hidden_by_now;

    #[test]
    fn pill_hides_only_the_overlapped_hour_label() {
        // 11:05 — pill covers the 11 AM label, not 10 or 12.
        assert!(hour_label_hidden_by_now(11.0 * 60.0 + 5.0, 11));
        assert!(!hour_label_hidden_by_now(11.0 * 60.0 + 5.0, 10));
        assert!(!hour_label_hidden_by_now(11.0 * 60.0 + 5.0, 12));
        // On the hour exactly.
        assert!(hour_label_hidden_by_now(9.0 * 60.0, 9));
        // Half past: pill still covers the 9 AM label's lower
        // half, so it hides; by 9:45 it sits between labels.
        assert!(hour_label_hidden_by_now(9.0 * 60.0 + 30.0, 9));
        assert!(!hour_label_hidden_by_now(9.0 * 60.0 + 45.0, 9));
        assert!(!hour_label_hidden_by_now(9.0 * 60.0 + 45.0, 10));
        // Just before the hour, pill reaches the next label.
        assert!(hour_label_hidden_by_now(10.0 * 60.0 - 5.0, 10));
    }
}

/// Blend colour `a` toward colour `b` by t (0 = a, 1 = b). Used to
/// soften the Saturday column and to dim past events (Skylight's
/// "dim past events" calm cue).
/// Soften a tint toward the workspace by t. In Glass the workspace
/// is transparent, so blending toward it would darken the RGB;
/// there the alpha is scaled down instead.
fn faint_tint(pal: &Palette, c: egui::Color32, t: f32) -> egui::Color32 {
    if pal.glass {
        egui::Color32::from_rgba_unmultiplied(
            c.r(),
            c.g(),
            c.b(),
            (c.a() as f32 * (1.0 - t)) as u8,
        )
    } else {
        blend(c, pal.workspace, t)
    }
}

fn blend(a: egui::Color32, b: egui::Color32, t: f32) -> egui::Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    egui::Color32::from_rgba_unmultiplied(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()), l(a.a(), b.a()))
}

/// Lane-pack one day's timed events: returns (event, start_min,
/// end_min, lane, lanes). Only single-day timed events live in the
/// time grid; multi-day events are represented in the all-day strip
/// (the Google Calendar convention) so they don't swallow a column.
fn layout_day(events: &[EventRow], day_iso: &str) -> Vec<(EventRow, i64, i64, usize, usize)> {
    let mut items: Vec<(EventRow, i64, i64)> = events
        .iter()
        .filter(|ev| {
            ev.start_minutes.is_some() && ev.start_date == day_iso && ev.end_date == day_iso
        })
        .map(|ev| {
            let s = ev.start_minutes.unwrap_or(0);
            let e = ev.end_minutes.unwrap_or(s + 60);
            (ev.clone(), s, e.max(s + 15))
        })
        .collect();
    items.sort_by_key(|(_, s, e)| (*s, -(*e - *s)));
    let mut out = Vec::new();
    let mut i = 0;
    while i < items.len() {
        let mut cluster_end = items[i].2;
        let mut j = i + 1;
        while j < items.len() && items[j].1 < cluster_end {
            cluster_end = cluster_end.max(items[j].2);
            j += 1;
        }
        let mut lane_ends: Vec<i64> = Vec::new();
        let mut placed: Vec<(usize, usize)> = Vec::new();
        for k in i..j {
            let s = items[k].1;
            let lane = match lane_ends.iter().position(|&end| end <= s) {
                Some(l) => l,
                None => {
                    lane_ends.push(0);
                    lane_ends.len() - 1
                }
            };
            lane_ends[lane] = items[k].2;
            placed.push((k, lane));
        }
        let lanes = lane_ends.len().max(1);
        for (k, lane) in placed {
            out.push((items[k].0.clone(), items[k].1, items[k].2, lane, lanes));
        }
        i = j;
    }
    out
}

/// One item in the all-day strip: a bar spanning one or more day
/// columns (continuous across days, like the reference calendar UIs).
struct StripItem {
    start: usize,
    end: usize,
    label: String,
    tint: egui::Color32,
    task: bool,
    /// To-dos: completed (struck, quiet) / overdue (clay badge
    /// colours) so state reads the same here as everywhere.
    done: bool,
    overdue: bool,
    action: CalAction,
}

fn strip_popup_item(it: &StripItem) -> CalPopupItem {
    CalPopupItem {
        label: it.label.clone(),
        sub: Some(
            if it.task {
                if it.done {
                    "To-do · done"
                } else if it.overdue {
                    "To-do · overdue"
                } else {
                    "To-do"
                }
            } else {
                "All-day event"
            }
            .to_string(),
        ),
        action: it.action.clone(),
    }
}

impl SutraApp {
    fn timeline(&mut self, ui: &mut egui::Ui, days: &[AdDate]) {
        let pal = self.pal();
        let today = today_ad();
        let avail_w = ui.available_width();
        let col_w = (avail_w - GUTTER_W) / days.len() as f32;
        let mut actions: Vec<CalAction> = Vec::new();
        let mut goto_day: Option<AdDate> = None;

        // ---- day headers ----
        // Three caption/UI lines: weekday (16), BS date (20), AD
        // date (16), plus s1 under. Today's disc circles the day
        // number only, sized to the number, with an s1 gap before
        // the month word — the old fixed-radius disc (0.92 * font
        // size) overran a two-digit number and covered "Poush".
        let header_h = tokens::TYPE_CAPTION.line_height
            + tokens::TYPE_UI.line_height
            + tokens::TYPE_CAPTION.line_height
            + tokens::S1;
        let meta = pal.meta;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
            ui.allocate_exact_size(egui::vec2(GUTTER_W, header_h), egui::Sense::hover());
            for day in days {
                let (rect, resp) =
                    ui.allocate_exact_size(egui::vec2(col_w, header_h), egui::Sense::click());
                let is_today = *day == today;
                let p = ui.painter();
                let cx = rect.center().x;
                let wd = weekday_name(*day);
                p.text(
                    egui::pos2(cx, rect.top()),
                    egui::Align2::CENTER_TOP,
                    if col_w >= 96.0 { wd } else { &wd[..3] },
                    tokens::TYPE_CAPTION.font_id(),
                    meta,
                );
                let date_y = rect.top() + tokens::TYPE_CAPTION.line_height;
                if let Some(bs) = bs_of(*day) {
                    // Very narrow columns show the day number only —
                    // the month is already in the header line above.
                    let num = bs.day.to_string();
                    let role = if col_w < 84.0 {
                        tokens::TYPE_CAPTION
                    } else {
                        tokens::TYPE_UI
                    };
                    let month = if col_w >= 64.0 {
                        BS_MONTHS[(bs.month - 1) as usize]
                    } else {
                        ""
                    };
                    if is_today {
                        let (disc_fill, disc_text) = color::today_disc(pal.dark);
                        let num_g = ui.fonts(|f| {
                            f.layout_no_wrap(num.clone(), role.font_id(), disc_text)
                        });
                        let mut mon_g = if month.is_empty() {
                            None
                        } else {
                            Some(ui.fonts(|f| {
                                f.layout_no_wrap(
                                    month.to_string(),
                                    role.font_id(),
                                    pal.accent, // B12: palette-adjusted, not a fixed token
                                )
                            }))
                        };
                        // One neat pill around the number (Phase
                        // 5): badge height, badge side padding,
                        // never crowding the month word after it.
                        let disc_d = (num_g.size().x + 2.0 * tokens::BADGE_PAD_X).max(20.0);
                        // A long month name in a narrow column
                        // would spill into the neighbouring day;
                        // the header line already names the month.
                        if let Some(g) = &mon_g {
                            if disc_d + tokens::S2 + g.size().x > col_w {
                                mon_g = None;
                            }
                        }
                        let total = disc_d
                            + mon_g.as_ref().map(|g| tokens::S2 + g.size().x).unwrap_or(0.0);
                        let start_x = cx - total / 2.0;
                        let cy = date_y + tokens::TYPE_UI.line_height / 2.0;
                        let pill = egui::Rect::from_center_size(
                            egui::pos2(start_x + disc_d / 2.0, cy),
                            egui::vec2(disc_d, tokens::BADGE_H),
                        );
                        p.rect_filled(pill, tokens::BADGE_H / 2.0, disc_fill);
                        // Number centred in the disc; month word
                        // starts exactly s1 after the disc edge.
                        let num_pos = egui::pos2(
                            start_x + (disc_d - num_g.size().x) / 2.0,
                            cy - num_g.size().y / 2.0,
                        );
                        p.galley(num_pos, num_g, disc_text);
                        if let Some(g) = mon_g {
                            let mon_pos = egui::pos2(
                                start_x + disc_d + tokens::S2,
                                cy - g.size().y / 2.0,
                            );
                            p.galley(mon_pos, g, pal.accent);
                        }
                    } else {
                        let label = if month.is_empty() {
                            num.clone()
                        } else {
                            format!("{} {}", bs.day, month)
                        };
                        p.text(
                            egui::pos2(cx, date_y + tokens::TYPE_UI.line_height / 2.0),
                            egui::Align2::CENTER_CENTER,
                            label,
                            role.font_id(),
                            pal.text,
                        );
                    }
                }
                if col_w >= 64.0 {
                    p.text(
                        egui::pos2(
                            cx,
                            date_y + tokens::TYPE_UI.line_height,
                        ),
                        egui::Align2::CENTER_TOP,
                        format!("{} {}", crate::calendar::AD_MONTHS[(day.month - 1) as usize], day.day),
                        tokens::TYPE_CAPTION.font_id(),
                        meta,
                    );
                }
                if resp.clicked() && days.len() > 1 {
                    goto_day = Some(*day);
                }
            }
        });

        // ---- all-day strip: continuous spanning bars ----
        let today_iso = iso_of(today);
        let mut items: Vec<StripItem> = Vec::new();
        for ev in &self.cal_events {
            let all_day = ev.start_minutes.is_none();
            let multi = ev.start_date != ev.end_date;
            if !(all_day || multi) {
                continue;
            }
            let start = days.iter().position(|d| iso_of(*d).as_str() >= ev.start_date.as_str());
            let end = days.iter().rposition(|d| iso_of(*d).as_str() <= ev.end_date.as_str());
            if let (Some(s), Some(e)) = (start, end) {
                if s <= e {
                    let tint = cat_tint(&pal, &ev.category, ev.color.as_deref());
                    let tint = if ev.end_date.as_str() < today_iso.as_str() {
                        blend(tint, pal.surface, 0.5)
                    } else {
                        tint
                    };
                    items.push(StripItem {
                        start: s,
                        end: e,
                        label: ev.title.clone(),
                        tint,
                        task: false,
                        done: false,
                        overdue: false,
                        action: CalAction::OpenEvent(ev.clone()),
                    });
                }
            }
        }
        for (di, day) in days.iter().enumerate() {
            let iso = iso_of(*day);
            for t in &self.tasks {
                if t.due_date.as_deref() == Some(iso.as_str()) {
                    let done = t.status == "done";
                    items.push(StripItem {
                        start: di,
                        end: di,
                        label: t.title.clone(),
                        tint: pal.faint,
                        task: true,
                        done,
                        overdue: !done && iso.as_str() < today_iso.as_str(),
                        action: CalAction::OpenTask(t.id.clone()),
                    });
                }
            }
        }
        // Lane-pack the bars (longer spans first within a start day).
        items.sort_by_key(|it| (it.start, std::cmp::Reverse(it.end)));
        let mut lane_end: Vec<usize> = Vec::new();
        let mut placed: Vec<(usize, usize)> = Vec::new(); // (item idx, lane)
        for (idx, it) in items.iter().enumerate() {
            let lane = match lane_end.iter().position(|&e| it.start > e) {
                Some(l) => l,
                None => {
                    lane_end.push(0);
                    lane_end.len() - 1
                }
            };
            lane_end[lane] = it.end;
            placed.push((idx, lane));
        }
        let lanes = lane_end.len();
        let vis_lanes = lanes.min(3);
        let hidden: Vec<usize> = (0..days.len())
            .map(|di| {
                placed
                    .iter()
                    .filter(|(idx, lane)| *lane >= 3 && items[*idx].start <= di && di <= items[*idx].end)
                    .count()
            })
            .collect();
        let has_hidden = hidden.iter().any(|&n| n > 0);
        // Narrow week columns: one count chip per day
        // instead of truncated title chips (item 3).
        let narrow = allday_narrow(col_w, days.len());
        let rows = if narrow {
            1
        } else {
            (vis_lanes + if has_hidden { 1 } else { 0 }).max(1)
        };
        // Bar 24 (chip height) + s1 row gap, s1 above and below.
        let bar_h = tokens::CHIP_H;
        let row_step = bar_h + tokens::S1;
        let strip_h = rows as f32 * row_step + tokens::S1;
        if narrow {
            let (strip, _) =
                ui.allocate_exact_size(egui::vec2(avail_w, strip_h), egui::Sense::hover());
            let p = ui.painter();
            // All-day strip: tonal band, no rule under it.
            p.rect_filled(strip, tokens::RADIUS_CONTROL, pal.faint);
            p.text(
                strip.min + egui::vec2(GUTTER_W - tokens::S2, tokens::S1),
                egui::Align2::RIGHT_TOP,
                "All-day",
                tokens::TYPE_CAPTION.font_id(),
                meta,
            );
            // QA hook: SUTRA_QA_CAL_POPUP=week opens the
            // busiest day's count popup once (screenshots).
            let qa_day = (0..days.len())
                .find(|di| {
                    items.iter().filter(|it| it.start <= *di && *di <= it.end).count() >= 2
                })
                .or_else(|| {
                    (0..days.len()).find(|di| {
                        items.iter().any(|it| it.start <= *di && *di <= it.end)
                    })
                });
            for di in 0..days.len() {
                let day_items: Vec<&StripItem> = items
                    .iter()
                    .filter(|it| it.start <= di && di <= it.end)
                    .collect();
                if day_items.is_empty() {
                    continue;
                }
                let tasks = day_items.iter().filter(|it| it.task).count();
                let events = day_items.len() - tasks;
                let x0 = strip.left() + GUTTER_W + di as f32 * col_w;
                let chip = egui::Rect::from_min_size(
                    egui::pos2(x0 + 3.0, strip.top() + tokens::S1),
                    egui::vec2(col_w - 6.0, bar_h),
                );
                let resp = ui.interact(
                    chip,
                    egui::Id::new(("cal_allday_count", di)),
                    egui::Sense::click(),
                );
                let any_overdue = day_items.iter().any(|it| it.overdue);
                let (fill, text) = if any_overdue {
                    let badge = tokens::due_badge(tokens::DueState::Overdue1, pal.dark);
                    (badge.bg, badge.fg)
                } else if resp.hovered() {
                    (pal.hover, pal.text)
                } else {
                    (pal.faint, pal.text)
                };
                p.rect_filled(chip, tokens::RADIUS_CHIP, fill);
                // Very narrow columns (800px window) cannot
                // hold "4 to-dos"; the count alone fits and
                // the tooltip/popup carry the words.
                let chip_label = if chip.width() < 64.0 {
                    format!("{}", tasks + events)
                } else {
                    allday_count_label(tasks, events)
                };
                p.text(
                    chip.center(),
                    egui::Align2::CENTER_CENTER,
                    chip_label,
                    tokens::TYPE_CAPTION.font_id(),
                    text,
                );
                resp.clone().on_hover_text(
                    day_items
                        .iter()
                        .map(|it| it.label.clone())
                        .collect::<Vec<_>>()
                        .join("\n"),
                );
                let qa_open = qa_day == Some(di)
                    && std::env::var("SUTRA_QA_CAL_POPUP").as_deref() == Ok("week")
                    && !ui.ctx().data(|d| {
                        d.get_temp::<bool>(egui::Id::new("qa_cal_popup_opened"))
                            .unwrap_or(false)
                    });
                if qa_open {
                    ui.ctx().data_mut(|d| {
                        d.insert_temp(egui::Id::new("qa_cal_popup_opened"), true)
                    });
                }
                if resp.clicked() || qa_open {
                    self.cal_popup = Some(CalDayPopup {
                        title: self.cal_day_title(days[di]),
                        anchor: chip,
                        items: day_items.iter().map(|it| strip_popup_item(it)).collect(),
                    });
                }
            }
        } else {
            let (strip, _) = ui.allocate_exact_size(egui::vec2(avail_w, strip_h), egui::Sense::hover());
            let p = ui.painter();
            p.rect_filled(strip, tokens::RADIUS_CONTROL, pal.faint);
            p.text(
                strip.min + egui::vec2(GUTTER_W - tokens::S2, tokens::S1),
                egui::Align2::RIGHT_TOP,
                "All-day",
                tokens::TYPE_CAPTION.font_id(),
                meta,
            );
            let mut task_drag = self.cal_task_drag.clone();
            for (idx, lane) in &placed {
                if *lane >= 3 {
                    continue;
                }
                let it = &items[*idx];
                let x0 = strip.left() + GUTTER_W + it.start as f32 * col_w;
                let x1 = strip.left() + GUTTER_W + (it.end + 1) as f32 * col_w;
                let mut r = egui::Rect::from_min_size(
                    egui::pos2(x0 + 3.0, strip.top() + tokens::S1 + *lane as f32 * row_step),
                    egui::vec2(x1 - x0 - 6.0, bar_h),
                );
                // To-do bars drag to another day (Phase 4); event
                // bars keep click-to-open (timed events drag in
                // the grid below).
                let task_id = match &it.action {
                    CalAction::OpenTask(id) => Some(id.clone()),
                    _ => None,
                };
                let is_task_dragged = task_id.is_some()
                    && task_drag.as_ref().map(|d| &d.id) == task_id.as_ref();
                let mut day_delta = 0i64;
                if is_task_dragged {
                    if let Some(d) = &task_drag {
                        day_delta = (d.acc.x / col_w).round() as i64;
                        r = r.translate(egui::vec2(day_delta as f32 * col_w, 0.0));
                    }
                }
                let resp = ui.interact(
                    r,
                    egui::Id::new(("cal_bar", idx)),
                    if it.task {
                        egui::Sense::click_and_drag()
                    } else {
                        egui::Sense::click()
                    },
                );
                if let Some(id) = &task_id {
                    if resp.drag_started() {
                        task_drag = Some(CalDrag { id: id.clone(), acc: egui::Vec2::ZERO });
                    }
                    if is_task_dragged && resp.dragged() {
                        if let Some(d) = &mut task_drag {
                            d.acc += resp.drag_delta();
                        }
                    }
                }
                // Overdue to-dos wear the clay due-badge colours;
                // done ones go quiet. Same states as every view.
                let (bar_fill, bar_text) = if it.overdue {
                    let badge = tokens::due_badge(
                        crate::tokens::DueState::Overdue1,
                        pal.dark,
                    );
                    (badge.bg, badge.fg)
                } else if it.done {
                    (pal.faint, pal.secondary)
                } else {
                    (it.tint, pal.text)
                };
                p.rect_filled(r, tokens::RADIUS_CHIP, bar_fill);
                let text_x = if it.task {
                    let box_rect = egui::Rect::from_min_size(
                        r.min + egui::vec2(tokens::S2, tokens::S2),
                        egui::vec2(tokens::S2, tokens::S2),
                    );
                    // Mini checkbox: filled tonal box, no outline.
                    p.rect_filled(
                        box_rect,
                        2.0,
                        blend(bar_fill, bar_text, 0.30),
                    );
                    if it.done {
                        p.line_segment(
                            [
                                box_rect.min + egui::vec2(1.5, 4.0),
                                box_rect.min + egui::vec2(3.5, 6.0),
                            ],
                            egui::Stroke::new(1.4, bar_text),
                        );
                        p.line_segment(
                            [
                                box_rect.min + egui::vec2(3.5, 6.0),
                                box_rect.min + egui::vec2(6.5, 2.0),
                            ],
                            egui::Stroke::new(1.4, bar_text),
                        );
                    }
                    r.left() + tokens::S2 + tokens::S2 + tokens::S1
                } else {
                    r.left() + tokens::S2
                };
                let mut job = egui::text::LayoutJob::default();
                job.append(
                    &it.label,
                    0.0,
                    egui::TextFormat {
                        font_id: tokens::TYPE_CAPTION.font_id(),
                        line_height: Some(tokens::TYPE_CAPTION.line_height),
                        color: bar_text,
                        strikethrough: if it.done {
                            egui::Stroke::new(1.0, bar_text)
                        } else {
                            egui::Stroke::NONE
                        },
                        ..Default::default()
                    },
                );
                job.wrap.max_width = r.right() - text_x - tokens::S1;
                job.wrap.max_rows = 1;
                job.wrap.overflow_character = Some('…');
                job.wrap.break_anywhere = false;
                let galley = ui.fonts(|f| f.layout_job(job));
                p.galley(
                    egui::pos2(text_x, r.center().y - galley.size().y / 2.0),
                    galley,
                    bar_text,
                );
                if resp.drag_stopped() && is_task_dragged {
                    if let Some(id) = &task_id {
                        actions.push(CalAction::RescheduleTask {
                            id: id.clone(),
                            day_delta,
                        });
                    }
                    task_drag = None;
                } else if resp.clicked() {
                    actions.push(match &it.action {
                        CalAction::OpenEvent(ev) => CalAction::OpenEvent(ev.clone()),
                        CalAction::OpenTask(id) => CalAction::OpenTask(id.clone()),
                        _ => unreachable!(),
                    });
                }
                // Full title tooltip (item 3), even when the
                // chip itself truncates.
                resp.clone().on_hover_text(it.label.clone());
                if let Some(id) = &task_id {
                    let label = it.label.clone();
                    resp.context_menu(|ui| {
                        if crate::components::menu_item(ui, &pal, crate::icons::Icon::ListTodo, "Open").clicked() {
                            actions.push(CalAction::OpenTask(id.clone()));
                            ui.close_menu();
                        }
                        crate::components::menu_divider(ui, &pal);
                        if crate::components::menu_item_danger(ui, &pal, crate::icons::Icon::Trash, "Delete to-do…").clicked() {
                            actions.push(CalAction::DeleteTask(id.clone(), label.clone()));
                            ui.close_menu();
                        }
                    });
                }
            }
            self.cal_task_drag = task_drag;
            if has_hidden {
                for (di, n) in hidden.iter().enumerate() {
                    if *n > 0 {
                        let x0 = strip.left() + GUTTER_W + di as f32 * col_w;
                        let more_rect = egui::Rect::from_min_size(
                            egui::pos2(x0 + 3.0, strip.top() + tokens::S1 + 3.0 * row_step),
                            egui::vec2(col_w - 6.0, bar_h),
                        );
                        let more_resp = ui.interact(
                            more_rect,
                            egui::Id::new(("cal_allday_more", di)),
                            egui::Sense::click(),
                        );
                        if more_resp.hovered() {
                            p.rect_filled(more_rect, tokens::RADIUS_CHIP, pal.hover);
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        p.text(
                            egui::pos2(more_rect.left() + tokens::S2, more_rect.center().y),
                            egui::Align2::LEFT_CENTER,
                            format!("+{n} more"),
                            tokens::TYPE_CAPTION.font_id(),
                            meta,
                        );
                        let hidden_items: Vec<CalPopupItem> = placed
                            .iter()
                            .filter(|(idx, lane)| {
                                *lane >= 3 && items[*idx].start <= di && di <= items[*idx].end
                            })
                            .map(|(idx, _)| strip_popup_item(&items[*idx]))
                            .collect();
                        more_resp.clone().on_hover_text(
                            hidden_items
                                .iter()
                                .map(|i| i.label.clone())
                                .collect::<Vec<_>>()
                                .join("\n"),
                        );
                        if more_resp.clicked() {
                            self.cal_popup = Some(CalDayPopup {
                                title: self.cal_day_title(days[di]),
                                anchor: more_rect,
                                items: hidden_items,
                            });
                        }
                    }
                }
            }
            // (strip separates by its faint band fill above)
        }

        // ---- time grid ----
        let mut drag = self.cal_drag.clone();
        let drag_id = drag.as_ref().map(|d| d.id.clone());
        let mut resize = self.cal_resize.clone();
        let resize_id = resize.as_ref().map(|d| d.id.clone());
        let out = egui::ScrollArea::vertical()
            .id_salt("cal_timeline")
            .show(ui, |ui| {
                let (rect, bg) = ui.allocate_exact_size(
                    egui::vec2(avail_w, 24.0 * HOUR_H + TIMELINE_BOTTOM_PAD),
                    egui::Sense::click(),
                );
                let p = ui.painter();
                let grid_bottom = rect.top() + 24.0 * HOUR_H;
                // Saturday shading (Nepal's weekly holiday) and the
                // today column. Today's tint is faint — the header
                // disc carries today — so it no longer competes
                // with Saturday's warmer, stronger tint. When today
                // is Saturday the two blend instead of one hiding
                // the other.
                // Tonal grid (v0.1.12, no lines): alternate
                // hour rows and alternate day columns carry
                // a faint fill; Saturday/today tints lay
                // over that. Hour labels stay in the gutter.
                for h in 0..24 {
                    if h % 2 == 0 {
                        p.rect_filled(
                            egui::Rect::from_min_size(
                                egui::pos2(rect.left() + GUTTER_W, rect.top() + h as f32 * HOUR_H),
                                egui::vec2(rect.width() - GUTTER_W, HOUR_H),
                            ),
                            0.0,
                            pal.faint,
                        );
                    }
                }
                for (di, day) in days.iter().enumerate() {
                    let x = rect.left() + GUTTER_W + di as f32 * col_w;
                    if di % 2 == 1 {
                        p.rect_filled(
                            egui::Rect::from_min_size(
                                egui::pos2(x, rect.top()),
                                egui::vec2(col_w, 24.0 * HOUR_H),
                            ),
                            0.0,
                            egui::Color32::from_rgba_unmultiplied(
                                pal.text.r(),
                                pal.text.g(),
                                pal.text.b(),
                                10,
                            ),
                        );
                    }
                    let sat = weekday_idx(*day) == 6;
                    let is_today = *day == today;
                    let tint = match (sat, is_today) {
                        (true, true) => Some(blend(
                            blend(pal.pink, pal.workspace, 0.55),
                            pal.accent_bg,
                            0.35,
                        )),
                        (true, false) => Some(blend(pal.pink, pal.workspace, 0.55)),
                        (false, true) => Some(faint_tint(&pal, pal.accent_bg, 0.55)),
                        (false, false) => None,
                    };
                    if let Some(tint) = tint {
                        p.rect_filled(
                            egui::Rect::from_min_size(egui::pos2(x, rect.top()), egui::vec2(col_w, 24.0 * HOUR_H)),
                            0.0,
                            tint,
                        );
                    }
                }
                let _ = grid_bottom;
                // Now minutes (Asia/Kathmandu, the app's fixed
                // calendar timezone), needed before the hour
                // labels so the now pill can hide the label it
                // overlaps (A3).
                let now_secs = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let now_min = (((now_secs + 20_700) % 86_400) / 60) as f32;
                let show_now = days.contains(&today);
                // Hour gutter labels (rows separate by the
                // alternating tonal bands above, no lines).
                for h in 0..=24i64 {
                    let y = rect.top() + h as f32 * HOUR_H;
                    if h < 24
                        && !(show_now && hour_label_hidden_by_now(now_min, h))
                    {
                        p.text(
                            egui::pos2(rect.left() + GUTTER_W - tokens::S2, y + tokens::S1),
                            egui::Align2::RIGHT_TOP,
                            hour_label(h),
                            tokens::TYPE_CAPTION.font_id(),
                            meta,
                        );
                    }
                }
                // Click on empty grid → create at that slot.
                if bg.clicked() {
                    if let Some(pos) = bg.interact_pointer_pos().filter(|pos| pos.y <= grid_bottom) {
                        let di = (((pos.x - rect.left() - GUTTER_W) / col_w).floor() as usize).min(days.len() - 1);
                        let mins = (((pos.y - rect.top()) / HOUR_H) * 60.0).floor() as i64;
                        actions.push(CalAction::CreateAt(days[di], (mins / 30) * 30));
                    }
                }
                // Now line + gutter pill.
                if show_now {
                    let y = rect.top() + now_min / 60.0 * HOUR_H;
                    // Now bar: faint filled bar across the
                    // grid, strong in today's column, with a
                    // time pill in the gutter. A mark, not a
                    // border.
                    crate::components::paint_bar(
                        p,
                        egui::Rect::from_min_size(
                            egui::pos2(rect.left() + GUTTER_W, y - 0.5),
                            egui::vec2(rect.width() - GUTTER_W, 1.0),
                        ),
                        egui::Color32::from_rgba_unmultiplied(
                            pal.accent.r(),
                            pal.accent.g(),
                            pal.accent.b(),
                            120,
                        ),
                    );
                    for (di, day) in days.iter().enumerate() {
                        if *day == today {
                            let x = rect.left() + GUTTER_W + di as f32 * col_w;
                            crate::components::paint_bar(
                                p,
                                egui::Rect::from_min_size(
                                    egui::pos2(x, y - 1.0),
                                    egui::vec2(col_w, 2.0),
                                ),
                                pal.accent,
                            );
                            p.circle_filled(egui::pos2(x + 3.0, y), 3.0, pal.accent);
                        }
                    }
                    // Time pill in the gutter, today-disc colours
                    // (measured text pairing); HH:MM without the
                    // suffix so caption text fits the gutter.
                    let (disc_fill, disc_text) = color::today_disc(pal.dark);
                    let pill = egui::Rect::from_min_size(
                        egui::pos2(rect.left() + 2.0, y - tokens::S5 / 2.0),
                        egui::vec2(GUTTER_W - 6.0, tokens::S5),
                    );
                    p.rect_filled(pill, tokens::S5 / 2.0, disc_fill);
                    let now_label = fmt_minutes(now_min as i64);
                    let now_label = now_label
                        .trim_end_matches(" AM")
                        .trim_end_matches(" PM");
                    p.text(
                        pill.center(),
                        egui::Align2::CENTER_CENTER,
                        now_label,
                        tokens::TYPE_CAPTION.font_id(),
                        disc_text,
                    );
                }
                // Timed events.
                for (di, day) in days.iter().enumerate() {
                    let iso = iso_of(*day);
                    let x0 = rect.left() + GUTTER_W + di as f32 * col_w;
                    for (ev, s, e, lane, lanes) in layout_day(&self.cal_events, &iso) {
                        let lw = col_w / lanes as f32;
                        let mut r = egui::Rect::from_min_size(
                            egui::pos2(
                                x0 + lane as f32 * lw + 2.0,
                                rect.top() + s as f32 / 60.0 * HOUR_H + 1.0,
                            ),
                            egui::vec2(lw - 4.0, (((e - s) as f32 / 60.0) * HOUR_H - 2.0).max(20.0)),
                        );
                        let is_dragged = drag_id.as_deref() == Some(ev.id.as_str());
                        let mut day_delta = 0i64;
                        let mut min_delta = 0i64;
                        if is_dragged {
                            if let Some(d) = &drag {
                                day_delta = (d.acc.x / col_w).round() as i64;
                                min_delta = (((d.acc.y / HOUR_H) * 60.0) / 30.0).round() as i64 * 30;
                                r = r.translate(egui::vec2(
                                    day_delta as f32 * col_w,
                                    min_delta as f32 / 60.0 * HOUR_H,
                                ));
                            }
                        }
                        let resp = ui.interact(
                            r,
                            egui::Id::new(("cal_ev", &ev.id)),
                            egui::Sense::click_and_drag(),
                        );
                        if resp.drag_started() {
                            drag = Some(CalDrag { id: ev.id.clone(), acc: egui::Vec2::ZERO });
                        }
                        if resp.dragged() && drag_id.as_deref() == Some(ev.id.as_str()) {
                            if let Some(d) = &mut drag {
                                d.acc += resp.drag_delta();
                            }
                        }
                        // Lower-edge resize handle (item 7): the
                        // bottom 8px drags the end time, snapped
                        // to 15 minutes; the preview stretches
                        // the card and its time line live.
                        let handle_h = 8.0_f32.min(r.height() / 3.0);
                        let handle = egui::Rect::from_min_size(
                            egui::pos2(r.left(), r.bottom() - handle_h),
                            egui::vec2(r.width(), handle_h),
                        );
                        let handle_resp = ui.interact(
                            handle,
                            egui::Id::new(("cal_ev_resize", &ev.id)),
                            egui::Sense::click_and_drag(),
                        );
                        if handle_resp.hovered() || handle_resp.dragged() {
                            ui.ctx()
                                .set_cursor_icon(egui::CursorIcon::ResizeVertical);
                        }
                        if handle_resp.drag_started() {
                            resize = Some(CalDrag {
                                id: ev.id.clone(),
                                acc: egui::Vec2::ZERO,
                            });
                            // A resize is not a move.
                            if drag_id.as_deref() == Some(ev.id.as_str()) {
                                drag = None;
                            }
                        }
                        let is_resizing = resize_id.as_deref() == Some(ev.id.as_str())
                            || (handle_resp.dragged()
                                && resize.as_ref().map(|d| d.id.as_str())
                                    == Some(ev.id.as_str()));
                        if handle_resp.dragged() && is_resizing {
                            if let Some(d) = &mut resize {
                                d.acc += handle_resp.drag_delta();
                            }
                        }
                        let mut shown_end = e;
                        if is_resizing {
                            if let Some(d) = &resize {
                                shown_end = resize_end(s, e, d.acc.y);
                                r.set_bottom(
                                    rect.top() + shown_end as f32 / 60.0 * HOUR_H - 1.0,
                                );
                            }
                        }
                        // QA hook: SUTRA_QA_RESIZE_MIN=<minutes>
                        // commits that resize on the first timed
                        // event today, once (before/after proof
                        // on copied QA data).
                        if iso == iso_of(today) {
                            if let Ok(v) = std::env::var("SUTRA_QA_RESIZE_MIN") {
                                let done_id = egui::Id::new("qa_resize_done");
                                if !ui.ctx().data(|d| {
                                    d.get_temp::<bool>(done_id).unwrap_or(false)
                                }) {
                                    if let Ok(mins) = v.parse::<i64>() {
                                        ui.ctx().data_mut(|d| {
                                            d.insert_temp(done_id, true)
                                        });
                                        actions.push(CalAction::ResizeCommit {
                                            id: ev.id.clone(),
                                            new_end: e + mins,
                                        });
                                    }
                                }
                            }
                        }
                        // Past events are dimmed toward the surface
                        // so the eye lands on what's ahead.
                        let past = iso.as_str() < iso_of(today).as_str()
                            || (iso.as_str() == iso_of(today).as_str()
                                && (e as f32) <= now_min);
                        let tint = cat_tint(&pal, &ev.category, ev.color.as_deref());
                        let tint = if past { blend(tint, pal.surface, 0.5) } else { tint };
                        // Past dimming is carried by the tint;
                        // text stays at text-2 (muted on these
                        // tints measures under 4.5:1).
                        let title_color = if past { pal.secondary } else { pal.text };
                        if is_dragged || is_resizing {
                            crate::components::paint_focus_glow(
                                p,
                                r,
                                tokens::RADIUS_CONTROL,
                                pal.accent,
                            );
                        }
                        p.rect_filled(r, tokens::RADIUS_CONTROL, tint);
                        if is_dragged || is_resizing {
                            crate::components::paint_focus_wash(
                                p,
                                r,
                                tokens::RADIUS_CONTROL,
                                pal.accent,
                            );
                        }
                        // Edge in a deeper shade of the event's own
                        // category tint (not a uniform accent bar).
                        p.rect_filled(
                            egui::Rect::from_min_size(r.min, egui::vec2(3.0, r.height())),
                            2.0,
                            blend(tint, pal.text, 0.22),
                        );
                        // Title truncates with a real ellipsis at
                        // the card's width (the old char-count
                        // cut wrapped the ellipsis onto its own
                        // line); the time line is painted under
                        // it when the card is tall enough.
                        let show_time =
                            r.height() >= 36.0 && lanes == 1 && r.width() >= 64.0;
                        let mut job = egui::text::LayoutJob::default();
                        job.append(
                            &ev.title,
                            0.0,
                            egui::TextFormat {
                                font_id: tokens::TYPE_CAPTION.font_id(),
                                line_height: Some(tokens::TYPE_CAPTION.line_height),
                                color: title_color,
                                ..Default::default()
                            },
                        );
                        // A card too narrow for one word lays
                        // out unwrapped and clips, rather than
                        // breaking the word across rows.
                        job.wrap.max_width = if r.width() < 72.0 {
                            240.0
                        } else {
                            r.width() - tokens::S3
                        };
                        job.wrap.max_rows = if show_time || r.height() < 36.0 {
                            1
                        } else {
                            2
                        };
                        job.wrap.overflow_character = Some('…');
                        job.wrap.break_anywhere = false;
                        let galley = ui.fonts(|f| f.layout_job(job));
                        // Clip inside the card: a word wider
                        // than a very narrow card must not wrap
                        // mid-word onto a second line.
                        p.with_clip_rect(r.shrink(2.0)).galley(
                            r.min + egui::vec2(tokens::S2, tokens::S1),
                            galley,
                            pal.text,
                        );
                        if show_time {
                            p.text(
                                r.min + egui::vec2(
                                    tokens::S2,
                                    tokens::S1 + tokens::TYPE_CAPTION.line_height,
                                ),
                                egui::Align2::LEFT_TOP,
                                {
                                    let (a, b) =
                                        (fmt_minutes(s), fmt_minutes(shown_end));
                                    if r.width() < 128.0 {
                                        // "3:00–4:00 PM": drop the
                                        // repeated suffix so the
                                        // line stays inside the card.
                                        let a_short = a
                                            .trim_end_matches(" AM")
                                            .trim_end_matches(" PM");
                                        format!("{a_short}–{b}")
                                    } else {
                                        format!("{a} – {b}")
                                    }
                                },
                                tokens::TYPE_CAPTION.font_id(),
                                pal.secondary,
                            );
                        }
                        // Resize grip: a short centred filled
                        // bar on the lower edge, on hover/drag.
                        if handle_resp.hovered() || is_resizing {
                            crate::components::paint_bar(
                                p,
                                egui::Rect::from_min_size(
                                    egui::pos2(r.center().x - 12.0, r.bottom() - 4.0),
                                    egui::vec2(24.0, 2.0),
                                ),
                                pal.secondary,
                            );
                        }
                        resp.clone().on_hover_text(format!(
                            "{}\n{} – {}",
                            ev.title,
                            fmt_minutes(s),
                            fmt_minutes(shown_end)
                        ));
                        if handle_resp.drag_stopped() && is_resizing {
                            actions.push(CalAction::ResizeCommit {
                                id: ev.id.clone(),
                                new_end: shown_end,
                            });
                            resize = None;
                        } else if resp.drag_stopped() && is_dragged && !is_resizing {
                            actions.push(CalAction::CommitDrag {
                                id: ev.id.clone(),
                                day_delta,
                                min_delta,
                            });
                            drag = None;
                        } else if resp.clicked() && !handle_resp.hovered() {
                            actions.push(CalAction::OpenEvent(ev.clone()));
                        }
                    }
                }
            });
        if self.cal_scroll_pending {
            // B6: on open, scroll so the now-line sits about
            // one third from the top (was a fixed 6:30 offset,
            // which left the now-label cut at the bottom later
            // in the day).
            let now_secs = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let now_min = (((now_secs + 20_700) % 86_400) / 60) as f32;
            if out.inner_rect.height() > 100.0 {
                let mut state = out.state;
                state.offset.y = now_scroll_offset(now_min, out.inner_rect.height());
                state.store(ui.ctx(), out.id);
                self.cal_scroll_pending = false;
                // The stored offset applies next frame; ask
                // for that frame, or an idle app keeps showing
                // the unscrolled (12 AM) grid until input.
                ui.ctx().request_repaint();
            }
        }
        self.cal_drag = drag;
        self.cal_resize = resize;

        // ---- apply actions ----
        if let Some(day) = goto_day {
            self.cal_anchor = day;
            self.cal_mode = 2;
            self.cal_scroll_pending = true;
            self.layout_dirty = true;
            self.reload_cal_events(false);
        }
        for action in actions {
            match action {
                CalAction::OpenEvent(ev) => self.open_event_edit(&ev),
                CalAction::OpenTask(id) => self.open_card_detail(&id),
                CalAction::DeleteTask(id, title) => {
                    self.pending_delete_todo = Some((id, title));
                }
                CalAction::RescheduleTask { id, day_delta } => {
                    if day_delta != 0 {
                        if let Some(t) = self.tasks.iter().find(|t| t.id == id).cloned() {
                            if let Some(due) = t.due_date.as_deref().and_then(parse_ad) {
                                let new_due = iso_of(add_days(due, day_delta));
                                if let Some(db) = &self.db {
                                    let _ = db.set_task_due_date(&id, Some(&new_due));
                                }
                                self.reload_tasks();
                                self.reload_board();
                            }
                        }
                    }
                }
                CalAction::CreateAt(day, mins) => self.open_event_new(day, Some(mins.clamp(0, 1380))),
                CalAction::CommitDrag { id, day_delta, min_delta } => {
                    self.commit_event_drag(&id, day_delta, min_delta);
                }
                CalAction::ResizeCommit { id, new_end } => {
                    self.commit_event_resize(&id, new_end);
                }
            }
        }
    }

    fn commit_event_drag(&mut self, id: &str, day_delta: i64, min_delta: i64) {
        if day_delta == 0 && min_delta == 0 {
            return;
        }
        let Some(ev) = self.cal_events.iter().find(|e| e.id == id).cloned() else {
            return;
        };
        let (Some(sd), Some(ed)) = (parse_ad(&ev.start_date), parse_ad(&ev.end_date)) else {
            return;
        };
        let new_start = iso_of(add_days(sd, day_delta));
        let new_end = iso_of(add_days(ed, day_delta));
        let (sm, em) = if ev.start_date == ev.end_date {
            match (ev.start_minutes, ev.end_minutes) {
                (Some(s), Some(e)) => {
                    let dur = (e - s).max(15);
                    let ns = (s + min_delta).clamp(0, 1440 - dur);
                    (Some(ns), Some(ns + dur))
                }
                other => other,
            }
        } else {
            (ev.start_minutes, ev.end_minutes)
        };
        if let Some(db) = &self.db {
            if db
                .update_event(
                    &ev.id, &ev.title, &ev.description, &new_start, &new_end, sm, em,
                    &ev.category, ev.color.as_deref(), ev.location.as_deref(),
                )
                .is_ok()
            {
                self.reload_events();
                self.reload_cal_events(true);
            }
        }
    }
}

impl SutraApp {
    /// Persist a lower-edge resize (item 7) and offer Undo
    /// through the shared Part 6 undo stack.
    fn commit_event_resize(&mut self, id: &str, new_end: i64) {
        let Some(ev) = self.cal_events.iter().find(|e| e.id == id).cloned() else {
            return;
        };
        let (Some(start), Some(old_end)) = (ev.start_minutes, ev.end_minutes) else {
            return;
        };
        let new_end = new_end.clamp(start + 15, 1440);
        if new_end == old_end {
            return;
        }
        if let Some(db) = &self.db {
            if db
                .update_event(
                    &ev.id,
                    &ev.title,
                    &ev.description,
                    &ev.start_date,
                    &ev.end_date,
                    ev.start_minutes,
                    Some(new_end),
                    &ev.category,
                    ev.color.as_deref(),
                    ev.location.as_deref(),
                )
                .is_ok()
            {
                self.push_undo(crate::manage::UndoAction::RestoreEventTimes {
                    ev: ev.clone(),
                    label: format!("Resized event “{}”", ev.title),
                });
                self.reload_events();
                self.reload_cal_events(true);
            }
        }
    }

    pub fn open_event_new(&mut self, day: AdDate, start_min: Option<i64>) {
        self.ev_open = true;
        self.ev_id = None;
        self.ev_title = String::new();
        self.ev_desc = String::new();
        self.ev_ad_start = iso_of(day);
        self.ev_ad_end = iso_of(day);
        self.ev_bs_start = bs_of(day).map(bs_iso).unwrap_or_default();
        self.ev_bs_end = self.ev_bs_start.clone();
        self.ev_all_day = start_min.is_none();
        let s = start_min.unwrap_or(540);
        self.ev_start_time = fmt_minutes(s);
        self.ev_end_time = fmt_minutes(s + 60);
        self.ev_category = "personal".to_string();
        self.ev_location = String::new();
        self.ev_err = None;
        self.ev_delete_armed = false;
        self.ev_time_picker = None;
        if matches!(
            self.card_picker.map(|p| p.field),
            Some(crate::app::DateField::EventStart | crate::app::DateField::EventEnd)
        ) {
            self.card_picker = None;
        }
    }

    pub fn open_event_edit(&mut self, ev: &EventRow) {
        self.ev_open = true;
        self.ev_id = Some(ev.id.clone());
        self.ev_title = ev.title.clone();
        self.ev_desc = ev.description.clone();
        self.ev_ad_start = ev.start_date.clone();
        self.ev_ad_end = ev.end_date.clone();
        self.ev_bs_start = parse_ad(&ev.start_date).and_then(bs_of).map(bs_iso).unwrap_or_default();
        self.ev_bs_end = parse_ad(&ev.end_date).and_then(bs_of).map(bs_iso).unwrap_or_default();
        self.ev_all_day = ev.start_minutes.is_none();
        self.ev_start_time = ev.start_minutes.map(fmt_minutes).unwrap_or_else(|| "9:00 AM".into());
        self.ev_end_time = ev.end_minutes.map(fmt_minutes).unwrap_or_else(|| "10:00 AM".into());
        self.ev_category = ev.category.clone();
        self.ev_location = ev.location.clone().unwrap_or_default();
        self.ev_err = None;
        self.ev_delete_armed = false;
        self.ev_time_picker = None;
        if matches!(
            self.card_picker.map(|p| p.field),
            Some(crate::app::DateField::EventStart | crate::app::DateField::EventEnd)
        ) {
            self.card_picker = None;
        }
    }

    /// One event-editor date column (item 6): typed AD field
    /// plus a calendar button opening the shared date
    /// picker, typed BS field under it. Both stay in sync;
    /// typing remains possible in either.
    fn event_date_column(&mut self, ui: &mut egui::Ui, pal: &Palette, is_start: bool) {
        let (ad_label, bs_label, field) = if is_start {
            ("Start · AD", "Start · BS", crate::app::DateField::EventStart)
        } else {
            ("End · AD", "End · BS", crate::app::DateField::EventEnd)
        };
        ui.vertical(|ui| {
            ui.label(
                RichText::new(ad_label)
                    .size(tokens::TYPE_CAPTION.size)
                    .color(pal.secondary),
            );
            let mut anchor = None;
            let mut toggle = false;
            let mut ad_changed = false;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = tokens::S2;
                let buf = if is_start {
                    &mut self.ev_ad_start
                } else {
                    &mut self.ev_ad_end
                };
                let r = components::text_input(ui, pal, buf, "YYYY-MM-DD", 150.0);
                ad_changed = r.changed();
                anchor = Some(r.rect);
                let btn = components::icon_button(
                    ui,
                    pal,
                    crate::icons::Icon::Calendar,
                    "Pick a date (BS and AD)",
                );
                if btn.clicked() {
                    toggle = true;
                }
                if let Some(a) = anchor {
                    anchor = Some(a.union(btn.rect));
                }
                // QA hook: SUTRA_QA_EVENT_PICKER=date opens the
                // start-date picker once (screenshots).
                if is_start
                    && std::env::var("SUTRA_QA_EVENT_PICKER").as_deref() == Ok("date")
                    && self.card_picker.is_none()
                {
                    let done_id = egui::Id::new("qa_event_date_picker");
                    if !ui.ctx().data(|d| d.get_temp::<bool>(done_id).unwrap_or(false)) {
                        ui.ctx().data_mut(|d| d.insert_temp(done_id, true));
                        toggle = true;
                    }
                }
            });
            if ad_changed {
                let ad_text = if is_start {
                    self.ev_ad_start.clone()
                } else {
                    self.ev_ad_end.clone()
                };
                if let Some(bs) = parse_ad(&ad_text).and_then(bs_of) {
                    if is_start {
                        self.ev_bs_start = bs_iso(bs);
                    } else {
                        self.ev_bs_end = bs_iso(bs);
                    }
                }
            }
            if toggle {
                if matches!(&self.card_picker, Some(p) if p.field == field) {
                    self.card_picker = None;
                } else if let Some(anchor) = anchor {
                    let buf = if is_start { &self.ev_ad_start } else { &self.ev_ad_end };
                    let shown = parse_ad(buf).unwrap_or_else(today_ad);
                    let shown_bs = bs_of(shown).unwrap_or(BsDate {
                        year: 2083,
                        month: 1,
                        day: 1,
                    });
                    self.card_picker = Some(crate::app::DatePicker {
                        field,
                        year: shown.year,
                        month: shown.month,
                        bs_year: shown_bs.year,
                        bs_month: shown_bs.month,
                        anchor,
                    });
                    self.ev_time_picker = None;
                }
            } else if let Some(p) = &mut self.card_picker {
                if p.field == field {
                    if let Some(anchor) = anchor {
                        p.anchor = anchor;
                    }
                }
            }
            ui.label(
                RichText::new(bs_label)
                    .size(tokens::TYPE_CAPTION.size)
                    .color(pal.secondary),
            );
            let buf = if is_start {
                &mut self.ev_bs_start
            } else {
                &mut self.ev_bs_end
            };
            let r = components::text_input(ui, pal, buf, "YYYY-MM-DD", 150.0);
            if r.changed() {
                let bs_text = if is_start {
                    self.ev_bs_start.clone()
                } else {
                    self.ev_bs_end.clone()
                };
                if let Some(bs) = parse_ad(&bs_text) {
                    if let Ok(ad) = bs_to_ad(BsDate {
                        year: bs.year,
                        month: bs.month,
                        day: bs.day,
                    }) {
                        if is_start {
                            self.ev_ad_start = iso_of(ad);
                        } else {
                            self.ev_ad_end = iso_of(ad);
                        }
                    }
                }
            }
        });
    }

    /// One event-editor time field (item 6): typed time plus
    /// a clock button opening a half-hour list. Typing
    /// remains possible; picking writes the same text field.
    fn event_time_column(&mut self, ui: &mut egui::Ui, pal: &Palette, is_start: bool) {
        ui.vertical(|ui| {
            ui.label(
                RichText::new(if is_start { "Start time" } else { "End time" })
                    .size(tokens::TYPE_CAPTION.size)
                    .color(pal.secondary),
            );
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = tokens::S2;
                let buf = if is_start {
                    &mut self.ev_start_time
                } else {
                    &mut self.ev_end_time
                };
                components::text_input(ui, pal, buf, "HH:MM", 110.0);
                let btn = components::icon_button(
                    ui,
                    pal,
                    crate::icons::Icon::Clock,
                    "Pick a time",
                );
                let mut toggle = btn.clicked();
                if is_start
                    && std::env::var("SUTRA_QA_EVENT_PICKER").as_deref() == Ok("time")
                    && self.ev_time_picker.is_none()
                {
                    let done_id = egui::Id::new("qa_event_time_picker");
                    if !ui.ctx().data(|d| d.get_temp::<bool>(done_id).unwrap_or(false)) {
                        ui.ctx().data_mut(|d| d.insert_temp(done_id, true));
                        toggle = true;
                    }
                }
                if toggle {
                    if matches!(self.ev_time_picker, Some((s, _)) if s == is_start) {
                        self.ev_time_picker = None;
                    } else {
                        self.ev_time_picker = Some((is_start, btn.rect));
                        if matches!(
                            self.card_picker.map(|p| p.field),
                            Some(
                                crate::app::DateField::EventStart
                                    | crate::app::DateField::EventEnd
                            )
                        ) {
                            self.card_picker = None;
                        }
                    }
                } else if let Some((s, anchor)) = &mut self.ev_time_picker {
                    if *s == is_start {
                        *anchor = btn.rect;
                    }
                }
            });
        });
    }

    /// Time-picker list for the event editor: every half
    /// hour, current value marked, scrolls inside itself.
    fn event_time_picker_ui(&mut self, ctx: &egui::Context) {
        let Some((is_start, anchor)) = self.ev_time_picker else {
            return;
        };
        let pal = self.pal();
        let screen = ctx.screen_rect();
        let width = 160.0;
        let height = 288.0;
        let x = anchor
            .left()
            .clamp(screen.left() + tokens::S2, (screen.right() - width - tokens::S2).max(screen.left() + tokens::S2));
        let mut y = anchor.bottom() + tokens::S1;
        if y + height > screen.bottom() - tokens::S2 {
            y = (anchor.top() - height - tokens::S1).max(screen.top() + tokens::S2);
        }
        let rect = egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(width, height));
        let current = parse_time(if is_start {
            &self.ev_start_time
        } else {
            &self.ev_end_time
        });
        let mut pick: Option<i64> = None;
        egui::Area::new(egui::Id::new("event_time_picker"))
            .order(egui::Order::Foreground)
            .fixed_pos(rect.min)
            .show(ctx, |ui| {
                crate::popup::popup_frame(ui, &pal, egui::Margin::same(tokens::S2), |ui, pal| {
                        ui.set_width(width - tokens::S2 * 2.0);
                        ui.set_height(height - tokens::S2 * 2.0);
                        let list_out = egui::ScrollArea::vertical()
                            .id_salt("event_time_list")
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                for step in 0..48i64 {
                                    let mins = step * 30;
                                    let selected = current == Some(mins);
                                    let label = fmt_minutes(mins);
                                    let (row, resp) = ui.allocate_exact_size(
                                        egui::vec2(ui.available_width(), tokens::CONTROL_H),
                                        egui::Sense::click(),
                                    );
                                    if selected {
                                        ui.painter().rect_filled(
                                            row,
                                            tokens::RADIUS_CONTROL,
                                            pal.accent_bg,
                                        );
                                    } else if resp.hovered() {
                                        ui.painter().rect_filled(
                                            row,
                                            tokens::RADIUS_CONTROL,
                                            pal.hover,
                                        );
                                    }
                                    crate::icons::paint(
                                        ui.painter(),
                                        crate::icons::Icon::Clock,
                                        egui::Rect::from_center_size(
                                            egui::pos2(
                                                row.left()
                                                    + tokens::S2
                                                    + tokens::ICON_SM / 2.0,
                                                row.center().y,
                                            ),
                                            egui::vec2(
                                                tokens::ICON_SM,
                                                tokens::ICON_SM,
                                            ),
                                        ),
                                        pal.secondary,
                                    );
                                    ui.painter().text(
                                        egui::pos2(
                                            row.left()
                                                + tokens::S2
                                                + tokens::ICON_SM
                                                + tokens::S2,
                                            row.center().y,
                                        ),
                                        egui::Align2::LEFT_CENTER,
                                        label,
                                        tokens::TYPE_UI.font_id(),
                                        pal.text,
                                    );
                                    if selected {
                                        crate::icons::paint(
                                            ui.painter(),
                                            crate::icons::Icon::Check,
                                            egui::Rect::from_center_size(
                                                egui::pos2(
                                                    row.right()
                                                        - tokens::S2
                                                        - tokens::ICON_SM / 2.0,
                                                    row.center().y,
                                                ),
                                                egui::vec2(
                                                    tokens::ICON_SM,
                                                    tokens::ICON_SM,
                                                ),
                                            ),
                                            pal.accent,
                                        );
                                    }
                                    if resp.clicked() {
                                        pick = Some(mins);
                                    }
                                }
                            });
                        // Open scrolled to the current value,
                        // once per opening (not every frame, or
                        // the user could not scroll away).
                        let scroll_key = egui::Id::new("event_time_scrolled");
                        let want = (is_start, current.unwrap_or(-1));
                        if ui.ctx().data(|d| d.get_temp::<(bool, i64)>(scroll_key))
                            != Some(want)
                        {
                            ui.ctx().data_mut(|d| d.insert_temp(scroll_key, want));
                            if let Some(cur) = current {
                                let mut state = list_out.state;
                                state.offset.y =
                                    ((cur / 30) as f32 * tokens::CONTROL_H - 64.0).max(0.0);
                                state.store(ui.ctx(), list_out.id);
                                ui.ctx().request_repaint();
                            }
                        }
                    });
            });
        if let Some(mins) = pick {
            if is_start {
                self.ev_start_time = fmt_minutes(mins);
            } else {
                self.ev_end_time = fmt_minutes(mins);
            }
            self.ev_time_picker = None;
            return;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.ev_time_picker = None;
            return;
        }
        if ctx.input(|i| i.pointer.any_pressed()) {
            if let Some(pos) = ctx.input(|i| i.pointer.interact_pos()) {
                if !rect.contains(pos) && !anchor.contains(pos) {
                    self.ev_time_picker = None;
                }
            }
        }
    }

    fn ev_save(&mut self) -> Result<(), String> {
        let title = self.ev_title.trim().to_string();
        if title.is_empty() {
            return Err("Give the event a title.".into());
        }
        let start = parse_ad(&self.ev_ad_start)
            .or_else(|| parse_ad(&self.ev_bs_start).and_then(|bs| {
                bs_to_ad(BsDate { year: bs.year, month: bs.month, day: bs.day }).ok()
            }))
            .ok_or("The start date isn't a valid AD or BS date (YYYY-MM-DD).")?;
        let end = parse_ad(&self.ev_ad_end)
            .or_else(|| parse_ad(&self.ev_bs_end).and_then(|bs| {
                bs_to_ad(BsDate { year: bs.year, month: bs.month, day: bs.day }).ok()
            }))
            .ok_or("The end date isn't a valid AD or BS date (YYYY-MM-DD).")?;
        let start_days = crate::schedule::days_from_civil(start.year, start.month, start.day);
        let end_days = crate::schedule::days_from_civil(end.year, end.month, end.day);
        if end_days < start_days {
            return Err("The end date is before the start date.".into());
        }
        let (sm, em) = if self.ev_all_day {
            (None, None)
        } else {
            let s = parse_time(&self.ev_start_time)
                .ok_or("The start time isn't valid (e.g. 9:30 AM).")?;
            let mut e = parse_time(&self.ev_end_time)
                .ok_or("The end time isn't valid (e.g. 10:30 AM).")?;
            if end_days == start_days && e <= s {
                return Err("The end time must be after the start time.".into());
            }
            if e <= s {
                e = s + 60;
            }
            (Some(s), Some(e))
        };
        let location = {
            let l = self.ev_location.trim();
            if l.is_empty() { None } else { Some(l.to_string()) }
        };
        let Some(db) = &self.db else {
            return Err("Database unavailable.".into());
        };
        let result = match &self.ev_id {
            Some(id) => db.update_event(
                id, &title, &self.ev_desc, &iso_of(start), &iso_of(end), sm, em,
                &self.ev_category, Some(self.ev_category.as_str()), location.as_deref(),
            ),
            None => db.create_event_full(
                &self.workspace_id, &title, &self.ev_desc, &iso_of(start), &iso_of(end),
                sm, em, &self.ev_category, Some(self.ev_category.as_str()), location.as_deref(),
            ).map(|_| ()),
        };
        result.map_err(|e| e.to_string())?;
        self.ev_open = false;
        self.reload_events();
        self.reload_cal_events(true);
        Ok(())
    }

    pub fn event_editor_window(&mut self, ctx: &egui::Context) {
        let pal = self.pal();
        let mut open = self.ev_open;
        let mut do_save = false;
        let mut do_delete = false;
        let mut do_duplicate = false;
        let editing = self.ev_id.is_some();

        let (fade, rise) = crate::motion::popup_t(ctx, egui::Id::new("event_editor"));
        crate::popup::scrim(ctx, "event_editor_scrim", (115.0 * fade) as u8);
        egui::Window::new("")
            .id(egui::Id::new("event_editor"))
            .order(egui::Order::Foreground)
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, rise))
            .fixed_size(egui::vec2(500.0, 600.0))
            .frame(egui::Frame::none())
            .show(ctx, |ui| {
                ui.set_opacity(fade);
                crate::popup::popup_frame(ui, &pal, egui::Margin::same(tokens::S6), |ui, pal| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(if editing { "Event" } else { "New event" })
                            .size(tokens::TYPE_H3.size)
                            .strong()
                            .color(pal.text),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if components::icon_button(ui, &pal, crate::icons::Icon::X, "Close").clicked() {
                            open = false;
                        }
                    });
                });
                ui.add_space(tokens::S2);
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.ev_title)
                            .hint_text("Event title")
                            .desired_width(f32::INFINITY)
                            .font(egui::TextStyle::Heading),
                    );
                    ui.add_space(tokens::S2);
                    if components::checkbox(ui, &pal, self.ev_all_day, "All-day") {
                        self.ev_all_day = !self.ev_all_day;
                    }
                    ui.add_space(tokens::S2);

                    // Dates: typed AD + BS fields kept in sync
                    // both ways, calendar button opens the
                    // shared date picker (item 6).
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = tokens::S4;
                        self.event_date_column(ui, &pal, true);
                        self.event_date_column(ui, &pal, false);
                    });
                    ui.add_space(tokens::S2);

                    if !self.ev_all_day {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = tokens::S3;
                            self.event_time_column(ui, &pal, true);
                            self.event_time_column(ui, &pal, false);
                        });
                        ui.add_space(tokens::S2);
                    }

                    ui.label(RichText::new("Category · This device only").size(tokens::TYPE_CAPTION.size).color(pal.secondary));
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(tokens::CONTROL_GAP, tokens::CONTROL_GAP);
                        let cats: Vec<(String, String, Option<String>)> = self
                            .db
                            .as_ref()
                            .and_then(|db| db.list_labels("category").ok())
                            .map(|ls| ls.iter().map(|l| (l.name.clone(), l.name.clone(), l.color.clone())).collect())
                            .filter(|v: &Vec<(String, String, Option<String>)>| !v.is_empty())
                            .unwrap_or_else(|| CATEGORIES.iter().map(|(k, l)| (k.to_string(), l.to_string(), None)).collect());
                        for (key, label, colour) in &cats {
                            let selected = &self.ev_category == key;
                            let tint = colour.as_deref().and_then(crate::manage::parse_hex_colour)
                                .unwrap_or_else(|| cat_tint(&pal, key, None));
                            if components::chip_button(ui, &pal, label, selected, Some(tint))
                                .clicked()
                            {
                                self.ev_category = key.clone();
                            }
                        }
                    });
                    ui.add_space(tokens::S2);

                    ui.label(RichText::new("Location").size(tokens::TYPE_CAPTION.size).color(pal.secondary));
                    components::text_input(
                        ui,
                        &pal,
                        &mut self.ev_location,
                        "Location",
                        f32::INFINITY,
                    );
                    ui.add_space(tokens::S2);
                    ui.label(RichText::new("Notes").size(tokens::TYPE_CAPTION.size).color(pal.secondary));
                    ui.add(
                        egui::TextEdit::multiline(&mut self.ev_desc)
                            .desired_width(f32::INFINITY)
                            .desired_rows(3),
                    );

                    if let Some(err) = &self.ev_err {
                        ui.add_space(tokens::S2);
                        ui.label(
                            RichText::new(err.clone())
                                .size(tokens::TYPE_CAPTION.size)
                                .color(pal.error),
                        );
                    }
                    ui.add_space(tokens::S3);
                    ui.horizontal(|ui| {
                        if editing {
                            let label = if self.ev_delete_armed { "Confirm delete" } else { "Delete" };
                            if components::secondary_button(ui, &pal, label).clicked() {
                                if self.ev_delete_armed {
                                    do_delete = true;
                                } else {
                                    self.ev_delete_armed = true;
                                }
                            }
                        }
                        if editing && components::secondary_button(ui, &pal, "Duplicate").clicked() {
                            do_duplicate = true;
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if components::primary_button(ui, &pal, "Save").clicked() {
                                do_save = true;
                            }
                            if components::secondary_button(ui, &pal, "Cancel").clicked() {
                                open = false;
                            }
                        });
                    });
                });
                });
            });

        self.ev_open = open;
        if self.ev_open {
            self.event_time_picker_ui(ctx);
        } else {
            self.ev_time_picker = None;
            if matches!(
                self.card_picker.map(|p| p.field),
                Some(crate::app::DateField::EventStart | crate::app::DateField::EventEnd)
            ) {
                self.card_picker = None;
            }
        }
        if do_duplicate {
            if let (Some(db), Some(id)) = (&self.db, &self.ev_id.clone()) {
                if let Ok(copy) = db.duplicate_event(id) {
                    self.reload_events();
                    self.reload_cal_events(true);
                    self.push_undo(crate::manage::UndoAction::TrashEvent {
                        id: copy,
                        label: format!("Duplicated event “{}”", self.ev_title),
                    });
                }
            }
        }
        if do_delete {
            if let (Some(db), Some(id)) = (&self.db, &self.ev_id.clone()) {
                if db.delete_event(id).is_ok() {
                    self.ev_open = false;
                    self.reload_events();
                    self.reload_cal_events(true);
                    self.push_undo(crate::manage::UndoAction::RestoreTrashDb {
                        kind: "event".into(),
                        id: id.clone(),
                        label: format!("Deleted event “{}”", self.ev_title),
                    });
                }
            }
        }
        if do_save {
            if let Err(e) = self.ev_save() {
                self.ev_err = Some(e);
                self.ev_open = true;
            }
        }
    }
}
