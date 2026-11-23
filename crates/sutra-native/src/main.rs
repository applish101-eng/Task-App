//! Sutra — native desktop shell (eframe/egui). No WebView, no browser engine:
//! the window is drawn by Rust (OpenGL via glow) and all data goes through the
//! same sutra-db SQLite layer and sutra-core calendar engine as the Tauri build.
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod calendar;

use eframe::egui;
use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Instant;
use sutra_core::calendar::{ad_to_bs, AdDate};
use sutra_db::{now_ms, BlockIn, Db, EventOut, TaskOut};

#[derive(PartialEq, Clone, Copy)]
enum Tab {
    Pages,
    Tasks,
    Calendar,
}

struct SutraApp {
    db: Option<Db>,
    db_error: Option<String>,
    workspace_id: String,
    pages: Vec<(String, Option<String>, String)>,
    selected: Option<String>,
    title_buf: String,
    body_buf: String,
    block_ids: Vec<String>,
    dirty: bool,
    last_edit: Option<Instant>,
    status: String,
    tab: Tab,
    tasks: Vec<TaskOut>,
    new_task: String,
    events: Vec<EventOut>,
    cal: calendar::CalState,
    id_counter: u64,
}

impl SutraApp {
    fn new() -> Self {
        let mut app = SutraApp {
            db: None,
            db_error: None,
            workspace_id: String::new(),
            pages: Vec::new(),
            selected: None,
            title_buf: String::new(),
            body_buf: String::new(),
            block_ids: Vec::new(),
            dirty: false,
            last_edit: None,
            status: String::new(),
            tab: Tab::Pages,
            tasks: Vec::new(),
            new_task: String::new(),
            events: Vec::new(),
            cal: calendar::CalState::current(),
            id_counter: 0,
        };
        app.open_db();
        app
    }

    fn db_path() -> PathBuf {
        let base = dirs::data_dir().unwrap_or_else(|| PathBuf::from("."));
        base.join("Sutra").join("sutra.db")
    }

    fn open_db(&mut self) {
        let path = Self::db_path();
        let fresh = !path.exists();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        match Db::open(&path) {
            Ok(db) => {
                if let Err(e) = db.migrate() {
                    self.db_error = Some(format!("Database migration failed: {e}"));
                    return;
                }
                match db.get_or_create_default_workspace("Personal") {
                    Ok(ws) => {
                        self.workspace_id = ws;
                        self.db = Some(db);
                        if fresh {
                            self.seed_welcome();
                        }
                        self.reload_pages();
                        self.reload_tasks();
                        self.reload_events();
                        if let Some(first) = self.pages.first().map(|p| p.0.clone()) {
                            self.select_page(&first);
                        }
                    }
                    Err(e) => self.db_error = Some(format!("Workspace setup failed: {e}")),
                }
            }
            Err(e) => {
                self.db_error = Some(format!(
                    "Could not open the database at {}: {e}",
                    path.display()
                ));
            }
        }
    }

    fn seed_welcome(&self) {
        let Some(db) = &self.db else { return };
        if let Ok(page_id) = db.create_page(&self.workspace_id, None, "Welcome to Sutra") {
            let body = "Welcome to Sutra — your offline workspace.\n\
                        सुत्रमा स्वागत छ । यो तपाईंको अफलाइन कार्यक्षेत्र हो ।\n\
                        \n\
                        Everything you write is stored in a local SQLite database on this computer. \
                        No account, no cloud.\n\
                        Use the sidebar to create pages, Tasks for your to-dos, and Calendar for the \
                        dual Bikram Sambat / Gregorian view.";
            let blocks: Vec<BlockIn> = body
                .lines()
                .enumerate()
                .map(|(i, line)| BlockIn {
                    id: format!("welcome-{i}"),
                    block_type: "text".to_string(),
                    content_json: serde_json::json!({ "text": line }).to_string(),
                    sort_key: format!("{i:04}"),
                })
                .collect();
            let _ = db.save_page_blocks(&page_id, &blocks);
        }
    }

