//! Central workspace: one active view at a time, switched from the
//! sidebar (there is no tab bar), laid out on a comfortable document
//! canvas (max ~860 px, centered) except the calendar and board, which
//! use the full width.

use eframe::egui::{self, RichText};
use std::time::Instant;
use sutra_core::calendar::{ad_to_bs, format_bs_en, AdDate};

use crate::app::{SutraApp, TabView};
use crate::calendar::today_ad;
use crate::components;
use crate::icons::Icon;
use crate::theme::Palette;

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
        .inner_margin(egui::Margin::symmetric(12.0, 8.0))
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new(value).size(20.0).strong().color(pal.text));
                ui.label(RichText::new(label).size(11.5).color(pal.muted));
            });
        });
}

impl SutraApp {
    pub fn show_centre(&mut self, ctx: &egui::Context) {
        let pal = self.pal();
        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(pal.workspace)
                    .inner_margin(egui::Margin::symmetric(16.0, 0.0)),
            )
            .show(ctx, |ui| {
                if let Some(err) = &self.db_error {
                    ui.add_space(16.0);
                    ui.heading("Database problem");
                    ui.label(err.clone());
                    ui.label("Your data has not been touched. Fix the problem and restart LifeOS.");
                    return;
                }

                // No tab bar (removed at the user's request, 2026-12-01):
                // the sidebar is the only navigation. The tab state in
                // app.rs still tracks the active view internally.
                ui.add_space(2.0);

                // ---- active view ----
                match self.active_view() {
                    TabView::Home => self.home_view(ui),
                    TabView::Page(_) => self.page_view(ui),
                    TabView::Note(_) => self.note_view(ui),
                    TabView::Tasks => self.tasks_view(ui),
                    TabView::Board => self.board_view(ui),
                    TabView::Calendar => {
                        self.calendar_view(ui);
                    }
                    TabView::Search => self.search_view(ui),
                }
            });
    }

    fn home_view(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal();
        egui::ScrollArea::vertical().show(ui, |ui| {
            components::canvas(ui, 860.0, |ui| {
                ui.add_space(12.0);
                ui.label(RichText::new("My Workspace").size(crate::theme::T_HEADING).strong().color(pal.text));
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
                ui.add_space(14.0);
                components::section_label(ui, &pal, "Today");
                let today_iso = format!("{}-{:02}-{:02}", today.year, today.month, today.day);
                let due_today: Vec<(String, String, bool)> = self
                    .tasks
                    .iter()
                    .filter(|t| t.due_date.as_deref() == Some(today_iso.as_str()))
                    .map(|t| (t.id.clone(), t.title.clone(), t.status == "done"))
                    .collect();
                let events_today: Vec<String> = self
                    .events
                    .iter()
                    .filter(|e| e.start_date == today_iso)
                    .map(|e| e.title.clone())
                    .collect();
                let mut toggles: Vec<(String, bool)> = Vec::new();
                for (id, title, done) in &due_today {
                    if let Some(new_done) =
                        components::task_row(ui, &pal, title, *done, None)
                    {
                        toggles.push((id.clone(), new_done));
                    }
                }
                for title in &events_today {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("•").color(pal.accent));
                        ui.label(RichText::new(title).size(13.5).color(pal.text));
                    });
                }
                if due_today.is_empty() && events_today.is_empty() {
                    ui.label(
                        RichText::new("Nothing scheduled for today.")
                            .size(13.0)
                            .color(pal.muted),
                    );
                }
                for (id, done) in toggles {
                    self.toggle_task(&id, done);
                }
                ui.add_space(14.0);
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
                    if components::primary_button(ui, &pal, "New page").clicked() {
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
        let pal = self.pal();
        let Some(page_id) = self.open_page_id.clone() else {
            ui.label("This page is no longer available.");
            return;
        };
        if self.active_view() != TabView::Page(page_id.clone()) {
            return;
        }
        let mode_key = format!("page:{page_id}");
        let rendered = self.editor_rendered(&mode_key);
        let mut open_parent: Option<String> = None;
        let mut pick_mode: Option<bool> = None;
        components::canvas(ui, 720.0, |ui| {
            ui.add_space(10.0);
            // Header row: breadcrumb left, save status + mode pill right.
            ui.horizontal(|ui| {
                let parent = self
                    .pages
                    .iter()
                    .find(|p| p.id == page_id)
                    .and_then(|p| p.parent_id.clone());
                if let Some(par) = parent {
                    let par_title = self.page_title(&par);
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(&par_title).size(12.0).color(pal.secondary),
                            )
                            .fill(egui::Color32::TRANSPARENT)
                            .stroke(egui::Stroke::NONE),
                        )
                        .clicked()
                    {
                        open_parent = Some(par);
                    }
                    ui.label(RichText::new("/").size(12.0).color(pal.muted));
                }
                ui.label(RichText::new("Page").size(12.0).color(pal.muted));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    pick_mode = components::mode_pill(ui, &pal, rendered);
                    ui.add_space(8.0);
                    if self.dirty {
                        ui.label(
                            RichText::new("Unsaved changes…").size(12.0).color(pal.muted),
                        );
                    } else {
                        ui.label(RichText::new(&self.status).size(12.0).color(pal.muted));
                    }
                });
            });
            ui.add_space(8.0);
            let title_resp = ui.add(
                egui::TextEdit::singleline(&mut self.title_buf)
                    .font(egui::FontId::new(28.0, egui::FontFamily::Name("Inter-Bold".into())))
                    .text_color(pal.text)
                    .frame(false)
                    .hint_text("Untitled")
                    .desired_width(f32::INFINITY),
            );
            if title_resp.changed() {
                self.dirty = true;
                self.last_edit = Some(Instant::now());
            }
            ui.add_space(6.0);
            egui::ScrollArea::vertical()
                .id_salt("editor_scroll")
                .show(ui, |ui| {
                    if rendered {
                        let text = self.body_buf.clone();
                        crate::markdown::render(ui, &pal, &text);
                    } else {
                        let body_resp = ui.add(
                            egui::TextEdit::multiline(&mut self.body_buf)
                                .font(egui::FontId::monospace(13.5))
                                .frame(false)
                                .hint_text("Start writing…")
                                .desired_width(f32::INFINITY)
                                .desired_rows(28),
                        );
                        if body_resp.changed() {
                            self.dirty = true;
                            self.last_edit = Some(Instant::now());
                        }
                    }
                });
        });
        if let Some(r) = pick_mode {
            self.set_editor_rendered(&mode_key, r);
        }
        if let Some(par) = open_parent {
            self.open_view(TabView::Page(par));
        }
    }

    fn note_view(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal();
        let Some(rel) = self.open_note.clone() else {
            ui.label("This note is no longer available.");
            return;
        };
        if self.active_view() != TabView::Note(rel.clone()) {
            return;
        }
        let file_name = rel.rsplit('/').next().unwrap_or(&rel).to_string();
        let stem = file_name.trim_end_matches(".md").to_string();
        let mode_key = format!("note:{rel}");
        let rendered = self.editor_rendered(&mode_key);
        let mut reload = false;
        let mut pick_mode: Option<bool> = None;
        components::canvas(ui, 720.0, |ui| {
            ui.add_space(10.0);
            // Header row: path breadcrumb left; save status, conflict
            // Reload and the Source/Rendered pill top-right.
            ui.horizontal(|ui| {
                ui.label(RichText::new(&rel).size(12.0).color(pal.muted));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    pick_mode = components::mode_pill(ui, &pal, rendered);
                    ui.add_space(8.0);
                    if self.note_conflict {
                        if components::secondary_button(ui, &pal, "Reload").clicked() {
                            reload = true;
                        }
                        ui.label(
                            RichText::new("Changed on disk — reload to see the other version")
                                .size(12.0)
                                .color(crate::theme::DANGER),
                        );
                    } else if self.dirty {
                        ui.label(
                            RichText::new("Unsaved changes…").size(12.0).color(pal.muted),
                        );
                    } else {
                        ui.label(RichText::new(&self.status).size(12.0).color(pal.muted));
                    }
                });
            });
            ui.add_space(8.0);
            ui.label(
                RichText::new(&stem)
                    .size(28.0)
                    .family(egui::FontFamily::Name("Inter-Bold".into()))
                    .color(pal.text),
            );
            ui.add_space(6.0);
            egui::ScrollArea::vertical()
                .id_salt("editor_scroll")
                .show(ui, |ui| {
                    if rendered {
                        let text = self.body_buf.clone();
                        crate::markdown::render(ui, &pal, &text);
                    } else {
                        let body_resp = ui.add(
                            egui::TextEdit::multiline(&mut self.body_buf)
                                .font(egui::FontId::monospace(13.5))
                                .frame(false)
                                .hint_text("Start writing…")
                                .desired_width(f32::INFINITY)
                                .desired_rows(28),
                        );
                        if body_resp.changed() {
                            self.dirty = true;
                            self.last_edit = Some(Instant::now());
                        }
                    }
                });
        });
        if let Some(r) = pick_mode {
            self.set_editor_rendered(&mode_key, r);
        }
        if reload {
            self.load_note(&rel);
        }
    }

    fn tasks_view(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal();
        egui::ScrollArea::vertical().show(ui, |ui| {
            components::canvas(ui, 860.0, |ui| {
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Tasks").size(crate::theme::T_TITLE).strong().color(pal.text));
                    let open_n = self.tasks.iter().filter(|t| t.status != "done").count();
                    ui.label(
                        RichText::new(format!("{open_n} open · {} total", self.tasks.len()))
                            .size(12.5)
                            .color(pal.muted),
                    );
                });
                ui.add_space(8.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(280.0, 28.0),
                    egui::Layout::left_to_right(egui::Align::TOP),
                    |ui| {
                        if let Some(idx) = components::segmented(
                            ui,
                            &pal,
                            &["All", "Active", "Completed"],
                            self.task_filter as usize,
                        ) {
                            self.task_filter = idx as u8;
                        }
                    },
                );
                ui.add_space(12.0);
                let mut add = false;
                ui.horizontal(|ui| {
                    let w = (ui.available_width() - 108.0).max(120.0);
                    let resp = ui.add_sized(
                        [w, 32.0],
                        egui::TextEdit::singleline(&mut self.new_task)
                            .hint_text("Add a task and press Enter…"),
                    );
                    if components::primary_button(ui, &pal, "Add task").clicked() {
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
                if self.task_filter != 2 {
                    render_group(ui, "To do", false, &mut toggles);
                }
                if self.task_filter != 1 {
                    render_group(ui, "Completed", true, &mut toggles);
                }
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
        let pal = self.pal();
        egui::ScrollArea::vertical().show(ui, |ui| {
            components::canvas(ui, 860.0, |ui| {
                ui.add_space(12.0);
                ui.label(RichText::new("Search").size(crate::theme::T_TITLE).strong().color(pal.text));
                ui.add_space(12.0);
                let mut run = false;
                ui.horizontal(|ui| {
                    let w = (ui.available_width() - 100.0).max(120.0);
                    let resp = ui.add_sized(
                        [w, 32.0],
                        egui::TextEdit::singleline(&mut self.search_query)
                            .hint_text("Search pages and content…"),
                    );
                    if components::primary_button(ui, &pal, "Search").clicked() {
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
                    self.search_vault_results = match &self.vault {
                        Some(vault) => vault.search(self.search_query.trim()),
                        None => Vec::new(),
                    };
                }
                ui.add_space(14.0);
                let mut open_note: Option<String> = None;
                if !self.search_vault_results.is_empty() {
                    components::section_label(ui, &pal, "Vault notes");
                    for (rel, snippet) in &self.search_vault_results {
                        let stem = rel
                            .rsplit('/')
                            .next()
                            .unwrap_or(rel)
                            .trim_end_matches(".md");
                        if components::nav_row(ui, &pal, Icon::Page, stem, false).clicked() {
                            open_note = Some(rel.clone());
                        }
                        if !snippet.is_empty() {
                            ui.horizontal(|ui| {
                                ui.add_space(29.0);
                                ui.label(
                                    RichText::new(snippet).size(12.0).color(pal.muted),
                                );
                            });
                        }
                    }
                    ui.add_space(10.0);
                }
                if !self.search_results.is_empty() {
                    components::section_label(ui, &pal, "Pages and tasks");
                }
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
                if self.search_results.is_empty() && self.search_vault_results.is_empty() {
                    ui.label(
                        RichText::new("No results yet — try a word from a note, page title or body.")
                            .size(13.0)
                            .color(pal.muted),
                    );
                }
                if let Some(rel) = open_note {
                    self.open_view(TabView::Note(rel));
                }
                if let Some(id) = open {
                    self.open_view(TabView::Page(id));
                }
            });
        });
    }
}
