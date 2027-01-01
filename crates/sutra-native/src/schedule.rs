//! Schedule (date-first board) and List presentations of the board's
//! tasks. Same underlying data as the status board and the calendar:
//! a schedule card is a task, its column is its due date. Dragging a
//! card to another day rewrites the task's due date in the database —
//! the calendar, board and Tasks list all read the same row.

use eframe::egui::{self, RichText};
use sutra_core::calendar::{ad_to_bs, bs_weekday, format_bs_en, AdDate};

use crate::app::SutraApp;
use crate::board::{task_card_face_lifted, DragItem};
use crate::components;
use crate::icons::Icon;
use crate::theme::Palette;
use crate::tokens;

// --- Gregorian day arithmetic (Howard Hinnant's civil algorithms) ---

pub fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y } as i64;
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = ((m + 9) % 12) as i64;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

pub fn civil_from_days(z: i64) -> AdDate {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    AdDate {
        year: (if m <= 2 { y + 1 } else { y }) as i32,
        month: m as u32,
        day: d as u32,
    }
}

pub fn add_days(ad: AdDate, n: i64) -> AdDate {
    civil_from_days(days_from_civil(ad.year, ad.month, ad.day) + n)
}

pub fn iso_of(ad: AdDate) -> String {
    format!("{}-{:02}-{:02}", ad.year, ad.month, ad.day)
}

fn weekday_of(ad: AdDate) -> usize {
    ad_to_bs(ad).map(|bs| bs_weekday(bs).unwrap_or(0) as usize).unwrap_or(0)
}

const WEEKDAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

const DAY_W: f32 = 214.0;
const DAY_GAP: f32 = tokens::S2; // gaps 8 (Pass 2)
/// Day columns rendered from the anchor day forward; arrows /
/// wheel at either end shift the anchor one day, so navigation
/// is unbounded while the rendered range stays bounded.
const SCHEDULE_DAYS: i64 = 28;
/// One mouse-wheel notch of raw scroll delta (egui line speed).
const WHEEL_STEP: f32 = 40.0;

/// Settle an offset on a column edge (§2.3): nearest multiple
/// of the column step, clamped to [0, max]; the far end rests
/// flush with the last column's right edge.
pub fn snap_offset(offset: f32, step: f32, max: f32) -> f32 {
    if max <= 0.0 || offset <= 0.0 {
        return 0.0;
    }
    if offset >= max {
        return max;
    }
    ((offset / step).round() * step).clamp(0.0, max)
}

/// Accumulate raw wheel delta into whole one-day steps (§2.3):
/// one notch = one day; trackpad dribbles add up. Returns
/// (steps, leftover accumulator). Positive = later days.
pub fn wheel_steps(acc: f32, delta: f32) -> (i32, f32) {
    let mut acc = acc + delta;
    let mut steps = 0;
    while acc >= WHEEL_STEP {
        steps += 1;
        acc -= WHEEL_STEP;
    }
    while acc <= -WHEEL_STEP {
        steps -= 1;
        acc += WHEEL_STEP;
    }
    (steps, acc)
}

/// §2.3: the Overdue column hides when empty.
pub fn overdue_column_visible(overdue_count: usize) -> bool {
    overdue_count > 0
}

/// §2.3: completed items stay out of Unscheduled unless
/// "Show completed" is on.
pub fn unscheduled_shows(done: bool, show_completed: bool) -> bool {
    !done || show_completed
}

#[cfg(test)]
mod schedule_snap_tests {
    use super::{overdue_column_visible, snap_offset, unscheduled_shows, wheel_steps};

    #[test]
    fn offset_settles_on_a_column_edge() {
        let step = 222.0; // DAY_W + 8 gap
        let max = 6011.0;
        assert_eq!(snap_offset(0.0, step, max), 0.0);
        assert_eq!(snap_offset(100.0, step, max), 0.0);
        assert_eq!(snap_offset(120.0, step, max), step);
        assert_eq!(snap_offset(222.0 * 3.0 + 40.0, step, max), step * 3.0);
        assert_eq!(snap_offset(99999.0, step, max), max);
        assert_eq!(snap_offset(-50.0, step, max), 0.0);
        assert_eq!(snap_offset(500.0, step, 0.0), 0.0);
    }

