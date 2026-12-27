//! Right side: a stack of panels (Today / Calendar / To Do / Focus
//! Timer) toggled from the icon row on top. Pressing an icon stacks
//! that panel on top of the others (or removes it if already shown);
//! panel headers drag to reorder, and the detach icon floats a panel
//! as its own window that can be placed anywhere and re-docked.
//! Board / Tasks icons after the separator open those centre views.
//! Panels render the same task/event data as the centre; nothing here
//! owns separate records. The timer keeps running while panels are
//! closed or detached (state lives in the app, not the widget).

use std::collections::HashSet;

use eframe::egui::{self, RichText, Stroke};
use sutra_core::calendar::{bs_to_ad, format_bs_en, BsDate};

use crate::app::{SidePanelKind, SutraApp, TabView};
use crate::tokens;
use crate::calendar::{self, today_ad};
use crate::components;
use crate::icons::Icon;
use crate::pomodoro::{Mode, Pomodoro};
use crate::theme::Palette;

const WEEKDAYS: [&str; 7] = [
    "Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday",
];

/// Display data precomputed once per frame so panel closures never
/// fight borrows with `&mut self`.
struct PanelData {
    marked: HashSet<(i32, u32, u32)>,
    selected_iso: String,
    due_tasks: Vec<(String, String, bool, Option<String>)>,
    anytime: Vec<(String, String, bool, Option<String>)>,
    today_tasks: Vec<(String, String, bool, Option<String>)>,
    today_iso: String,
    today_events: Vec<String>,
    weekday: &'static str,
    today_weekday: &'static str,
    timer_frac: f32,
}

/// How the Calendar panel lays out this frame (Part A A1):
/// one week or full month, the day-cell height the height
/// budget allows, an optional grid cap (scroll backstop),
/// and whether the selected-date lines under the grid show.
#[derive(Clone, Copy)]
struct CalLayout {
    one_week: bool,
    cell_h: f32,
    max_grid_h: Option<f32>,
    date_lines: bool,
}

impl CalLayout {
    fn natural(one_week: bool, display: u8) -> Self {
        Self {
            one_week,
            cell_h: calendar::compact_cell_h(display),
            max_grid_h: None,
            date_lines: !one_week,
        }
    }
}

#[derive(Default)]
struct PanelIntents {
    toggles: Vec<(String, bool)>,
    opens: Vec<String>,
    deletes: Vec<(String, String)>,
    add_quick: bool,
    add_today: bool,
    toggle_quick_add: bool,
    toggle_today_add: bool,
    date_clicked: Option<BsDate>,
    go: Option<TabView>,
    go_today_note: bool,
    toggle_panel: Option<SidePanelKind>,
    fold_panel: Option<SidePanelKind>,
    close_panel: Option<SidePanelKind>,
    detach_panel: Option<SidePanelKind>,
    redock_panel: Option<SidePanelKind>,
    /// (dragged, drop target) — dragged lands above target;
    /// target None = dropped below the stack (move to end).
    reorder: Option<(SidePanelKind, Option<SidePanelKind>)>,
    move_detached: Option<(SidePanelKind, egui::Vec2)>,
    /// Part A (A1): calendar chevron — Some(true) expands to
    /// the full month, Some(false) folds to one week; the
    /// choice is remembered in ui.layout.
    cal_month_choice: Option<bool>,
    detached_pos: Vec<(SidePanelKind, [f32; 2])>,
}

/// One to-do row in a right panel (Part A A2): tick, click
/// to edit, right-click delete (confirmed centrally). The
/// title wraps to two lines with a full-title tooltip. Under
/// a "For <date>" heading the date badge is hidden (the
/// heading already says it); elsewhere (`show_date`) the
/// badge goes on its own line under the title, so overdue
/// still looks overdue here without starving the title.
fn panel_todo_row(
    ui: &mut egui::Ui,
    pal: &Palette,
    today_iso: &str,
    row: &(String, String, bool, Option<String>),
    show_date: bool,
    it: &mut PanelIntents,
) {
    let (id, title, done, due) = row;
    let meta = if show_date {
        due.as_deref().and_then(crate::board::due_label)
    } else {
        None
    };
    let action = components::task_row_panel(
        ui,
        pal,
        id,
        title,
        *done,
        meta.as_deref(),
        crate::centre::due_state(*done, due.as_deref(), today_iso),
    );
    if let Some(new_done) = action.toggle {
        it.toggles.push((id.clone(), new_done));
    }
    if action.open {
        it.opens.push(id.clone());
    }
    if action.delete {
        it.deletes.push((id.clone(), title.clone()));
    }
}

/// Height the pinned Focus Timer panel occupies in the right
/// column's bottom zone (Round 3 §2.1): card frame margins +
/// header + segmented control + time/Start/Reset row +
/// progress bar, plus the optional note / session-count
/// lines. Folded, it is just its header. Wrapped (panel under
/// TIMER_WRAP_PANEL_W), Start/Reset take a second row.
pub fn timer_panel_reserve(
    folded: bool,
    wrap: bool,
    has_note: bool,
    has_count: bool,
) -> f32 {
    if folded {
        return 2.0 * tokens::S1 + tokens::CONTROL_H;
    }
    // Exact stack (Part A A1: the old reserve over-held ~30px
    // and starved the To Do list): card frame, header, item
    // spacing, body gap, segmented, spacing + gap, time row,
    // spacing + gap, progress bar.
    let mut h = 2.0 * tokens::S1 // card frame top+bottom
        + tokens::CONTROL_H // header
        + tokens::S1 // item spacing header -> body
        + tokens::S1 // body gap (panel_card)
        + tokens::CONTROL_H // segmented control
        + tokens::S1 + tokens::S1
        + tokens::CONTROL_H // time + Start + Reset row
        + tokens::S1 + tokens::S1
        + 6.0; // progress bar
    if wrap {
        h += tokens::CONTROL_H + tokens::S1;
    }
    if has_note {
        h += tokens::S1 + tokens::TYPE_CAPTION.line_height;
    }
    if has_count {
        h += tokens::S1 + tokens::TYPE_CAPTION.line_height;
    }
    h
}

/// Under 260px of panel width the timer's Start/Reset wrap
/// below the time (Round 3 §2.1); at or above it they share
/// the time's row.
pub fn timer_wraps(panel_width: f32) -> bool {
    panel_width < tokens::TIMER_WRAP_PANEL_W
}

/// Fixed (non-grid) height of the Calendar panel: card frame,
/// panel header, month header row, weekday row, and the date
/// lines when they show. Grid rows add on top of this.
pub fn calendar_fixed_height(header_wraps: bool, date_lines: bool) -> f32 {
    2.0 * tokens::S1 // card frame
        + tokens::CONTROL_H // panel header
        + tokens::S1 // item spacing header -> body
        + tokens::S1 // body gap (panel_card)
        + tokens::CONTROL_H // month header row
        + if header_wraps {
            tokens::CONTROL_H + tokens::S1 // Today on its own row
        } else {
            0.0
        }
        + tokens::S1 // item spacing
        + tokens::S1 // gap under month header
        + tokens::TYPE_CAPTION.line_height // weekday row
        + tokens::S1 // item spacing weekday -> grid
        + if date_lines {
            tokens::S1 + 2.0 * tokens::TYPE_CAPTION.line_height + tokens::S1
        } else {
            0.0
        }
}

/// Estimated height of the Calendar panel at a given cell
/// height. The rendered height is measured for the zone
/// layout itself; this estimate drives the A1 height budget.
#[cfg(test)]
pub fn calendar_panel_height(
    weeks: usize,
    cell_h: f32,
    one_week: bool,
    header_wraps: bool,
    date_lines: bool,
) -> f32 {
    let rows = if one_week { 1 } else { weeks.max(1) } as f32;
    calendar_fixed_height(header_wraps, date_lines)
        + rows * cell_h
        + (rows - 1.0).max(0.0) * tokens::S1 // grid row spacing
}

