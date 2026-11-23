//! Application state and all database glue for the native shell.
//! Rendering lives in left.rs / centre.rs / right.rs; this file owns data.

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Instant;
use sutra_core::calendar::{ad_to_bs, bs_to_ad, AdDate, BsDate};
use sutra_db::{now_ms, BlockIn, Db, EventOut, TaskOut};

use crate::calendar::{today_ad, CalState};
use crate::pomodoro::Pomodoro;

#[derive(PartialEq, Clone, Debug)]
pub enum TabView {
    Home,
    Page(String),
    Tasks,
    Calendar,
    Search,
}

pub struct SutraApp {
    pub db: Option<Db>,
    pub db_error: Option<String>,
    pub workspace_id: String,
    pub workspace_name: String,
    pub pages: Vec<(String, Option<String>, String)>,
    pub tasks: Vec<TaskOut>,
    pub events: Vec<EventOut>,

    // Centre tabs
    pub tabs: Vec<TabView>,
    pub active_tab: usize,
    pub recents: Vec<String>,

    // Page editor (bound to the page of the active Page tab)
    pub open_page_id: Option<String>,
    pub title_buf: String,
    pub body_buf: String,
    pub block_ids: Vec<String>,
    pub dirty: bool,
    pub last_edit: Option<Instant>,
    pub status: String,

    // Layout (persisted in the settings table, scope 'device')
    pub left_open: bool,
    pub right_open: bool,
    pub left_width: f32,
    pub right_width: f32,
    pub dark: bool,
    pub layout_dirty: bool,

    // Right panel
    pub selected_bs: BsDate,
    pub right_cal: CalState,
    pub quick_task: String,

    // Centre views
    pub full_cal: CalState,
    pub new_task: String,
    pub search_query: String,
    pub search_results: Vec<(String, String, String)>,

    pub pomodoro: Pomodoro,
    pub id_counter: u64,
}

const LAYOUT_KEY: &str = "ui.layout";
const RECENTS_KEY: &str = "ui.recents";

