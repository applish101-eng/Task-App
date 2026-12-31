//! Part 6: everything can be added, edited and deleted.
//!
//! Settings → Manage is the one place for the things that have no
//! natural home screen: the one Trash (notes/files from the vault
//! `.trash/` + tombstoned to-dos/events), priorities, event
//! categories, timer presets, sidebar rows, right panels,
//! pinned/recent, vaults, saved backgrounds, attachments and
//! synced devices. Same pattern everywhere: visible "+ New",
//! Edit loads the fields, "..."/right-click style row buttons for
//! duplicate/delete, Enter saves an edit, Delete deletes the
//! selected row, other deletes offer Undo (toast + Ctrl+Z).
//!
//! Removing a vault/background from a list never deletes files.
//! Home keeps working when its row is hidden or renamed (Ctrl+H
//! and Ctrl+K always reach it). BS/AD data is not editable here
//! or anywhere.

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use eframe::egui::{self, RichText};

use crate::app::{SidePanelKind, SutraApp, TabView};
use crate::components;
use crate::icons::Icon;
use crate::theme::Palette;
use crate::tokens;

/// Sidebar destination ids, default order.
pub const NAV_IDS: [&str; 6] = ["home", "todo", "kanban", "calendar", "allnotes", "graph"];
pub const NAV_DEFAULT_LABELS: [&str; 6] = ["Home", "To Do", "Kanban", "Calendar", "All notes", "Graph"];

pub fn nav_view(id: &str) -> TabView {
    match id {
        "todo" => TabView::Tasks,
        "kanban" => TabView::Board,
        "calendar" => TabView::Calendar,
        "allnotes" => TabView::AllNotes,
        "graph" => TabView::Graph,
        _ => TabView::Home,
    }
}

/// Warm colour choices for labels/columns (no blue, skill §6).
pub const COLOUR_CHOICES: [&str; 8] = [
    "#d97757", "#c9a227", "#7d9b76", "#5b8a72", "#8e7cc3", "#c0392b", "#b07d4f", "#87867f",
];

pub fn parse_hex_colour(s: &str) -> Option<egui::Color32> {
    let h = s.trim_start_matches('#');
    if h.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(h, 16).ok()?;
    Some(egui::Color32::from_rgb(
        (v >> 16) as u8,
        (v >> 8) as u8,
        v as u8,
    ))
}

#[derive(Clone, Debug)]
pub struct SavedBackground {
    pub name: String,
    pub kind: String, // theme | solid | image
    pub color: String,
    pub image: String,
}

/// One undoable Part 6 action (Ctrl+Z = last action).
#[derive(Clone, Debug)]
pub enum UndoAction {
    RestoreTrashDb { kind: String, id: String, label: String },
    RestoreTrashFile { name: String, label: String },
    RestoreLabel { id: String, label: String },
    RestorePreset { id: String, label: String },
    RestorePeer { id: String, label: String },
    RestoreColumn { id: String, label: String },
    /// Undo a pin/unpin/reorder: the previous pinned list.
    RestorePinned { pinned: Vec<String>, label: String },
    RestoreRecents { recents: Vec<String>, label: String },
    RestoreNav { order: Vec<String>, hidden: HashSet<String>, labels: HashMap<String, String>, label: String },
    RestorePanels { stack: Vec<SidePanelKind>, label: String },
    RestoreVaultList { vaults: Vec<String>, names: HashMap<String, String>, label: String },
    RestoreBackgrounds { saved: Vec<SavedBackground>, label: String },
    /// Undo a duplicate: the copy goes to Trash.
    TrashDuplicate { rel: String, label: String },
    TrashTodo { id: String, label: String },
    TrashEvent { id: String, label: String },
    /// Undo a calendar resize/move: the event row as it was.
    RestoreEventTimes { ev: sutra_db::EventRow, label: String },
}

impl UndoAction {
    pub fn label(&self) -> &str {
        match self {
            UndoAction::RestoreTrashDb { label, .. }
            | UndoAction::RestoreTrashFile { label, .. }
            | UndoAction::RestoreLabel { label, .. }
            | UndoAction::RestorePreset { label, .. }
            | UndoAction::RestorePeer { label, .. }
            | UndoAction::RestoreColumn { label, .. }
            | UndoAction::RestorePinned { label, .. }
            | UndoAction::RestoreRecents { label, .. }
            | UndoAction::RestoreNav { label, .. }
            | UndoAction::RestorePanels { label, .. }
            | UndoAction::RestoreVaultList { label, .. }
            | UndoAction::RestoreBackgrounds { label, .. }
            | UndoAction::TrashDuplicate { label, .. }
            | UndoAction::TrashTodo { label, .. }
            | UndoAction::TrashEvent { label, .. }
            | UndoAction::RestoreEventTimes { label, .. } => label,
        }
    }
}

#[derive(Default)]
pub struct ManageState {
    // Sidebar rows (persisted in ui.layout "manage")
    pub nav_order: Vec<String>,
    pub nav_hidden: HashSet<String>,
    pub nav_labels: HashMap<String, String>,
    /// Vault root path -> display name in the app (folder untouched).
    pub vault_names: HashMap<String, String>,
    pub saved_backgrounds: Vec<SavedBackground>,
    // Undo (last action, Ctrl+Z) + toast
    pub undo: Vec<UndoAction>,
    pub undo_toast: Option<(String, Instant)>,
    // Manage screen buffers
    pub new_label: HashMap<String, String>,
    pub edit_label: Option<(String, String, String)>, // (id, kind, buffer)
    pub delete_label: Option<(String, String, String)>, // (id, kind, name)
    pub new_preset_name: String,
    pub new_preset_minutes: String,
    pub edit_preset: Option<(String, String, String)>, // (id, name, minutes)
    pub edit_nav: Option<(String, String)>,            // (id, buffer)
    pub edit_vault: Option<(String, String)>,          // (root, buffer)
    pub edit_device: Option<(String, String)>,         // (id, buffer)
    pub edit_asset: Option<(String, String)>,          // (rel, buffer)
    pub edit_background: Option<(usize, String)>,
    pub new_background_name: String,
    pub confirm_empty_trash: bool,
    /// Manage tab: 0 Trash, 1 Lists, 2 Layout, 3 Files and devices.
    pub manage_tab: u8,
    pub confirm_delete_forever: Option<(String, String, String)>, // (source, id, title)
    pub message: Option<String>,
}