/// Full month by default at every window height (waa,
/// 2026-12-27, overriding Part A's one-week-under-900
/// default). Only a remembered chevron choice folds the
/// calendar to one week.
pub fn calendar_one_week(choice: Option<bool>) -> bool {
    match choice {
        Some(month) => !month,
        None => false,
    }
}

/// Middle-zone height that shows `rows` fully visible to-do
/// rows at the two-line panel height, under the To Do panel
/// header and its "For <date>" line. With the full month as
/// the default the list simply gets the remaining height;
/// this only sets the one-row floor for very short windows.
pub fn todo_middle_min_height(rows: usize) -> f32 {
    2.0 * tokens::S1 // card frame
        + tokens::CONTROL_H // panel header
        + tokens::S1 // item spacing header -> body
        + tokens::S1 // body gap
        + tokens::TYPE_CAPTION.line_height // "For <date>" line
        + tokens::S1 // item spacing
        + rows as f32 * tokens::PANEL_TODO_ROW_2LINE_H
        + rows.saturating_sub(1) as f32 * tokens::S1 // row spacing
}

/// Smallest day-cell height that stays readable: a 13px day
/// number (BS/AD), or BS over AD stacked (Full).
pub fn calendar_min_cell_h(display: u8) -> f32 {
    if display == 2 {
        30.0
    } else {
        20.0
    }
}

/// Day-cell height for the full month inside
/// `budget_h` of calendar-panel height. Cells shrink from
/// their natural height toward the readable floor before the
/// To Do list may drop below its row floor; if even the floor
/// does not fit, the grid scrolls inside its cap instead
/// (see `calendar_grid_cap`).
pub fn calendar_cell_h_for_budget(
    weeks: usize,
    display: u8,
    header_wraps: bool,
    date_lines: bool,
    budget_h: f32,
) -> f32 {
    let rows = weeks.max(1) as f32;
    let fixed = calendar_fixed_height(header_wraps, date_lines)
        + (rows - 1.0) * tokens::S1;
    let fit = (budget_h - fixed) / rows;
    fit.clamp(
        calendar_min_cell_h(display),
        calendar::compact_cell_h(display),
    )
}

/// Grid-area cap (backstop) so the month can never push the
/// middle zone below `middle_min_h` in a very short window:
/// whatever the cell height, the grid scrolls inside this
/// height. At 768px the cap is above the natural grid, so
/// the whole month shows without scrolling.
pub fn calendar_grid_cap(
    available: f32,
    timer_reserve: f32,
    middle_min_h: f32,
    header_wraps: bool,
    date_lines: bool,
) -> f32 {
    // timer_reserve already includes the gap above the timer;
    // one more gap sits between calendar and middle zone.
    let panel_budget = available
        - timer_reserve
        - tokens::RIGHT_ZONE_GAP
        - middle_min_h;
    (panel_budget - calendar_fixed_height(header_wraps, date_lines)).max(0.0)
}

/// Height of the middle (scrolling) zone once the calendar
/// above it has rendered and the timer reserve below is
/// taken out. Never negative; a very short window squeezes
/// the scroll area, never the timer.
pub fn middle_height(available: f32, timer_reserve: f32) -> f32 {
    (available - timer_reserve).max(0.0)
}

impl SutraApp {
    fn panel_data(&self, ctx: &egui::Context) -> PanelData {
        let selected_iso = self.selected_ad_iso();
        let today = today_ad();
        let today_iso = format!("{:04}-{:02}-{:02}", today.year, today.month, today.day);
        let mut due_tasks: Vec<(String, String, bool, Option<String>)> = self
            .tasks
            .iter()
            .filter(|t| t.due_date.as_deref() == Some(selected_iso.as_str()))
            .map(|t| (t.id.clone(), t.title.clone(), t.status == "done", t.due_date.clone()))
            .collect();
        // Anytime holds a mid-tick row until its slide switch
        // point (§3), like the centre lists.
        let mut anytime: Vec<(String, String, bool, Option<String>)> = self
            .tasks
            .iter()
            .filter(|t| {
                t.due_date.is_none()
                    && (t.status != "done"
                        || crate::motion::tick_holding_from(ctx, &t.id) == Some(false))
            })
            .take(6)
            .map(|t| (t.id.clone(), t.title.clone(), t.status == "done", None))
            .collect();
        let mut today_tasks: Vec<(String, String, bool, Option<String>)> = self
            .tasks
            .iter()
            .filter(|t| t.due_date.as_deref() == Some(today_iso.as_str()))
            .map(|t| (t.id.clone(), t.title.clone(), t.status == "done", t.due_date.clone()))
            .collect();
        // Deleted ghosts fade in their old panel place (§3).
        for (ghost, _) in crate::motion::delete_ghosts(ctx) {
            let row = (ghost.id, ghost.title, ghost.done, ghost.due.clone());
            if ghost.due.as_deref() == Some(selected_iso.as_str()) {
                due_tasks.push(row.clone());
            }
            if ghost.due.as_deref() == Some(today_iso.as_str()) {
                today_tasks.push(row.clone());
            }
            if ghost.due.is_none() && !ghost.done {
                anytime.push(row);
            }
        }
        let today_events = self
            .events
            .iter()
            .filter(|e| e.start_date == today_iso)
            .map(|e| e.title.clone())
            .collect();
        let weekday = sutra_core::calendar::bs_weekday(self.selected_bs)
            .map(|w| WEEKDAYS[w as usize])
            .unwrap_or("");
        let today_weekday = sutra_core::calendar::ad_to_bs(today)
            .ok()
            .and_then(|bs| sutra_core::calendar::bs_weekday(bs).ok())
            .map(|w| WEEKDAYS[w as usize])
            .unwrap_or("");
        let timer_frac = {
            let total = Pomodoro::len_for(self.pomodoro.mode).as_secs_f32();
            let remaining = self.pomodoro.remaining_now().as_secs_f32();
            if total > 0.0 { 1.0 - remaining / total } else { 0.0 }
        };
        PanelData {
            marked: self.marked_days(),
            selected_iso,
            today_iso,
            due_tasks,
            anytime,
            today_tasks,
            today_events,
            weekday,
            today_weekday,
            timer_frac,
        }
    }

    fn panel_open(&self, kind: SidePanelKind) -> bool {
        self.panel_stack.contains(&kind)
            || self.panel_detached.iter().any(|(k, _)| *k == kind)
    }