impl SutraApp {
    pub fn new() -> Self {
        let today = today_ad();
        let selected_bs = ad_to_bs(today).unwrap_or(BsDate { year: 2082, month: 1, day: 1 });
        let mut app = SutraApp {
            db: None,
            db_error: None,
            workspace_id: String::new(),
            workspace_name: "Personal".to_string(),
            pages: Vec::new(),
            tasks: Vec::new(),
            events: Vec::new(),
            tabs: vec![TabView::Home],
            active_tab: 0,
            recents: Vec::new(),
            open_page_id: None,
            title_buf: String::new(),
            body_buf: String::new(),
            block_ids: Vec::new(),
            dirty: false,
            last_edit: None,
            status: String::new(),
            left_open: true,
            right_open: true,
            left_width: 255.0,
            right_width: 295.0,
            dark: false,
            layout_dirty: false,
            selected_bs,
            right_cal: CalState::current(),
            quick_task: String::new(),
            full_cal: CalState::current(),
            new_task: String::new(),
            search_query: String::new(),
            search_results: Vec::new(),
            pomodoro: Pomodoro::new(),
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
                        self.load_layout();
                        if fresh {
                            self.seed_welcome();
                        }
                        self.reload_pages();
                        self.reload_tasks();
                        self.reload_events();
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
                        Left: your pages and navigation. Centre: open pages in tabs. \
                        Right: today's calendar, tasks and focus timer.";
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

    // ---------- persisted layout ----------

    fn load_layout(&mut self) {
        let Some(db) = &self.db else { return };
        if let Ok(Some(json)) = db.get_setting(LAYOUT_KEY) {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&json) {
                self.left_open = v["left_open"].as_bool().unwrap_or(true);
                self.right_open = v["right_open"].as_bool().unwrap_or(true);
                self.left_width = v["left_width"].as_f64().unwrap_or(255.0) as f32;
                self.right_width = v["right_width"].as_f64().unwrap_or(295.0) as f32;
                self.dark = v["dark"].as_bool().unwrap_or(false);
            }
        }
        if let Ok(Some(json)) = db.get_setting(RECENTS_KEY) {
            if let Ok(v) = serde_json::from_str::<Vec<String>>(&json) {
                self.recents = v;
            }
        }
    }

    pub fn save_layout(&mut self) {
        let Some(db) = &self.db else { return };
        let json = serde_json::json!({
            "left_open": self.left_open,
            "right_open": self.right_open,
            "left_width": self.left_width,
            "right_width": self.right_width,
            "dark": self.dark,
        })
        .to_string();
        let _ = db.set_setting(LAYOUT_KEY, &json);
        let recents = serde_json::to_string(&self.recents).unwrap_or_else(|_| "[]".into());
        let _ = db.set_setting(RECENTS_KEY, &recents);
        self.layout_dirty = false;
    }

    // ---------- data reloads ----------

    pub fn reload_pages(&mut self) {
        if let Some(db) = &self.db {
            if let Ok(pages) = db.list_pages(&self.workspace_id) {
                self.pages = pages;
            }
        }
    }

    pub fn reload_tasks(&mut self) {
        if let Some(db) = &self.db {
            if let Ok(tasks) = db.list_tasks(&self.workspace_id) {
                self.tasks = tasks;
            }
        }
    }

    pub fn reload_events(&mut self) {
        if let Some(db) = &self.db {
            if let Ok(events) = db.list_events(&self.workspace_id) {
                self.events = events;
            }
        }
    }

    pub fn page_title(&self, id: &str) -> String {
        self.pages
            .iter()
            .find(|p| p.0 == id)
            .map(|p| if p.2.is_empty() { "Untitled".to_string() } else { p.2.clone() })
            .unwrap_or_else(|| "Page".to_string())
    }

    // ---------- tabs ----------

    pub fn active_view(&self) -> TabView {
        self.tabs
            .get(self.active_tab)
            .cloned()
            .unwrap_or(TabView::Home)
    }

    /// Open a view, or activate its existing tab (never a duplicate).
    pub fn open_view(&mut self, view: TabView) {
        if let Some(pos) = self.tabs.iter().position(|t| t == &view) {
            self.activate_tab(pos);
            return;
        }
        self.tabs.push(view.clone());
        let pos = self.tabs.len() - 1;
        self.activate_tab(pos);
    }

    pub fn activate_tab(&mut self, pos: usize) {
        if pos >= self.tabs.len() {
            return;
        }
        // Leaving a page tab: persist pending edits first.
        if self.dirty {
            self.save_current();
        }
        self.active_tab = pos;
        if let TabView::Page(id) = self.tabs[pos].clone() {
            self.load_page(&id);
            self.touch_recent(&id);
        }
    }

    pub fn close_tab(&mut self, pos: usize) {
        if pos >= self.tabs.len() || self.tabs[pos] == TabView::Home {
            return;
        }
        if let TabView::Page(id) = self.tabs[pos].clone() {
            if self.open_page_id.as_deref() == Some(id.as_str()) && self.dirty {
                self.save_current();
            }
        }
        self.tabs.remove(pos);
        if self.active_tab >= self.tabs.len() {
            self.active_tab = self.tabs.len().saturating_sub(1);
        } else if pos < self.active_tab {
            self.active_tab -= 1;
        }
        // If the new active tab is a page, make the editor follow it.
        if let TabView::Page(id) = self.active_view() {
            if self.open_page_id.as_deref() != Some(id.as_str()) {
                self.load_page(&id);
            }
        } else {
            self.open_page_id = None;
            self.dirty = false;
        }
    }

    fn touch_recent(&mut self, page_id: &str) {
        self.recents.retain(|r| r != page_id);
        self.recents.insert(0, page_id.to_string());
        self.recents.truncate(8);
        self.layout_dirty = true; // recents persist with the layout write
    }

    // ---------- page editor ----------

    pub fn create_page_and_open(&mut self, title: &str) {
        let created = match &self.db {
            Some(db) => db.create_page(&self.workspace_id, None, title).ok(),
            None => None,
        };
        if let Some(id) = created {
            self.reload_pages();
            self.open_view(TabView::Page(id));
        }
    }

    pub fn load_page(&mut self, page_id: &str) {
        self.open_page_id = Some(page_id.to_string());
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

    fn new_block_id(&mut self) -> String {
        self.id_counter += 1;
        format!("nb{:x}-{}", now_ms(), self.id_counter)
    }

    pub fn save_current(&mut self) {
        let Some(page_id) = self.open_page_id.clone() else {
            return;
        };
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

    // ---------- shared helpers for the panels ----------

    pub fn selected_ad_iso(&self) -> String {
        match bs_to_ad(self.selected_bs) {
            Ok(ad) => format!("{:04}-{:02}-{:02}", ad.year, ad.month, ad.day),
            Err(_) => String::new(),
        }
    }

    pub fn marked_days(&self) -> HashSet<(i32, u32, u32)> {
        let mut set = HashSet::new();
        for ev in &self.events {
            if let Some(bs) = parse_ad_iso(&ev.start_date).and_then(|ad| ad_to_bs(ad).ok()) {
                set.insert((bs.year, bs.month, bs.day));
            }
        }
        for t in &self.tasks {
            if let Some(due) = &t.due_date {
                if let Some(bs) = parse_ad_iso(due).and_then(|ad| ad_to_bs(ad).ok()) {
                    set.insert((bs.year, bs.month, bs.day));
                }
            }
        }
        set
    }

    pub fn toggle_task(&mut self, task_id: &str, done: bool) {
        if let Some(db) = &self.db {
            if db.set_task_status(task_id, if done { "done" } else { "todo" }).is_ok() {
                self.reload_tasks();
            }
        }
    }
}

pub fn parse_ad_iso(s: &str) -> Option<AdDate> {
    let p: Vec<i32> = s.split('-').map(|x| x.parse().unwrap_or(0)).collect();
    if p.len() == 3 && p[0] > 0 {
        Some(AdDate { year: p[0], month: p[1] as u32, day: p[2] as u32 })
    } else {
        None
    }
}

pub fn ad_iso(ad: AdDate) -> String {
    format!("{:04}-{:02}-{:02}", ad.year, ad.month, ad.day)
}