    fn reload_pages(&mut self) {
        if let Some(db) = &self.db {
            if let Ok(pages) = db.list_pages(&self.workspace_id) {
                self.pages = pages;
            }
        }
    }

    fn reload_tasks(&mut self) {
        if let Some(db) = &self.db {
            if let Ok(tasks) = db.list_tasks(&self.workspace_id) {
                self.tasks = tasks;
            }
        }
    }

    fn reload_events(&mut self) {
        if let Some(db) = &self.db {
            if let Ok(events) = db.list_events(&self.workspace_id) {
                self.events = events;
            }
        }
    }

    fn new_block_id(&mut self) -> String {
        self.id_counter += 1;
        format!("nb{:x}-{}", now_ms(), self.id_counter)
    }

    fn save_current(&mut self) {
        let Some(page_id) = self.selected.clone() else {
            return;
        };
        // Title first (its own op), then the block set. Each database borrow
        // is scoped so it never overlaps a &mut self call.
        let stored_title = self
            .pages
            .iter()
            .find(|p| &p.0 == &page_id)
            .map(|p| p.2.clone());
        if stored_title.as_deref() != Some(self.title_buf.as_str()) {
            let ok = match &self.db {
                Some(db) => db.update_page_title(&page_id, &self.title_buf).is_ok(),
                None => false,
            };
            if ok {
                self.reload_pages();
            }
        }
        let lines: Vec<String> = self.body_buf.split('\n').map(|s| s.to_string()).collect();
        let mut blocks = Vec::with_capacity(lines.len());
        for (i, line) in lines.iter().enumerate() {
            let id = if i < self.block_ids.len() {
                self.block_ids[i].clone()
            } else {
                self.new_block_id()
            };
            blocks.push(BlockIn {
                id,
                block_type: "text".to_string(),
                content_json: serde_json::json!({ "text": line }).to_string(),
                sort_key: format!("{i:04}"),
            });
        }
        let result = match &self.db {
            Some(db) => db.save_page_blocks(&page_id, &blocks),
            None => return,
        };
        match result {
            Ok(()) => {
                self.block_ids = blocks.iter().map(|b| b.id.clone()).collect();
                self.dirty = false;
                self.status = "All changes saved".to_string();
            }
            Err(e) => {
                self.status = format!("Save failed: {e}");
            }
        }
    }

    fn select_page(&mut self, page_id: &str) {
        if self.dirty {
            self.save_current();
        }
        self.selected = Some(page_id.to_string());
        self.title_buf = self
            .pages
            .iter()
            .find(|p| &p.0 == page_id)
            .map(|p| p.2.clone())
            .unwrap_or_default();
        self.body_buf = String::new();
        self.block_ids = Vec::new();
        if let Some(db) = &self.db {
            if let Ok(blocks) = db.get_page_blocks(page_id) {
                self.block_ids = blocks.iter().map(|b| b.id.clone()).collect();
                self.body_buf = blocks
                    .iter()
                    .map(|b| sutra_db::extract_text(&b.content_json))
                    .collect::<Vec<_>>()
                    .join("\n");
            }
        }
        self.dirty = false;
    }

    fn event_bs_days(&self) -> HashSet<(i32, u32, u32)> {
        let mut set = HashSet::new();
        for ev in &self.events {
            let parts: Vec<i32> = ev.start_date.split('-').map(|s| s.parse().unwrap_or(0)).collect();
            if parts.len() == 3 {
                let ad = AdDate { year: parts[0], month: parts[1] as u32, day: parts[2] as u32 };
                if let Ok(bs) = ad_to_bs(ad) {
                    set.insert((bs.year, bs.month, bs.day));
                }
            }
        }
        set
    }
}