    pub fn show_right(&mut self, ctx: &egui::Context, shown_width: f32) {
        // Whether the panel shows at all is decided in main.rs
        // (effective_panels: centre minimum, right collapses
        // first, saved width untouched). Width is the saved
        // preference (220–420) driven by the divider drag in
        // app.rs — exact_width, not egui's own panel resize, so
        // drag-to-collapse and the centre cap are exact.
        let pal = self.pal();
        let data = self.panel_data(ctx);
        let active = self.active_view();
        let stack = self.panel_stack.clone();

        let mut collapse = false;
        let mut it = PanelIntents::default();

        egui::SidePanel::right("right_panel")
            .resizable(false)
            // Displayed width: glides between rail and saved
            // width on open/close (main.rs), exact otherwise.
            .exact_width(shown_width)
            .frame(
                egui::Frame::none()
                    .fill(pal.sidebar)
                    .inner_margin(egui::Margin::symmetric(tokens::S3, tokens::S2)),
            )
            .show(ctx, |ui| {
                // Icon row: panel toggles, separator, centre
                // openers, collapse. Seven 32px icon buttons are
                // 224px + separator/gaps; at the 220px panel
                // minimum (196px content) they cannot share one
                // row, so the centre openers + collapse move
                // into a "..." menu and the row never wraps
                // (Part A A2).
                let row_w = ui.available_width();
                let one_row = row_w >= 240.0;
                let open_states: Vec<(SidePanelKind, bool)> = SidePanelKind::ALL
                    .iter()
                    .map(|k| (*k, self.panel_open(*k)))
                    .collect();
                let mut toggles = |ui: &mut egui::Ui, it: &mut PanelIntents| {
                    for (kind, open) in &open_states {
                        let tip = if *open {
                            format!("Hide {} panel", kind.label())
                        } else {
                            format!("Show {} panel", kind.label())
                        };
                        if components::icon_button_active(ui, &pal, kind.icon(), &tip, *open)
                            .clicked()
                        {
                            it.toggle_panel = Some(*kind);
                        }
                    }
                };
                let mut openers = |ui: &mut egui::Ui,
                                   it: &mut PanelIntents,
                                   collapse: &mut bool| {
                    if components::icon_button_active(
                        ui,
                        &pal,
                        Icon::ListChecks,
                        "To Do — open as tab",
                        active == TabView::Tasks,
                    )
                    .clicked()
                    {
                        it.go = Some(TabView::Tasks);
                    }
                    if components::icon_button_active(
                        ui,
                        &pal,
                        Icon::Board,
                        "Kanban — open as tab",
                        active == TabView::Board,
                    )
                    .clicked()
                    {
                        it.go = Some(TabView::Board);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if components::icon_button(ui, &pal, Icon::PanelLeft, "Collapse panel")
                            .clicked()
                        {
                            *collapse = true;
                        }
                    });
                };
                if one_row {
                    let gap = ((row_w - 224.0 - tokens::S2) / 7.0).clamp(0.0, tokens::S1);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        toggles(ui, &mut it);
                        let (sep, _) = ui.allocate_exact_size(
                            egui::vec2(tokens::S2, tokens::ICON_BTN),
                            egui::Sense::hover(),
                        );
                        ui.painter().vline(
                            sep.center().x,
                            sep.top() + 5.0..=sep.bottom() - 5.0,
                            Stroke::new(1.0, pal.border),
                        );
                        openers(ui, &mut it, &mut collapse);
                    });
                } else {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = tokens::S1;
                        toggles(ui, &mut it);
                        ui.with_layout(
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                let mut menu_go: Option<TabView> = None;
                                let mut menu_collapse = false;
                                components::more_menu_button(
                                    ui,
                                    &pal,
                                    "More: open a tab, collapse panel",
                                    |ui| {
                                        if ui.button("To Do — open as tab").clicked() {
                                            menu_go = Some(TabView::Tasks);
                                            ui.close_menu();
                                        }
                                        if ui.button("Kanban — open as tab").clicked() {
                                            menu_go = Some(TabView::Board);
                                            ui.close_menu();
                                        }
                                        ui.separator();
                                        if ui.button("Collapse panel").clicked() {
                                            menu_collapse = true;
                                            ui.close_menu();
                                        }
                                    },
                                );
                                if menu_go.is_some() {
                                    it.go = menu_go;
                                }
                                if menu_collapse {
                                    collapse = true;
                                }
                            },
                        );
                    });
                }
                ui.add_space(tokens::S1);

                // Three zones (Round 3 §2.1): Calendar fixed
                // at the top, To Do / Today scrolling in the
                // middle (the only part that scrolls), Focus
                // Timer pinned at the bottom. Role decides the
                // zone, so Calendar and Timer headers no longer
                // drag-reorder; the middle panels still reorder
                // among themselves, and toggle / fold / detach /
                // close work for every panel as before. A
                // detached panel simply leaves its zone empty
                // and the remaining zones keep their places.
                let in_zone = |kind: SidePanelKind| {
                    stack.contains(&kind)
                        || self.panel_closing.iter().any(|(k, _)| *k == kind)
                };
                let calendar_zone = in_zone(SidePanelKind::Calendar);
                let timer_zone = in_zone(SidePanelKind::Timer);
                let middle_kinds: Vec<SidePanelKind> = stack
                    .iter()
                    .copied()
                    .filter(|k| {
                        !matches!(k, SidePanelKind::Calendar | SidePanelKind::Timer)
                    })
                    .collect();

                // Timer reserve follows the fold/close glides,
                // so the middle zone grows and shrinks with the
                // panel instead of the timer clipping mid-fold.
                let timer_fold_t = crate::motion::bool_t(
                    ui.ctx(),
                    egui::Id::new(("panel_fold", SidePanelKind::Timer.id()))
                        .with("collapse"),
                    !self.panel_folded.contains(&SidePanelKind::Timer),
                    tokens::MOTION_PANEL_SECS,
                );
                let timer_open_t = crate::motion::bool_t(
                    ui.ctx(),
                    egui::Id::new(("side_panel", SidePanelKind::Timer.id()))
                        .with("collapse"),
                    stack.contains(&SidePanelKind::Timer),
                    tokens::MOTION_PANEL_SECS,
                );
                let timer_wrap = timer_wraps(shown_width);
                let timer_full = timer_panel_reserve(
                    false,
                    timer_wrap,
                    self.pomodoro.note.is_some(),
                    self.pomodoro.focus_count > 0,
                );
                let timer_folded_h = timer_panel_reserve(true, timer_wrap, false, false);
                let timer_reserve = if timer_zone {
                    (tokens::RIGHT_ZONE_GAP
                        + timer_folded_h
                        + timer_fold_t * (timer_full - timer_folded_h))
                        * timer_open_t
                } else {
                    0.0
                };

                // Full month by default at every height (waa,
                // 2026-12-27); the chevron folds to one week
                // and the choice is remembered. The month
                // renders at natural cell height and the To
                // Do list gets the remaining height — cells
                // shrink (and finally the grid scrolls) only
                // in a window so short that the list would
                // drop under its one-row floor.
                let avail_h = ui.available_height();
                let window_h = ctx.screen_rect().height();
                let cal_one_week = calendar_one_week(self.cal_month_choice);
                let cal_date_lines = !cal_one_week
                    && window_h >= tokens::RIGHT_CAL_WEEK_BELOW_H;
                let cal_header_wraps =
                    shown_width < tokens::CALENDAR_HEADER_WRAP_PANEL_W;
                let todo_open = middle_kinds.contains(&SidePanelKind::Todo)
                    && !self.panel_folded.contains(&SidePanelKind::Todo);
                let middle_min = if todo_open {
                    // Other middle panels (Today) sit above or
                    // below the list in the same scroll zone;
                    // reserve only their header block — their
                    // content scrolls with the list, it does
                    // not squeeze the month.
                    let others: f32 = middle_kinds
                        .iter()
                        .filter(|k| **k != SidePanelKind::Todo)
                        .map(|_| {
                            tokens::CONTROL_H + 2.0 * tokens::S1
                                + tokens::RIGHT_ZONE_GAP
                        })
                        .sum();
                    todo_middle_min_height(tokens::RIGHT_TODO_ROWS_FLOOR)
                        + others
                } else {
                    0.0
                };
                let cal_layout = if calendar_zone && todo_open {
                    let panel_budget = avail_h
                        - timer_reserve
                        - tokens::RIGHT_ZONE_GAP
                        - middle_min;
                    CalLayout {
                        one_week: cal_one_week,
                        cell_h: if cal_one_week {
                            calendar::compact_cell_h(self.cal_display)
                        } else {
                            calendar_cell_h_for_budget(
                                calendar::compact_weeks(
                                    &self.right_cal,
                                    self.cal_display,
                                ),
                                self.cal_display,
                                cal_header_wraps,
                                cal_date_lines,
                                panel_budget,
                            )
                        },
                        max_grid_h: Some(calendar_grid_cap(
                            avail_h,
                            timer_reserve,
                            middle_min,
                            cal_header_wraps,
                            cal_date_lines,
                        )),
                        date_lines: cal_date_lines,
                    }
                } else {
                    let mut layout =
                        CalLayout::natural(cal_one_week, self.cal_display);
                    layout.date_lines = cal_date_lines;
                    layout
                };

                // -- top zone: Calendar --
                if calendar_zone {
                    let open = stack.contains(&SidePanelKind::Calendar);
                    let visible = crate::motion::collapsible(
                        ui,
                        egui::Id::new(("side_panel", SidePanelKind::Calendar.id())),
                        open,
                        |ui| {
                            self.panel_card(
                                ui,
                                &pal,
                                SidePanelKind::Calendar,
                                &data,
                                &mut it,
                                false,
                                cal_layout,
                            );
                        },
                    );
                    if !open && !visible {
                        self.panel_closing
                            .retain(|(k, _)| *k != SidePanelKind::Calendar);
                    }
                    ui.add_space(tokens::RIGHT_ZONE_GAP);
                }

                // -- middle zone: the only scrolling part --
                // Always allocated (even empty) so the timer
                // stays pinned to the bottom edge.
                let middle_h = middle_height(ui.available_height(), timer_reserve);
                egui::ScrollArea::vertical()
                    .id_salt("right_stack_scroll")
                    .max_height(middle_h)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if stack.is_empty() && self.panel_closing.is_empty() {
                            ui.label(
                                RichText::new(
                                    "No panels stacked. Use the icons above to add one.",
                                )
                                .size(12.5)
                                .color(pal.muted),
                            );
                        }
                        // Render list: middle panels in stack
                        // order, plus any still gliding shut.
                        let mut render_list: Vec<(SidePanelKind, bool)> =
                            middle_kinds.iter().map(|k| (*k, true)).collect();
                        for (kind, idx) in &self.panel_closing {
                            if !matches!(
                                kind,
                                SidePanelKind::Calendar | SidePanelKind::Timer
                            ) && !stack.contains(kind)
                            {
                                let at = (*idx).min(render_list.len());
                                render_list.insert(at, (*kind, false));
                            }
                        }
                        let mut still_closing: Vec<(SidePanelKind, usize)> =
                            Vec::new();
                        for (pos, (kind, open)) in render_list.iter().enumerate() {
                            let visible = crate::motion::collapsible(
                                ui,
                                egui::Id::new(("side_panel", kind.id())),
                                *open,
                                |ui| {
                                    // Frameless drop zone: panels
                                    // stay borderless (tone only).
                                    let (zone, hover, released) =
                                        components::drop_zone::<SidePanelKind, _>(
                                            ui,
                                            |ui| {
                                                self.panel_card(
                                                    ui, &pal, *kind, &data,
                                                    &mut it, false, cal_layout,
                                                );
                                            },
                                        );
                                    if hover.is_some() {
                                        ui.painter().rect_stroke(
                                            zone.response.rect,
                                            crate::theme::R_MD,
                                            Stroke::new(1.5, pal.accent),
                                        );
                                    }
                                    if let Some(payload) = released {
                                        if *payload != *kind {
                                            it.reorder =
                                                Some((*payload, Some(*kind)));
                                        }
                                    }
                                },
                            );
                            if !open && visible {
                                still_closing.push((*kind, pos));
                            }
                            if visible && pos + 1 < render_list.len() {
                                ui.add_space(tokens::RIGHT_ZONE_GAP);
                            }
                        }
                        // Calendar/Timer closing entries are
                        // retired by their own zones above/below.
                        self.panel_closing.retain(|(k, _)| {
                            matches!(
                                k,
                                SidePanelKind::Calendar | SidePanelKind::Timer
                            )
                        });
                        self.panel_closing.extend(still_closing);
                        // Bottom padding so the last panel never
                        // sits flush against the timer zone.
                        ui.add_space(tokens::S6);
                        // Drop below the middle panels = move to
                        // the end of the middle zone. Only while
                        // a panel drag is in flight.
                        if middle_kinds.len() > 1
                            && egui::DragAndDrop::has_payload_of_type::<
                                SidePanelKind,
                            >(ui.ctx())
                        {
                            let (zone, hover, released) =
                                components::drop_zone::<SidePanelKind, _>(ui, |ui| {
                                    ui.allocate_exact_size(
                                        egui::vec2(ui.available_width(), 24.0),
                                        egui::Sense::hover(),
                                    );
                                });
                            if hover.is_some() {
                                ui.painter().rect_stroke(
                                    zone.response.rect,
                                    crate::theme::R_MD,
                                    Stroke::new(1.5, pal.accent),
                                );
                            }
                            if let Some(payload) = released {
                                it.reorder = Some((*payload, None));
                            }
                        }
                    });

                // -- bottom zone: Focus Timer, pinned --
                if timer_zone {
                    ui.add_space(tokens::RIGHT_ZONE_GAP);
                    let timer_open = stack.contains(&SidePanelKind::Timer);
                    let visible = crate::motion::collapsible(
                        ui,
                        egui::Id::new(("side_panel", SidePanelKind::Timer.id())),
                        timer_open,
                        |ui| {
                            self.panel_card(
                                ui,
                                &pal,
                                SidePanelKind::Timer,
                                &data,
                                &mut it,
                                false,
                                cal_layout,
                            );
                        },
                    );
                    if !timer_open && !visible {
                        self.panel_closing
                            .retain(|(k, _)| *k != SidePanelKind::Timer);
                    }
                }
            });

        self.show_detached_panels(ctx, &pal, &data, &mut it);

        if collapse {
            self.right_open = false;
            self.layout_dirty = true;
        }
        self.apply_panel_intents(it, &data.selected_iso);
    }

    /// Floating detached panels. Rendered whether the right side is
    /// open or collapsed to its rail.
    fn show_detached_panels(
        &mut self,
        ctx: &egui::Context,
        pal: &Palette,
        data: &PanelData,
        it: &mut PanelIntents,
    ) {
        let detached = self.panel_detached.clone();
        for (kind, pos) in detached {
            let resp = egui::Window::new(kind.label())
                .id(egui::Id::new(("detached_panel", kind.id())))
                .title_bar(false)
                .collapsible(false)
                .resizable(true)
                .fixed_pos(egui::pos2(pos[0], pos[1]))
                .default_width(tokens::RIGHT_PANEL_DEFAULT)
                .frame(
                    egui::Frame::none()
                        .fill(pal.elevated)
                        .rounding(crate::theme::R_MD)
                        .shadow(egui::epaint::Shadow {
                            offset: egui::vec2(0.0, 6.0),
                            blur: 18.0,
                            spread: 0.0,
                            color: egui::Color32::from_black_alpha(90),
                        })
                        .inner_margin(egui::Margin::same(tokens::S3)),
                )
                .show(ctx, |ui| {
                    ui.set_width(ui.available_width().max(232.0));
                    // Detached calendar follows the same
                    // remembered month/one-week choice, at
                    // natural cell height (it floats).
                    let cal = CalLayout::natural(
                        calendar_one_week(self.cal_month_choice),
                        self.cal_display,
                    );
                    self.panel_card(ui, pal, kind, data, it, true, cal);
                });
            if let Some(inner) = resp {
                // Clamp inside the window (skill §9): the stored
                // position is corrected, so a header drag can never
                // strand a panel off-screen.
                let rect = inner.response.rect;
                let screen = ctx.screen_rect();
                let target = match it.move_detached {
                    Some((k, delta)) if k == kind => {
                        egui::pos2(pos[0] + delta.x, pos[1] + delta.y)
                    }
                    _ => rect.min,
                };
                let clamped = egui::pos2(
                    target.x.clamp(
                        screen.left() + tokens::S2,
                        (screen.right() - rect.width() - tokens::S2)
                            .max(screen.left() + tokens::S2),
                    ),
                    target.y.clamp(
                        screen.top() + tokens::S2,
                        (screen.bottom() - rect.height() - tokens::S2)
                            .max(screen.top() + tokens::S2),
                    ),
                );
                if (clamped.x - pos[0]).abs() > 1.0 || (clamped.y - pos[1]).abs() > 1.0 {
                    it.detached_pos.push((kind, [clamped.x, clamped.y]));
                    if it.move_detached.map(|(k, _)| k) == Some(kind) {
                        // Position already includes the drag delta.
                        it.move_detached = None;
                    }
                }
            }
        }
    }

    /// One panel card: header (drag handle, label, extra controls,
    /// detach/dock, close) + body. In the stack the header's
    /// icon+label is the drag source for reordering; detached, it
    /// drags the floating window.
    fn panel_card(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        kind: SidePanelKind,
        data: &PanelData,
        it: &mut PanelIntents,
        detached: bool,
        cal: CalLayout,
    ) {
        // The stack wraps panels in a stroke-free style scope for
        // the drop zone; restore the app visuals for panel content
        // (checkboxes, inputs) inside the card.
        *ui.style_mut() = (*ui.ctx().style()).clone();
        // One content inset for every panel, stacked or detached:
        // outer frame S3 + card S1 on both sides, so Calendar,
        // To Do, Today and Timer share identical left/right
        // content edges and nothing clusters left (round 13).
        // No background, no border in the stack; the detached
        // window paints its own surface fill.
        let folded = self.panel_folded.contains(&kind);
        let frame =
            egui::Frame::none().inner_margin(egui::Margin::symmetric(tokens::S1, tokens::S1));
        frame.show(ui, |ui| {
            // Header: fold chevron, icon + label, then extras /
            // detach / close on the right. At the 220px panel
            // minimum the chevron plus three right buttons
            // leave no room for the kind icon, so the icon (not
            // the label or any button) drops out there.
            let label_w = ui
                .fonts(|f| {
                    f.layout_no_wrap(
                        kind.label().to_string(),
                        tokens::TYPE_UI.font_id(),
                        pal.text,
                    )
                    .size()
                    .x
                })
                + tokens::S2;
            let right_buttons = if matches!(
                kind,
                SidePanelKind::Today | SidePanelKind::Todo
            ) || (kind == SidePanelKind::Calendar && !folded)
            {
                3.0
            } else {
                2.0
            };
            let right_w = right_buttons * tokens::ICON_BTN
                + (right_buttons - 1.0) * tokens::S1;
            let grip_w = if detached {
                tokens::ICON_SM + tokens::S1
            } else {
                0.0
            };
            let show_icon = ui.available_width()
                >= tokens::ICON_BTN
                    + tokens::S1
                    + grip_w
                    + tokens::ICON_MD
                    + tokens::S2
                    + label_w
                    + tokens::S1
                    + right_w;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = tokens::S1;
                // Fold to the header (Round 3 §2.1); the choice
                // is remembered in ui.layout.
                let chev_tip = if folded {
                    format!("Unfold {} panel", kind.label())
                } else {
                    format!("Fold {} panel", kind.label())
                };
                let fold_t = crate::motion::collapse_t(
                    ui.ctx(),
                    egui::Id::new(("panel_fold", kind.id())),
                    !folded,
                );
                if components::fold_button(ui, pal, fold_t, &chev_tip).clicked() {
                    it.fold_panel = Some(kind);
                }
                if detached {
                    // Visible grip = the drag handle (skill §9).
                    let drag_w = grip_w
                        + if show_icon {
                            tokens::ICON_MD + tokens::S2
                        } else {
                            0.0
                        }
                        + label_w;
                    let (rect, resp) = ui.allocate_exact_size(
                        egui::vec2(drag_w, tokens::CONTROL_H),
                        egui::Sense::click_and_drag(),
                    );
                    let grip_rect = egui::Rect::from_center_size(
                        egui::pos2(rect.left() + tokens::ICON_SM / 2.0, rect.center().y),
                        egui::vec2(tokens::ICON_SM, tokens::ICON_SM),
                    );
                    crate::icons::paint(ui.painter(), Icon::Grip, grip_rect, pal.muted);
                    let mut text_x = rect.left() + grip_w;
                    if show_icon {
                        let icon_rect = egui::Rect::from_min_size(
                            egui::pos2(text_x, rect.center().y - tokens::ICON_MD / 2.0),
                            egui::vec2(tokens::ICON_MD, tokens::ICON_MD),
                        );
                        crate::icons::paint(
                            ui.painter(),
                            kind.icon(),
                            icon_rect,
                            pal.secondary,
                        );
                        text_x += tokens::ICON_MD + tokens::S2;
                    }
                    ui.painter().text(
                        egui::pos2(text_x, rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        kind.label(),
                        tokens::TYPE_UI.font_id(),
                        pal.text,
                    );
                    if resp.dragged() {
                        it.move_detached = Some((kind, resp.drag_delta()));
                    }
                    if kind == SidePanelKind::Calendar && resp.clicked() {
                        it.go = Some(TabView::Calendar);
                    }
                    resp.on_hover_text(if kind == SidePanelKind::Calendar {
                        "Drag to move panel · click title opens Calendar"
                    } else {
                        "Drag to move panel"
                    });
                } else if matches!(kind, SidePanelKind::Todo | SidePanelKind::Today) {
                    // Middle-zone panels drag to reorder among
                    // themselves (Round 3 §2.1 zones).
                    let header_resp = ui
                        .dnd_drag_source(
                            egui::Id::new(("panel_drag", kind.id())),
                            kind,
                            |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = tokens::S2;
                                    if show_icon {
                                        let (rect, _) = ui.allocate_exact_size(
                                            egui::vec2(
                                                tokens::ICON_MD,
                                                tokens::CONTROL_H,
                                            ),
                                            egui::Sense::hover(),
                                        );
                                        let icon_rect =
                                            egui::Rect::from_center_size(
                                                rect.center(),
                                                egui::vec2(
                                                    tokens::ICON_MD,
                                                    tokens::ICON_MD,
                                                ),
                                            );
                                        crate::icons::paint(
                                            ui.painter(),
                                            kind.icon(),
                                            icon_rect,
                                            pal.secondary,
                                        );
                                    }
                                    ui.label(
                                        RichText::new(kind.label())
                                            .size(tokens::TYPE_UI.size)
                                            .strong()
                                            .color(pal.text),
                                    );
                                });
                            },
                        )
                        .response;
                    header_resp.on_hover_text("Drag to reorder panels");
                } else {
                    // Calendar (top zone) and Focus Timer
                    // (bottom zone) stay in their zones; their
                    // headers do not drag. The Calendar title
                    // still opens the Calendar tab (B5).
                    let drag_w = if show_icon {
                        tokens::ICON_MD + tokens::S2
                    } else {
                        0.0
                    } + label_w;
                    let (rect, resp) = ui.allocate_exact_size(
                        egui::vec2(drag_w, tokens::CONTROL_H),
                        egui::Sense::click(),
                    );
                    let mut text_x = rect.left();
                    if show_icon {
                        let icon_rect = egui::Rect::from_min_size(
                            egui::pos2(text_x, rect.center().y - tokens::ICON_MD / 2.0),
                            egui::vec2(tokens::ICON_MD, tokens::ICON_MD),
                        );
                        crate::icons::paint(
                            ui.painter(),
                            kind.icon(),
                            icon_rect,
                            pal.secondary,
                        );
                        text_x += tokens::ICON_MD + tokens::S2;
                    }
                    ui.painter().text(
                        egui::pos2(text_x, rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        kind.label(),
                        tokens::TYPE_UI.font_id(),
                        pal.text,
                    );
                    if kind == SidePanelKind::Calendar && resp.clicked() {
                        it.go = Some(TabView::Calendar);
                    }
                    resp.on_hover_text(if kind == SidePanelKind::Calendar {
                        "Calendar stays at the top · click title opens Calendar"
                    } else {
                        "Focus Timer stays at the bottom"
                    });
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = tokens::S1;
                    if components::icon_button(
                        ui,
                        pal,
                        Icon::X,
                        &format!("Close {} panel", kind.label()),
                    )
                    .clicked()
                    {
                        it.close_panel = Some(kind);
                    }
                    if detached {
                        if components::icon_button(
                            ui,
                            pal,
                            Icon::Dock,
                            &format!("Dock {} panel back", kind.label()),
                        )
                        .clicked()
                        {
                            it.redock_panel = Some(kind);
                        }
                    } else if components::icon_button(
                        ui,
                        pal,
                        Icon::Detach,
                        &format!("Detach {} panel", kind.label()),
                    )
                    .clicked()
                    {
                        it.detach_panel = Some(kind);
                    }
                    // Per-panel header extras, left of detach/close.
                    // (B5: Calendar used to add a second, identical
                    // detach icon here to open the workspace; the
                    // panel title click does that now, leaving one
                    // detach icon with one meaning.)
                    match kind {
                        SidePanelKind::Calendar if !folded => {
                            // Chevron: expand the month /
                            // fold back to one week. The choice
                            // is remembered in ui.layout.
                            let (chev, tip) = if cal.one_week {
                                (Icon::ChevronDown, "Show full month")
                            } else {
                                (Icon::ChevronUp, "Show one week")
                            };
                            if components::icon_button(ui, pal, chev, tip)
                                .clicked()
                            {
                                it.cal_month_choice = Some(cal.one_week);
                            }
                        }
                        SidePanelKind::Today => {
                            if components::icon_button(
                                ui,
                                pal,
                                Icon::Plus,
                                "Add a to-do for today",
                            )
                            .clicked()
                            {
                                it.toggle_today_add = true;
                            }
                        }
                        SidePanelKind::Todo => {
                            if components::icon_button(
                                ui,
                                pal,
                                Icon::Plus,
                                "Add a to-do for this date",
                            )
                            .clicked()
                            {
                                it.toggle_quick_add = true;
                            }
                        }
                        _ => {}
                    }
                });
            });
            // Folded = header only; the body glides shut/open
            // with the shared panel motion.
            crate::motion::collapsible(
                ui,
                egui::Id::new(("panel_fold", kind.id())),
                !folded,
                |ui| {
                    ui.add_space(tokens::S1);
                    self.panel_body(ui, pal, kind, data, it, cal);
                },
            );
        });
    }

    fn panel_body(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        kind: SidePanelKind,
        data: &PanelData,
        it: &mut PanelIntents,
        cal: CalLayout,
    ) {
        match kind {
            SidePanelKind::Today => {
                let today = today_ad();
                let today_bs = sutra_core::calendar::ad_to_bs(today).ok();
                ui.label(
                    RichText::new(format!(
                        "{} · {}",
                        today_bs.map(format_bs_en).unwrap_or_default(),
                        data.today_weekday
                    ))
                    .size(14.0)
                    .color(pal.text),
                );
                ui.label(
                    RichText::new(format!(
                        "AD {:04}-{:02}-{:02}",
                        today.year, today.month, today.day
                    ))
                    .size(12.0)
                    .color(pal.secondary),
                );
                ui.add_space(8.0);
                for title in &data.today_events {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = tokens::S2;
                        ui.label(RichText::new("•").color(pal.accent));
                        // Long titles truncate with a tooltip as
                        // the panel narrows, never clip or wrap
                        // the row taller (Final Phase 3).
                        components::truncated_label(
                            ui,
                            title,
                            tokens::TYPE_UI.font_id(),
                            pal.text,
                        );
                    });
                }
                for row in &data.today_tasks {
                    panel_todo_row(ui, pal, &data.today_iso, row, true, it);
                }
                if data.today_events.is_empty() && data.today_tasks.is_empty() {
                    ui.label(
                        RichText::new("Nothing scheduled for today.")
                            .size(12.5)
                            .color(pal.muted),
                    );
                }
                // Quick-add for today (Final Phase 4: creating in
                // Today lands in Kanban/To Do/Schedule/Calendar).
                if self.today_add_open {
                    ui.add_space(4.0);
                    let resp = components::text_input(
                        ui,
                        pal,
                        &mut self.today_task,
                        "Add to-do for today — Enter",
                        f32::INFINITY,
                    );
                    if self.today_add_focus {
                        resp.request_focus();
                        self.today_add_focus = false;
                    }
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        it.add_today = true;
                    }
                    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        self.today_add_open = false;
                        self.today_task.clear();
                    }
                }
                ui.add_space(8.0);
                if components::secondary_button_wide(ui, pal, "Open today's note").clicked() {
                    it.go_today_note = true;
                }
            }
            SidePanelKind::Calendar => {
                // BS/AD/Full lives only in Settings now
                // (persisted cal_display); panel is just the grid.
                if let Some(d) = calendar::compact(
                    ui,
                    &mut self.right_cal,
                    self.selected_bs,
                    &data.marked,
                    self.cal_display,
                    cal.one_week,
                    cal.cell_h,
                    cal.max_grid_h,
                ) {
                    it.date_clicked = Some(d);
                }
                // Date lines drop out in one-week mode and in
                // short windows: that height belongs to
                // the To Do list; the "For <date>" line and
                // Today panel already name the date.
                if cal.date_lines {
                    ui.add_space(tokens::S1);
                    ui.label(
                        RichText::new(format!(
                            "{} · {}",
                            format_bs_en(self.selected_bs),
                            data.weekday
                        ))
                        .size(12.0)
                        .color(pal.secondary),
                    );
                    if let Some(ad) = bs_to_ad(self.selected_bs).ok() {
                        ui.label(
                            RichText::new(format!(
                                "AD {:04}-{:02}-{:02}",
                                ad.year, ad.month, ad.day
                            ))
                            .size(11.5)
                            .color(pal.muted),
                        );
                    }
                }
            }
            SidePanelKind::Todo => {
                ui.label(
                    RichText::new(format!("For {}", format_bs_en(self.selected_bs)))
                        .size(12.0)
                        .color(pal.secondary),
                );
                ui.add_space(4.0);
                for row in &data.due_tasks {
                    // A2: under "For <date>" no date badge —
                    // the heading already says the date.
                    panel_todo_row(ui, pal, &data.today_iso, row, false, it);
                }
                if data.due_tasks.is_empty() {
                    ui.label(
                        RichText::new("Nothing due on this date.")
                            .size(12.5)
                            .color(pal.muted),
                    );
                }
                // Inline quick-add, revealed by the header +.
                // Enter adds, Esc cancels; no permanent input row.
                if self.quick_add_open {
                    ui.add_space(4.0);
                    let resp = components::text_input(
                        ui,
                        pal,
                        &mut self.quick_task,
                        "Add to-do — Enter",
                        f32::INFINITY,
                    );
                    if self.quick_add_focus {
                        resp.request_focus();
                        self.quick_add_focus = false;
                    }
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        it.add_quick = true;
                    }
                    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        self.quick_add_open = false;
                        self.quick_task.clear();
                    }
                }
                if !data.anytime.is_empty() {
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new("Anytime")
                            .size(crate::theme::T_LABEL)
                            .strong()
                            .color(pal.muted),
                    );
                    for row in &data.anytime {
                        panel_todo_row(ui, pal, &data.today_iso, row, true, it);
                    }
                }
            }
            SidePanelKind::Timer => {
                // Compact (P0): mode segment, then time + Start/
                // Pause + Reset on ONE row, progress under. No
                // repeated mode label under the time — the segment
                // already says it. Primary action stays visible in
                // the default 3-panel stack at 768px height, and
                // the stack scrolls for anything beyond that.
                let modes = [Mode::Focus, Mode::Break, Mode::LongBreak];
                let current =
                    modes.iter().position(|m| *m == self.pomodoro.mode).unwrap_or(0);
                if let Some(idx) =
                    components::segmented(ui, pal, &["Focus", "Short", "Long"], current)
                {
                    self.pomodoro.set_mode(modes[idx]);
                }
                ui.add_space(tokens::S1);
                // Compact: time, Start and Reset on one row.
                // Under 260px of panel width Start/Reset wrap
                // below the time (Round 3 §2.1). Content width
                // is panel width minus the S3 outer + S1 card
                // margins on both sides.
                let panel_width =
                    ui.available_width() + 2.0 * (tokens::S3 + tokens::S1);
                let label = if self.pomodoro.running { "Pause" } else { "Start" };
                if timer_wraps(panel_width) {
                    ui.label(
                        RichText::new(self.pomodoro.display())
                            .size(tokens::TYPE_H1.size)
                            .color(pal.text),
                    );
                    ui.add_space(tokens::S1);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = tokens::S2;
                        let reset_w = 56.0;
                        let primary_w =
                            (ui.available_width() - reset_w - tokens::S2).max(40.0);
                        if components::primary_button_wide(ui, pal, label, primary_w)
                            .clicked()
                        {
                            if self.pomodoro.running {
                                self.pomodoro.pause();
                            } else {
                                self.pomodoro.start();
                            }
                        }
                        if components::secondary_button(ui, pal, "Reset").clicked() {
                            self.pomodoro.reset();
                        }
                    });
                } else {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = tokens::S2;
                        ui.label(
                            RichText::new(self.pomodoro.display())
                                .size(tokens::TYPE_H1.size)
                                .color(pal.text),
                        );
                        // Reset is the small secondary beside the
                        // primary; primary takes the remaining width.
                        let reset_w = 56.0;
                        let primary_w =
                            (ui.available_width() - reset_w - tokens::S2).max(40.0);
                        if components::primary_button_wide(ui, pal, label, primary_w)
                            .clicked()
                        {
                            if self.pomodoro.running {
                                self.pomodoro.pause();
                            } else {
                                self.pomodoro.start();
                            }
                        }
                        if components::secondary_button(ui, pal, "Reset").clicked() {
                            self.pomodoro.reset();
                        }
                    });
                }
                ui.add_space(tokens::S1);
                components::progress_bar(ui, pal, data.timer_frac);
                if let Some(note) = &self.pomodoro.note {
                    ui.add_space(tokens::S1);
                    ui.label(
                        RichText::new(note)
                            .size(tokens::TYPE_CAPTION.size)
                            .color(pal.secondary),
                    );
                }
                if self.pomodoro.focus_count > 0 {
                    ui.add_space(tokens::S1);
                    ui.label(
                        RichText::new(format!(
                            "{} focus session(s) completed",
                            self.pomodoro.focus_count
                        ))
                        .size(tokens::TYPE_CAPTION.size)
                        .color(pal.muted),
                    );
                }
            }
        }
    }

    fn apply_panel_intents(&mut self, it: PanelIntents, selected_iso: &str) {
        if let Some(kind) = it.toggle_panel {
            if self.panel_open(kind) {
                if let Some(idx) = self.panel_stack.iter().position(|k| *k == kind) {
                    self.panel_closing.push((kind, idx));
                }
                self.panel_stack.retain(|k| *k != kind);
                self.panel_detached.retain(|(k, _)| *k != kind);
            } else {
                self.panel_closing.retain(|(k, _)| *k != kind);
                // New panels stack on top of the others.
                self.panel_stack.insert(0, kind);
                self.right_open = true;
            }
            self.layout_dirty = true;
        }
        if let Some(kind) = it.close_panel {
            if let Some(idx) = self.panel_stack.iter().position(|k| *k == kind) {
                self.panel_closing.push((kind, idx));
            }
            self.panel_stack.retain(|k| *k != kind);
            self.panel_detached.retain(|(k, _)| *k != kind);
            self.layout_dirty = true;
        }
        if let Some(kind) = it.detach_panel {
            self.panel_stack.retain(|k| *k != kind);
            if !self.panel_detached.iter().any(|(k, _)| *k == kind) {
                // Float over the centre, cascading by detached count.
                let n = self.panel_detached.len() as f32;
                self.panel_detached
                    .push((kind, [760.0 - n * 28.0, 110.0 + n * 28.0]));
            }
            self.layout_dirty = true;
        }
        if let Some(kind) = it.redock_panel {
            self.panel_detached.retain(|(k, _)| *k != kind);
            if !self.panel_stack.contains(&kind) {
                self.panel_stack.insert(0, kind);
            }
            self.right_open = true;
            self.layout_dirty = true;
        }
        if let Some((dragged, target)) = it.reorder {
            self.panel_stack.retain(|k| *k != dragged);
            match target {
                Some(t) => {
                    let idx = self
                        .panel_stack
                        .iter()
                        .position(|k| *k == t)
                        .unwrap_or(self.panel_stack.len());
                    self.panel_stack.insert(idx, dragged);
                }
                None => self.panel_stack.push(dragged),
            }
            self.layout_dirty = true;
        }
        if let Some((kind, delta)) = it.move_detached {
            if let Some((_, pos)) =
                self.panel_detached.iter_mut().find(|(k, _)| *k == kind)
            {
                pos[0] += delta.x;
                pos[1] += delta.y;
            }
            self.layout_dirty = true;
        }
        for (kind, pos) in it.detached_pos {
            if let Some((_, stored)) =
                self.panel_detached.iter_mut().find(|(k, _)| *k == kind)
            {
                // Only adopt egui's position when it differs from a
                // header drag we already applied this frame.
                if it.move_detached.map(|(k, _)| k) != Some(kind) {
                    *stored = pos;
                    self.layout_dirty = true;
                }
            }
        }
        if let Some(month) = it.cal_month_choice {
            self.cal_month_choice = Some(month);
            self.layout_dirty = true;
        }
        if let Some(kind) = it.fold_panel {
            if !self.panel_folded.remove(&kind) {
                self.panel_folded.insert(kind);
            }
            self.layout_dirty = true;
        }
        if it.toggle_quick_add {
            // Adding from a folded panel unfolds it first.
            self.panel_folded.remove(&SidePanelKind::Todo);
            self.quick_add_open = !self.quick_add_open;
            if self.quick_add_open {
                self.quick_add_focus = true;
            }
        }
        if it.toggle_today_add {
            self.panel_folded.remove(&SidePanelKind::Today);
            self.today_add_open = !self.today_add_open;
            if self.today_add_open {
                self.today_add_focus = true;
            }
        }
        if it.go_today_note {
            self.open_today();
        }
        if let Some(view) = it.go {
            self.open_view(view);
        }
        if let Some(d) = it.date_clicked {
            self.selected_bs = d;
            self.right_cal.year = d.year;
            self.right_cal.month = d.month;
        }
        for (id, done) in it.toggles {
            self.toggle_task(&id, done);
        }
        for id in it.opens {
            self.open_card_detail(&id);
        }
        for (id, title) in it.deletes {
            self.pending_delete_todo = Some((id, title));
        }
        if it.add_quick {
            self.quick_add_open = false;
            if !self.quick_task.trim().is_empty() {
                let title = self.quick_task.trim().to_string();
                self.quick_task.clear();
                self.create_todo_everywhere(&title, Some(selected_iso));
            }
        }
        if it.add_today {
            self.today_add_open = false;
            if !self.today_task.trim().is_empty() {
                let title = self.today_task.trim().to_string();
                self.today_task.clear();
                let today = today_ad();
                let iso = format!("{:04}-{:02}-{:02}", today.year, today.month, today.day);
                self.create_todo_everywhere(&title, Some(&iso));
            }
        }
    }

    pub fn show_right_rail(&mut self, ctx: &egui::Context) {
        let pal = self.pal();
        let data = self.panel_data(ctx);
        let active = self.active_view();
        let mut open = false;
        let mut it = PanelIntents::default();
        egui::SidePanel::right("right_rail")
            .exact_width(48.0)
            .resizable(false)
            .frame(egui::Frame::none().fill(pal.sidebar))
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(8.0);
                    if components::icon_button(
                        ui,
                        &pal,
                        Icon::PanelLeft,
                        "Open right panel",
                    )
                    .clicked()
                    {
                        open = true;
                    }
                    ui.separator();
                    // Panel toggles, vertical; adding one opens the side.
                    for kind in SidePanelKind::ALL {
                        let tip = if self.panel_open(kind) {
                            format!("Hide {} panel", kind.label())
                        } else {
                            format!("Show {} panel", kind.label())
                        };
                        if components::icon_button_active(
                            ui,
                            &pal,
                            kind.icon(),
                            &tip,
                            self.panel_open(kind),
                        )
                        .clicked()
                        {
                            it.toggle_panel = Some(kind);
                        }
                    }
                    ui.separator();
                    if components::icon_button_active(
                        ui,
                        &pal,
                        Icon::ListChecks,
                        "To Do — open as tab",
                        active == TabView::Tasks,
                    )
                    .clicked()
                    {
                        it.go = Some(TabView::Tasks);
                    }
                    if components::icon_button_active(
                        ui,
                        &pal,
                        Icon::Board,
                        "Kanban — open as tab",
                        active == TabView::Board,
                    )
                    .clicked()
                    {
                        it.go = Some(TabView::Board);
                    }
                    ui.separator();
                    // Rail is 48px: day number only, full date
                    // in the tooltip (QA W2 clipped text).
                    ui.label(
                        RichText::new(format!("{}", self.selected_bs.day))
                            .size(tokens::TYPE_CAPTION.size)
                            .color(pal.muted),
                    )
                    .on_hover_text(format_bs_en(self.selected_bs));
                    ui.separator();
                    ui.label(
                        RichText::new(self.pomodoro.display())
                            .size(tokens::TYPE_CAPTION.size)
                            .color(pal.secondary),
                    );
                });
            });
        // Detached panels float regardless of the rail.
        self.show_detached_panels(ctx, &pal, &data, &mut it);
        if open {
            self.right_open = true;
            self.layout_dirty = true;
        }
        self.apply_panel_intents(it, &data.selected_iso);
    }
}

