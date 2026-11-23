//! Right sidebar: the global daily companion — compact BS/AD calendar,
//! to-do for the selected date, and the Pomodoro focus timer. It renders the
//! same task data as the centre; nothing here owns separate records.

use eframe::egui;
use sutra_core::calendar::{bs_to_ad, format_bs_en, BsDate};

use crate::app::SutraApp;
use crate::calendar;
use crate::pomodoro::Mode;

const WEEKDAYS: [&str; 7] = [
    "Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday",
];

impl SutraApp {
    pub fn show_right(&mut self, ctx: &egui::Context) {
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

        let mut new_w: Option<f32> = None;
        let mut collapse = false;
        let mut toggles: Vec<(String, bool)> = Vec::new();
        let mut add_quick = false;
        let mut date_clicked: Option<BsDate> = None;

        egui::SidePanel::right("right_panel")
            .resizable(true)
            .default_width(self.right_width)
            .width_range(240.0..=420.0)
            .show(ctx, |ui| {
                new_w = Some(ui.max_rect().width());
                ui.horizontal(|ui| {
                    ui.heading("Today");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("»").on_hover_text("Collapse panel (Ctrl+Shift+B)").clicked() {
                            collapse = true;
                        }
                    });
                });
                ui.strong(format!(
                    "{} · {}",
                    format_bs_en(self.selected_bs),
                    weekday
                ));
                if let Some(ad) = selected_ad {
                    ui.weak(format!("AD {}-{:02}-{:02}", ad.year, ad.month, ad.day));
                }
                ui.separator();

                egui::ScrollArea::vertical().show(ui, |ui| {
                    egui::CollapsingHeader::new("Calendar")
                        .default_open(true)
                        .show(ui, |ui| {
                            if let Some(d) =
                                calendar::compact(ui, &mut self.right_cal, self.selected_bs, &marked)
                            {
                                date_clicked = Some(d);
                            }
                        });

                    egui::CollapsingHeader::new("To Do")
                        .default_open(true)
                        .show(ui, |ui| {
                            ui.weak(format!("For {}", format_bs_en(self.selected_bs)));
                            for (id, title, done) in &due_tasks {
                                let mut checked = *done;
                                ui.horizontal(|ui| {
                                    if ui.checkbox(&mut checked, "").changed() {
                                        toggles.push((id.clone(), checked));
                                    }
                                    let mut txt = egui::RichText::new(title);
                                    if *done {
                                        txt = txt.strikethrough().weak();
                                    }
                                    ui.label(txt);
                                });
                            }
                            if due_tasks.is_empty() {
                                ui.weak("Nothing due on this date.");
                            }
                            ui.horizontal(|ui| {
                                let resp = ui.add(
                                    egui::TextEdit::singleline(&mut self.quick_task)
                                        .hint_text("Add a task for this date…")
                                        .desired_width(170.0),
                                );
                                if ui.button("Add").clicked()
                                    || (resp.lost_focus()
                                        && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                                {
                                    add_quick = true;
                                }
                            });
                            if !anytime.is_empty() {
                                ui.add_space(4.0);
                                ui.weak("Anytime");
                                for (id, title, done) in &anytime {
                                    let mut checked = *done;
                                    ui.horizontal(|ui| {
                                        if ui.checkbox(&mut checked, "").changed() {
                                            toggles.push((id.clone(), checked));
                                        }
                                        ui.label(title);
                                    });
                                }
                            }
                        });

                    egui::CollapsingHeader::new("Focus Timer")
                        .default_open(true)
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                for (mode, label) in [
                                    (Mode::Focus, "Focus"),
                                    (Mode::Break, "Short"),
                                    (Mode::LongBreak, "Long"),
                                ] {
                                    if ui
                                        .selectable_label(self.pomodoro.mode == mode, label)
                                        .clicked()
                                    {
                                        self.pomodoro.set_mode(mode);
                                    }
                                }
                            });
                            ui.label(
                                egui::RichText::new(self.pomodoro.display())
                                    .size(34.0)
                                    .strong(),
                            );
                            ui.weak(self.pomodoro.label());
                            ui.horizontal(|ui| {
                                if self.pomodoro.running {
                                    if ui.button("⏸ Pause").clicked() {
                                        self.pomodoro.pause();
                                    }
                                } else if ui.button("▶ Start").clicked() {
                                    self.pomodoro.start();
                                }
                                if ui.button("Reset").clicked() {
                                    self.pomodoro.reset();
                                }
                            });
                            if let Some(note) = &self.pomodoro.note {
                                ui.label(note);
                            }
                            if self.pomodoro.focus_count > 0 {
                                ui.weak(format!(
                                    "Focus sessions completed: {}",
                                    self.pomodoro.focus_count
                                ));
                            }
                        });
                });
            });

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
        if let Some(d) = date_clicked {
            self.selected_bs = d;
            self.right_cal.year = d.year;
            self.right_cal.month = d.month;
        }
        for (id, done) in toggles {
            self.toggle_task(&id, done);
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
        egui::SidePanel::right("right_rail")
            .exact_width(44.0)
            .resizable(false)
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    if ui.button("«").on_hover_text("Open Today panel (Ctrl+Shift+B)").clicked() {
                        self.right_open = true;
                        self.layout_dirty = true;
                    }
                    ui.separator();
                    ui.label("📅").on_hover_text("Calendar");
                    ui.small(format_bs_en(self.selected_bs));
                    ui.separator();
                    ui.label("⏱").on_hover_text("Focus timer");
                    ui.small(self.pomodoro.display());
                });
            });
    }
}
