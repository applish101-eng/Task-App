//! Right sidebar: the global daily companion — compact BS/AD calendar,
//! to-do for the selected date, and the Pomodoro focus timer, each in its
//! own collapsible section card. It renders the same task data as the
//! centre; nothing here owns separate records. The timer keeps running
//! while the panel is collapsed (state lives in the app, not the widget).

use eframe::egui::{self, RichText, Stroke};
use sutra_core::calendar::{bs_to_ad, format_bs_en, BsDate};

use crate::app::{SutraApp, TabView};
use crate::calendar;
use crate::components;
use crate::icons::Icon;
use crate::pomodoro::{Mode, Pomodoro};

const WEEKDAYS: [&str; 7] = [
    "Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday",
];

impl SutraApp {
    pub fn show_right(&mut self, ctx: &egui::Context) {
        let pal = self.pal();
        // Precompute display data so the panel closure never fights borrows.
        let marked = self.marked_days();
        let selected_iso = self.selected_ad_iso();
        let due_tasks: Vec<(String, String, bool)> = self
            .tasks
            .iter()
            .filter(|t| t.due_date.as_deref() == Some(selected_iso.as_str()))
            .map(|t| (t.id.clone(), t.title.clone(), t.status == "done"))
            .collect();
        let anytime: Vec<(String, String, bool)> = self
            .tasks
            .iter()
            .filter(|t| t.due_date.is_none() && t.status != "done")
            .take(6)
            .map(|t| (t.id.clone(), t.title.clone(), false))
            .collect();
        let selected_ad = bs_to_ad(self.selected_bs).ok();
        let weekday = sutra_core::calendar::bs_weekday(self.selected_bs)
            .map(|w| WEEKDAYS[w as usize])
            .unwrap_or("");
        let timer_frac = {
            let total = Pomodoro::len_for(self.pomodoro.mode).as_secs_f32();
            let remaining = self.pomodoro.remaining_now().as_secs_f32();
            if total > 0.0 { 1.0 - remaining / total } else { 0.0 }
        };
        let mut sec_cal = self.sec_cal;
        let mut sec_todo = self.sec_todo;
        let mut sec_timer = self.sec_timer;

        let active = self.active_view();
        let today_active =
            matches!(&active, TabView::Note(rel) if *rel == self.today_rel());

        let mut new_w: Option<f32> = None;
        let mut collapse = false;
        let mut toggles: Vec<(String, bool)> = Vec::new();
        let mut add_quick = false;
        let mut date_clicked: Option<BsDate> = None;
        let mut go: Option<TabView> = None;
        let mut go_today = false;

        egui::SidePanel::right("right_panel")
            .resizable(true)
            .default_width(self.right_width)
            .width_range(220.0..=380.0)
            .frame(
                egui::Frame::none()
                    .fill(pal.sidebar)
                    .inner_margin(egui::Margin::symmetric(10.0, 6.0)),
            )
            .show(ctx, |ui| {
                // max_rect is inside the frame margin; add it back so the
                // persisted width is the panel's full width.
                new_w = Some(ui.max_rect().width() + 20.0);
                ui.add_space(6.0);
                // Icon tab row: Today / Calendar / Tasks / Board live
                // here now (moved from the left spine). Icons only,
                // words in tooltips; active = view open in centre.
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    if components::icon_button_active(ui, &pal, Icon::Clock, "Today", today_active)
                        .clicked()
                    {
                        go_today = true;
                    }
                    if components::icon_button_active(
                        ui,
                        &pal,
                        Icon::Calendar,
                        "Calendar",
                        active == TabView::Calendar,
                    )
                    .clicked()
                    {
                        go = Some(TabView::Calendar);
                    }
                    if components::icon_button_active(
                        ui,
                        &pal,
                        Icon::Tasks,
                        "Tasks",
                        active == TabView::Tasks,
                    )
                    .clicked()
                    {
                        go = Some(TabView::Tasks);
                    }
                    if components::icon_button_active(
                        ui,
                        &pal,
                        Icon::Board,
                        "Board",
                        active == TabView::Board,
                    )
                    .clicked()
                    {
                        go = Some(TabView::Board);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if components::icon_button(ui, &pal, Icon::PanelLeft, "Collapse panel (Ctrl+Shift+B)").clicked() {
                            collapse = true;
                        }
                    });
                });
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!("{} · {}", format_bs_en(self.selected_bs), weekday))
                        .size(14.0)
                        .color(pal.text),
                );
                if let Some(ad) = selected_ad {
                    ui.label(
                        RichText::new(format!("AD {}-{:02}-{:02}", ad.year, ad.month, ad.day))
                            .size(12.0)
                            .color(pal.secondary),
                    );
                }
                ui.add_space(8.0);

                egui::ScrollArea::vertical().show(ui, |ui| {
                    let mut pick_display: Option<usize> = None;
                    components::section_extra(
                        ui,
                        &pal,
                        "Calendar",
                        &mut sec_cal,
                        126.0,
                        |ui| {
                            pick_display = components::segmented_small(
                                ui,
                                &pal,
                                &["BS", "AD", "Full"],
                                self.cal_display as usize,
                                126.0,
                            );
                        },
                        |ui| {
                            if let Some(d) = calendar::compact(
                                ui,
                                &mut self.right_cal,
                                self.selected_bs,
                                &marked,
                                self.cal_display,
                            ) {
                                date_clicked = Some(d);
                            }
                        },
                    );
                    if let Some(i) = pick_display {
                        self.cal_display = i as u8;
                        self.layout_dirty = true;
                    }

                    let mut toggle_quick_add = false;
                    components::section_extra(
                        ui,
                        &pal,
                        "To Do",
                        &mut sec_todo,
                        28.0,
                        |ui| {
                            if components::icon_button(
                                ui,
                                &pal,
                                Icon::Plus,
                                "Add a task for this date",
                            )
                            .clicked()
                            {
                                toggle_quick_add = true;
                            }
                        },
                        |ui| {
                        ui.label(
                            RichText::new(format!("For {}", format_bs_en(self.selected_bs)))
                                .size(12.0)
                                .color(pal.secondary),
                        );
                        ui.add_space(2.0);
                        for (id, title, done) in &due_tasks {
                            if let Some(new_done) =
                                components::task_row(ui, &pal, title, *done, None)
                            {
                                toggles.push((id.clone(), new_done));
                            }
                        }
                        if due_tasks.is_empty() {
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
                            let resp = ui.add_sized(
                                [ui.available_width(), 30.0],
                                egui::TextEdit::singleline(&mut self.quick_task)
                                    .hint_text("Task for this date — Enter to add"),
                            );
                            if self.quick_add_focus {
                                resp.request_focus();
                                self.quick_add_focus = false;
                            }
                            if resp.lost_focus()
                                && ui.input(|i| i.key_pressed(egui::Key::Enter))
                            {
                                add_quick = true;
                            }
                            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                                self.quick_add_open = false;
                                self.quick_task.clear();
                            }
                        }
                        if !anytime.is_empty() {
                            ui.add_space(8.0);
                            ui.label(
                                RichText::new("Anytime").size(crate::theme::T_LABEL).strong().color(pal.muted),
                            );
                            for (id, title, done) in &anytime {
                                if let Some(new_done) =
                                    components::task_row(ui, &pal, title, *done, None)
                                {
                                    toggles.push((id.clone(), new_done));
                                }
                            }
                        }
                        },
                    );
                    if toggle_quick_add {
                        self.quick_add_open = !self.quick_add_open;
                        if self.quick_add_open {
                            self.quick_add_focus = true;
                            sec_todo = true;
                        }
                    }

                    components::section(ui, &pal, "Focus Timer", &mut sec_timer, |ui| {
                        let modes = [Mode::Focus, Mode::Break, Mode::LongBreak];
                        let current = modes.iter().position(|m| *m == self.pomodoro.mode).unwrap_or(0);
                        if let Some(idx) = components::segmented(ui, &pal, &["Focus", "Short", "Long"], current) {
                            self.pomodoro.set_mode(modes[idx]);
                        }
                        ui.add_space(8.0);
                        ui.vertical_centered(|ui| {
                            // Clean Inter at 28 — no mono/serif novelty.
                            ui.label(
                                RichText::new(self.pomodoro.display())
                                    .size(28.0)
                                    .color(pal.text),
                            );
                            ui.label(
                                RichText::new(self.pomodoro.label())
                                    .size(12.0)
                                    .color(pal.secondary),
                            );
                        });
                        ui.add_space(6.0);
                        components::progress_bar(ui, &pal, timer_frac);
                        ui.add_space(10.0);
                        let w = ui.available_width();
                        if self.pomodoro.running {
                            if ui
                                .add_sized(
                                    [w, 32.0],
                                    egui::Button::new(
                                        RichText::new("Pause").color(pal.on_primary),
                                    )
                                    .fill(pal.primary)
                                    .stroke(Stroke::NONE)
                                    .rounding(crate::theme::R_SM),
                                )
                                .clicked()
                            {
                                self.pomodoro.pause();
                            }
                        } else if ui
                            .add_sized(
                                [w, 32.0],
                                egui::Button::new(
                                    RichText::new("Start focus").color(pal.on_primary),
                                )
                                .fill(pal.primary)
                                .stroke(Stroke::NONE)
                                .rounding(crate::theme::R_SM),
                            )
                            .clicked()
                        {
                            self.pomodoro.start();
                        }
                        ui.add_space(4.0);
                        ui.vertical_centered(|ui| {
                            if components::secondary_button(ui, &pal, "Reset").clicked() {
                                self.pomodoro.reset();
                            }
                        });
                        if let Some(note) = &self.pomodoro.note {
                            ui.add_space(4.0);
                            ui.label(RichText::new(note).size(12.0).color(pal.secondary));
                        }
                        if self.pomodoro.focus_count > 0 {
                            ui.add_space(2.0);
                            ui.label(
                                RichText::new(format!(
                                    "{} focus session(s) completed",
                                    self.pomodoro.focus_count
                                ))
                                .size(11.5)
                                .color(pal.muted),
                            );
                        }
                    });
                });
            });

        self.sec_cal = sec_cal;
        self.sec_todo = sec_todo;
        self.sec_timer = sec_timer;

        if let Some(w) = new_w {
            if (w - self.right_width).abs() > 2.0 {
                self.right_width = w;
                self.layout_dirty = true;
            }
        }
        if collapse {
            self.right_open = false;
            self.layout_dirty = true;
        }
        if go_today {
            self.open_today();
        }
        if let Some(view) = go {
            self.open_view(view);
        }
        if let Some(d) = date_clicked {
            self.selected_bs = d;
            self.right_cal.year = d.year;
            self.right_cal.month = d.month;
        }
        for (id, done) in toggles {
            self.toggle_task(&id, done);
        }
        if add_quick {
            self.quick_add_open = false;
        }
        if add_quick && !self.quick_task.trim().is_empty() {
            let title = self.quick_task.trim().to_string();
            let created = match &self.db {
                Some(db) => db.create_task(&self.workspace_id, &title).ok(),
                None => None,
            };
            if let Some(task_id) = created {
                if let Some(db) = &self.db {
                    let _ = db.set_task_due_date(&task_id, Some(&selected_iso));
                }
                self.quick_task.clear();
                self.reload_tasks();
            }
        }
    }

    pub fn show_right_rail(&mut self, ctx: &egui::Context) {
        let pal = self.pal();
        let active = self.active_view();
        let today_active =
            matches!(&active, TabView::Note(rel) if *rel == self.today_rel());
        let mut open = false;
        let mut go: Option<TabView> = None;
        let mut go_today = false;
        egui::SidePanel::right("right_rail")
            .exact_width(44.0)
            .resizable(false)
            .frame(egui::Frame::none().fill(pal.sidebar))
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(8.0);
                    if components::icon_button(ui, &pal, Icon::PanelLeft, "Open Today panel (Ctrl+Shift+B)").clicked() {
                        open = true;
                    }
                    ui.separator();
                    // Same four view icons as the open panel, vertical.
                    if components::icon_button_active(ui, &pal, Icon::Clock, "Today", today_active)
                        .clicked()
                    {
                        go_today = true;
                    }
                    if components::icon_button_active(
                        ui,
                        &pal,
                        Icon::Calendar,
                        "Calendar",
                        active == TabView::Calendar,
                    )
                    .clicked()
                    {
                        go = Some(TabView::Calendar);
                    }
                    if components::icon_button_active(
                        ui,
                        &pal,
                        Icon::Tasks,
                        "Tasks",
                        active == TabView::Tasks,
                    )
                    .clicked()
                    {
                        go = Some(TabView::Tasks);
                    }
                    if components::icon_button_active(
                        ui,
                        &pal,
                        Icon::Board,
                        "Board",
                        active == TabView::Board,
                    )
                    .clicked()
                    {
                        go = Some(TabView::Board);
                    }
                    ui.separator();
                    ui.label(
                        RichText::new(format_bs_en(self.selected_bs))
                            .size(10.5)
                            .color(pal.muted),
                    );
                    ui.separator();
                    ui.label(
                        RichText::new(self.pomodoro.display()).size(11.0).color(pal.secondary),
                    );
                });
            });
        if open {
            self.right_open = true;
            self.layout_dirty = true;
        }
        if go_today {
            self.open_today();
        }
        if let Some(view) = go {
            self.open_view(view);
        }
    }
}