#[cfg(test)]
mod zone_tests {
    use super::{
        calendar_cell_h_for_budget, calendar_grid_cap, calendar_min_cell_h,
        calendar_one_week, calendar_panel_height, middle_height,
        timer_panel_reserve, timer_wraps, todo_middle_min_height,
    };
    use crate::calendar;
    use crate::tokens;

    /// Zone height available at a window height: side-panel
    /// frame margins (8+8), icon row (32) and its gap.
    fn zones_avail(window_h: f32) -> f32 {
        window_h - 16.0 - tokens::CONTROL_H - tokens::S1
    }

    #[test]
    fn timer_reserve_covers_time_start_reset() {
        // Header + segmented + time row + progress + margins,
        // exact stack (A1: no over-reserve starving the list).
        let base = timer_panel_reserve(false, false, false, false);
        assert!(base >= 130.0 && base <= 145.0, "reserve {base}");
        assert!(timer_panel_reserve(false, false, true, true) > base);
        // Wrapped Start/Reset add exactly one control row.
        assert_eq!(
            timer_panel_reserve(false, true, false, false) - base,
            tokens::CONTROL_H + tokens::S1
        );
        // Folded is header only, whatever else is set.
        assert_eq!(
            timer_panel_reserve(true, true, true, true),
            2.0 * tokens::S1 + tokens::CONTROL_H
        );
    }