impl ManageState {
    pub fn nav_order_or_default(&self) -> Vec<String> {
        let mut order: Vec<String> = self
            .nav_order
            .iter()
            .filter(|id| NAV_IDS.contains(&id.as_str()))
            .cloned()
            .collect();
        for id in NAV_IDS {
            if !order.iter().any(|o| o == id) {
                order.push(id.to_string());
            }
        }
        order
    }
    pub fn nav_label(&self, id: &str) -> String {
        if let Some(l) = self.nav_labels.get(id) {
            if !l.trim().is_empty() {
                return l.clone();
            }
        }
        NAV_IDS
            .iter()
            .position(|n| n == &id)
            .map(|i| NAV_DEFAULT_LABELS[i].to_string())
            .unwrap_or_else(|| id.to_string())
    }
}

impl SutraApp {
    pub fn push_undo(&mut self, action: UndoAction) {
        let label = action.label().to_string();
        self.manage.undo.push(action);
        if self.manage.undo.len() > 50 {
            self.manage.undo.remove(0);
        }
        self.manage.undo_toast = Some((label, Instant::now()));
    }

    /// Ctrl+Z / toast Undo: undo the last Part 6 action.
    pub fn undo_last(&mut self) -> bool {
        let Some(action) = self.manage.undo.pop() else {
            return false;
        };
        let label = action.label().to_string();
        match action {
            UndoAction::RestoreTrashDb { kind, id, .. } => {
                if let Some(db) = &self.db {
                    let _ = db.restore_trash_db(&kind, &id);
                }
                self.reload_tasks();
                self.reload_board();
                self.reload_events();
            }
            UndoAction::RestoreTrashFile { name, .. } => {
                if let Some(vault) = &self.vault {
                    let _ = vault.restore_trash(&name, "");
                }
                self.rescan_vault();
            }
            UndoAction::RestoreLabel { id, .. } => {
                if let Some(db) = &self.db {
                    let _ = db.restore_label(&id);
                }
            }
            UndoAction::RestorePreset { id, .. } => {
                if let Some(db) = &self.db {
                    let _ = db.restore_timer_preset(&id);
                }
                self.refresh_timer_presets();
            }
            UndoAction::RestorePeer { id, .. } => {
                if let Some(db) = &self.db {
                    let _ = db.restore_peer(&id);
                    self.sync_peers = db.list_peers().unwrap_or_default();
                }
            }
            UndoAction::RestoreColumn { id, .. } => {
                if let Some(db) = &self.db {
                    let _ = db.restore_board_column(&id);
                }
                self.reload_board();
            }
            UndoAction::RestorePinned { pinned, .. } => {
                self.widgets.pinned = pinned;
                self.widgets_dirty = true;
            }
            UndoAction::RestoreRecents { recents, .. } => {
                self.recents = recents;
                self.layout_dirty = true;
            }
            UndoAction::RestoreNav { order, hidden, labels, .. } => {
                self.manage.nav_order = order;
                self.manage.nav_hidden = hidden;
                self.manage.nav_labels = labels;
                self.layout_dirty = true;
            }
            UndoAction::RestorePanels { stack, .. } => {
                self.panel_stack = stack;
                self.layout_dirty = true;
            }
            UndoAction::RestoreVaultList { vaults, names, .. } => {
                self.recent_vaults = vaults;
                self.manage.vault_names = names;
                self.layout_dirty = true;
                self.save_recent_vaults();
            }
            UndoAction::RestoreBackgrounds { saved, .. } => {
                self.manage.saved_backgrounds = saved;
                self.layout_dirty = true;
            }
            UndoAction::TrashTodo { id, .. } => {
                if let Some(db) = &self.db { let _ = db.delete_task(&id); }
                self.reload_tasks(); self.reload_board();
            }
            UndoAction::TrashEvent { id, .. } => {
                if let Some(db) = &self.db { let _ = db.delete_event(&id); }
                self.reload_events();
            }
            UndoAction::RestoreEventTimes { ev, .. } => {
                if let Some(db) = &self.db {
                    let _ = db.update_event(
                        &ev.id,
                        &ev.title,
                        &ev.description,
                        &ev.start_date,
                        &ev.end_date,
                        ev.start_minutes,
                        ev.end_minutes,
                        &ev.category,
                        ev.color.as_deref(),
                        ev.location.as_deref(),
                    );
                }
                self.reload_events();
                self.reload_cal_events(true);
            }
            UndoAction::TrashDuplicate { rel, .. } => {
                if let Some(vault) = &self.vault {
                    let _ = vault.delete_to_trash(&rel);
                }
                self.rescan_vault();
            }
        }
        self.status = format!("Undid: {label}");
        self.manage.undo_toast = None;
        true
    }

    pub fn save_recent_vaults(&mut self) {
        if let Some(db) = &self.db {
            let json = serde_json::to_string(&self.recent_vaults)
                .unwrap_or_else(|_| "[]".into());
            let _ = db.set_setting("vault.recents", &json);
        }
    }

    pub fn duplicate_todo(&mut self, task_id: &str) {
        if let Some(db) = &self.db {
            match db.duplicate_task(task_id) {
                Ok(copy) => {
                    self.reload_tasks();
                    self.reload_board();
                    let title = self.tasks.iter().find(|t| t.id == task_id).map(|t| t.title.clone()).unwrap_or_default();
                    self.push_undo(UndoAction::TrashTodo { id: copy, label: format!("Duplicated to-do “{title}”") });
                }
                Err(e) => self.status = e.to_string(),
            }
        }
    }

    pub fn refresh_timer_presets(&mut self) {
        if let Some(db) = &self.db {
            if let Ok(presets) = db.list_timer_presets() {
                let pairs: Vec<(String, i64)> =
                    presets.iter().map(|p| (p.name.clone(), p.minutes)).collect();
                self.pomodoro.apply_presets(&pairs);
            }
        }
    }

    fn manage_message(&mut self, msg: String) {
        self.manage.message = Some(msg.clone());
        self.status = msg;
    }

    // ---------- Settings → Manage ----------

