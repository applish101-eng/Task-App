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

impl SutraApp {
    pub fn schedule_view(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal();
        let today = crate::calendar::today_ad();
        let today_iso = iso_of(today);
        let anchor = self.schedule_anchor;
        let sunday = add_days(anchor, -(weekday_of(anchor) as i64));
        let saturday = add_days(sunday, 6);

        // ---- week navigation ----
        let mut nav: i64 = 0;
        let mut go_today = false;
        ui.horizontal(|ui| {
            if components::icon_button(ui, &pal, Icon::ChevronLeft, "Previous week").clicked() {
                nav = -7;
            }
            if components::secondary_button(ui, &pal, "Today").clicked() {
                go_today = true;
            }
            if components::icon_button(ui, &pal, Icon::ChevronRight, "Next week").clicked() {
                nav = 7;
            }
            ui.add_space(8.0);
            ui.label(
                RichText::new(format!(
                    "{} {} – {} {} {}",
                    sunday.day,
                    MONTHS[(sunday.month - 1) as usize],
                    saturday.day,
                    MONTHS[(saturday.month - 1) as usize],
                    saturday.year
                ))
                .size(15.0)
                .strong()
                .color(pal.text),
            );
            if let (Ok(bs0), Ok(bs1)) = (ad_to_bs(sunday), ad_to_bs(saturday)) {
                ui.label(
                    RichText::new(format!("{} – {}", format_bs_en(bs0), format_bs_en(bs1)))
                        .size(12.5)
                        .color(pal.secondary),
                );
            }
        });
        if nav != 0 {
            self.schedule_anchor = add_days(anchor, nav);
        }
        if go_today {
            self.schedule_anchor = today;
        }
        ui.add_space(8.0);

        // ---- overdue strip ----
        let overdue: Vec<sutra_db::TaskOut> = self
            .tasks
            .iter()
            .filter(|t| {
                t.status != "done"
                    && t.due_date.as_deref().is_some_and(|d| d < today_iso.as_str())
            })
            .cloned()
            .collect();
        let mut open_task: Option<String> = None;
        if !overdue.is_empty() {
            // B7 (step-1 minimal; the Overdue column is step 2
            // §2.3): a compact strip, not a large clay block.
            // Quiet faint ground, "Overdue" + small clay count,
            // chips wrap to the next line (capped to the strip
            // width) instead of running off the right edge cut.
            // The chip area caps at two rows and scrolls inside
            // so many overdue items cannot grow the strip.
            egui::Frame::none()
                .fill(pal.faint)
                .rounding(crate::theme::R_MD)
                .inner_margin(egui::Margin::symmetric(
                    crate::tokens::S3,
                    crate::tokens::S2,
                ))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = crate::tokens::S2;
                        ui.label(
                            RichText::new("Overdue")
                                .size(crate::tokens::TYPE_UI.size)
                                .strong()
                                .color(pal.text),
                        );
                        let badge = crate::tokens::due_badge(
                            crate::tokens::DueState::Overdue2Plus,
                            pal.dark,
                        );
                        components::badge_pill(
                            ui,
                            badge.bg,
                            badge.fg,
                            &format!("{}", overdue.len()),
                        );
                    });
                    ui.add_space(crate::tokens::S2);
                    let strip_w = ui.available_width();
                    egui::ScrollArea::vertical()
                        .id_salt("overdue_scroll")
                        .max_height(2.0 * crate::tokens::CONTROL_H + crate::tokens::S2)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = egui::vec2(
                                    crate::tokens::S2,
                                    crate::tokens::S2,
                                );
                                for t in &overdue {
                                    let label = match &t.due_date {
                                        Some(d) => crate::board::due_label(d)
                                            .map(|l| format!("{} \u{00b7} {}", t.title, l))
                                            .unwrap_or_else(|| t.title.clone()),
                                        None => t.title.clone(),
                                    };
                                    if components::chip_button_capped(
                                        ui,
                                        &pal,
                                        &label,
                                        false,
                                        Some(pal.surface),
                                        strip_w,
                                    )
                                    .clicked()
                                    {
                                        open_task = Some(t.id.clone());
                                    }
                                }
                            });
                        });
                });
            ui.add_space(12.0);
        }

        // ---- day columns ----
        let unscheduled: Vec<sutra_db::TaskOut> = self
            .tasks
            .iter()
            .filter(|t| t.due_date.is_none())
            .cloned()
            .collect();
        let mut reschedule: Option<(String, Option<String>)> = None; // task, new due
        // Some(None) = add in Unscheduled, Some(Some(iso)) = that day.
        let mut add_to: Option<Option<String>> = None;
        let mut delete_task: Option<(String, String)> = None;
        let avail_h = ui.available_height();

        let sched_out = egui::ScrollArea::horizontal()
            .id_salt("schedule_hscroll")
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    // Unscheduled column (drop target clears the date).
                    self.schedule_column(
                        ui,
                        &pal,
                        "Unscheduled",
                        "No date",
                        None,
                        &unscheduled,
                        avail_h,
                        &mut open_task,
                        &mut reschedule,
                        &mut add_to,
                        &mut delete_task,
                    );
                    for i in 0..7 {
                        let day = add_days(sunday, i);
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
                            WEEKDAYS[i as usize],
                            &format!("{ad_label} · {bs_label}"),
                            Some(iso),
                            &day_tasks,
                            avail_h,
                            &mut open_task,
                            &mut reschedule,
                            &mut add_to,
                            &mut delete_task,
                        );
                    }
                });
            });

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
        iso: Option<String>,
        tasks: &[sutra_db::TaskOut],
        avail_h: f32,
        open_task: &mut Option<String>,
        reschedule: &mut Option<(String, Option<String>)>,
        add_to: &mut Option<Option<String>>,
        delete_task: &mut Option<(String, String)>,
    ) {
        let today_iso = iso_of(crate::calendar::today_ad());
        let is_today = iso.as_deref() == Some(today_iso.as_str());
        let is_saturday = title == "Saturday";
        // One neutral ground for every day column; today reads by
        // contrast (elevated + hairline + accent title), Saturday by
        // its name. Colour is for the work, not the chrome.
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
                    .stroke(if is_today {
                        egui::Stroke::new(1.0, pal.border)
                    } else {
                        egui::Stroke::NONE
                    })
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
                                components::count_badge(ui, pal, tasks.len());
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
                                    .id_salt(format!(
                                        "sched_scroll_{}",
                                        iso.as_deref().unwrap_or("none")
                                    ))
                                    .max_height((avail_h - reserve).max(80.0))
                                    .auto_shrink([false, false])
                                    .show(ui, |ui| {
                                        ui.set_width(inner_w);
                                        ui.spacing_mut().item_spacing.y = 0.0;
                                        if tasks.is_empty() {
                                            // A message, not an input:
                                            // plain text, no box.
                                            ui.label(
                                                RichText::new("Nothing scheduled.")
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
                                                                * crate::tokens::S3,
                                                        lifted,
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
                                                ui.painter().rect_stroke(
                                                    r,
                                                    crate::tokens::RADIUS_CARD,
                                                    egui::Stroke::new(1.0, pal.border),
                                                );
                                            }
                                            if inner.response.clicked() {
                                                *open_task = Some(t.id.clone());
                                            }
                                            inner.response.context_menu(|ui| {
                                                if ui.button("Open").clicked() {
                                                    *open_task = Some(t.id.clone());
                                                    ui.close_menu();
                                                }
                                                if ui.button("Delete to-do…").clicked() {
                                                    *delete_task = Some((
                                                        t.id.clone(),
                                                        t.title.clone(),
                                                    ));
                                                    ui.close_menu();
                                                }
                                            });
                                        }
                                    });
                            },
                        );
                        if hover.is_some() {
                            ui.painter().rect_stroke(
                                zone.response.rect,
                                crate::tokens::RADIUS_CARD,
                                egui::Stroke::new(1.5, pal.accent),
                            );
                        }
                        if let Some(payload) =
                            released
                        {
                            if let DragItem::Task(task_id) = &*payload {
                                *reschedule = Some((task_id.clone(), iso.clone()));
                            }
                        }

                        {
                            ui.add_space(crate::tokens::S2);
                            let key = format!(
                                "sched_{}",
                                iso.as_deref().unwrap_or("none")
                            );
                            let text = self.new_card_text.entry(key).or_default();
                            // Shared input: 32 high, 12 side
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
                            ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                        ui.painter().circle_filled(drect.center(), 4.0, dot);
                        ui.label(RichText::new(&col.name).size(14.0).strong().color(pal.text));
                        components::count_badge(ui, &pal, cards.len());
                    });
                    ui.add_space(4.0);
                    if cards.is_empty() {
                        ui.label(RichText::new("No cards.").size(12.0).color(pal.muted));
                    }
                    for card in &cards {
                        let done = card.status == "done";
                        // One ROW_H row, hover fades in; the
                        // shared checkbox draws its tick and the
                        // title strikes through (200ms).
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
                            let check_t = components::paint_checkbox(
                                ui,
                                &pal,
                                box_rect,
                                done,
                                cb_resp.hovered(),
                                egui::Id::new(("task_check", &card.task_id)),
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
                            let strike_t = ((check_t - 0.5) * 2.0).clamp(0.0, 1.0);
                            if strike_t > 0.0 {
                                ui.painter().hline(
                                    resp.rect.left()
                                        ..=(resp.rect.left()
                                            + resp.rect.width() * strike_t),
                                    resp.rect.center().y - 2.0,
                                    egui::Stroke::new(1.0_f32, pal.secondary),
                                );
                            }
                            if resp.clicked() {
                                open_task = Some(card.task_id.clone());
                            }
                            resp.context_menu(|ui| {
                                if ui.button("Open").clicked() {
                                    open_task = Some(card.task_id.clone());
                                    ui.close_menu();
                                }
                                if ui.button("Delete to-do…").clicked() {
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
                                    RichText::new(excerpt).size(12.0).color(pal.muted),
                                );
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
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
                                                            .size(12.0)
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
                        let r = ui.max_rect();
                        let y = ui.cursor().top();
                        ui.painter().hline(r.left()..=r.right(), y, egui::Stroke::new(1.0, pal.border));
                        ui.add_space(4.0);
                    }
                    ui.add_space(16.0);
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