    #[test]
    fn timer_wraps_under_260_panel_width() {
        assert!(timer_wraps(220.0));
        assert!(timer_wraps(259.0));
        assert!(!timer_wraps(260.0));
        assert!(!timer_wraps(tokens::RIGHT_PANEL_DEFAULT));
        assert!(!timer_wraps(420.0));
    }

    #[test]
    fn default_width_is_288_inside_the_range() {
        assert_eq!(tokens::RIGHT_PANEL_DEFAULT, 288.0);
        assert!(tokens::RIGHT_PANEL_MIN < tokens::RIGHT_PANEL_DEFAULT);
        assert!(tokens::RIGHT_PANEL_DEFAULT < tokens::RIGHT_PANEL_MAX);
    }

    #[test]
    fn full_month_is_the_default_remembered_choice_wins() {
        // waa, 2026-12-27: full month by default at every
        // height (overrides Part A's one-week-under-900).
        assert!(!calendar_one_week(None));
        // Remembered chevron choice: week folds, month shows.
        assert!(calendar_one_week(Some(false)));
        assert!(!calendar_one_week(Some(true)));
    }

    /// Fully visible two-line to-do rows the middle zone
    /// holds at a window height with Calendar + To Do +
    /// Timer open and the calendar at natural cell height.
    fn rows_at(window_h: f32, weeks: usize, display: u8, one_week: bool) -> usize {
        let avail = zones_avail(window_h);
        let timer = tokens::RIGHT_ZONE_GAP
            + timer_panel_reserve(false, false, false, false);
        let cal = calendar_panel_height(
            weeks,
            calendar::compact_cell_h(display),
            one_week,
            false,
            false,
        );
        let middle =
            middle_height(avail - cal - tokens::RIGHT_ZONE_GAP, timer);
        (0..=12)
            .rev()
            .find(|r| middle >= todo_middle_min_height(*r))
            .unwrap_or(0)
    }