impl eframe::App for SutraApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Debounced autosave: 1.2 s after the last edit, and only claim
        // "saved" after the database write actually succeeds.
        if self.dirty {
            if let Some(t) = self.last_edit {
                if t.elapsed() > std::time::Duration::from_millis(1200) {
                    self.save_current();
                }
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(300));
        }

        egui::TopBottomPanel::top("tabs").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("Sutra");
                ui.separator();
                ui.selectable_value(&mut self.tab, Tab::Pages, "📄 Pages");
                ui.selectable_value(&mut self.tab, Tab::Tasks, "✓ Tasks");
                ui.selectable_value(&mut self.tab, Tab::Calendar, "📅 Calendar");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(&self.status);
                });
            });
        });

        if let Some(err) = &self.db_error {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.heading("Database problem");
                ui.label(err);
                ui.label("Your data has not been touched. Fix the problem and restart Sutra.");
            });
            return;
        }

        match self.tab {
            Tab::Pages => self.pages_tab(ctx),
            Tab::Tasks => self.tasks_tab(ctx),
            Tab::Calendar => {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let days = self.event_bs_days();
                    calendar::show(ui, &mut self.cal, &days);
                });
            }
        }
    }
}

impl SutraApp {
    fn pages_tab(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("page_list")
            .default_width(240.0)
            .show(ctx, |ui| {
                if ui.button("＋ New page").clicked() {
                    if let Some(db) = &self.db {
                        if let Ok(id) = db.create_page(&self.workspace_id, None, "Untitled") {
                            self.reload_pages();
                            self.select_page(&id);
                        }
                    }
                }
                ui.separator();
                let mut clicked: Option<String> = None;
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for (id, parent, title) in &self.pages {
                        let indent = if parent.is_some() { "    " } else { "" };
                        let label = format!("{indent}{}", if title.is_empty() { "Untitled" } else { title });
                        if ui
                            .selectable_label(self.selected.as_deref() == Some(id.as_str()), label)
                            .clicked()
                        {
                            clicked = Some(id.clone());
                        }
                    }
                });
                if let Some(id) = clicked {
                    self.select_page(&id);
                }
            });

        egui::CentralPanel::default().show(ctx, |ui| {
            if self.selected.is_none() {
                ui.label("Create a page to get started.");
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
                        .desired_rows(28),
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
                    ui.label("Unsaved changes…");
                }
            });
        });
    }

    fn tasks_tab(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.horizontal(|ui| {
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut self.new_task)
                        .hint_text("New task…")
                        .desired_width(320.0),
                );
                let add = ui.button("Add task").clicked()
                    || (resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
                if add && !self.new_task.trim().is_empty() {
                    if let Some(db) = &self.db {
                        let title = self.new_task.trim().to_string();
                        if db.create_task(&self.workspace_id, &title).is_ok() {
                            self.new_task.clear();
                            self.reload_tasks();
                        }
                    }
                }
            });
            ui.separator();
            let mut toggled: Option<(String, String)> = None;
            egui::ScrollArea::vertical().show(ui, |ui| {
                for task in &self.tasks {
                    let mut done = task.status == "done";
                    ui.horizontal(|ui| {
                        if ui.checkbox(&mut done, "").changed() {
                            toggled = Some((
                                task.id.clone(),
                                if done { "done".into() } else { "todo".into() },
                            ));
                        }
                        let mut txt = egui::RichText::new(&task.title);
                        if done {
                            txt = txt.strikethrough().weak();
                        }
                        ui.label(txt);
                        if let Some(due) = &task.due_date {
                            ui.weak(format!("due {due}"));
                        }
                    });
                }
            });
            if let Some((id, status)) = toggled {
                if let Some(db) = &self.db {
                    if db.set_task_status(&id, &status).is_ok() {
                        self.reload_tasks();
                    }
                }
            }
            if self.tasks.is_empty() {
                ui.label("No tasks yet.");
            }
        });
    }
}

fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "noto_devanagari".to_string(),
        egui::FontData::from_static(include_bytes!("../assets/NotoSansDevanagari-Regular.ttf")),
    );
    for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        fonts
            .families
            .entry(family)
            .or_default()
            .push("noto_devanagari".to_string());
    }
    ctx.set_fonts(fonts);
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Sutra")
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([360.0, 560.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Sutra",
        options,
        Box::new(|cc| {
            setup_fonts(&cc.egui_ctx);
            Ok(Box::new(SutraApp::new()))
        }),
    )
}
