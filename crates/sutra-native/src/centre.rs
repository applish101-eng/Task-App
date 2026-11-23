//! Central workspace: custom tab bar + one view per tab kind, laid out on a
//! comfortable document canvas (max ~860 px, centered) except the calendar,
//! which uses the full width. Tabs are open views, not data — closing one
//! never deletes anything.

use eframe::egui::{self, RichText};
use std::time::Instant;
use sutra_core::calendar::{ad_to_bs, format_bs_en, AdDate};

use crate::app::{SutraApp, TabView};
use crate::calendar::{self, today_ad};
use crate::components::{self, TabClick};
use crate::icons::Icon;
use crate::theme::{self, Palette};

fn due_label(iso: &str) -> Option<String> {
    let mut parts = iso.split('-');
    let y: i32 = parts.next()?.parse().ok()?;
    let m: u32 = parts.next()?.parse().ok()?;
    let d: u32 = parts.next()?.parse().ok()?;
    let bs = ad_to_bs(AdDate { year: y, month: m, day: d }).ok()?;
    Some(format_bs_en(bs))
}

fn stat(ui: &mut egui::Ui, pal: &Palette, value: &str, label: &str) {
    egui::Frame::none()
        .fill(pal.faint)
        .rounding(8.0)
        .inner_margin(egui::Margin::symmetric(14.0, 10.0))
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new(value).size(20.0).strong().color(pal.text));
                ui.label(RichText::new(label).size(11.5).color(pal.muted));
            });
        });
}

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
        let pal = theme::palette(self.dark);
        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(pal.surface)
                    .inner_margin(egui::Margin::symmetric(14.0, 0.0)),
            )
            .show(ctx, |ui| {
                if let Some(err) = &self.db_error {
                    ui.add_space(24.0);
                    ui.heading("Database problem");
                    ui.label(err.clone());
                    ui.label("Your data has not been touched. Fix the problem and restart Sutra.");
                    return;
                }

                // ---- tab bar ----
                let mut activate: Option<usize> = None;
                let mut close: Option<usize> = None;
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    egui::ScrollArea::horizontal()
                        .id_salt("tabbar_scroll")
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            for (i, tab) in self.tabs.clone().iter().enumerate() {
                                let title = self.tab_title(tab);
                                match components::tab(
                                    ui,
                                    &pal,
                                    &title,
                                    self.active_tab == i,
                                    *tab != TabView::Home,
                                ) {
                                    TabClick::Activate => activate = Some(i),
                                    TabClick::Close => close = Some(i),
                                    TabClick::None => {}
                                }
                                ui.add_space(2.0);
                            }
                        });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if self.dirty {
                            ui.label(RichText::new("Unsaved changes…").size(12.0).color(pal.muted));
                        } else {
                            ui.label(RichText::new(&self.status).size(12.0).color(pal.muted));
                        }
                    });
                });
                let rect = ui.max_rect();
                ui.painter().hline(
                    rect.left()..=rect.right(),
                    ui.cursor().top(),
                    egui::Stroke::new(1.0, pal.border),
                );
                ui.add_space(4.0);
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
                        ui.add_space(8.0);
                        calendar::show(ui, &mut self.full_cal, &days);
                    }
                    TabView::Search => self.search_view(ui),
                }
            });
    }

    fn home_view(&mut self, ui: &mut egui::Ui) {
        let pal = theme::palette(self.dark);
        egui::ScrollArea::vertical().show(ui, |ui| {
            components::canvas(ui, 860.0, |ui| {
                ui.add_space(18.0);
                ui.label(RichText::new("My Workspace").size(26.0).strong().color(pal.text));
                ui.label(
                    RichText::new("Your pages, projects and work")
                        .size(13.5)
                        .color(pal.secondary),
                );
                ui.add_space(14.0);
                let today = today_ad();
                let bs = ad_to_bs(today).ok();
                ui.label(
                    RichText::new(format!(
                        "Today · {} · AD {}-{:02}-{:02}",
                        bs.map(format_bs_en).unwrap_or_default(),
                        today.year,
                        today.month,
                        today.day
                    ))
                    .size(13.0)
                    .color(pal.secondary),
                );
                ui.add_space(12.0);
                let open_tasks = self.tasks.iter().filter(|t| t.status != "done").count();
                ui.horizontal(|ui| {
                    stat(ui, &pal, &self.pages.len().to_string(), "Pages");
                    stat(ui, &pal, &open_tasks.to_string(), "Open tasks");
                    stat(ui, &pal, &self.events.len().to_string(), "Events");
                });
                ui.add_space(20.0);
                components::section_label(ui, &pal, "Recently opened");
                let mut open: Option<String> = None;
                if self.recents.is_empty() {
                    ui.label(
                        RichText::new("Pages you open will appear here.")
                            .size(13.0)
                            .color(pal.muted),
                    );
                }
                for id in self.recents.clone() {
                    if components::nav_row(ui, &pal, Icon::Page, &self.page_title(&id), false)
                        .clicked()
                    {
                        open = Some(id);
                    }
                }
                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    if components::primary_button(ui, "+ New page").clicked() {
                        self.create_page_and_open("Untitled");
                    }
                    if components::secondary_button(ui, &pal, "Open tasks").clicked() {
                        self.open_view(TabView::Tasks);
                    }
                });
                if let Some(id) = open {
                    self.open_view(TabView::Page(id));
                }
            });
        });
    }

    fn page_view(&mut self, ui: &mut egui::Ui) {
        let pal = theme::palette(self.dark);
        let Some(page_id) = self.open_page_id.clone() else {
            ui.label("This page is no longer available.");
            return;
        };
        if self.active_view() != TabView::Page(page_id.clone()) {
            return;
        }
        components::canvas(ui, 860.0, |ui| {
            ui.add_space(18.0);
            let title_resp = ui.add(
                egui::TextEdit::singleline(&mut self.title_buf)
                    .font(egui::TextStyle::Heading)
                    .frame(false)
                    .hint_text("Untitled")
                    .desired_width(f32::INFINITY),
            );
            if title_resp.changed() {
                self.dirty = true;
                self.last_edit = Some(Instant::now());
            }
            if self.dirty {
                ui.label(RichText::new("Unsaved changes…").size(11.5).color(pal.muted));
            }
            ui.add_space(6.0);
            egui::ScrollArea::vertical().show(ui, |ui| {
                let body_resp = ui.add(
                    egui::TextEdit::multiline(&mut self.body_buf)
                        .frame(false)
                        .hint_text("Start writing…")
                        .desired_width(f32::INFINITY)
                        .desired_rows(28),
                );
                if body_resp.changed() {
                    self.dirty = true;
                    self.last_edit = Some(Instant::now());
                }
            });
        });
    }

    fn tasks_view(&mut self, ui: &mut egui::Ui) {
        let pal = theme::palette(self.dark);
        egui::ScrollArea::vertical().show(ui, |ui| {
            components::canvas(ui, 860.0, |ui| {
                ui.add_space(18.0);
                ui.label(RichText::new("Tasks").size(24.0).strong().color(pal.text));
                ui.add_space(12.0);
                let mut add = false;
                ui.horizontal(|ui| {
                    let w = (ui.available_width() - 108.0).max(120.0);
                    let resp = ui.add_sized(
                        [w, 32.0],
                        egui::TextEdit::singleline(&mut self.new_task)
                            .hint_text("Add a task and press Enter…"),
                    );
                    if components::primary_button(ui, "Add task").clicked() {
                        add = true;
                    }
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        add = true;
                    }
                });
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
                ui.add_space(16.0);

                let rows: Vec<(String, String, bool, Option<String>)> = self
                    .tasks
                    .iter()
                    .map(|t| {
                        (
                            t.id.clone(),
                            t.title.clone(),
                            t.status == "done",
                            t.due_date.clone(),
                        )
                    })
                    .collect();
                let mut toggles: Vec<(String, bool)> = Vec::new();
                let render_group = |ui: &mut egui::Ui,
                                    label: &str,
                                    want_done: bool,
                                    toggles: &mut Vec<(String, bool)>| {
                    let group: Vec<_> = rows.iter().filter(|r| r.2 == want_done).collect();
                    if group.is_empty() {
                        return;
                    }
                    components::section_label(ui, &pal, label);
                    for (id, title, done, due) in group {
                        let meta = due.as_deref().and_then(due_label);
                        if let Some(new_done) = components::task_row(
                            ui,
                            &pal,
                            title,
                            *done,
                            meta.as_deref(),
                        ) {
                            toggles.push((id.clone(), new_done));
                        }
                    }
                    ui.add_space(10.0);
                };
                render_group(ui, "To do", false, &mut toggles);
                render_group(ui, "Completed", true, &mut toggles);
                if rows.is_empty() {
                    ui.label(
                        RichText::new("No tasks yet — add your first one above.")
                            .size(13.0)
                            .color(pal.muted),
                    );
                }
                for (id, done) in toggles {
                    self.toggle_task(&id, done);
                }
            });
        });
    }

    fn search_view(&mut self, ui: &mut egui::Ui) {
        let pal = theme::palette(self.dark);
        egui::ScrollArea::vertical().show(ui, |ui| {
            components::canvas(ui, 860.0, |ui| {
                ui.add_space(18.0);
                ui.label(RichText::new("Search").size(24.0).strong().color(pal.text));
                ui.add_space(12.0);
                let mut run = false;
                ui.horizontal(|ui| {
                    let w = (ui.available_width() - 100.0).max(120.0);
                    let resp = ui.add_sized(
                        [w, 32.0],
                        egui::TextEdit::singleline(&mut self.search_query)
                            .hint_text("Search pages and content…"),
                    );
                    if components::primary_button(ui, "Search").clicked() {
                        run = true;
                    }
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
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
                ui.add_space(14.0);
                let mut open: Option<String> = None;
                for (etype, eid, title) in &self.search_results {
                    if etype == "page" {
                        if components::nav_row(ui, &pal, Icon::Page, title, false).clicked() {
                            open = Some(eid.clone());
                        }
                    } else {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(etype).size(11.5).color(pal.muted));
                            ui.label(RichText::new(title).size(13.5).color(pal.text));
                        });
                    }
                }
                if self.search_results.is_empty() {
                    ui.label(
                        RichText::new("No results yet — try a word from a page title or body.")
                            .size(13.0)
                            .color(pal.muted),
                    );
                }
                if let Some(id) = open {
                    self.open_view(TabView::Page(id));
                }
            });
        });
    }
}