    #[test]
    fn full_month_at_768_leaves_the_list_the_rest() {
        // The month renders whole at natural cell height;
        // the To Do list gets the remaining height. Honest
        // counts at 768px (two-line rows): BS/AD five-week
        // month 4 rows, six-week month 3, Full (BS over AD)
        // five-week 3. Folding to one week gives the list
        // back its rows.
        assert_eq!(rows_at(768.0, 5, 0, false), 4);
        assert_eq!(rows_at(768.0, 6, 0, false), 3);
        assert_eq!(rows_at(768.0, 5, 2, false), 3);
        assert!(rows_at(768.0, 5, 0, true) >= 5);
        // The grid cap at 768 sits above the natural grid:
        // the whole month shows, nothing scrolls inside it.
        let avail = zones_avail(768.0);
        let timer = tokens::RIGHT_ZONE_GAP
            + timer_panel_reserve(false, false, false, false);
        let need = todo_middle_min_height(tokens::RIGHT_TODO_ROWS_FLOOR);
        for (weeks, display) in [(5, 0), (6, 0), (5, 2), (6, 2)] {
            let cap = calendar_grid_cap(avail, timer, need, false, false);
            let grid = weeks as f32 * calendar::compact_cell_h(display)
                + (weeks - 1) as f32 * tokens::S1;
            assert!(cap >= grid, "weeks {weeks} display {display}: cap {cap} < grid {grid}");
        }
    }