    #[test]
    fn one_wheel_notch_moves_one_day() {
        assert_eq!(wheel_steps(0.0, 40.0), (1, 0.0));
        assert_eq!(wheel_steps(0.0, -40.0), (-1, 0.0));
        // Trackpad dribbles accumulate to a whole step.
        let (steps, acc) = wheel_steps(0.0, 15.0);
        assert_eq!((steps, acc), (0, 15.0));
        assert_eq!(wheel_steps(acc, 25.0), (1, 0.0));
        // Fast spin: three notches, three days.
        assert_eq!(wheel_steps(0.0, 120.0), (3, 0.0));
    }

    #[test]
    fn overdue_column_hides_when_empty() {
        assert!(!overdue_column_visible(0));
        assert!(overdue_column_visible(1));
    }

    #[test]
    fn completed_hidden_from_unscheduled_unless_shown() {
        assert!(unscheduled_shows(false, false));
        assert!(!unscheduled_shows(true, false));
        assert!(unscheduled_shows(true, true));
        assert!(unscheduled_shows(false, true));
    }
}

impl SutraApp {
    pub fn schedule_view(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal();
        let today = crate::calendar::today_ad();
        let today_iso = iso_of(today);

        // §2.3 columns, in order: Overdue first (hidden when
        // empty), Unscheduled, then day columns from the anchor
        // day forward. Opening Schedule resets the anchor to
        // today at offset 0 (board_view), so today is in view
        // beside Overdue/Unscheduled.
        let overdue: Vec<sutra_db::TaskOut> = self
            .tasks
            .iter()
            .filter(|t| {
                t.status != "done"
                    && t.due_date.as_deref().is_some_and(|d| d < today_iso.as_str())
            })
            .cloned()
            .collect();
        let show_overdue = overdue_column_visible(overdue.len());
        let unscheduled: Vec<sutra_db::TaskOut> = self
            .tasks
            .iter()
            .filter(|t| {
                t.due_date.is_none()
                    && unscheduled_shows(
                        t.status == "done",
                        self.schedule_show_completed,
                    )
            })
            .cloned()
            .collect();

        let step = DAY_W + DAY_GAP;
        let leading = if show_overdue { 2 } else { 1 }; // + Unscheduled
        let n_cols = leading + SCHEDULE_DAYS as usize;
        let content_w = n_cols as f32 * DAY_W + (n_cols - 1) as f32 * DAY_GAP;
        let viewport_w = ui.available_width();
        let max_offset = (content_w - viewport_w).max(0.0);
        self.schedule_offset_target =
            snap_offset(self.schedule_offset_target, step, max_offset);
        self.schedule_offset = self.schedule_offset.clamp(0.0, max_offset);

        // ---- navigation: arrows / wheel / keyboard move one
        // day at a time and settle on a column edge (§2.3) ----
        let mut step_delta: i32 = 0;
        let mut go_today = false;
        // First day column at (or nearest) the left edge, for
        // the range label.
        let first_col = (self.schedule_offset_target / step).round() as i64;
        let first_day = add_days(
            self.schedule_anchor,
            (first_col - leading as i64).max(0),
        );
        let last_label_day = add_days(first_day, 6);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = tokens::S2;
            if components::icon_button(ui, &pal, Icon::ChevronLeft, "Previous day").clicked() {
                step_delta -= 1;
            }
            if components::secondary_button(ui, &pal, "Today").clicked() {
                go_today = true;
            }
            if components::icon_button(ui, &pal, Icon::ChevronRight, "Next day").clicked() {
                step_delta += 1;
            }
            ui.add_space(tokens::S2);
            ui.label(
                RichText::new(format!(
                    "{} {} – {} {} {}",
                    first_day.day,
                    MONTHS[(first_day.month - 1) as usize],
                    last_label_day.day,
                    MONTHS[(last_label_day.month - 1) as usize],
                    last_label_day.year
                ))
                .size(tokens::TYPE_H3.size)
                .strong()
                .color(pal.text),
            );
            if let (Ok(bs0), Ok(bs1)) = (ad_to_bs(first_day), ad_to_bs(last_label_day)) {
                ui.label(
                    RichText::new(format!("{} – {}", format_bs_en(bs0), format_bs_en(bs1)))
                        .size(tokens::TYPE_CAPTION.size)
                        .color(pal.secondary),
                );
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if components::checkbox(
                    ui,
                    &pal,
                    self.schedule_show_completed,
                    "Show completed",
                ) {
                    self.schedule_show_completed = !self.schedule_show_completed;
                    self.layout_dirty = true;
                }
            });
        });
        ui.add_space(tokens::S2);

        // Keyboard arrows (not while typing in a field).
        if !ui.ctx().wants_keyboard_input() {
            if ui.input(|i| i.key_pressed(egui::Key::ArrowRight)) {
                step_delta += 1;
            }
            if ui.input(|i| i.key_pressed(egui::Key::ArrowLeft)) {
                step_delta -= 1;
            }
        }
        // Mouse wheel over the columns: one notch, one day.
        // Consume the delta so neither the horizontal area nor
        // a column's card list also scrolls; column lists keep
        // their scrollbar. Not while dragging a card.
        let columns_rect = ui.available_rect_before_wrap();
        let pointer = ui.ctx().pointer_latest_pos();
        let dragging = egui::DragAndDrop::payload::<DragItem>(ui.ctx()).is_some();
        if !dragging && pointer.is_some_and(|pos| columns_rect.contains(pos)) {
            let raw = ui.ctx().input_mut(|i| {
                let raw = i.raw_scroll_delta;
                i.raw_scroll_delta = egui::Vec2::ZERO;
                i.smooth_scroll_delta = egui::Vec2::ZERO;
                raw
            });
            // Wheel down / right (negative egui delta) = later days.
            let forward = -(raw.x + raw.y);
            if forward != 0.0 {
                let (steps, acc) = wheel_steps(self.schedule_wheel_acc, forward);
                // One day per frame at most: some platforms
                // report a notch as several lines (or a
                // press+release pair) in a single frame, and
                // §2.3 moves one day at a time. A fast spin
                // still steps once per frame.
                let dir = steps.signum();
                let now = ui.ctx().input(|i| i.time);
                let (last_t, last_dir) = self.schedule_wheel_last;
                if steps != 0 && dir == last_dir && now - last_t < 0.09 {
                    // Press+release pair for one notch.
                    self.schedule_wheel_acc = 0.0;
                } else if steps != 0 {
                    self.schedule_wheel_last = (now, dir);
                    self.schedule_wheel_acc =
                        if steps.abs() > 1 { 0.0 } else { acc };
                    step_delta += dir;
                } else {
                    self.schedule_wheel_acc = acc;
                }
            }
        }

        if go_today {
            self.schedule_anchor = today;
            self.schedule_offset_target = 0.0;
            self.schedule_wheel_acc = 0.0;
        }
        // Apply one-day steps: move the settled offset; at
        // either end shift the anchor day instead, so arrows
        // and wheel navigate without bound.
        for _ in 0..step_delta.unsigned_abs() {
            if step_delta > 0 {
                if self.schedule_offset_target < max_offset - 0.5 {
                    self.schedule_offset_target =
                        snap_offset(self.schedule_offset_target + step, step, max_offset);
                } else {
                    self.schedule_anchor = add_days(self.schedule_anchor, 1);
                }
            } else if self.schedule_offset_target > 0.5 {
                self.schedule_offset_target =
                    snap_offset(self.schedule_offset_target - step, step, max_offset);
            } else {
                self.schedule_anchor = add_days(self.schedule_anchor, -1);
            }
        }
        // Settle on the target edge (Lively glide; Subtle and
        // Off snap — Subtle is opacity only).
        if (self.schedule_offset - self.schedule_offset_target).abs() > 0.5 {
            if self.anim_mode.movement() {
                let dt = ui.input(|i| i.stable_dt).min(0.05);
                let t = 1.0 - (-dt * 14.0).exp();
                self.schedule_offset +=
                    (self.schedule_offset_target - self.schedule_offset) * t;
                if (self.schedule_offset - self.schedule_offset_target).abs() <= 0.5 {
                    self.schedule_offset = self.schedule_offset_target;
                } else {
                    ui.ctx().request_repaint();
                }
            } else {
                self.schedule_offset = self.schedule_offset_target;
            }
        } else {
            self.schedule_offset = self.schedule_offset_target;
        }

        // ---- columns ----
        let mut open_task: Option<String> = None;
        let mut reschedule: Option<(String, Option<String>)> = None;
        let mut add_to: Option<Option<String>> = None;
        let mut delete_task: Option<(String, String)> = None;
        let avail_h = ui.available_height();
        let anchor = self.schedule_anchor;

        let sched_out = egui::ScrollArea::horizontal()
            .id_salt("schedule_hscroll")
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
            .auto_shrink([false, false])
            .horizontal_scroll_offset(self.schedule_offset)
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = DAY_GAP;
                    if show_overdue {
                        // Same style as the day columns, small
                        // clay count; cards drag out to a day,
                        // but it is not a drop target and has
                        // no add input (a new to-do cannot be
                        // born overdue).
                        self.schedule_column(
                            ui,
                            &pal,
                            "Overdue",
                            "Due before today",
                            "overdue",
                            None,
                            &overdue,
                            avail_h,
                            true,
                            false,
                            false,
                            &mut open_task,
                            &mut reschedule,
                            &mut add_to,
                            &mut delete_task,
                        );
                    }
                    self.schedule_column(
                        ui,
                        &pal,
                        "Unscheduled",
                        "No date",
                        "none",
                        None,
                        &unscheduled,
                        avail_h,
                        false,
                        true,
                        true,
                        &mut open_task,
                        &mut reschedule,
                        &mut add_to,
                        &mut delete_task,
                    );
                    for i in 0..SCHEDULE_DAYS {
                        let day = add_days(anchor, i);
                        let iso = iso_of(day);
                        let day_tasks: Vec<sutra_db::TaskOut> = self
                            .tasks
                            .iter()
                            .filter(|t| t.due_date.as_deref() == Some(iso.as_str()))
                            .cloned()
                            .collect();
                        let bs_label = ad_to_bs(day).map(format_bs_en).unwrap_or_default();
                        let ad_label = format!("{} {}", day.day, MONTHS[(day.month - 1) as usize]);
                        self.schedule_column(
                            ui,
                            &pal,
                            WEEKDAYS[weekday_of(day)],
                            &format!("{ad_label} · {bs_label}"),
                            &iso.clone(),
                            Some(iso),
                            &day_tasks,
                            avail_h,
                            false,
                            true,
                            true,
                            &mut open_task,
                            &mut reschedule,
                            &mut add_to,
                            &mut delete_task,
                        );
                    }
                });
            });
        // Scrollbar drag: follow it, then settle on an edge.
        if ui.ctx().input(|i| i.pointer.any_down())
            && (sched_out.state.offset.x - self.schedule_offset).abs() > 1.0
        {
            self.schedule_offset = sched_out.state.offset.x.clamp(0.0, max_offset);
            self.schedule_offset_target =
                snap_offset(self.schedule_offset, step, max_offset);
        }

        let sched_max = (sched_out.content_size.x - sched_out.inner_rect.width()).max(0.0);
        if sched_out.state.offset.x < sched_max - 0.5 {
            crate::board::edge_fade(ui, &pal, sched_out.inner_rect, true);
        }
        if sched_out.state.offset.x > 0.5 {
            crate::board::edge_fade(ui, &pal, sched_out.inner_rect, false);
        }
        if let Some(task_id) = open_task {
            self.open_card_detail(&task_id);
        }
        if let Some((task_id, due)) = reschedule {
            if let Some(db) = &self.db {
                let _ = db.set_task_due_date(&task_id, due.as_deref());
            }
            self.reload_tasks();
            self.reload_board();
        }
        if let Some(iso) = add_to {
            let key = format!("sched_{}", iso.as_deref().unwrap_or("none"));
            let title = self
                .new_card_text
                .get(&key)
                .map(|s| s.trim().to_string())
                .unwrap_or_default();
            if !title.is_empty() {
                self.new_card_text.remove(&key);
                // One record: also in Kanban "To Do", To Do list,
                // Calendar/right panel for that date (Phase 4).
                self.create_todo_everywhere(&title, iso.as_deref());
            }
        }
        if let Some((task_id, title)) = delete_task {
            self.pending_delete_todo = Some((task_id, title));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn schedule_column(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        title: &str,
        subtitle: &str,
        key: &str,
        iso: Option<String>,
        tasks: &[sutra_db::TaskOut],
        avail_h: f32,
        clay_count: bool,
        show_add: bool,
        droppable: bool,
        open_task: &mut Option<String>,
        reschedule: &mut Option<(String, Option<String>)>,
        add_to: &mut Option<Option<String>>,
        delete_task: &mut Option<(String, String)>,
    ) {
        let today_iso = iso_of(crate::calendar::today_ad());
        let is_today = iso.as_deref() == Some(today_iso.as_str());
        let is_saturday = title == "Saturday";
        // One neutral ground for every day column; today reads by
        // tone (elevated vs faint, no border) + accent title,
        // Saturday by its name. Colour is for the work.
        let _ = is_saturday;
        let bg = if is_today { pal.elevated } else { pal.faint };
        // Final Phase 2: 12px padding inside the column, 8px
        // between items, and no box around the card list itself
        // (the column surface is the only container; the drop
        // zone is frameless except its drag-hover marker).
        let inner_w = DAY_W - 2.0 * crate::tokens::S3;
        ui.allocate_ui_with_layout(
            egui::vec2(DAY_W, avail_h),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                egui::Frame::none()
                    .fill(bg)
                    .rounding(crate::tokens::RADIUS_CARD)
                    .inner_margin(egui::Margin::same(crate::tokens::S3))
                    .show(ui, |ui| {
                        ui.set_width(inner_w);
                        ui.spacing_mut().item_spacing.y = 0.0;
                        // Title + count badge on one centre line:
                        // the 20px pill centres on the title.
                        ui.allocate_ui_with_layout(
                            egui::vec2(inner_w, crate::tokens::BADGE_H),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.spacing_mut().item_spacing.x = crate::tokens::S2;
                                ui.label(
                                    RichText::new(title)
                                        .size(crate::tokens::TYPE_UI.size)
                                        .strong()
                                        .color(if is_today {
                                            pal.accent
                                        } else {
                                            pal.text
                                        }),
                                );
                                if clay_count {
                                    // §2.3: small clay count on
                                    // the Overdue column.
                                    let badge = crate::tokens::due_badge(
                                        crate::tokens::DueState::Overdue2Plus,
                                        pal.dark,
                                    );
                                    components::badge_pill(
                                        ui,
                                        badge.bg,
                                        badge.fg,
                                        &format!("{}", tasks.len()),
                                    );
                                } else {
                                    components::count_badge(ui, pal, tasks.len());
                                }
                            },
                        );
                        ui.add_space(crate::tokens::S1);
                        ui.label(
                            RichText::new(subtitle)
                                .size(crate::tokens::TYPE_CAPTION.size)
                                .color(pal.secondary),
                        );
                        ui.add_space(crate::tokens::S2);

                        // Header/subtitle/input/padding reserve;
                        // the card list scrolls in what is left.
                        let reserve = 112.0;
                        let (zone, hover, released) = components::drop_zone::<DragItem, _>(
                            ui,
                            |ui| {
                                egui::ScrollArea::vertical()
                                    .id_salt(format!("sched_scroll_{key}"))
                                    .max_height((avail_h - reserve).max(80.0))
                                    .auto_shrink([false, false])
                                    .show(ui, |ui| {
                                        ui.set_width(inner_w);
                                        ui.spacing_mut().item_spacing.y = 0.0;
                                        if tasks.is_empty() {
                                            // A message, not an input:
                                            // plain text, no box.
                                            ui.label(
                                                RichText::new(if key == "none" {
                                                    "No unscheduled to-dos."
                                                } else {
                                                    "Nothing scheduled."
                                                })
                                                    .size(
                                                        crate::tokens::TYPE_CAPTION
                                                            .size,
                                                    )
                                                    .color(pal.secondary),
                                            );
                                            // Breathing room, and a
                                            // usable drop target on
                                            // an empty day.
                                            ui.add_space(crate::tokens::S6);
                                        }
                                        for (i, t) in tasks.iter().enumerate() {
                                            if i > 0 {
                                                ui.add_space(crate::tokens::S2);
                                            }
                                            let drag_id = egui::Id::new(("sched", &t.id));
                                            let lifted = ui.ctx().is_being_dragged(drag_id);
                                            let inner = ui.dnd_drag_source(
                                                drag_id,
                                                DragItem::Task(t.id.clone()),
                                                |ui| {
                                                    task_card_face_lifted(
                                                        ui,
                                                        pal,
                                                        &t.title,
                                                        &t.priority,
                                                        t.start_date.as_deref(),
                                                        t.due_date.as_deref(),
                                                        !t.description
                                                            .trim()
                                                            .is_empty(),
                                                        t.status == "done",
                                                        inner_w
                                                            - 2.0
                                                                * crate::tokens::S2,
                                                        if lifted { 1.0 } else { 0.0 },
                                                    );
                                                },
                                            );
                                            if lifted {
                                                let r = inner.response.rect;
                                                ui.painter().rect_filled(
                                                    r,
                                                    crate::tokens::RADIUS_CARD,
                                                    pal.faint,
                                                );
                                                // Lifted placeholder:
                                                // tonal fill only.
                                            }
                                            if inner.response.clicked()
                                                && !inner
                                                    .response
                                                    .interact_pointer_pos()
                                                    .is_some_and(|pos| {
                                                        let r = inner.response.rect;
                                                        egui::Rect::from_min_size(
                                                            egui::pos2(
                                                                r.right()
                                                                    - crate::tokens::S1
                                                                    - crate::tokens::COMPACT_ICON_BTN,
                                                                r.top() + crate::tokens::S1,
                                                            ),
                                                            egui::vec2(
                                                                crate::tokens::COMPACT_ICON_BTN,
                                                                crate::tokens::COMPACT_ICON_BTN,
                                                            ),
                                                        )
                                                        .contains(pos)
                                                    })
                                            {
                                                *open_task = Some(t.id.clone());
                                            }
                                            inner.response.context_menu(|ui| {
                                                if crate::components::menu_item(ui, &pal, crate::icons::Icon::ListTodo, "Open").clicked() {
                                                    *open_task = Some(t.id.clone());
                                                    ui.close_menu();
                                                }
                                                crate::components::menu_divider(ui, &pal);
                                                if crate::components::menu_item_danger(ui, &pal, crate::icons::Icon::Trash, "Delete to-do…").clicked() {
                                                    *delete_task = Some((
                                                        t.id.clone(),
                                                        t.title.clone(),
                                                    ));
                                                    ui.close_menu();
                                                }
                                            });
                                            // Title-row ⋮ (Pass 2).
                                            let menu_rect = egui::Rect::from_min_size(
                                                egui::pos2(
                                                    inner.response.rect.right()
                                                        - crate::tokens::S1
                                                        - crate::tokens::COMPACT_ICON_BTN,
                                                    inner.response.rect.top()
                                                        + crate::tokens::S1,
                                                ),
                                                egui::vec2(
                                                    crate::tokens::COMPACT_ICON_BTN,
                                                    crate::tokens::COMPACT_ICON_BTN,
                                                ),
                                            );
                                            components::more_menu_button_at(
                                                ui,
                                                pal,
                                                menu_rect,
                                                ("schedule_card", &t.id),
                                                "Card actions",
                                                inner.response.hovered(),
                                                |ui, pal| {
                                                    if components::menu_item_c(ui, pal, Icon::ListTodo, "Open").clicked() {
                                                        *open_task = Some(t.id.clone());
                                                    }
                                                    components::menu_divider(ui, pal);
                                                    if components::menu_item_c_danger(ui, pal, Icon::Trash, "Delete to-do…").clicked() {
                                                        *delete_task = Some((t.id.clone(), t.title.clone()));
                                                    }
                                                },
                                            );
                                        }
                                    });
                            },
                        );
                        if droppable && hover.is_some() {
                            // Drop target: accent glow + wash,
                            // never an outline.
                            crate::components::paint_focus_glow(
                                ui.painter(),
                                zone.response.rect,
                                crate::tokens::RADIUS_CARD,
                                pal.accent,
                            );
                            crate::components::paint_focus_wash(
                                ui.painter(),
                                zone.response.rect,
                                crate::tokens::RADIUS_CARD,
                                pal.accent,
                            );
                        }
                        if droppable {
                            if let Some(payload) = released {
                                if let DragItem::Task(task_id) = &*payload {
                                    *reschedule = Some((task_id.clone(), iso.clone()));
                                }
                            }
                        }

                        if show_add {
                            ui.add_space(crate::tokens::S2);
                            let key = format!("sched_{key}");
                            let text = self.new_card_text.entry(key).or_default();
                            // Shared input: 28 high, 8 side
                            // padding, placeholder centred.
                            let resp = components::text_input(
                                ui,
                                pal,
                                text,
                                "Add a to-do…",
                                inner_w,
                            );
                            if resp.lost_focus()
                                && ui.input(|i| i.key_pressed(egui::Key::Enter))
                            {
                                *add_to = Some(iso.clone());
                            }
                        }
                    });
            },
        );
    }

    // ------------------------------------------------------------------
    // List presentation: the board's columns as grouped task rows.
    // ------------------------------------------------------------------

    pub fn list_view(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal();
        let mut open_task: Option<String> = None;
        let mut toggle: Option<String> = None;
        let mut delete_task: Option<(String, String)> = None;
        let today = crate::calendar::today_ad();
        let today_iso = iso_of(today);
        egui::ScrollArea::vertical()
            .id_salt("board_list")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (idx, col) in self.board_columns.clone().iter().enumerate() {
                    let cards: Vec<sutra_db::BoardCard> = self
                        .board_cards
                        .iter()
                        .filter(|c| {
                            c.column_id == col.id
                                && (self.board_search.trim().is_empty()
                                    || c.title
                                        .to_lowercase()
                                        .contains(&self.board_search.trim().to_lowercase()))
                                && self
                                    .board_priority_filter
                                    .as_ref()
                                    .is_none_or(|p| &c.priority == p)
                        })
                        .cloned()
                        .collect();
                    let (dot, _bg) = crate::board::column_tint(&pal, &col.name, idx);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = crate::tokens::S2;
                        let (drect, _) =
                            ui.allocate_exact_size(egui::vec2(crate::tokens::S2, crate::tokens::S2), egui::Sense::hover());
                        ui.painter().circle_filled(drect.center(), crate::tokens::S2 / 2.0, dot);
                        ui.label(RichText::new(&col.name).size(crate::tokens::TYPE_UI.size).strong().color(pal.text));
                        components::count_badge(ui, &pal, cards.len());
                    });
                    ui.add_space(crate::tokens::S1);
                    if cards.is_empty() {
                        ui.label(RichText::new("No cards.").size(crate::tokens::TYPE_CAPTION.size).color(pal.secondary));
                    }
                    for card in &cards {
                        let done = card.status == "done";
                        // One ROW_H row, hover fades in; the
                        // shared checkbox pops/draws its tick
                        // and the title strikes through (§3).
                        // Reserve scrollbar room so the priority
                        // dot at the right edge is never cut.
                        let (row_rect, row_resp) = ui.allocate_exact_size(
                            egui::vec2(
                                ui.available_width() - crate::tokens::S3,
                                crate::tokens::ROW_H,
                            ),
                            egui::Sense::hover(),
                        );
                        let hover_t = crate::motion::hover_t(
                            ui,
                            row_resp.id,
                            ui.rect_contains_pointer(row_rect),
                        );
                        if hover_t > 0.0 {
                            ui.painter().rect_filled(
                                row_rect,
                                crate::tokens::RADIUS_CONTROL,
                                crate::motion::lerp(
                                    egui::Color32::TRANSPARENT,
                                    pal.hover,
                                    hover_t,
                                ),
                            );
                        }
                        ui.allocate_ui_at_rect(row_rect, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = crate::tokens::CONTROL_GAP;
                            ui.add_space(crate::tokens::S2);
                            let (hit, cb_resp) = ui.allocate_exact_size(
                                egui::vec2(
                                    crate::tokens::HIT_MIN,
                                    crate::tokens::HIT_MIN,
                                ),
                                egui::Sense::click(),
                            );
                            // B11: optical centre of the title
                            // line, ~2px above the row centre.
                            let box_rect = egui::Rect::from_center_size(
                                egui::pos2(hit.center().x, hit.center().y - 2.0),
                                egui::vec2(16.0, 16.0),
                            );
                            let (check_t, strike_phase) =
                                components::paint_checkbox_task(
                                    ui,
                                    &pal,
                                    box_rect,
                                    done,
                                    cb_resp.hovered(),
                                    &card.task_id,
                                );
                            if cb_resp.clicked() {
                                toggle = Some(card.task_id.clone());
                            }
                            let title_color =
                                crate::motion::lerp(pal.text, pal.secondary, check_t);
                            let resp = ui.add(
                                egui::Label::new(
                                    RichText::new(&card.title)
                                        .size(crate::tokens::TYPE_UI.size)
                                        .color(title_color),
                                )
                                .sense(egui::Sense::click()),
                            );
                            let strike_t = strike_phase;
                            if strike_t > 0.0 {
                                crate::components::paint_bar(
                                    ui.painter(),
                                    egui::Rect::from_min_size(
                                        egui::pos2(
                                            resp.rect.left(),
                                            resp.rect.center().y - 2.5,
                                        ),
                                        egui::vec2(resp.rect.width() * strike_t, 1.0),
                                    ),
                                    pal.secondary,
                                );
                            }
                            if resp.clicked() {
                                open_task = Some(card.task_id.clone());
                            }
                            resp.context_menu(|ui| {
                                if crate::components::menu_item(ui, &pal, crate::icons::Icon::ListTodo, "Open").clicked() {
                                    open_task = Some(card.task_id.clone());
                                    ui.close_menu();
                                }
                                crate::components::menu_divider(ui, &pal);
                                if crate::components::menu_item_danger(ui, &pal, crate::icons::Icon::Trash, "Delete to-do…").clicked() {
                                    delete_task = Some((
                                        card.task_id.clone(),
                                        card.title.clone(),
                                    ));
                                    ui.close_menu();
                                }
                            });
                            if !card.description.trim().is_empty() {
                                let excerpt: String =
                                    card.description.chars().take(48).collect();
                                ui.label(
                                    RichText::new(excerpt).size(crate::tokens::TYPE_CAPTION.size).color(pal.secondary),
                                );
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    // Row ⋮ (Pass 2), far right.
                                    components::more_menu_button(ui, &pal, "Card actions", |ui, pal| {
                                        if components::menu_item_c(ui, pal, Icon::ListTodo, "Open").clicked() {
                                            open_task = Some(card.task_id.clone());
                                        }
                                        components::menu_divider(ui, pal);
                                        if components::menu_item_c_danger(ui, pal, Icon::Trash, "Delete to-do…").clicked() {
                                            delete_task = Some((card.task_id.clone(), card.title.clone()));
                                        }
                                    });
                                    if card.priority != "none" {
                                        // Dot + text-2 label, no chip
                                        // fill — same as board cards.
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x =
                                                crate::tokens::S1;
                                            let (rect, _) = ui.allocate_exact_size(
                                                egui::vec2(
                                                    crate::tokens::S2,
                                                    crate::tokens::S2,
                                                ),
                                                egui::Sense::hover(),
                                            );
                                            ui.painter().circle_filled(
                                                rect.center(),
                                                crate::tokens::S2 / 2.0,
                                                crate::board::priority_dot(
                                                    &card.priority,
                                                ),
                                            );
                                            ui.label(
                                                RichText::new(
                                                    crate::board::priority_label(
                                                        &card.priority,
                                                    ),
                                                )
                                                .size(crate::tokens::TYPE_CAPTION.size)
                                                .color(crate::tokens::priority_label(
                                                    pal.dark,
                                                )),
                                            );
                                        });
                                    }
                                    if let Some(iso) = &card.due_date {
                                        if let Some(label) = crate::board::due_label(iso) {
                                            // Same due badge as Kanban
                                            // cards and to-do rows, so
                                            // overdue reads overdue in
                                            // List too (Phase 4).
                                            let state = crate::centre::due_state(
                                                done,
                                                Some(iso.as_str()),
                                                &today_iso,
                                            );
                                            match state {
                                                Some(state) => {
                                                    let badge =
                                                        crate::tokens::due_badge(
                                                            state, pal.dark,
                                                        );
                                                    components::badge_pill(
                                                        ui, badge.bg, badge.fg, &label,
                                                    );
                                                }
                                                None => {
                                                    ui.label(
                                                        RichText::new(label)
                                                            .size(crate::tokens::TYPE_CAPTION.size)
                                                            .color(pal.secondary),
                                                    );
                                                }
                                            }
                                        }
                                    }
                                },
                            );
                        });
                        });
                        // Section gap is spacing only (no rule).
                        ui.add_space(crate::tokens::S1);
                    }
                    ui.add_space(crate::tokens::S3); // sections 12
                }
            });
        if let Some(task_id) = open_task {
            self.open_card_detail(&task_id);
        }
        if let Some(task_id) = toggle {
            let done = self
                .tasks
                .iter()
                .find(|t| t.id == task_id)
                .map(|t| t.status == "done")
                .unwrap_or(false);
            // Tick <-> Done column, previous column on untick.
            self.toggle_task(&task_id, !done);
        }
        if let Some((task_id, title)) = delete_task {
            self.pending_delete_todo = Some((task_id, title));
        }
    }
}