    pub fn settings_manage(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        ui.label(
            RichText::new(
                "Everything can be added, edited and deleted. Deletes go to Trash or offer Undo (Ctrl+Z).",
            )
            .size(tokens::TYPE_CAPTION.size)
            .color(pal.secondary),
        );
        if let Some(msg) = self.manage.message.clone() {
            ui.add_space(tokens::S2);
            ui.label(RichText::new(msg).size(tokens::TYPE_CAPTION.size).color(pal.accent));
        }
        // Split into four tabs instead of one long scroll
        // (v0.1.7 Part C item 5).
        ui.add_space(tokens::S3);
        if let Some(idx) = components::segmented(
            ui,
            pal,
            &["Trash", "Lists", "Layout", "Files and devices"],
            self.manage.manage_tab as usize,
        ) {
            self.manage.manage_tab = idx as u8;
        }
        match self.manage.manage_tab {
            1 => {
                self.manage_labels(ui, pal, "priority", "Priorities");
                self.manage_labels(ui, pal, "category", "Event categories");
                self.manage_presets(ui, pal);
            }
            2 => {
                self.manage_sidebar(ui, pal);
                self.manage_panels(ui, pal);
                self.manage_pinned_recent(ui, pal);
            }
            3 => {
                self.manage_vaults(ui, pal);
                self.manage_backgrounds(ui, pal);
                self.manage_attachments(ui, pal);
                self.manage_devices(ui, pal);
            }
            _ => {
                self.manage_trash(ui, pal);
            }
        }
    }

    /// Fixed-width row label so the buttons after it line up
    /// in a column down the section (Part C item 5). Long
    /// names truncate with a tooltip.
    fn row_label(&self, ui: &mut egui::Ui, pal: &Palette, text: &str, color: egui::Color32) {
        let (rect, resp) = ui.allocate_exact_size(
            egui::vec2(200.0, tokens::CONTROL_H),
            egui::Sense::hover(),
        );
        let mut job = egui::text::LayoutJob::default();
        job.append(
            text,
            0.0,
            egui::TextFormat {
                font_id: tokens::TYPE_UI.font_id(),
                line_height: Some(tokens::TYPE_UI.line_height),
                color,
                ..Default::default()
            },
        );
        job.wrap.max_width = 200.0 - tokens::S2;
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = false;
        job.wrap.overflow_character = Some('…');
        let galley = ui.fonts(|f| f.layout_job(job));
        ui.painter().galley(
            egui::pos2(rect.left(), rect.center().y - tokens::TYPE_UI.line_height / 2.0),
            galley,
            color,
        );
        resp.on_hover_text(text);
        let _ = pal;
    }

    /// "This device only" mark for things that do not sync
    /// (Part C item 6).
    fn device_only(&self, ui: &mut egui::Ui, pal: &Palette) {
        ui.label(
            RichText::new("This device only — not synced to other devices.")
                .size(tokens::TYPE_CAPTION.size)
                .color(pal.secondary),
        );
        ui.add_space(tokens::S2);
    }

    fn section(&self, ui: &mut egui::Ui, pal: &Palette, title: &str) {
        ui.add_space(tokens::S3);
        components::section_label(ui, pal, title);
        ui.add_space(tokens::S2);
    }