    #[test]
    fn very_short_window_keeps_the_one_row_floor() {
        // Only a very short window shrinks cells / caps the
        // grid, and then only down to the one-row floor;
        // the timer is never squeezed.
        let avail = zones_avail(560.0);
        let timer = tokens::RIGHT_ZONE_GAP
            + timer_panel_reserve(false, false, false, false);
        let need = todo_middle_min_height(tokens::RIGHT_TODO_ROWS_FLOOR);
        for (weeks, display) in [(5, 0), (6, 0), (6, 2)] {
            let budget = avail - timer - tokens::RIGHT_ZONE_GAP - need;
            let cell = calendar_cell_h_for_budget(
                weeks, display, false, false, budget,
            );
            assert!(cell >= calendar_min_cell_h(display));
            let cal = calendar_panel_height(weeks, cell, false, false, false);
            let cap = calendar_grid_cap(avail, timer, need, false, false);
            let grid = weeks as f32 * cell + (weeks - 1) as f32 * tokens::S1;
            let cal_capped = cal - (grid - cap).max(0.0);
            let middle = middle_height(
                avail - cal_capped - tokens::RIGHT_ZONE_GAP,
                timer,
            );
            assert!(
                middle >= need - 0.5,
                "weeks {weeks} display {display}: middle {middle} < need {need}"
            );
        }
        assert_eq!(middle_height(100.0, timer), 0.0);
    }

    #[test]
    fn cells_shrink_only_when_budget_forces_it() {
        // Roomy budget: natural cell height, untouched.
        assert_eq!(
            calendar_cell_h_for_budget(5, 0, false, false, 600.0),
            calendar::compact_cell_h(0)
        );
        // Tight budget: shrinks, but never under the floor.
        let cell = calendar_cell_h_for_budget(6, 2, false, false, 200.0);
        assert_eq!(cell, calendar_min_cell_h(2));
    }
}
