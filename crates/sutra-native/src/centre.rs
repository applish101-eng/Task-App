//! Central workspace: the tab bar and one view per tab kind.
//! Tabs are open views, not data — closing one never deletes anything.

use eframe::egui;
use std::time::Instant;
use sutra_core::calendar::format_bs_en;

use crate::app::{SutraApp, TabView};
use crate::calendar::{self, today_ad};
use sutra_core::calendar::ad_to_bs;

impl SutraApp {
    fn tab_title(&self, tab: &TabView) -> String {
        match tab {
            TabView::Home => "Home".to_string(),
            TabView::Page(id) => self.page_title(id),
            TabView::Tasks => "Tasks".to_string(),
            TabView::Calendar => "Calendar".to_string(),
            TabView::Search => "Search".to_string(),
        }
    }

    pub fn show_centre(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default().show(ctx, |ui| {
            if let Some(err) = &self.db_error {
                ui.heading("Database problem");
                ui.label(err.clone());
                ui.label("Your data has not been touched. Fix the problem and restart Sutra.");
                return;
            }

            // ---- tab bar ----
            let mut activate: Option<usize> = None;
            let mut close: Option<usize> = None;
            ui.horizontal(|ui| {
                egui::ScrollArea::horizontal()
                    .id_salt("tabbar_scroll")
                    .show(ui, |ui| {
                        for (i, tab) in self.tabs.clone().iter().enumerate() {
                            let title = self.tab_title(tab);
                            ui.horizontal(|ui| {
                                if ui
                                    .selectable_label(self.active_tab == i, &title)
                                    .clicked()
                                {
                                    activate = Some(i);
                                }
                                if *tab != TabView::Home
                                    && ui.small_button("×").on_hover_text("Close tab").clicked()
                                {
                                    close = Some(i);
                                }
                            });
                        }
                    });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if self.dirty {
                        ui.weak("Unsaved changes…");
                    } else {
                        ui.weak(&self.status);
                    }
                });
            });
            ui.separator();
            if let Some(i) = close {
                self.close_tab(i);
            } else if let Some(i) = activate {
                self.activate_tab(i);
            }

            // ---- active view ----
            match self.active_view() {
                TabView::Home => self.home_view(ui),
                TabView::Page(_) => self.page_view(ui),
                TabView::Tasks => self.tasks_view(ui),
                TabView::Calendar => {
                    let days = self.marked_days();
                    calendar::show(ui, &mut self.full_cal, &days);
                }
                TabView::Search => self.search_view(ui),
            }
        });
    }

    fn home_view(&mut self, ui: &mut egui::Ui) {
        ui.heading("My Workspace");
        ui.weak("Your pages, projects and work");
        ui.add_space(8.0);
        let today = today_ad();
        let bs = ad_to_bs(today).ok();
        ui.label(format!(
            "Today: {} · AD {}-{:02}-{:02}",
            bs.map(format_bs_en).unwrap_or_default(),
            today.year,
            today.month,
            today.day
        ));
        let open_tasks = self.tasks.iter().filter(|t| t.status != "done").count();
        ui.label(format!(
            "{} pages · {} open tasks · {} events",
            self.pages.len(),
            open_tasks,
            self.events.len()
        ));
        ui.add_space(10.0);
        ui.strong("Recently opened");
        let mut open: Option<String> = None;
        if self.recents.is_empty() {
            ui.weak("Pages you open will appear here.");
        }
        for id in self.recents.clone() {
            if ui.link(self.page_title(&id)).clicked() {
                open = Some(id);
            }
        }
        ui.add_space(10.0);
        if ui.button("＋ New page").clicked() {
            self.create_page_and_open("Untitled");
        }
        if let Some(id) = open {
            self.open_view(TabView::Page(id));
        }
    }

    fn page_view(&mut self, ui: &mut egui::Ui) {
        let Some(page_id) = self.open_page_id.clone() else {
            ui.label("This page is no longer available.");
            return;
        };
        if self.active_view() != TabView::Page(page_id.clone()) {
            return;
        }
        let title_resp = ui.add(
            egui::TextEdit::singleline(&mut self.title_buf)
                .font(egui::TextStyle::Heading)
                .desired_width(f32::INFINITY),
        );
        if title_resp.changed() {
            self.dirty = true;
            self.last_edit = Some(Instant::now());
        }
        ui.separator();
        egui::ScrollArea::vertical().show(ui, |ui| {
            let body_resp = ui.add(
                egui::TextEdit::multiline(&mut self.body_buf)
                    .desired_width(f32::INFINITY)
                    .desired_rows(30),
            );
            if body_resp.changed() {
                self.dirty = true;
                self.last_edit = Some(Instant::now());
            }
        });
        ui.horizontal(|ui| {
            if ui.button("Save now").clicked() {
                self.save_current();
            }
            if self.dirty {
                ui.weak("Unsaved changes…");
            }
        });
    }

    fn tasks_view(&mut self, ui: &mut egui::Ui) {
        ui.heading("Tasks");
        ui.horizontal(|ui| {
            let resp = ui.add(
                egui::TextEdit::singleline(&mut self.new_task)
                    .hint_text("New task…")
                    .desired_width(320.0),
            );
            let add = ui.button("Add task").clicked()
                || (resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
            if add && !self.new_task.trim().is_empty() {
                let title = self.new_task.trim().to_string();
                let created = match &self.db {
                    Some(db) => db.create_task(&self.workspace_id, &title).ok(),
                    None => None,
                };
                if created.is_some() {
                    self.new_task.clear();
                    self.reload_tasks();
                }
            }
        });
        ui.separator();
        let rows: Vec<(String, String, bool, Option<String>)> = self
            .tasks
            .iter()
            .map(|t| (t.id.clone(), t.title.clone(), t.status == "done", t.due_date.clone()))
            .collect();
        let mut toggles: Vec<(String, bool)> = Vec::new();
        egui::ScrollArea::vertical().show(ui, |ui| {
            for (id, title, done, due) in &rows {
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
                    if let Some(d) = due {
                        ui.weak(format!("due {d}"));
                    }
                });
            }
            if rows.is_empty() {
                ui.label("No tasks yet.");
            }
        });
        for (id, done) in toggles {
            self.toggle_task(&id, done);
        }
    }

    fn search_view(&mut self, ui: &mut egui::Ui) {
        ui.heading("Search");
        let mut run = false;
        ui.horizontal(|ui| {
            let resp = ui.add(
                egui::TextEdit::singleline(&mut self.search_query)
                    .hint_text("Search pages and content…")
                    .desired_width(320.0),
            );
            if ui.button("Search").clicked()
                || (resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
            {
                run = true;
            }
        });
        if run && !self.search_query.trim().is_empty() {
            if let Some(db) = &self.db {
                if let Ok(results) = db.search(self.search_query.trim()) {
                    self.search_results = results;
                }
            }
        }
        ui.separator();
        let mut open: Option<String> = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            for (etype, eid, title) in &self.search_results {
                ui.horizontal(|ui| {
                    ui.weak(etype);
                    if etype == "page" {
                        if ui.link(title).clicked() {
                            open = Some(eid.clone());
                        }
                    } else {
                        ui.label(title);
                    }
                });
            }
            if self.search_results.is_empty() {
                ui.weak("No results yet — try a word from a page title or body.");
            }
        });
        if let Some(id) = open {
            self.open_view(TabView::Page(id));
        }
    }
}