    fn manage_trash(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        self.section(ui, pal, "Trash (notes, files, to-dos, events)");
        let files = self.trash_entries.clone();
        let db_items = self
            .db
            .as_ref()
            .and_then(|db| db.list_trash_db().ok())
            .unwrap_or_default();
        if files.is_empty() && db_items.is_empty() {
            ui.label(RichText::new("Trash is empty. Deleted notes, files, to-dos and events land here.").size(tokens::TYPE_CAPTION.size).color(pal.secondary));
            return;
        }
        for (name, is_folder) in &files {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = tokens::S2;
                self.row_label(ui, pal, &format!("{} {}", if *is_folder { "Folder" } else { "File" }, name), pal.text);
                if components::ghost_button(ui, pal, "Restore").clicked() {
                    let result = self.vault.as_ref().map(|v| v.restore_trash(name, ""));
                    match result {
                        Some(Ok(rel)) => { self.rescan_vault(); self.manage_message(format!("Restored {rel}")); }
                        Some(Err(e)) => self.manage_message(e),
                        None => {}
                    }
                }
                if components::ghost_button(ui, pal, "Delete forever…").clicked() {
                    self.manage.confirm_delete_forever =
                        Some(("file".into(), name.clone(), name.clone()));
                }
            });
        }
        for item in &db_items {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = tokens::S2;
                let kind_label = if item.kind == "todo" { "To-do" } else { "Event" };
                self.row_label(ui, pal, &format!("{kind_label} {}", item.title), pal.text);
                if components::ghost_button(ui, pal, "Restore").clicked() {
                    if let Some(db) = &self.db {
                        let _ = db.restore_trash_db(&item.kind, &item.id);
                    }
                    self.reload_tasks(); self.reload_board(); self.reload_events();
                    self.manage_message(format!("Restored {}", item.title));
                }
                if components::ghost_button(ui, pal, "Delete forever…").clicked() {
                    self.manage.confirm_delete_forever =
                        Some((item.kind.clone(), item.id.clone(), item.title.clone()));
                }
            });
        }
        ui.add_space(tokens::S2);
        if self.manage.confirm_empty_trash {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = tokens::S2;
                ui.label(RichText::new("Empty Trash for good? This cannot be undone.").size(tokens::TYPE_UI.size).color(pal.error));
                if components::danger_button(ui, pal, "Empty Trash").clicked() {
                    let mut n = 0;
                    if let Some(vault) = &self.vault {
                        n += vault.empty_trash().unwrap_or(0);
                    }
                    if let Some(db) = &self.db {
                        n += db.empty_trash_db().unwrap_or(0);
                    }
                    self.manage.confirm_empty_trash = false;
                    self.rescan_vault();
                    self.manage_message(format!("Trash emptied ({n} item(s) deleted forever)."));
                }
                if components::ghost_button(ui, pal, "Cancel").clicked() {
                    self.manage.confirm_empty_trash = false;
                }
            });
        } else if components::ghost_button(ui, pal, "Empty Trash…").clicked() {
            self.manage.confirm_empty_trash = true;
        }
        if let Some((source, id, title)) = self.manage.confirm_delete_forever.clone() {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = tokens::S2;
                ui.label(RichText::new(format!("Delete \"{title}\" forever?")).size(tokens::TYPE_UI.size).color(pal.error));
                if components::danger_button(ui, pal, "Delete forever").clicked() {
                    if source == "file" {
                        if let Some(vault) = &self.vault {
                            let _ = vault.delete_trash_forever(&id);
                        }
                        self.rescan_vault();
                    } else if let Some(db) = &self.db {
                        let _ = db.delete_trash_db_forever(&source, &id);
                    }
                    self.manage.confirm_delete_forever = None;
                    self.manage_message(format!("Deleted {title} forever."));
                }
                if components::ghost_button(ui, pal, "Cancel").clicked() {
                    self.manage.confirm_delete_forever = None;
                }
            });
        }
    }

    fn manage_labels(&mut self, ui: &mut egui::Ui, pal: &Palette, kind: &str, title: &str) {
        self.section(ui, pal, title);
        self.device_only(ui, pal);
        let labels = self.db.as_ref().and_then(|db| db.list_labels(kind).ok()).unwrap_or_default();
        // + New
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = tokens::S2;
            let buf = self.manage.new_label.entry(kind.to_string()).or_default();
            let resp = components::text_input(ui, pal, buf, &format!("+ New {}", kind), 180.0);
            let submit = components::primary_button(ui, pal, "+ New").clicked()
                || (resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
            if submit {
                let name = self.manage.new_label.get(kind).cloned().unwrap_or_default();
                if let Some(db) = &self.db {
                    match db.add_label(kind, &name, Some(COLOUR_CHOICES[0])) {
                        Ok(_) => {
                            self.manage.new_label.insert(kind.to_string(), String::new());
                            self.manage_message(format!("Added {kind} {name}"));
                        }
                        Err(e) => self.manage_message(e.to_string()),
                    }
                }
            }
            if components::ghost_button(ui, pal, "Restore defaults").clicked() {
                if let Some(db) = &self.db {
                    let _ = db.restore_default_labels(kind);
                }
                self.manage_message(format!("{title} restored to defaults."));
            }
        });
        for label in &labels {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = tokens::S2;
                // colour dot + click cycles the warm choices
                let colour = label.color.as_deref().and_then(parse_hex_colour).unwrap_or(pal.muted);
                let (rect, resp) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::click());
                ui.painter().circle_filled(rect.center(), 7.0, colour);
                resp.clone().on_hover_text("Change colour");
                if resp.clicked() {
                    let cur = label.color.as_deref().unwrap_or("");
                    let idx = COLOUR_CHOICES.iter().position(|c| *c == cur).map(|i| (i + 1) % COLOUR_CHOICES.len()).unwrap_or(0);
                    if let Some(db) = &self.db {
                        let _ = db.recolour_label(&label.id, Some(COLOUR_CHOICES[idx]));
                    }
                }
                if matches!(&self.manage.edit_label, Some((id, k, _)) if id == &label.id && k == kind) {
                    let mut save = false;
                    if let Some((_, _, buf)) = &mut self.manage.edit_label {
                        let resp = components::text_input(ui, pal, buf, "Name", 160.0);
                        if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            save = true;
                        }
                    }
                    if components::primary_button(ui, pal, "Save").clicked() { save = true; }
                    if save {
                        if let Some((id, _, buf)) = self.manage.edit_label.take() {
                            if let Some(db) = &self.db {
                                match db.rename_label(&id, &buf) {
                                    Ok(()) => self.manage_message(format!("Renamed to {buf}")),
                                    Err(e) => self.manage_message(e.to_string()),
                                }
                            }
                            self.reload_tasks(); self.reload_board(); self.reload_events();
                        }
                    }
                } else {
                    self.row_label(ui, pal, &label.name, pal.text);
                    if components::ghost_button(ui, pal, "Edit").clicked() {
                        self.manage.edit_label = Some((label.id.clone(), kind.to_string(), label.name.clone()));
                    }
                }
                if components::icon_button_compact(ui, pal, Icon::ArrowUp, "Move up", false).clicked() {
                    if let Some(db) = &self.db { let _ = db.move_label(&label.id, -1); }
                }
                if components::icon_button_compact(ui, pal, Icon::ArrowDown, "Move down", false).clicked() {
                    if let Some(db) = &self.db { let _ = db.move_label(&label.id, 1); }
                }
                if components::ghost_button(ui, pal, "Delete…").clicked() {
                    self.manage.delete_label = Some((label.id.clone(), kind.to_string(), label.name.clone()));
                }
            });
        }
        // Delete asks what replaces it.
        if let Some((id, del_kind, name)) = self.manage.delete_label.clone() {
            if del_kind == kind {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = tokens::S2;
                    ui.label(RichText::new(format!("Delete \"{name}\"? Existing items become:")).size(tokens::TYPE_UI.size).color(pal.error));
                    for other in labels.iter().filter(|l| l.id != id) {
                        if components::ghost_button(ui, pal, &other.name).clicked() {
                            if let Some(db) = &self.db {
                                let _ = db.delete_label(&id, Some(&other.name));
                            }
                            self.manage.delete_label = None;
                            self.reload_tasks(); self.reload_board(); self.reload_events();
                            self.push_undo(UndoAction::RestoreLabel { id: id.clone(), label: format!("Deleted {kind} “{name}”") });
                        }
                    }
                    if components::ghost_button(ui, pal, "Cancel").clicked() {
                        self.manage.delete_label = None;
                    }
                });
            }
        }
    }

    fn manage_presets(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        self.section(ui, pal, "Timer presets");
        self.device_only(ui, pal);
        let presets = self.db.as_ref().and_then(|db| db.list_timer_presets().ok()).unwrap_or_default();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = tokens::S2;
            components::text_input(ui, pal, &mut self.manage.new_preset_name, "+ New preset", 160.0);
            components::text_input(ui, pal, &mut self.manage.new_preset_minutes, "Minutes", 80.0);
            if components::primary_button(ui, pal, "+ New").clicked() {
                let minutes: i64 = self.manage.new_preset_minutes.trim().parse().unwrap_or(0);
                if let Some(db) = &self.db {
                    match db.add_timer_preset(&self.manage.new_preset_name.clone(), minutes) {
                        Ok(_) => {
                            self.manage.new_preset_name.clear();
                            self.manage.new_preset_minutes.clear();
                            self.refresh_timer_presets();
                            self.manage_message("Preset added.".into());
                        }
                        Err(e) => self.manage_message(e.to_string()),
                    }
                }
            }
            if components::ghost_button(ui, pal, "Restore defaults").clicked() {
                if let Some(db) = &self.db { let _ = db.restore_default_presets(); }
                self.refresh_timer_presets();
                self.manage_message("Timer presets restored (Focus 25, Short 5, Long 15).".into());
            }
        });
        for preset in &presets {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = tokens::S2;
                if matches!(&self.manage.edit_preset, Some((id, _, _)) if id == &preset.id) {
                    let mut save = false;
                    if let Some((_, name, minutes)) = &mut self.manage.edit_preset {
                        components::text_input(ui, pal, name, "Name", 140.0);
                        let resp = components::text_input(ui, pal, minutes, "Minutes", 70.0);
                        if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) { save = true; }
                    }
                    if components::primary_button(ui, pal, "Save").clicked() { save = true; }
                    if save {
                        if let Some((id, name, minutes)) = self.manage.edit_preset.take() {
                            if let Some(db) = &self.db {
                                match db.edit_timer_preset(&id, &name, minutes.trim().parse().unwrap_or(0)) {
                                    Ok(()) => { self.refresh_timer_presets(); self.manage_message("Preset saved.".into()); }
                                    Err(e) => self.manage_message(e.to_string()),
                                }
                            }
                        }
                    }
                } else {
                    self.row_label(ui, pal, &format!("{} — {} min", preset.name, preset.minutes), pal.text);
                    if components::ghost_button(ui, pal, "Edit").clicked() {
                        self.manage.edit_preset = Some((preset.id.clone(), preset.name.clone(), preset.minutes.to_string()));
                    }
                }
                if components::icon_button_compact(ui, pal, Icon::ArrowUp, "Move up", false).clicked() {
                    if let Some(db) = &self.db { let _ = db.move_timer_preset(&preset.id, -1); }
                    self.refresh_timer_presets();
                }
                if components::icon_button_compact(ui, pal, Icon::ArrowDown, "Move down", false).clicked() {
                    if let Some(db) = &self.db { let _ = db.move_timer_preset(&preset.id, 1); }
                    self.refresh_timer_presets();
                }
                if components::ghost_button(ui, pal, "Delete").clicked() {
                    if let Some(db) = &self.db {
                        match db.delete_timer_preset(&preset.id) {
                            Ok(()) => {
                                self.refresh_timer_presets();
                                self.push_undo(UndoAction::RestorePreset { id: preset.id.clone(), label: format!("Deleted preset “{}”", preset.name) });
                            }
                            Err(e) => self.manage_message(e.to_string()),
                        }
                    }
                }
            });
        }
        ui.label(RichText::new("The first three presets are the timer's segments, in order.").size(tokens::TYPE_CAPTION.size).color(pal.secondary));
    }

    fn manage_sidebar(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        self.section(ui, pal, "Sidebar rows");
        let order = self.manage.nav_order_or_default();
        for (i, id) in order.iter().enumerate() {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = tokens::S2;
                let hidden = self.manage.nav_hidden.contains(id);
                if matches!(&self.manage.edit_nav, Some((eid, _)) if eid == id) {
                    let mut save = false;
                    if let Some((_, buf)) = &mut self.manage.edit_nav {
                        let resp = components::text_input(ui, pal, buf, "Row name", 160.0);
                        if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) { save = true; }
                    }
                    if components::primary_button(ui, pal, "Save").clicked() { save = true; }
                    if save {
                        if let Some((eid, buf)) = self.manage.edit_nav.take() {
                            self.push_nav_undo("Renamed sidebar row");
                            if buf.trim().is_empty() { self.manage.nav_labels.remove(&eid); }
                            else { self.manage.nav_labels.insert(eid, buf.trim().to_string()); }
                            self.layout_dirty = true;
                        }
                    }
                } else {
                    self.row_label(ui, pal, &self.manage.nav_label(id), if hidden { pal.muted } else { pal.text });
                    if components::ghost_button(ui, pal, "Edit").clicked() {
                        self.manage.edit_nav = Some((id.clone(), self.manage.nav_label(id)));
                    }
                }
                if components::ghost_button(ui, pal, if hidden { "Show" } else { "Hide" }).clicked() {
                    self.push_nav_undo(if hidden { "Showed sidebar row" } else { "Hid sidebar row" });
                    if hidden { self.manage.nav_hidden.remove(id); } else { self.manage.nav_hidden.insert(id.clone()); }
                    self.layout_dirty = true;
                }
                if components::icon_button_compact(ui, pal, Icon::ArrowUp, "Move up", false).clicked() && i > 0 {
                    self.push_nav_undo("Reordered sidebar rows");
                    let mut order = self.manage.nav_order_or_default();
                    order.swap(i, i - 1);
                    self.manage.nav_order = order;
                    self.layout_dirty = true;
                }
                if components::icon_button_compact(ui, pal, Icon::ArrowDown, "Move down", false).clicked() && i + 1 < order.len() {
                    self.push_nav_undo("Reordered sidebar rows");
                    let mut order = self.manage.nav_order_or_default();
                    order.swap(i, i + 1);
                    self.manage.nav_order = order;
                    self.layout_dirty = true;
                }
            });
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = tokens::S2;
            if components::ghost_button(ui, pal, "Restore default rows").clicked() {
                self.push_nav_undo("Restored sidebar rows");
                self.manage.nav_order.clear();
                self.manage.nav_hidden.clear();
                self.manage.nav_labels.clear();
                self.layout_dirty = true;
            }
            ui.label(RichText::new("Home always works: Ctrl+H, even hidden or renamed.").size(tokens::TYPE_CAPTION.size).color(pal.secondary));
        });
    }

    fn push_nav_undo(&mut self, label: &str) {
        let action = UndoAction::RestoreNav {
            order: self.manage.nav_order.clone(),
            hidden: self.manage.nav_hidden.clone(),
            labels: self.manage.nav_labels.clone(),
            label: label.to_string(),
        };
        self.push_undo(action);
    }

    fn manage_panels(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        self.section(ui, pal, "Right panels");
        for kind in SidePanelKind::ALL {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = tokens::S2;
                let shown = self.panel_stack.contains(&kind)
                    || self.panel_detached.iter().any(|(k, _)| *k == kind);
                self.row_label(ui, pal, kind.label(), if shown { pal.text } else { pal.muted });
                if components::ghost_button(ui, pal, if shown { "Hide" } else { "Show" }).clicked() {
                    let before = self.panel_stack.clone();
                    if shown {
                        self.panel_stack.retain(|k| *k != kind);
                        self.panel_detached.retain(|(k, _)| *k != kind);
                    } else {
                        self.panel_stack.insert(0, kind);
                        self.right_open = true;
                    }
                    self.layout_dirty = true;
                    self.push_undo(UndoAction::RestorePanels { stack: before, label: format!("{} panel {}", if shown { "Hid" } else { "Showed" }, kind.label()) });
                }
                if components::icon_button_compact(ui, pal, Icon::ArrowUp, "Move up", false).clicked() {
                    if let Some(pos) = self.panel_stack.iter().position(|k| *k == kind) {
                        if pos > 0 {
                            let before = self.panel_stack.clone();
                            self.panel_stack.swap(pos, pos - 1);
                            self.layout_dirty = true;
                            self.push_undo(UndoAction::RestorePanels { stack: before, label: "Reordered panels".into() });
                        }
                    }
                }
                if components::icon_button_compact(ui, pal, Icon::ArrowDown, "Move down", false).clicked() {
                    if let Some(pos) = self.panel_stack.iter().position(|k| *k == kind) {
                        if pos + 1 < self.panel_stack.len() {
                            let before = self.panel_stack.clone();
                            self.panel_stack.swap(pos, pos + 1);
                            self.layout_dirty = true;
                            self.push_undo(UndoAction::RestorePanels { stack: before, label: "Reordered panels".into() });
                        }
                    }
                }
            });
        }
        if components::ghost_button(ui, pal, "Restore default panels").clicked() {
            let before = self.panel_stack.clone();
            self.panel_stack = vec![SidePanelKind::Calendar, SidePanelKind::Todo, SidePanelKind::Timer];
            self.panel_detached.clear();
            self.panel_folded.clear();
            self.layout_dirty = true;
            self.push_undo(UndoAction::RestorePanels { stack: before, label: "Restored default panels".into() });
        }
    }

    fn manage_pinned_recent(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        // Remove stale entries first (v0.1.7 Part B item 8):
        // a deleted note must not linger in Recent (or Pinned).
        // Only when a vault is actually open and scanned, so a
        // missing vault never wipes the lists.
        if self.vault.is_some() {
            fn collect(
                entries: &[crate::vault::VaultEntry],
                out: &mut std::collections::HashSet<String>,
            ) {
                for e in entries {
                    match e {
                        crate::vault::VaultEntry::Note { rel_path, .. } => {
                            out.insert(rel_path.clone());
                        }
                        crate::vault::VaultEntry::Folder { children, .. } => {
                            collect(children, out)
                        }
                    }
                }
            }
            let mut exists = std::collections::HashSet::new();
            collect(&self.vault_tree, &mut exists);
            let before_recents = self.recents.len();
            self.recents.retain(|r| match r.strip_prefix("note:") {
                Some(rel) => exists.contains(rel),
                None => true,
            });
            if self.recents.len() != before_recents {
                self.layout_dirty = true;
            }
            let before_pinned = self.widgets.pinned.len();
            self.widgets.pinned.retain(|rel| exists.contains(rel));
            if self.widgets.pinned.len() != before_pinned {
                self.widgets_dirty = true;
            }
        }
        self.section(ui, pal, "Pinned and Recent");
        if self.widgets.pinned.is_empty() {
            ui.label(RichText::new("Nothing pinned. Right-click a note to pin it.").size(tokens::TYPE_CAPTION.size).color(pal.secondary));
        }
        let pinned = self.widgets.pinned.clone();
        for (i, rel) in pinned.iter().enumerate() {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = tokens::S2;
                self.row_label(ui, pal, &format!("Pinned: {rel}"), pal.text);
                if components::icon_button_compact(ui, pal, Icon::ArrowUp, "Move up", false).clicked() && i > 0 {
                    let before = self.widgets.pinned.clone();
                    self.widgets.pinned.swap(i, i - 1);
                    self.widgets_dirty = true;
                    self.push_undo(UndoAction::RestorePinned { pinned: before, label: "Reordered pinned".into() });
                }
                if components::icon_button_compact(ui, pal, Icon::ArrowDown, "Move down", false).clicked() && i + 1 < pinned.len() {
                    let before = self.widgets.pinned.clone();
                    self.widgets.pinned.swap(i, i + 1);
                    self.widgets_dirty = true;
                    self.push_undo(UndoAction::RestorePinned { pinned: before, label: "Reordered pinned".into() });
                }
                if components::ghost_button(ui, pal, "Unpin").clicked() {
                    let before = self.widgets.pinned.clone();
                    self.widgets.pinned.retain(|p| p != rel);
                    self.widgets_dirty = true;
                    self.push_undo(UndoAction::RestorePinned { pinned: before, label: format!("Unpinned “{rel}”") });
                }
            });
        }
        let recents: Vec<String> = self.recents.iter().filter(|r| r.starts_with("note:")).cloned().collect();
        for key in &recents {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = tokens::S2;
                self.row_label(ui, pal, &format!("Recent: {}", key.trim_start_matches("note:")), pal.secondary);
                if components::ghost_button(ui, pal, "Remove").clicked() {
                    let before = self.recents.clone();
                    self.recents.retain(|r| r != key);
                    self.layout_dirty = true;
                    self.push_undo(UndoAction::RestoreRecents { recents: before, label: "Removed from Recent".into() });
                }
            });
        }
        if !recents.is_empty() && components::ghost_button(ui, pal, "Clear Recent").clicked() {
            let before = self.recents.clone();
            self.recents.retain(|r| !r.starts_with("note:"));
            self.layout_dirty = true;
            self.push_undo(UndoAction::RestoreRecents { recents: before, label: "Cleared Recent".into() });
        }
    }

    fn manage_vaults(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        self.section(ui, pal, "Vaults");
        ui.label(RichText::new("Rename changes the name in LifeOS only. Remove from list never deletes files. Add with the vault row in the sidebar.").size(tokens::TYPE_CAPTION.size).color(pal.secondary));
        let vaults = self.recent_vaults.clone();
        if vaults.is_empty() {
            ui.label(RichText::new("No vaults yet.").size(tokens::TYPE_CAPTION.size).color(pal.secondary));
        }
        for root in &vaults {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = tokens::S2;
                let display = self.manage.vault_names.get(root).cloned()
                    .unwrap_or_else(|| root.rsplit(['/', '\\']).next().unwrap_or(root).to_string());
                if matches!(&self.manage.edit_vault, Some((r, _)) if r == root) {
                    let mut save = false;
                    if let Some((_, buf)) = &mut self.manage.edit_vault {
                        let resp = components::text_input(ui, pal, buf, "Vault name in LifeOS", 180.0);
                        if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) { save = true; }
                    }
                    if components::primary_button(ui, pal, "Save").clicked() { save = true; }
                    if save {
                        if let Some((r, buf)) = self.manage.edit_vault.take() {
                            let before_vaults = self.recent_vaults.clone();
                            let before_names = self.manage.vault_names.clone();
                            if buf.trim().is_empty() { self.manage.vault_names.remove(&r); }
                            else { self.manage.vault_names.insert(r, buf.trim().to_string()); }
                            self.layout_dirty = true;
                            self.push_undo(UndoAction::RestoreVaultList { vaults: before_vaults, names: before_names, label: "Renamed vault".into() });
                        }
                    }
                } else {
                    ui.label(RichText::new(&display).size(tokens::TYPE_UI.size).color(pal.text))
                        .on_hover_text(root);
                    if components::ghost_button(ui, pal, "Edit").clicked() {
                        self.manage.edit_vault = Some((root.clone(), display.clone()));
                    }
                }
                if components::ghost_button(ui, pal, "Remove from list").clicked() {
                    let before_vaults = self.recent_vaults.clone();
                    let before_names = self.manage.vault_names.clone();
                    self.recent_vaults.retain(|v| v != root);
                    self.save_recent_vaults();
                    self.manage_message("Removed from the list. Its files were not touched.".into());
                    self.push_undo(UndoAction::RestoreVaultList { vaults: before_vaults, names: before_names, label: "Removed vault from list".into() });
                }
            });
        }
    }

    fn manage_backgrounds(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        self.section(ui, pal, "Saved backgrounds");
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = tokens::S2;
            components::text_input(ui, pal, &mut self.manage.new_background_name, "+ New saved background", 200.0);
            if components::primary_button(ui, pal, "+ Save current").clicked() {
                let name = if self.manage.new_background_name.trim().is_empty() {
                    "My background".to_string()
                } else {
                    self.manage.new_background_name.trim().to_string()
                };
                self.manage.saved_backgrounds.push(SavedBackground {
                    name,
                    kind: self.bg.kind.name().to_string(),
                    color: crate::background::format_hex(self.bg.solid),
                    image: self.bg.image_file.clone().unwrap_or_default(),
                });
                self.manage.new_background_name.clear();
                self.layout_dirty = true;
                self.manage_message("Background saved. Edit it in Appearance.".into());
            }
        });
        let saved = self.manage.saved_backgrounds.clone();
        for (i, bg) in saved.iter().enumerate() {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = tokens::S2;
                if matches!(&self.manage.edit_background, Some((idx, _)) if *idx == i) {
                    let mut save = false;
                    if let Some((_, buf)) = &mut self.manage.edit_background {
                        let resp = components::text_input(ui, pal, buf, "Background name", 160.0);
                        if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) { save = true; }
                    }
                    if components::primary_button(ui, pal, "Save").clicked() { save = true; }
                    if save {
                        if let Some((idx, buf)) = self.manage.edit_background.take() {
                            if let Some(entry) = self.manage.saved_backgrounds.get_mut(idx) {
                                if !buf.trim().is_empty() { entry.name = buf.trim().to_string(); }
                            }
                            self.layout_dirty = true;
                        }
                    }
                } else {
                    self.row_label(ui, pal, &format!("{} ({})", bg.name, bg.kind), pal.text);
                    if components::ghost_button(ui, pal, "Edit").clicked() {
                        self.manage.edit_background = Some((i, bg.name.clone()));
                    }
                }
                if components::ghost_button(ui, pal, "Use").clicked() {
                    if let Some(kind) = crate::background::BgKind::from_name(&bg.kind) {
                        self.bg.kind = kind;
                        if let Some(rgb) = crate::background::parse_hex(&bg.color) {
                            self.bg.solid = rgb;
                            self.bg.hex_buf = bg.color.clone();
                        }
                        if !bg.image.is_empty() {
                            self.bg.image_file = Some(bg.image.clone());
                        }
                        self.layout_dirty = true;
                    }
                }
                if components::icon_button_compact(ui, pal, Icon::ArrowUp, "Move up", false).clicked() && i > 0 {
                    let before = self.manage.saved_backgrounds.clone();
                    self.manage.saved_backgrounds.swap(i, i - 1);
                    self.layout_dirty = true;
                    self.push_undo(UndoAction::RestoreBackgrounds { saved: before, label: "Reordered backgrounds".into() });
                }
                if components::ghost_button(ui, pal, "Remove from list").clicked() {
                    let before = self.manage.saved_backgrounds.clone();
                    self.manage.saved_backgrounds.remove(i);
                    self.layout_dirty = true;
                    self.manage_message("Removed from the list. The image file was not deleted.".into());
                    self.push_undo(UndoAction::RestoreBackgrounds { saved: before, label: "Removed background from list".into() });
                }
            });
        }
    }

    fn manage_attachments(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        self.section(ui, pal, "Images and attachments");
        let Some(vault) = self.vault.clone() else {
            ui.label(RichText::new("Open a vault to manage its attachments.").size(tokens::TYPE_CAPTION.size).color(pal.secondary));
            return;
        };
        let assets = vault.list_assets();
        let unused: HashSet<String> = vault.unused_assets().into_iter().collect();
        if assets.is_empty() {
            ui.label(RichText::new("No attachments yet. Paste, drop or use /image in a note to add one.").size(tokens::TYPE_CAPTION.size).color(pal.secondary));
            return;
        }
        ui.label(RichText::new(format!("{} file(s), {} unused", assets.len(), unused.len())).size(tokens::TYPE_CAPTION.size).color(pal.secondary));
        for rel in &assets {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = tokens::S2;
                let tag = if unused.contains(rel) { " (unused)" } else { "" };
                if matches!(&self.manage.edit_asset, Some((r, _)) if r == rel) {
                    let mut save = false;
                    if let Some((_, buf)) = &mut self.manage.edit_asset {
                        let resp = components::text_input(ui, pal, buf, "New name", 160.0);
                        if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) { save = true; }
                    }
                    if components::primary_button(ui, pal, "Save").clicked() { save = true; }
                    if save {
                        if let Some((r, buf)) = self.manage.edit_asset.take() {
                            match vault.rename_asset(&r, &buf) {
                                Ok(new_rel) => { self.rescan_vault(); self.manage_message(format!("Renamed to {new_rel}; note links updated.")); }
                                Err(e) => self.manage_message(e),
                            }
                        }
                    }
                } else {
                    self.row_label(ui, pal, &format!("{rel}{tag}"), pal.text);
                    if components::ghost_button(ui, pal, "Rename").clicked() {
                        let stem = rel.rsplit('/').next().unwrap_or(rel)
                            .rsplit_once('.').map(|(s, _)| s.to_string())
                            .unwrap_or_else(|| rel.clone());
                        self.manage.edit_asset = Some((rel.clone(), stem));
                    }
                }
                if components::ghost_button(ui, pal, "Replace…").clicked() {
                    if let Some(src) = rfd_pick_image() {
                        match vault.replace_asset(rel, &src) {
                            Ok(()) => self.manage_message("Replaced. The old file is in Trash.".into()),
                            Err(e) => self.manage_message(e),
                        }
                    }
                }
                if components::ghost_button(ui, pal, "Remove").clicked() {
                    match vault.remove_asset(rel) {
                        Ok(()) => {
                            self.rescan_vault();
                            let name = rel.rsplit('/').next().unwrap_or(rel).to_string();
                            self.push_undo(UndoAction::RestoreTrashFile { name, label: format!("Removed “{rel}”") });
                        }
                        Err(e) => self.manage_message(e),
                    }
                }
            });
        }
    }

    fn manage_devices(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        self.section(ui, pal, "Synced devices");
        let peers = self.db.as_ref().and_then(|db| db.list_peers().ok()).unwrap_or_default();
        if peers.is_empty() {
            ui.label(RichText::new("No paired devices. Pair one in Settings → Sync.").size(tokens::TYPE_CAPTION.size).color(pal.secondary));
            return;
        }
        for peer in &peers {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = tokens::S2;
                if matches!(&self.manage.edit_device, Some((id, _)) if id == &peer.device_id) {
                    let mut save = false;
                    if let Some((_, buf)) = &mut self.manage.edit_device {
                        let resp = components::text_input(ui, pal, buf, "Device name", 180.0);
                        if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) { save = true; }
                    }
                    if components::primary_button(ui, pal, "Save").clicked() { save = true; }
                    if save {
                        if let Some((id, buf)) = self.manage.edit_device.take() {
                            if let Some(db) = &self.db {
                                match db.rename_peer(&id, &buf) {
                                    Ok(()) => { self.sync_peers = db.list_peers().unwrap_or_default(); self.manage_message("Device renamed.".into()); }
                                    Err(e) => self.manage_message(e.to_string()),
                                }
                            }
                        }
                    }
                } else {
                    let suffix = if peer.revoked { " (unpaired)" } else { "" };
                    self.row_label(ui, pal, &format!("{}{suffix}", peer.display_name), pal.text);
                    if components::ghost_button(ui, pal, "Edit").clicked() {
                        self.manage.edit_device = Some((peer.device_id.clone(), peer.display_name.clone()));
                    }
                }
                if !peer.revoked && components::ghost_button(ui, pal, "Unpair").clicked() {
                    if let Some(db) = &self.db {
                        let _ = db.unpair_peer(&peer.device_id);
                        self.sync_peers = db.list_peers().unwrap_or_default();
                    }
                    self.push_undo(UndoAction::RestorePeer { id: peer.device_id.clone(), label: format!("Unpaired “{}”", peer.display_name) });
                }
            });
        }
    }

    /// Undo toast: the one shared wording/look (Part C 3).
    pub fn part6_undo_toast(&mut self, ctx: &egui::Context) {
        let Some((label, when)) = self.manage.undo_toast.clone() else { return };
        if when.elapsed().as_secs() > 8 {
            self.manage.undo_toast = None;
            return;
        }
        ctx.request_repaint_after(std::time::Duration::from_secs(1));
        let pal = self.pal();
        match components::undo_toast(ctx, &pal, "part6_undo_toast", &label) {
            Some(components::UndoToastAction::Undo) => { self.undo_last(); }
            Some(components::UndoToastAction::Dismiss) => {
                self.manage.undo_toast = None;
            }
            None => {}
        }
    }
}

fn rfd_pick_image() -> Option<std::path::PathBuf> {
    rfd::FileDialog::new()
        .set_title("Replace with image")
        .add_filter("Images", &["png", "jpg", "jpeg"])
        .pick_file()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nav_defaults_and_home_always_reachable() {
        let mut st = ManageState::default();
        assert_eq!(st.nav_order_or_default(), NAV_IDS.to_vec());
        st.nav_hidden.insert("home".into());
        st.nav_labels.insert("home".into(), "Start".into());
        assert_eq!(st.nav_label("home"), "Start");
        // Hidden/renamed Home still maps to the Home view.
        assert_eq!(nav_view("home"), TabView::Home);
        st.nav_order = vec!["kanban".into(), "bogus".into()];
        let order = st.nav_order_or_default();
        assert_eq!(order[0], "kanban");
        assert_eq!(order.len(), 6); // + Graph
    }
}
