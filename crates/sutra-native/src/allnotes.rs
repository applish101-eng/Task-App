//! All notes page (Part 2): every vault note in one list —
//! search titles and text (matching line under each result),
//! folder filter chips from the real folders (subfolders
//! included, "All" first, wrap + More), sortable columns
//! (icon+name / folder / last edited, choice remembered),
//! arrows + Enter, folder management (new / rename / delete),
//! drag a note onto a chip to move it (never overwrites),
//! delete to `.trash/`, and a Trash view from "..." (restore,
//! delete forever with confirmation; Part 6 unifies Trash
//! app-wide later).
//!
//! Fast with 2,000 notes: the index (names, folders, mtimes)
//! is built once per vault-tree change, search runs
//! off-thread debounced, and rows are virtualised — only
//! visible rows paint (and only they register note-icon
//! metadata interest).

use eframe::egui::{self, Align2, Rect, RichText, Sense, Stroke};
use std::collections::{HashMap, HashSet};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use sutra_core::calendar::ad_to_bs;

use crate::app::{highlighted_job, strip_markdown, SutraApp, TabView};
use crate::calendar::{ad_from_unix_secs, today_ad, AD_MONTHS, BS_MONTHS};
use crate::components;
use crate::icons::{self, Icon};
use crate::theme::Palette;
use crate::tokens;
use crate::vault::VaultEntry;

// ---------------------------------------------------------------------------
// Pure logic (unit-tested)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortCol {
    Name,
    Folder,
    Edited,
}

impl SortCol {
    pub fn name(self) -> &'static str {
        match self {
            SortCol::Name => "name",
            SortCol::Folder => "folder",
            SortCol::Edited => "edited",
        }
    }
    pub fn from_name(s: &str) -> Option<SortCol> {
        match s {
            "name" => Some(SortCol::Name),
            "folder" => Some(SortCol::Folder),
            "edited" => Some(SortCol::Edited),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct NoteRow {
    pub rel: String,
    pub name: String,
    /// Vault-relative folder, "" for the vault root.
    pub folder: String,
    /// File mtime, Unix seconds (0 when unknown).
    pub mtime: i64,
}

pub fn stem_of(rel: &str) -> &str {
    rel.rsplit('/')
        .next()
        .unwrap_or(rel)
        .trim_end_matches(".md")
}

pub fn folder_of(rel: &str) -> &str {
    rel.rsplit_once('/').map(|(d, _)| d).unwrap_or("")
}

/// Collect note rows (mtimes filled by the caller) and every
/// folder rel, subfolders included, from the vault tree.
pub fn collect_index(entries: &[VaultEntry]) -> (Vec<NoteRow>, Vec<String>) {
    fn walk(entries: &[VaultEntry], notes: &mut Vec<NoteRow>, folders: &mut Vec<String>) {
        for e in entries {
            match e {
                VaultEntry::Folder { rel_path, children, .. } => {
                    folders.push(rel_path.clone());
                    walk(children, notes, folders);
                }
                VaultEntry::Note { name, rel_path } => notes.push(NoteRow {
                    rel: rel_path.clone(),
                    name: name.clone(),
                    folder: folder_of(rel_path).to_string(),
                    mtime: 0,
                }),
            }
        }
    }
    let mut notes = Vec::new();
    let mut folders = Vec::new();
    walk(entries, &mut notes, &mut folders);
    folders.sort_by_key(|f| f.to_lowercase());
    (notes, folders)
}

/// Recursive chip counts: a folder chip counts notes in it and
/// its subfolders (the filter is recursive too, so the count
/// always matches the list). Root counts root notes only.
pub fn folder_counts(rows: &[NoteRow], folders: &[String]) -> HashMap<String, usize> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    counts.insert(String::new(), rows.iter().filter(|r| r.folder.is_empty()).count());
    for f in folders {
        let prefix = format!("{f}/");
        counts.insert(
            f.clone(),
            rows.iter()
                .filter(|r| r.folder == *f || r.folder.starts_with(&prefix))
                .count(),
        );
    }
    counts
}

/// Folder filter: None = All, Some("") = vault root only,
/// Some(folder) = that folder and its subfolders.
pub fn in_folder(row: &NoteRow, filter: Option<&str>) -> bool {
    match filter {
        None => true,
        Some("") => row.folder.is_empty(),
        Some(f) => row.folder == f || row.folder.starts_with(&format!("{f}/")),
    }
}

/// Filter + sort row indices. `search` is the off-thread
/// result set (rel -> matching line); None = no search.
pub fn view_rows(
    rows: &[NoteRow],
    filter: Option<&str>,
    search: Option<&HashMap<String, String>>,
    sort: SortCol,
    asc: bool,
) -> Vec<usize> {
    let mut idx: Vec<usize> = rows
        .iter()
        .enumerate()
        .filter(|(_, r)| in_folder(r, filter))
        .filter(|(_, r)| search.is_none_or(|s| s.contains_key(&r.rel)))
        .map(|(i, _)| i)
        .collect();
    let name_key = |r: &NoteRow| r.name.to_lowercase();
    idx.sort_by(|&a, &b| {
        let (ra, rb) = (&rows[a], &rows[b]);
        let ord = match sort {
            SortCol::Name => name_key(ra)
                .cmp(&name_key(rb))
                .then_with(|| ra.folder.to_lowercase().cmp(&rb.folder.to_lowercase())),
            SortCol::Folder => ra
                .folder
                .to_lowercase()
                .cmp(&rb.folder.to_lowercase())
                .then_with(|| name_key(ra).cmp(&name_key(rb))),
            SortCol::Edited => ra
                .mtime
                .cmp(&rb.mtime)
                .then_with(|| name_key(ra).cmp(&name_key(rb))),
        };
        if asc { ord } else { ord.reverse() }
    });
    idx
}

/// How many chips fit in `max_rows` wrapped rows of `avail`
/// width, reserving room for the More chip in the last row.
/// Returns widths.len() when everything fits without More.
pub fn chips_visible(widths: &[f32], avail: f32, gap: f32, max_rows: usize, more_w: f32) -> usize {
    let fits = |take: usize, reserve_more: bool| -> bool {
        let mut rows = 1usize;
        let mut x = 0.0f32;
        for (i, w) in widths.iter().take(take).enumerate() {
            let need = if i == 0 || x == 0.0 { *w } else { gap + w };
            if x + need > avail && x > 0.0 {
                rows += 1;
                x = *w;
            } else {
                x += need;
            }
            if rows > max_rows {
                return false;
            }
        }
        if reserve_more {
            let need = if x == 0.0 { more_w } else { gap + more_w };
            if x + need > avail {
                rows += 1;
            }
            if rows > max_rows {
                return false;
            }
        }
        true
    };
    if fits(widths.len(), false) {
        return widths.len();
    }
    let mut take = widths.len();
    while take > 0 && !fits(take, true) {
        take -= 1;
    }
    take.max(1)
}

/// Move a selection index by `delta`, clamped (no wrap: the
/// list ends are ends). None selects the first/last row.
pub fn move_selection(current: Option<usize>, delta: i32, len: usize) -> Option<usize> {
    if len == 0 {
        return None;
    }
    let next = match current {
        None => {
            if delta < 0 {
                len - 1
            } else {
                0
            }
        }
        Some(i) => (i as i64 + delta as i64).clamp(0, len as i64 - 1) as usize,
    };
    Some(next)
}

/// Last-edited label: Today / Yesterday, else the BS date
/// (BS first, skill §12) with the AD date in the tooltip.
pub fn edited_labels(mtime: i64, today_days: i64) -> (String, String) {
    if mtime <= 0 {
        return ("—".to_string(), "Last edited time unknown".to_string());
    }
    let ad = ad_from_unix_secs(mtime as u64);
    let ad_label = format!(
        "{} {} {}",
        ad.day,
        AD_MONTHS[(ad.month - 1) as usize],
        ad.year
    );
    let days = mtime.div_euclid(86_400);
    let label = if days == today_days {
        "Today".to_string()
    } else if days == today_days - 1 {
        "Yesterday".to_string()
    } else {
        match ad_to_bs(ad) {
            Ok(bs) => format!(
                "{} {} {}",
                bs.day,
                BS_MONTHS[(bs.month - 1) as usize],
                bs.year
            ),
            Err(_) => ad_label.clone(),
        }
    };
    (label, format!("Last edited {ad_label}"))
}

fn today_days() -> i64 {
    let t = today_ad();
    crate::schedule::days_from_civil(t.year, t.month, t.day)
}

// ---------------------------------------------------------------------------
// State
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
enum Dialog {
    NewFolder { parent: String, buf: String },
    Rename { rel: String, is_folder: bool, buf: String },
    DeleteNote { rel: String },
    DeleteFolder { rel: String },
    DeleteForever { name: String },
    EmptyTrash,
    DeleteMany { rels: Vec<String> },
    DeleteDbForever { kind: String, id: String, title: String },
}

type SearchMsg = (u64, String, Vec<(String, String)>, f64);

pub struct AllNotesState {
    // Index cache
    rows: Vec<NoteRow>,
    folders: Vec<String>,
    counts: HashMap<String, usize>,
    index_fingerprint: u64,
    index_root: Option<std::path::PathBuf>,
    index_stale: bool,
    index_ms: f64,
    pub(crate) was_active: bool,
    // Search (off-thread, debounced)
    query: String,
    query_seen: String,
    query_changed_at: Option<Instant>,
    search_gen: u64,
    search_pending_query: Option<String>,
    search_rx: Option<std::sync::mpsc::Receiver<SearchMsg>>,
    search_results: Option<HashMap<String, String>>,
    search_ms: Option<f64>,
    search_focused: bool,
    // Filter / sort / selection
    folder_filter: Option<String>,
    chips_expanded: bool,
    pub sort_col: SortCol,
    pub sort_asc: bool,
    selected: Option<String>,
    /// Part 6 multi-select (Ctrl+click): move/delete together.
    checked: HashSet<String>,
    scroll_to_selected: bool,
    list_offset: f32,
    list_h: f32,
    view_cache: Vec<usize>,
    view_dirty: bool,
    // Drag note -> chip
    drag_rel: Option<String>,
    chip_rects: Vec<(Option<String>, Rect)>,
    // Trash + dialogs + message
    show_trash: bool,
    dialog: Option<Dialog>,
    dialog_focus: bool,
    dialog_error: Option<String>,
    message: Option<String>,
    perf_written: bool,
}

impl Default for AllNotesState {
    fn default() -> Self {
        AllNotesState {
            rows: Vec::new(),
            folders: Vec::new(),
            counts: HashMap::new(),
            index_fingerprint: 0,
            index_root: None,
            index_stale: true,
            index_ms: 0.0,
            was_active: false,
            query: String::new(),
            query_seen: String::new(),
            query_changed_at: None,
            search_gen: 0,
            search_pending_query: None,
            search_rx: None,
            search_results: None,
            search_ms: None,
            search_focused: false,
            folder_filter: None,
            chips_expanded: false,
            sort_col: SortCol::Name,
            sort_asc: true,
            selected: None,
            checked: HashSet::new(),
            scroll_to_selected: false,
            list_offset: 0.0,
            list_h: 0.0,
            view_cache: Vec::new(),
            view_dirty: true,
            drag_rel: None,
            chip_rects: Vec::new(),
            show_trash: false,
            dialog: None,
            dialog_focus: false,
            dialog_error: None,
            message: None,
            perf_written: false,
        }
    }
}

impl AllNotesState {
    pub fn new() -> Self {
        let mut st = AllNotesState::default();
        // QA hooks (dev only): prefill search / Trash / folder
        // filter / expanded chips for screenshots.
        if let Ok(q) = std::env::var("SUTRA_QA_ALLNOTES_QUERY") {
            st.query = q;
        }
        if std::env::var("SUTRA_QA_ALLNOTES_TRASH").as_deref() == Ok("1") {
            st.show_trash = true;
        }
        if let Ok(f) = std::env::var("SUTRA_QA_ALLNOTES_FOLDER") {
            st.folder_filter = Some(if f == "root" { String::new() } else { f });
        }
        if std::env::var("SUTRA_QA_ALLNOTES_MORE").as_deref() == Ok("1") {
            st.chips_expanded = true;
        }
        st
    }

    fn rebuild_index(&mut self, app: &SutraApp) {
        let start = Instant::now();
        let (mut rows, folders) = collect_index(&app.vault_tree);
        if let Some(vault) = &app.vault {
            for row in &mut rows {
                row.mtime = std::fs::metadata(vault.abs_path(&row.rel))
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0);
            }
            self.index_root = Some(vault.root.clone());
        } else {
            self.index_root = None;
        }
        self.counts = folder_counts(&rows, &folders);
        self.rows = rows;
        self.folders = folders;
        self.index_stale = false;
        self.view_dirty = true;
        self.index_ms = start.elapsed().as_secs_f64() * 1000.0;
        // A filter pointing at a folder that is gone (deleted
        // or renamed elsewhere) falls back to All.
        if let Some(f) = &self.folder_filter {
            if !f.is_empty() && !self.folders.iter().any(|x| x == f) {
                self.folder_filter = None;
            }
        }
        if let Some(sel) = &self.selected {
            if !self.rows.iter().any(|r| &r.rel == sel) {
                self.selected = None;
            }
        }
    }

    fn fingerprint(app: &SutraApp) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        fn walk(entries: &[VaultEntry], h: &mut std::collections::hash_map::DefaultHasher) {
            for e in entries {
                e.rel_path().hash(h);
                if let VaultEntry::Folder { children, .. } = e {
                    walk(children, h);
                }
            }
        }
        walk(&app.vault_tree, &mut h);
        if let Some(v) = &app.vault {
            v.root.hash(&mut h);
        }
        h.finish()
    }
}

#[derive(Default)]
struct Intents {
    open_note: Option<String>,
    duplicate: Option<String>,
    export: Option<String>,
    local_graph: Option<String>,
    move_many: Option<(Vec<String>, String)>,
    restore_db: Option<(String, String)>,
    new_note: bool,
    move_note: Option<(String, String)>,
    pin_toggle: Option<String>,
    restore_trash: Option<String>,
    change_folder_icon: Option<String>,
    refresh: bool,
}

// ---------------------------------------------------------------------------
// View
// ---------------------------------------------------------------------------

impl SutraApp {
    pub fn all_notes_view(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal();
        let mut st = std::mem::take(&mut self.all_notes);
        let mut it = Intents::default();

        // Index: rebuild on entry, on tree change, after own
        // ops. Entry rescans the vault so notes added or
        // edited outside LifeOS show with fresh mtimes.
        if !st.was_active && self.vault.is_some() {
            self.rescan_vault();
        }
        let fp = AllNotesState::fingerprint(self);
        if !st.was_active || st.index_stale || fp != st.index_fingerprint {
            st.index_fingerprint = fp;
            st.rebuild_index(self);
        }
        st.was_active = true;

        self.all_notes_poll_search(ui, &mut st);
        self.all_notes_keyboard(ui, &mut st, &mut it);

        let total = st.rows.len();
        let has_vault = self.vault.is_some();

        ui.add_space(tokens::S6);
        // ---- Title row ----
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = tokens::S2;
            ui.label(
                RichText::new(if st.show_trash { "Trash" } else { "All notes" })
                    .size(tokens::TYPE_TITLE.size)
                    .strong()
                    .color(pal.text),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = tokens::S2;
                if st.show_trash {
                    if components::secondary_button(ui, &pal, "Back to notes").clicked() {
                        st.show_trash = false;
                    }
                } else if has_vault
                    && components::primary_button(ui, &pal, "New note").clicked()
                {
                    it.new_note = true;
                }
                if has_vault {
                    let folder_selected = st
                        .folder_filter
                        .as_deref()
                        .filter(|f| !f.is_empty())
                        .map(|f| f.to_string());
                    components::more_menu_button(ui, &pal, "More actions", |ui, pal| {
                        if components::menu_item(ui, pal, Icon::FolderPlus, "New folder…")
                            .clicked()
                        {
                            let parent =
                                st.folder_filter.clone().unwrap_or_default();
                            st.dialog = Some(Dialog::NewFolder {
                                parent,
                                buf: String::new(),
                            });
                            st.dialog_focus = true;
                            st.dialog_error = None;
                            ui.close_menu();
                        }
                        if let Some(folder) = &folder_selected {
                            if components::menu_item(
                                ui,
                                pal,
                                Icon::Pencil,
                                "Rename folder…",
                            )
                            .clicked()
                            {
                                st.dialog = Some(Dialog::Rename {
                                    rel: folder.clone(),
                                    is_folder: true,
                                    buf: stem_of(folder).to_string(),
                                });
                                st.dialog_focus = true;
                                st.dialog_error = None;
                                ui.close_menu();
                            }
                        }
                        components::menu_divider(ui, pal);
                        if components::menu_item(ui, pal, Icon::Trash, "Trash").clicked() {
                            st.show_trash = true;
                            ui.close_menu();
                        }
                        if components::menu_item(ui, pal, Icon::Sync, "Refresh list")
                            .clicked()
                        {
                            it.refresh = true;
                            ui.close_menu();
                        }
                        if let Some(folder) = &folder_selected {
                            components::menu_divider(ui, pal);
                            if components::menu_item_danger(
                                ui,
                                pal,
                                Icon::Trash,
                                "Delete folder…",
                            )
                            .clicked()
                            {
                                st.dialog = Some(Dialog::DeleteFolder {
                                    rel: folder.clone(),
                                });
                                st.dialog_error = None;
                                ui.close_menu();
                            }
                        }
                    });
                }
            });
        });
        ui.add_space(tokens::S1);
        // ---- Count / subtitle ----
        let shown = if st.view_dirty {
            st.view_cache = view_rows(
                &st.rows,
                st.folder_filter.as_deref(),
                st.search_results.as_ref(),
                st.sort_col,
                st.sort_asc,
            );
            st.view_dirty = false;
            st.view_cache.len()
        } else {
            st.view_cache.len()
        };
        let subtitle = if !has_vault {
            if let Some(path) = &self.vault_missing {
                format!("Vault folder missing: {path}")
            } else {
                "No vault open.".to_string()
            }
        } else if st.show_trash {
            let n = self.trash_entries.len();
            if n == 1 {
                "1 deleted item. Restore puts it in the vault root.".to_string()
            } else {
                format!("{n} deleted items. Restore puts them in the vault root.")
            }
        } else if shown != total {
            format!("{shown} of {total} notes")
        } else if total == 1 {
            "1 note".to_string()
        } else {
            format!("{total} notes")
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = tokens::S2;
            ui.label(
                RichText::new(subtitle)
                    .size(tokens::TYPE_CAPTION.size)
                    .color(pal.muted),
            );
            if st.search_pending_query.is_some() {
                ui.label(
                    RichText::new("Searching…")
                        .size(tokens::TYPE_CAPTION.size)
                        .color(pal.muted),
                );
            }
        });

        // ---- Message banner (move clash, restored, …) ----
        if let Some(msg) = st.message.clone() {
            ui.add_space(tokens::S2);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = tokens::S2;
                let (bar, _) =
                    ui.allocate_exact_size(egui::vec2(2.0, tokens::ROW_H), Sense::hover());
                ui.painter().rect_filled(bar, 1.0, pal.accent);
                ui.label(
                    RichText::new(&msg)
                        .size(tokens::TYPE_UI.size)
                        .color(pal.secondary),
                );
                if components::ghost_button(ui, &pal, "Dismiss").clicked() {
                    st.message = None;
                }
            });
        }

        if !has_vault {
            ui.add_space(tokens::S6);
            ui.label(
                RichText::new("Open or create a vault to see your notes here.")
                    .size(tokens::TYPE_H3.size)
                    .strong()
                    .color(pal.text),
            );
            ui.add_space(tokens::S2);
            ui.label(
                RichText::new(
                    "Use the vault row at the bottom of the sidebar to open or create one.",
                )
                .size(tokens::TYPE_UI.size)
                .color(pal.secondary),
            );
            self.all_notes = st;
            return;
        }

        if st.show_trash {
            ui.add_space(tokens::S4);
            self.all_notes_trash(ui, &pal, &mut st, &mut it);
            self.all_notes_dialogs(ui, &pal, &mut st, &mut it);
            self.all_notes_apply(&mut st, it);
            self.all_notes = st;
            return;
        }

        // ---- Search ----
        ui.add_space(tokens::S4);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = tokens::S2;
            let clear_w = if st.query.is_empty() { 0.0 } else { 72.0 + tokens::S2 };
            let w = (ui.available_width() - clear_w).max(120.0);
            let resp = components::text_input(
                ui,
                &pal,
                &mut st.query,
                "Search titles and text…",
                w,
            );
            st.search_focused = resp.has_focus();
            if !st.query.is_empty()
                && components::ghost_button(ui, &pal, "Clear").clicked()
            {
                st.query.clear();
            }
        });

        // ---- Folder chips ----
        ui.add_space(tokens::S3);
        self.all_notes_chips(ui, &pal, &mut st, &mut it);

        // ---- Part 6 multi-select toolbar ----
        if !st.checked.is_empty() {
            ui.add_space(tokens::S2);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = tokens::S2;
                ui.label(RichText::new(format!("{} selected", st.checked.len())).size(tokens::TYPE_UI.size).color(pal.text));
                let checked: Vec<String> = st.checked.iter().cloned().collect();
                components::popup_menu_button(ui, &pal, "Move selected to…", |ui, pal| {
                    let mut dests: Vec<(String, String)> = vec![(String::new(), "Vault root".to_string())];
                    for f in &st.folders {
                        dests.push((f.clone(), f.clone()));
                    }
                    for (dest, label) in dests {
                        if components::menu_item(ui, pal, Icon::Folder, &label).clicked() {
                            it.move_many = Some((checked.clone(), dest));
                        }
                    }
                });
                if components::danger_button(ui, &pal, "Delete selected…").clicked() {
                    st.dialog = Some(Dialog::DeleteMany { rels: checked.clone() });
                    st.dialog_error = None;
                }
                if components::ghost_button(ui, &pal, "Clear selection").clicked() {
                    st.checked.clear();
                }
            });
        }

        // ---- Column headers ----
        ui.add_space(tokens::S3);
        let (name_w, folder_w, edited_w) = column_widths(ui.available_width());
        self.all_notes_header(ui, &pal, &mut st, name_w, folder_w, edited_w);

        // ---- List / empty states ----
        if total == 0 {
            empty_state(
                ui,
                &pal,
                "No notes yet",
                "Write your first note — it is a plain .md file in your vault.",
                Some("New note"),
                &mut it,
            );
        } else if shown == 0 {
            let searching = !st.query.trim().is_empty();
            let folder = st.folder_filter.clone();
            if searching {
                ui.add_space(tokens::S6);
                ui.label(
                    RichText::new(format!("No notes match “{}”", st.query.trim()))
                        .size(tokens::TYPE_H3.size)
                        .strong()
                        .color(pal.text),
                );
                ui.add_space(tokens::S2);
                ui.label(
                    RichText::new(if folder.is_some() {
                        "Try a shorter search, clear it, or show all folders."
                    } else {
                        "Try a shorter search, or clear it to see every note."
                    })
                    .size(tokens::TYPE_UI.size)
                    .color(pal.secondary),
                );
                ui.add_space(tokens::S4);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = tokens::S2;
                    if components::secondary_button(ui, &pal, "Clear search").clicked() {
                        st.query.clear();
                    }
                    if folder.is_some()
                        && components::ghost_button(ui, &pal, "Show all folders").clicked()
                    {
                        st.folder_filter = None;
                        st.view_dirty = true;
                    }
                });
            } else if let Some(folder) = folder {
                let label = if folder.is_empty() {
                    "the vault root".to_string()
                } else {
                    format!("“{folder}”")
                };
                ui.add_space(tokens::S6);
                ui.label(
                    RichText::new(format!("No notes in {label} yet"))
                        .size(tokens::TYPE_H3.size)
                        .strong()
                        .color(pal.text),
                );
                ui.add_space(tokens::S2);
                ui.label(
                    RichText::new(
                        "Create a note here, drag one onto the folder chip, or show all notes.",
                    )
                    .size(tokens::TYPE_UI.size)
                    .color(pal.secondary),
                );
                ui.add_space(tokens::S4);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = tokens::S2;
                    if components::primary_button(ui, &pal, "New note").clicked() {
                        it.new_note = true;
                    }
                    if components::ghost_button(ui, &pal, "Show all notes").clicked() {
                        st.folder_filter = None;
                        st.view_dirty = true;
                    }
                });
            }
        } else {
            self.all_notes_list(ui, &pal, &mut st, &mut it, name_w, folder_w, edited_w);
        }

        // Drag ghost follows the pointer.
        if let Some(rel) = &st.drag_rel {
            if let Some(pos) = ui.ctx().pointer_latest_pos() {
                let label = stem_of(rel).to_string();
                let w = ui
                    .fonts(|f| {
                        f.layout_no_wrap(label.clone(), tokens::TYPE_UI.font_id(), pal.text)
                            .size()
                            .x
                    })
                    + tokens::S6;
                let rect = Rect::from_min_size(
                    pos + egui::vec2(tokens::S3, tokens::S3),
                    egui::vec2(w, tokens::ROW_H),
                );
                let painter = ui.ctx().layer_painter(egui::LayerId::new(
                    egui::Order::Foreground,
                    egui::Id::new("all_notes_drag_ghost"),
                ));
                painter.rect(
                    rect,
                    tokens::RADIUS_CONTROL,
                    pal.elevated,
                    Stroke::new(1.0_f32, pal.accent),
                );
                painter.text(
                    egui::pos2(rect.left() + tokens::S3, rect.center().y),
                    Align2::LEFT_CENTER,
                    label,
                    tokens::TYPE_UI.font_id(),
                    pal.text,
                );
            }
        }

        self.all_notes_dialogs(ui, &pal, &mut st, &mut it);
        self.all_notes_perf_qa(&mut st);
        self.all_notes_apply(&mut st, it);
        self.all_notes = st;
    }

    fn all_notes_perf_qa(&self, st: &mut AllNotesState) {
        if st.perf_written {
            return;
        }
        if let Ok(path) = std::env::var("SUTRA_QA_ALLNOTES_PERF_FILE") {
            let _ = std::fs::write(
                path,
                format!(
                    "notes={} index_ms={:.2} search_ms={}\n",
                    st.rows.len(),
                    st.index_ms,
                    st.search_ms
                        .map(|m| format!("{m:.2}"))
                        .unwrap_or_else(|| "none".to_string())
                ),
            );
            st.perf_written = true;
        }
    }

    /// Debounced off-thread search: typing never blocks on
    /// reading 2,000 files; stale generations are dropped.
    fn all_notes_poll_search(&mut self, ui: &egui::Ui, st: &mut AllNotesState) {
        if let Some(rx) = &st.search_rx {
            while let Ok((gen, _q, hits, ms)) = rx.try_recv() {
                if gen == st.search_gen {
                    st.search_results = Some(hits.into_iter().collect());
                    st.search_ms = Some(ms);
                    st.search_pending_query = None;
                    st.view_dirty = true;
                    st.perf_written = false;
                }
            }
        }
        let query = st.query.trim().to_string();
        if query != st.query_seen {
            st.query_seen = query.clone();
            st.query_changed_at = Some(Instant::now());
        }
        if query.is_empty() {
            if st.search_results.is_some() || st.search_pending_query.is_some() {
                st.search_results = None;
                st.search_pending_query = None;
                st.search_gen += 1; // drop in-flight results
                st.view_dirty = true;
            }
            return;
        }
        let already = st.search_pending_query.as_deref() == Some(query.as_str())
            || (st.search_results.is_some()
                && st.query_seen == query
                && st.query_changed_at.is_none());
        if already {
            if st.search_pending_query.is_some() {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(50));
            }
            return;
        }
        let due = st
            .query_changed_at
            .is_some_and(|t| t.elapsed() >= std::time::Duration::from_millis(150));
        if !due {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(50));
            return;
        }
        st.query_changed_at = None;
        st.search_gen += 1;
        let gen = st.search_gen;
        st.search_pending_query = Some(query.clone());
        let (tx, rx) = std::sync::mpsc::channel();
        st.search_rx = Some(rx);
        if let Some(vault) = self.vault.clone() {
            std::thread::spawn(move || {
                let start = Instant::now();
                let hits = vault.search_all(&query);
                let ms = start.elapsed().as_secs_f64() * 1000.0;
                let _ = tx.send((gen, query, hits, ms));
            });
        } else {
            st.search_pending_query = None;
        }
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(50));
    }

    fn all_notes_keyboard(
        &mut self,
        ui: &egui::Ui,
        st: &mut AllNotesState,
        it: &mut Intents,
    ) {
        if st.dialog.is_some() || self.search_open || self.settings_open || st.show_trash {
            return;
        }
        // Another text field (right panel, editor) owns keys.
        if ui.ctx().wants_keyboard_input() && !st.search_focused {
            return;
        }
        let (down, up, page_down, page_up, home, end, enter, delete, esc) =
            ui.ctx().input_mut(|i| {
                (
                    i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                    i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
                    i.consume_key(egui::Modifiers::NONE, egui::Key::PageDown),
                    i.consume_key(egui::Modifiers::NONE, egui::Key::PageUp),
                    // Home/End belong to the search text while typing.
                    if st.search_focused {
                        false
                    } else {
                        i.consume_key(egui::Modifiers::NONE, egui::Key::Home)
                    },
                    if st.search_focused {
                        false
                    } else {
                        i.consume_key(egui::Modifiers::NONE, egui::Key::End)
                    },
                    i.consume_key(egui::Modifiers::NONE, egui::Key::Enter),
                    // Delete only when not typing in search.
                    if st.search_focused {
                        false
                    } else {
                        i.consume_key(egui::Modifiers::NONE, egui::Key::Delete)
                    },
                    i.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
                )
            });
        if esc {
            if !st.query.is_empty() {
                st.query.clear();
            } else {
                st.selected = None;
            }
            return;
        }
        // View may be stale on the frame results landed.
        if st.view_dirty {
            st.view_cache = view_rows(
                &st.rows,
                st.folder_filter.as_deref(),
                st.search_results.as_ref(),
                st.sort_col,
                st.sort_asc,
            );
            st.view_dirty = false;
        }
        let len = st.view_cache.len();
        if len == 0 {
            return;
        }
        let current = st.selected.as_ref().and_then(|sel| {
            st.view_cache
                .iter()
                .position(|&i| &st.rows[i].rel == sel)
        });
        let page = ((st.list_h / tokens::ROW_H).floor() as i32).max(1);
        let delta = if down {
            Some(1)
        } else if up {
            Some(-1)
        } else if page_down {
            Some(page)
        } else if page_up {
            Some(-page)
        } else if home {
            Some(-(len as i32))
        } else if end {
            Some(len as i32)
        } else {
            None
        };
        if let Some(delta) = delta {
            if let Some(next) = move_selection(current, delta, len) {
                st.selected = Some(st.rows[st.view_cache[next]].rel.clone());
                st.scroll_to_selected = true;
            }
            return;
        }
        if enter {
            if let Some(sel) = &st.selected {
                it.open_note = Some(sel.clone());
            } else if let Some(&first) = st.view_cache.first() {
                it.open_note = Some(st.rows[first].rel.clone());
            }
        }
        if delete {
            if let Some(sel) = &st.selected {
                st.dialog = Some(Dialog::DeleteNote { rel: sel.clone() });
                st.dialog_error = None;
            }
        }
    }

    fn all_notes_chips(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        st: &mut AllNotesState,
        it: &mut Intents,
    ) {
        // (filter value, label, count)
        let mut chips: Vec<(Option<String>, String, usize)> = vec![
            (None, "All".to_string(), st.rows.len()),
            (
                Some(String::new()),
                "Vault root".to_string(),
                st.counts.get("").copied().unwrap_or(0),
            ),
        ];
        for folder in &st.folders {
            chips.push((
                Some(folder.clone()),
                folder.clone(),
                st.counts.get(folder).copied().unwrap_or(0),
            ));
        }
        let avail = ui.available_width();
        let chip_max = (avail - tokens::S6).max(96.0);
        let folder_icons = self.widgets.folder_icons.clone();
        let widths: Vec<f32> = chips
            .iter()
            .map(|(value, label, count)| {
                let has_icon = value
                    .as_deref()
                    .is_some_and(|f| !f.is_empty() && folder_icons.contains_key(f));
                components::filter_chip_width_icon(ui, label, Some(*count), has_icon)
                    .min(chip_max)
            })
            .collect();
        let more_label = "More";
        let hidden_guess = chips.len().saturating_sub(1);
        let more_w =
            components::filter_chip_width(ui, more_label, Some(hidden_guess.max(1)));
        // While dragging, every chip is a drop target: expand.
        let expanded = st.chips_expanded || st.drag_rel.is_some();
        let visible_count = if expanded {
            chips.len()
        } else {
            chips_visible(&widths, avail, tokens::S2, 2, more_w)
        };
        let mut visible: Vec<usize> = (0..visible_count).collect();
        // The selected folder stays visible when collapsed.
        if !expanded {
            if let Some(sel) = chips
                .iter()
                .position(|(value, _, _)| value == &st.folder_filter)
            {
                if !visible.contains(&sel) {
                    if visible.len() > 1 {
                        let last = visible.len() - 1;
                        visible[last] = sel;
                    } else {
                        visible.push(sel);
                    }
                }
            }
        }
        let hidden = chips.len() - visible_count;
        let pointer = ui.ctx().pointer_latest_pos();
        // Last frame's chip rects decide the drop highlight;
        // this frame's are recorded as chips draw.
        let prev_chip_rects = std::mem::take(&mut st.chip_rects);
        let folders = st.folders.clone();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(tokens::S2, tokens::S2);
            for &i in &visible {
                let (value, label, count) = &chips[i];
                let selected = &st.folder_filter == value;
                // Drop highlight needs last frame's rect; the
                // rect is recorded again below for the drop.
                let drop_target = st.drag_rel.is_some()
                    && value.is_some()
                    && pointer.is_some_and(|pos| {
                        prev_chip_rects
                            .iter()
                            .any(|(v, r)| v == value && r.contains(pos))
                    });
                let icon_value = value
                    .as_deref()
                    .filter(|f| !f.is_empty())
                    .and_then(|f| folder_icons.get(f));
                let resp = components::filter_chip_icon(
                    ui,
                    pal,
                    label,
                    Some(*count),
                    selected,
                    drop_target,
                    chip_max,
                    icon_value.is_some(),
                );
                if let Some(icon_value) = icon_value {
                    // Folder icon shows on its chip (icon
                    // refresh); emoji/image/lucide alike.
                    self.paint_icon_value(
                        ui,
                        components::chip_icon_rect(resp.rect),
                        Some(icon_value),
                        None,
                        Icon::Folder,
                        pal.secondary,
                    );
                }
                st.chip_rects.push((value.clone(), resp.rect));
                if resp.clicked() {
                    st.folder_filter = value.clone();
                    st.view_dirty = true;
                }
                let tip = match value {
                    None => "All notes".to_string(),
                    Some(f) if f.is_empty() => {
                        "Notes in the vault root. Drop a note here to move it to the root."
                            .to_string()
                    }
                    Some(f) => format!(
                        "{f} and its subfolders. Drop a note here to move it into {f}."
                    ),
                };
                resp.clone().on_hover_text(tip);
                if let Some(folder) = value.clone().filter(|f| !f.is_empty()) {
                    resp.context_menu(|ui| {
                        if components::menu_item(ui, pal, Icon::FolderPlus, "New subfolder…")
                            .clicked()
                        {
                            st.dialog = Some(Dialog::NewFolder {
                                parent: folder.clone(),
                                buf: String::new(),
                            });
                            st.dialog_focus = true;
                            st.dialog_error = None;
                            ui.close_menu();
                        }
                        components::menu_divider(ui, pal);
                        if components::menu_item(ui, pal, Icon::Pencil, "Rename folder…")
                            .clicked()
                        {
                            st.dialog = Some(Dialog::Rename {
                                rel: folder.clone(),
                                is_folder: true,
                                buf: stem_of(&folder).to_string(),
                            });
                            st.dialog_focus = true;
                            st.dialog_error = None;
                            ui.close_menu();
                        }
                        if components::menu_item(ui, pal, Icon::CopyPlus, "Duplicate folder")
                            .clicked()
                        {
                            it.duplicate = Some(folder.clone());
                            ui.close_menu();
                        }
                        if components::menu_item(ui, pal, Icon::Sparkles, "Change folder icon")
                            .clicked()
                        {
                            it.change_folder_icon = Some(folder.clone());
                            ui.close_menu();
                        }
                        components::menu_divider(ui, pal);
                        if components::menu_item_danger(ui, pal, Icon::Trash, "Delete folder…")
                            .clicked()
                        {
                            st.dialog =
                                Some(Dialog::DeleteFolder { rel: folder.clone() });
                            st.dialog_error = None;
                            ui.close_menu();
                        }
                    });
                }
                let _ = &folders;
            }
            if hidden > 0 || st.chips_expanded {
                let (label, count) = if st.chips_expanded {
                    ("Less", None)
                } else {
                    ("More", Some(hidden))
                };
                let resp = components::filter_chip(
                    ui,
                    pal,
                    label,
                    count,
                    false,
                    false,
                    chip_max,
                );
                if resp.clicked() {
                    st.chips_expanded = !st.chips_expanded;
                }
                resp.on_hover_text(if st.chips_expanded {
                    "Show fewer folders"
                } else {
                    "Show all folders"
                });
            }
        });
    }

    fn all_notes_header(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        st: &mut AllNotesState,
        name_w: f32,
        folder_w: f32,
        edited_w: f32,
    ) {
        let (rect, _) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), tokens::ROW_H),
            Sense::hover(),
        );
        let cols = [
            (SortCol::Name, "Name", rect.left(), name_w, false),
            (
                SortCol::Folder,
                "Folder",
                rect.left() + name_w,
                folder_w,
                false,
            ),
            (
                SortCol::Edited,
                "Last edited",
                rect.left() + name_w + folder_w,
                edited_w,
                true,
            ),
        ];
        for (col, label, x, w, right) in cols {
            let seg = Rect::from_min_size(egui::pos2(x, rect.top()), egui::vec2(w, rect.height()));
            let resp = ui.interact(seg, ui.id().with(("all_notes_sort", label)), Sense::click());
            let active = st.sort_col == col;
            if resp.hovered() {
                ui.painter().rect_filled(seg, tokens::RADIUS_CONTROL, pal.hover);
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            let color = if active || resp.hovered() {
                pal.text
            } else {
                pal.secondary
            };
            let text_x = if right {
                seg.right() - tokens::S2 - tokens::S4
            } else if col == SortCol::Name {
                seg.left() + tokens::S8
            } else {
                seg.left() + tokens::S2
            };
            let align = if right {
                Align2::RIGHT_CENTER
            } else {
                Align2::LEFT_CENTER
            };
            ui.painter().text(
                egui::pos2(text_x, seg.center().y),
                align,
                label,
                tokens::TYPE_CAPTION.font_id(),
                color,
            );
            if active {
                let chev = Rect::from_center_size(
                    egui::pos2(
                        if right {
                            seg.right() - tokens::S2 - tokens::ICON_SM / 2.0
                        } else {
                            text_x
                                + ui.fonts(|f| {
                                    f.layout_no_wrap(
                                        label.to_string(),
                                        tokens::TYPE_CAPTION.font_id(),
                                        color,
                                    )
                                    .size()
                                    .x
                                })
                                + tokens::S2
                                + tokens::ICON_SM / 2.0
                        },
                        seg.center().y,
                    ),
                    egui::vec2(tokens::ICON_SM, tokens::ICON_SM),
                );
                icons::paint(
                    ui.painter(),
                    if st.sort_asc {
                        Icon::ChevronUp
                    } else {
                        Icon::ChevronDown
                    },
                    chev,
                    pal.accent,
                );
            }
            resp.clone().on_hover_text(format!(
                "Sort by {} ({})",
                label.to_lowercase(),
                if active && st.sort_asc {
                    "ascending — click for descending"
                } else if active {
                    "descending — click for ascending"
                } else {
                    "click to sort"
                }
            ));
            if resp.clicked() {
                if st.sort_col == col {
                    st.sort_asc = !st.sort_asc;
                } else {
                    st.sort_col = col;
                    // Edited reads newest-first first; names A–Z.
                    st.sort_asc = col != SortCol::Edited;
                }
                st.view_dirty = true;
                self.layout_dirty = true; // sort choice remembered
            }
        }
        ui.painter().hline(
            rect.left()..=rect.right(),
            rect.bottom(),
            Stroke::new(1.0_f32, pal.border),
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn all_notes_list(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        st: &mut AllNotesState,
        it: &mut Intents,
        name_w: f32,
        folder_w: f32,
        edited_w: f32,
    ) {
        let searching = st.search_results.is_some();
        let row_h = if searching {
            tokens::ROW_H + tokens::S4
        } else {
            tokens::ROW_H
        };
        let view = st.view_cache.clone();
        let pinned: HashSet<String> = self.widgets.pinned.iter().cloned().collect();
        let folders = st.folders.clone();
        let query = st.query.trim().to_string();
        let today = today_days();

        // Scroll the selection into view on keyboard moves.
        let mut area = egui::ScrollArea::vertical()
            .id_salt("all_notes_list")
            .auto_shrink([false, false]);
        if st.scroll_to_selected {
            if let Some(sel) = &st.selected {
                if let Some(pos) = view.iter().position(|&i| &st.rows[i].rel == sel) {
                    let top = pos as f32 * row_h;
                    let bottom = top + row_h;
                    let offset = if top < st.list_offset {
                        top
                    } else if bottom > st.list_offset + st.list_h && st.list_h > 0.0 {
                        bottom - st.list_h
                    } else {
                        st.list_offset
                    };
                    area = area.vertical_scroll_offset(offset.max(0.0));
                }
            }
            st.scroll_to_selected = false;
        }
        let out = area.show_rows(ui, row_h, view.len(), |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for &row_idx in &view[range] {
                let row = st.rows[row_idx].clone();
                let selected = st.selected.as_deref() == Some(row.rel.as_str());
                let dragging = st.drag_rel.as_deref() == Some(row.rel.as_str());
                let (rect, resp) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), row_h),
                    Sense::click_and_drag(),
                );
                if selected || dragging {
                    ui.painter()
                        .rect_filled(rect, tokens::RADIUS_CONTROL, pal.accent_bg);
                    let bar = Rect::from_min_size(
                        egui::pos2(rect.left() + 2.0, rect.center().y - tokens::S2),
                        egui::vec2(2.0, tokens::S4),
                    );
                    ui.painter().rect_filled(bar, 1.0, pal.accent);
                } else {
                    let t = crate::motion::hover_t(ui, resp.id, resp.hovered());
                    if t > 0.0 {
                        ui.painter().rect_filled(
                            rect,
                            tokens::RADIUS_CONTROL,
                            crate::motion::lerp(
                                egui::Color32::TRANSPARENT,
                                pal.hover,
                                t,
                            ),
                        );
                    }
                }
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                // Icon + name
                let name_y = if searching {
                    rect.top() + tokens::S1 + tokens::TYPE_UI.line_height / 2.0
                } else {
                    rect.center().y
                };
                let icon_rect = Rect::from_center_size(
                    egui::pos2(rect.left() + tokens::S2 + tokens::ICON_MD / 2.0, name_y),
                    egui::vec2(tokens::ICON_MD, tokens::ICON_MD),
                );
                self.paint_note_icon(
                    ui,
                    icon_rect,
                    &row.rel,
                    if selected { pal.text } else { pal.secondary },
                );
                let pin_w = if pinned.contains(&row.rel) {
                    tokens::ICON_SM + tokens::S2
                } else {
                    0.0
                };
                let name_avail = (name_w - tokens::S8 - pin_w - tokens::S2).max(40.0);
                let name_color = if selected || resp.hovered() {
                    pal.text
                } else {
                    pal.secondary
                };
                let galley = ui.fonts(|f| {
                    f.layout_job(highlighted_job(
                        &row.name,
                        &query,
                        tokens::TYPE_UI,
                        name_color,
                        pal.accent,
                        name_avail,
                    ))
                });
                ui.painter().galley(
                    egui::pos2(
                        rect.left() + tokens::S8,
                        name_y - tokens::TYPE_UI.line_height / 2.0,
                    ),
                    galley,
                    name_color,
                );
                if pinned.contains(&row.rel) {
                    let pin_rect = Rect::from_center_size(
                        egui::pos2(
                            rect.left() + name_w - tokens::S2 - tokens::ICON_SM / 2.0,
                            name_y,
                        ),
                        egui::vec2(tokens::ICON_SM, tokens::ICON_SM),
                    );
                    icons::paint(ui.painter(), Icon::Pin, pin_rect, pal.muted);
                }
                // Matching line under the result.
                if searching {
                    if let Some(snippet) =
                        st.search_results.as_ref().and_then(|s| s.get(&row.rel))
                    {
                        let line = strip_markdown(snippet);
                        if !line.is_empty() {
                            let avail = (name_w + folder_w - tokens::S8).max(40.0);
                            let galley = ui.fonts(|f| {
                                f.layout_job(highlighted_job(
                                    &line,
                                    &query,
                                    tokens::TYPE_CAPTION,
                                    pal.muted,
                                    pal.accent,
                                    avail,
                                ))
                            });
                            ui.painter().galley(
                                egui::pos2(
                                    rect.left() + tokens::S8,
                                    rect.top()
                                        + tokens::S1
                                        + tokens::TYPE_UI.line_height,
                                ),
                                galley,
                                pal.muted,
                            );
                        }
                    }
                }
                // Folder column
                let folder_label = if row.folder.is_empty() {
                    "Vault root"
                } else {
                    &row.folder
                };
                let folder_x = rect.left() + name_w + tokens::S2;
                let mut job = egui::text::LayoutJob::default();
                job.append(
                    folder_label,
                    0.0,
                    egui::TextFormat {
                        font_id: tokens::TYPE_CAPTION.font_id(),
                        line_height: Some(tokens::TYPE_CAPTION.line_height),
                        color: pal.muted,
                        ..Default::default()
                    },
                );
                job.wrap.max_width = (folder_w - tokens::S4).max(24.0);
                job.wrap.max_rows = 1;
                job.wrap.break_anywhere = true;
                job.wrap.overflow_character = Some('…');
                let galley = ui.fonts(|f| f.layout_job(job));
                ui.painter().galley(
                    egui::pos2(
                        folder_x,
                        name_y - tokens::TYPE_CAPTION.line_height / 2.0,
                    ),
                    galley,
                    pal.muted,
                );
                // Last edited column
                let (label, tip) = edited_labels(row.mtime, today);
                ui.painter().text(
                    egui::pos2(rect.right() - tokens::S2, name_y),
                    Align2::RIGHT_CENTER,
                    label,
                    tokens::TYPE_CAPTION.font_id(),
                    pal.muted,
                );
                let _ = edited_w;
                resp.clone().on_hover_text(format!("{}\n{tip}", row.rel));

                if resp.clicked() {
                    if ui.input(|i| i.modifiers.ctrl || i.modifiers.command) {
                        if !st.checked.remove(&row.rel) {
                            st.checked.insert(row.rel.clone());
                        }
                        st.selected = Some(row.rel.clone());
                    } else {
                        st.selected = Some(row.rel.clone());
                        it.open_note = Some(row.rel.clone());
                    }
                }
                if resp.double_clicked() {
                    it.open_note = Some(row.rel.clone());
                }
                if resp.drag_started() {
                    st.selected = Some(row.rel.clone());
                    st.drag_rel = Some(row.rel.clone());
                }
                if resp.drag_stopped() {
                    if let Some(drag_rel) = st.drag_rel.take() {
                        if let Some(pos) = ui.ctx().pointer_latest_pos() {
                            let target = st
                                .chip_rects
                                .iter()
                                .find(|(_, r)| r.contains(pos))
                                .and_then(|(v, _)| v.clone());
                            if let Some(dest) = target {
                                it.move_note = Some((drag_rel, dest));
                            }
                        }
                    }
                }
                let rel = row.rel.clone();
                let is_pinned = pinned.contains(&rel);
                let folders = folders.clone();
                resp.context_menu(|ui| {
                    if components::menu_item(ui, pal, Icon::Page, "Open").clicked() {
                        it.open_note = Some(rel.clone());
                        ui.close_menu();
                    }
                    if components::menu_item(
                        ui,
                        pal,
                        Icon::Pin,
                        if is_pinned { "Unpin" } else { "Pin" },
                    )
                    .clicked()
                    {
                        it.pin_toggle = Some(rel.clone());
                        ui.close_menu();
                    }
                    components::menu_divider(ui, pal);
                    if components::menu_item(ui, pal, Icon::Pencil, "Rename…").clicked() {
                        st.dialog = Some(Dialog::Rename {
                            rel: rel.clone(),
                            is_folder: false,
                            buf: stem_of(&rel).to_string(),
                        });
                        st.dialog_focus = true;
                        st.dialog_error = None;
                        ui.close_menu();
                    }
                    let current_folder = folder_of(&rel).to_string();
                    components::submenu_item(ui, pal, Icon::Folder, "Move to…", |ui, pal| {
                        egui::ScrollArea::vertical()
                            .id_salt(("all_notes_move", &rel))
                            .max_height(320.0)
                            .show(ui, |ui| {
                                ui.with_layout(
                                    egui::Layout::top_down_justified(egui::Align::LEFT),
                                    |ui| {
                                        let mut dests: Vec<(String, String)> =
                                            vec![(String::new(), "Vault root".to_string())];
                                        for f in &folders {
                                            dests.push((f.clone(), f.clone()));
                                        }
                                        for (dest, label) in dests {
                                            let here = dest == current_folder;
                                            if components::check_menu_button(
                                                ui,
                                                pal,
                                                Icon::Folder,
                                                here,
                                                &label,
                                                !here,
                                            )
                                            .clicked()
                                            {
                                                it.move_note =
                                                    Some((rel.clone(), dest));
                                                ui.close_menu();
                                            }
                                        }
                                    },
                                );
                            });
                    });
                    if components::menu_item(ui, pal, Icon::CopyPlus, "Duplicate").clicked() {
                        it.duplicate = Some(rel.clone());
                        ui.close_menu();
                    }
                    if components::menu_item(ui, pal, Icon::Download, "Export a copy as .md")
                        .clicked()
                    {
                        it.export = Some(rel.clone());
                        ui.close_menu();
                    }
                    if components::menu_item(ui, pal, Icon::Share, "Local graph").clicked() {
                        it.local_graph = Some(rel.clone());
                        ui.close_menu();
                    }
                    if components::menu_item(
                        ui,
                        pal,
                        Icon::ListChecks,
                        "Select for move/delete (Ctrl+click)",
                    )
                    .clicked()
                    {
                        st.checked.insert(rel.clone());
                        ui.close_menu();
                    }
                    components::menu_divider(ui, pal);
                    if components::menu_item_danger(ui, pal, Icon::Trash, "Delete…").clicked() {
                        st.dialog = Some(Dialog::DeleteNote { rel: rel.clone() });
                        st.dialog_error = None;
                        ui.close_menu();
                    }
                });
            }
        });
        st.list_offset = out.state.offset.y;
        st.list_h = out.inner_rect.height();
        // Drag released outside a row (pointer let go over a
        // chip): the row's drag_stopped may not fire, so a
        // global release also ends the drag.
        if st.drag_rel.is_some()
            && ui.ctx().input(|i| i.pointer.any_released())
            && it.move_note.is_none()
        {
            if let Some(drag_rel) = st.drag_rel.take() {
                if let Some(pos) = ui.ctx().pointer_latest_pos() {
                    let target = st
                        .chip_rects
                        .iter()
                        .find(|(_, r)| r.contains(pos))
                        .and_then(|(v, _)| v.clone());
                    if let Some(dest) = target {
                        it.move_note = Some((drag_rel, dest));
                    }
                }
            }
        }
    }

    fn all_notes_trash(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        st: &mut AllNotesState,
        it: &mut Intents,
    ) {
        let entries = self.trash_entries.clone();
        let db_items = self.db.as_ref().and_then(|db| db.list_trash_db().ok()).unwrap_or_default();
        // One Trash: to-dos/events below the files, Empty only
        // on ask + confirmation (dialog).
        if !entries.is_empty() || !db_items.is_empty() {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = tokens::S2;
                ui.label(RichText::new("Notes, files, to-dos and events share this Trash.").size(tokens::TYPE_CAPTION.size).color(pal.muted));
                if components::ghost_button(ui, pal, "Empty Trash…").clicked() {
                    st.dialog = Some(Dialog::EmptyTrash);
                    st.dialog_error = None;
                }
            });
            ui.add_space(tokens::S2);
            for item in &db_items {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = tokens::S2;
                    let kind_label = if item.kind == "todo" { "To-do" } else { "Event" };
                    ui.label(RichText::new(format!("{kind_label}: {}", item.title)).size(tokens::TYPE_UI.size).color(pal.secondary));
                    if components::ghost_button_wide(ui, pal, "Restore", 88.0).clicked() {
                        it.restore_db = Some((item.kind.clone(), item.id.clone()));
                    }
                    if components::danger_button(ui, pal, "Delete forever…").clicked() {
                        st.dialog = Some(Dialog::DeleteDbForever {
                            kind: item.kind.clone(),
                            id: item.id.clone(),
                            title: item.title.clone(),
                        });
                        st.dialog_error = None;
                    }
                });
            }
            if !db_items.is_empty() {
                ui.add_space(tokens::S3);
            }
        }
        if entries.is_empty() && db_items.is_empty() {
            ui.add_space(tokens::S6);
            ui.label(
                RichText::new("Trash is empty")
                    .size(tokens::TYPE_H3.size)
                    .strong()
                    .color(pal.text),
            );
            ui.add_space(tokens::S2);
            ui.label(
                RichText::new(
                    "Notes and folders you delete land here first, so nothing is lost by accident.",
                )
                .size(tokens::TYPE_UI.size)
                .color(pal.secondary),
            );
            ui.add_space(tokens::S4);
            if components::secondary_button(ui, pal, "Back to notes").clicked() {
                st.show_trash = false;
            }
            return;
        }
        let today = today_days();
        egui::ScrollArea::vertical()
            .id_salt("all_notes_trash")
            .auto_shrink([false, false])
            .show_rows(ui, tokens::ROW_H, entries.len(), |ui, range| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for (name, is_folder) in &entries[range] {
                    let (rect, resp) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width(), tokens::ROW_H),
                        Sense::hover(),
                    );
                    let t = crate::motion::hover_t(ui, resp.id, resp.hovered());
                    if t > 0.0 {
                        ui.painter().rect_filled(
                            rect,
                            tokens::RADIUS_CONTROL,
                            crate::motion::lerp(
                                egui::Color32::TRANSPARENT,
                                pal.hover,
                                t,
                            ),
                        );
                    }
                    let icon_rect = Rect::from_center_size(
                        egui::pos2(
                            rect.left() + tokens::S2 + tokens::ICON_MD / 2.0,
                            rect.center().y,
                        ),
                        egui::vec2(tokens::ICON_MD, tokens::ICON_MD),
                    );
                    icons::paint(
                        ui.painter(),
                        if *is_folder { Icon::Folder } else { Icon::Page },
                        icon_rect,
                        pal.secondary,
                    );
                    let display = if *is_folder {
                        name.clone()
                    } else {
                        stem_of(name).to_string()
                    };
                    let buttons_w = 88.0 + tokens::S2 + 132.0 + tokens::S2;
                    let name_avail =
                        (rect.width() - tokens::S8 - buttons_w - 120.0).max(60.0);
                    let mut job = egui::text::LayoutJob::default();
                    job.append(
                        &display,
                        0.0,
                        egui::TextFormat {
                            font_id: tokens::TYPE_UI.font_id(),
                            line_height: Some(tokens::TYPE_UI.line_height),
                            color: pal.secondary,
                            ..Default::default()
                        },
                    );
                    job.wrap.max_width = name_avail;
                    job.wrap.max_rows = 1;
                    job.wrap.break_anywhere = false;
                    let galley = ui.fonts(|f| f.layout_job(job));
                    ui.painter().galley(
                        egui::pos2(
                            rect.left() + tokens::S8,
                            rect.center().y - tokens::TYPE_UI.line_height / 2.0,
                        ),
                        galley,
                        pal.secondary,
                    );
                    // When it landed in Trash (file mtime).
                    if let Some(vault) = &self.vault {
                        let mtime = std::fs::metadata(
                            vault.abs_path(&format!(".trash/{name}")),
                        )
                        .and_then(|m| m.modified())
                        .ok()
                        .and_then(|t: SystemTime| t.duration_since(UNIX_EPOCH).ok())
                        .map(|d| d.as_secs() as i64)
                        .unwrap_or(0);
                        let (label, _) = edited_labels(mtime, today);
                        ui.painter().text(
                            egui::pos2(rect.right() - buttons_w - tokens::S2, rect.center().y),
                            Align2::RIGHT_CENTER,
                            label,
                            tokens::TYPE_CAPTION.font_id(),
                            pal.muted,
                        );
                    }
                    let restore_rect = Rect::from_min_size(
                        egui::pos2(
                            rect.right() - buttons_w + tokens::S2,
                            rect.center().y - tokens::CONTROL_H / 2.0,
                        ),
                        egui::vec2(88.0, tokens::CONTROL_H),
                    );
                    let forever_rect = Rect::from_min_size(
                        egui::pos2(
                            restore_rect.right() + tokens::S2,
                            restore_rect.top(),
                        ),
                        egui::vec2(132.0, tokens::CONTROL_H),
                    );
                    let name_owned = name.clone();
                    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(restore_rect), |ui| {
                        if components::ghost_button_wide(ui, pal, "Restore", 88.0).clicked() {
                            it.restore_trash = Some(name_owned.clone());
                        }
                    });
                    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(forever_rect), |ui| {
                        if components::danger_button(ui, pal, "Delete forever…").clicked() {
                            st.dialog = Some(Dialog::DeleteForever {
                                name: name_owned.clone(),
                            });
                            st.dialog_error = None;
                        }
                    });
                    resp.on_hover_text(format!(
                        ".trash/{name}{}",
                        if *is_folder { " (folder)" } else { "" }
                    ));
                }
            });
    }

    fn all_notes_dialogs(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        st: &mut AllNotesState,
        _it: &mut Intents,
    ) {
        let Some(dialog) = st.dialog.clone() else {
            return;
        };
        let mut close = ui.ctx().input(|i| i.key_pressed(egui::Key::Escape));
        let mut submit = false;
        let (title, body): (String, String) = match &dialog {
            Dialog::NewFolder { parent, .. } => (
                "New folder".to_string(),
                if parent.is_empty() {
                    "In the vault root.".to_string()
                } else {
                    format!("Inside “{parent}”.")
                },
            ),
            Dialog::Rename { is_folder, .. } => (
                if *is_folder {
                    "Rename folder".to_string()
                } else {
                    "Rename note".to_string()
                },
                "A name that already exists here is refused — nothing is overwritten."
                    .to_string(),
            ),
            Dialog::DeleteNote { rel } => (
                "Delete this note?".to_string(),
                format!(
                    "“{}” moves to the vault Trash (.trash/). Nothing is deleted for good.",
                    stem_of(rel)
                ),
            ),
            Dialog::DeleteFolder { rel } => {
                let n = st.counts.get(rel).copied().unwrap_or(0);
                (
                    "Delete this folder?".to_string(),
                    format!(
                        "“{rel}” and everything in it ({n} note{}) move to the vault Trash (.trash/). Nothing is deleted for good.",
                        if n == 1 { "" } else { "s" }
                    ),
                )
            }
            Dialog::EmptyTrash => (
                "Empty Trash?".to_string(),
                "Every note, file, to-do and event in Trash is deleted forever. This cannot be undone.".to_string(),
            ),
            Dialog::DeleteMany { rels } => (
                format!("Delete {} notes?", rels.len()),
                "They move to Trash. Nothing is deleted for good.".to_string(),
            ),
            Dialog::DeleteDbForever { title, .. } => (
                "Delete forever?".to_string(),
                format!("“{title}” is removed from Trash for good. This cannot be undone."),
            ),
            Dialog::DeleteForever { name } => (
                "Delete forever?".to_string(),
                format!(
                    "“{}” is removed from Trash for good. This cannot be undone.",
                    stem_of(name)
                ),
            ),
        };
        let submit_label = match &dialog {
            Dialog::NewFolder { .. } => "Create folder",
            Dialog::Rename { .. } => "Rename",
            Dialog::DeleteNote { .. } | Dialog::DeleteFolder { .. } | Dialog::DeleteMany { .. } => "Move to Trash",
            Dialog::DeleteForever { .. } | Dialog::DeleteDbForever { .. } => "Delete forever",
            Dialog::EmptyTrash => "Empty Trash",
        };
        let danger = matches!(
            dialog,
            Dialog::DeleteNote { .. }
                | Dialog::DeleteFolder { .. }
                | Dialog::DeleteForever { .. }
                | Dialog::EmptyTrash
                | Dialog::DeleteMany { .. }
                | Dialog::DeleteDbForever { .. }
        );
        let has_input = matches!(dialog, Dialog::NewFolder { .. } | Dialog::Rename { .. });
        let (fade, rise) =
            crate::motion::popup_t(ui.ctx(), egui::Id::new("all_notes_dialog"));
        // Scrim (skill §7 level 3) on the Middle layer, like
        // Settings/search; the dialog window is Foreground.
        ui.ctx()
            .layer_painter(egui::LayerId::new(
                egui::Order::Middle,
                egui::Id::new("all_notes_dialog_scrim"),
            ))
            .rect_filled(
                ui.ctx().screen_rect(),
                0.0,
                egui::Color32::from_black_alpha((115.0 * fade) as u8),
            );
        let mut open = true;
        egui::Window::new("")
            .id(egui::Id::new("all_notes_dialog"))
            .order(egui::Order::Foreground)
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, rise))
            .fixed_size(egui::vec2(420.0, 0.0))
            .frame(egui::Frame::none())
            .open(&mut open)
            .show(ui.ctx(), |ui| {
                ui.set_opacity(fade);
                crate::popup::popup_frame(ui, pal, egui::Margin::same(tokens::S6), |ui, pal| {
                ui.label(
                    RichText::new(title)
                        .size(tokens::TYPE_H3.size)
                        .strong()
                        .color(pal.text),
                );
                ui.add_space(tokens::S2);
                ui.label(
                    RichText::new(body)
                        .size(tokens::TYPE_UI.size)
                        .color(pal.secondary),
                );
                if has_input {
                    ui.add_space(tokens::S4);
                    if let Some(Dialog::NewFolder { buf, .. } | Dialog::Rename { buf, .. }) =
                        &mut st.dialog
                    {
                        let resp =
                            components::text_input(ui, pal, buf, "Name", f32::INFINITY);
                        if st.dialog_focus {
                            resp.request_focus();
                            st.dialog_focus = false;
                        }
                        if resp.lost_focus()
                            && ui.input(|i| i.key_pressed(egui::Key::Enter))
                        {
                            submit = true;
                        }
                    }
                }
                if let Some(err) = &st.dialog_error {
                    ui.add_space(tokens::S2);
                    ui.label(
                        RichText::new(err)
                            .size(tokens::TYPE_UI.size)
                            .color(pal.error),
                    );
                }
                ui.add_space(tokens::S4);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = tokens::S2;
                    if components::secondary_button(ui, pal, "Cancel").clicked() {
                        close = true;
                    }
                    ui.with_layout(
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            let clicked = if danger {
                                components::danger_button(ui, pal, submit_label).clicked()
                            } else {
                                components::primary_button(ui, pal, submit_label).clicked()
                            };
                            if clicked {
                                submit = true;
                            }
                        },
                    );
                });
                });
            });
        if submit {
            match self.all_notes_dialog_submit(st, &dialog) {
                Ok(msg) => {
                    st.dialog = None;
                    st.dialog_error = None;
                    if let Some(msg) = msg {
                        st.message = Some(msg.clone());
                        self.status = msg;
                    }
                }
                Err(err) => st.dialog_error = Some(err),
            }
        } else if close || !open {
            st.dialog = None;
            st.dialog_error = None;
        }
    }

    fn all_notes_dialog_submit(
        &mut self,
        st: &mut AllNotesState,
        dialog: &Dialog,
    ) -> Result<Option<String>, String> {
        match dialog {
            Dialog::NewFolder { parent, buf } => {
                let name = crate::vault::sanitize_filename(buf.trim());
                if buf.trim().is_empty() {
                    return Err("Give the folder a name.".to_string());
                }
                let vault = self.vault.clone().ok_or("No vault open.")?;
                let rel = if parent.is_empty() {
                    name.clone()
                } else {
                    format!("{parent}/{name}")
                };
                if vault.entry_exists(&rel) {
                    return Err(format!(
                        "“{name}” already exists here. Nothing was overwritten."
                    ));
                }
                let created = vault
                    .create_folder(parent, &name)
                    .map_err(|e| format!("Could not create folder: {e}"))?;
                self.rescan_vault();
                st.index_stale = true;
                st.folder_filter = Some(created.clone());
                st.view_dirty = true;
                Ok(Some(format!("Folder “{created}” created.")))
            }
            Dialog::Rename { rel, buf, .. } => {
                let new_rel = self.vault_rename_entry(rel, buf)?;
                // Filter / selection follow a renamed folder/note.
                let remap = |s: &str| -> Option<String> {
                    if s == rel {
                        Some(new_rel.clone())
                    } else {
                        s.strip_prefix(&format!("{rel}/"))
                            .map(|rest| format!("{new_rel}/{rest}"))
                    }
                };
                if let Some(f) = &st.folder_filter {
                    if let Some(n) = remap(f) {
                        st.folder_filter = Some(n);
                    }
                }
                if let Some(sel) = &st.selected {
                    if let Some(n) = remap(sel) {
                        st.selected = Some(n);
                    }
                }
                st.index_stale = true;
                st.view_dirty = true;
                Ok(Some(format!("Renamed to “{}”.", stem_of(&new_rel))))
            }
            Dialog::DeleteNote { rel } => {
                let msg = self.vault_delete(rel);
                if st.selected.as_deref() == Some(rel.as_str()) {
                    st.selected = None;
                }
                st.index_stale = true;
                st.view_dirty = true;
                Ok(Some(msg))
            }
            Dialog::DeleteFolder { rel } => {
                let msg = self.vault_delete(rel);
                if st
                    .folder_filter
                    .as_deref()
                    .is_some_and(|f| f == rel || f.starts_with(&format!("{rel}/")))
                {
                    st.folder_filter = None;
                }
                if st
                    .selected
                    .as_deref()
                    .is_some_and(|s| s.starts_with(&format!("{rel}/")))
                {
                    st.selected = None;
                }
                st.index_stale = true;
                st.view_dirty = true;
                Ok(Some(msg))
            }
            Dialog::EmptyTrash => {
                let mut n = 0;
                if let Some(vault) = &self.vault {
                    n += vault.empty_trash().unwrap_or(0);
                }
                if let Some(db) = &self.db {
                    n += db.empty_trash_db().unwrap_or(0);
                }
                self.rescan_vault();
                self.reload_tasks();
                self.reload_board();
                self.reload_events();
                st.index_stale = true;
                Ok(Some(format!("Trash emptied ({n} item(s) deleted forever).")))
            }
            Dialog::DeleteMany { rels } => {
                let mut n = 0;
                for rel in rels {
                    self.vault_delete(rel);
                    n += 1;
                }
                st.checked.clear();
                st.index_stale = true;
                st.view_dirty = true;
                Ok(Some(format!("{n} note(s) moved to Trash.")))
            }
            Dialog::DeleteDbForever { kind, id, title } => {
                if let Some(db) = &self.db {
                    db.delete_trash_db_forever(kind, id).map_err(|e| e.to_string())?;
                }
                Ok(Some(format!("“{title}” deleted forever.")))
            }
            Dialog::DeleteForever { name } => {
                let vault = self.vault.clone().ok_or("No vault open.")?;
                vault.delete_trash_forever(name)?;
                self.rescan_vault();
                Ok(Some(format!("“{}” deleted forever.", stem_of(name))))
            }
        }
    }

    fn all_notes_apply(&mut self, st: &mut AllNotesState, it: Intents) {
        if let Some(folder) = it.change_folder_icon {
            self.open_icon_picker(crate::app::IconTarget::Folder(folder));
        }
        if it.refresh {
            self.rescan_vault();
            st.index_stale = true;
            st.message = Some("List refreshed.".to_string());
        }
        if let Some((rel, dest)) = it.move_note {
            if folder_of(&rel) == dest {
                st.message = Some(format!(
                    "“{}” is already in {}.",
                    stem_of(&rel),
                    if dest.is_empty() {
                        "the vault root".to_string()
                    } else {
                        format!("“{dest}”")
                    }
                ));
            } else {
                let (msg, new_rel) = self.vault_move(&rel, &dest);
                if let Some(new_rel) = new_rel {
                    st.selected = Some(new_rel);
                    st.index_stale = true;
                    st.view_dirty = true;
                }
                st.message = Some(msg.clone());
                self.status = msg;
            }
        }
        if let Some(rel) = it.duplicate {
            if let Some(vault) = &self.vault {
                match vault.duplicate_entry(&rel) {
                    Ok(copy) => {
                        self.rescan_vault();
                        st.index_stale = true;
                        st.view_dirty = true;
                        st.message = Some(format!("Duplicated to {copy}"));
                        self.push_undo(crate::manage::UndoAction::TrashDuplicate {
                            rel: copy,
                            label: format!("Duplicated note “{rel}”"),
                        });
                    }
                    Err(e) => st.message = Some(e),
                }
            }
        }
        if let Some(rel) = it.export {
            self.export_note_copy(&rel);
            st.message = Some(self.status.clone());
        }
        if let Some(rel) = it.local_graph {
            self.open_local_graph(&rel);
        }
        if let Some((rels, dest)) = it.move_many {
            let mut moved = 0;
            let mut last_msg = String::new();
            for rel in &rels {
                if folder_of(rel) == dest {
                    continue;
                }
                let (msg, new_rel) = self.vault_move(rel, &dest);
                last_msg = msg;
                if new_rel.is_some() {
                    moved += 1;
                }
            }
            st.checked.clear();
            st.index_stale = true;
            st.view_dirty = true;
            st.message = Some(if moved > 0 {
                format!("Moved {moved} note(s).")
            } else {
                last_msg
            });
        }
        if let Some((kind, id)) = it.restore_db {
            if let Some(db) = &self.db {
                let _ = db.restore_trash_db(&kind, &id);
            }
            self.reload_tasks();
            self.reload_board();
            self.reload_events();
            st.message = Some("Restored from Trash.".to_string());
        }
        if let Some(rel) = it.pin_toggle {
            self.toggle_pin_note(&rel);
            st.message = Some(self.status.clone());
        }
        if let Some(name) = it.restore_trash {
            let msg = self.vault_restore_trash(&name, "");
            st.index_stale = true;
            st.view_dirty = true;
            st.message = Some(msg.clone());
            self.status = msg;
        }
        if it.new_note {
            let folder = st.folder_filter.clone().unwrap_or_default();
            self.vault_new_note(&folder);
        }
        if let Some(rel) = it.open_note {
            self.open_view(TabView::Note(rel));
        }
    }
}

fn column_widths(total: f32) -> (f32, f32, f32) {
    let edited_w = 132.0f32.min(total * 0.3);
    let folder_w = (total * 0.28).clamp(104.0, 200.0);
    let name_w = (total - folder_w - edited_w).max(120.0);
    (name_w, folder_w, edited_w)
}

fn empty_state(
    ui: &mut egui::Ui,
    pal: &Palette,
    title: &str,
    body: &str,
    button: Option<&str>,
    it: &mut Intents,
) {
    ui.add_space(tokens::S6);
    ui.label(
        RichText::new(title)
            .size(tokens::TYPE_H3.size)
            .strong()
            .color(pal.text),
    );
    ui.add_space(tokens::S2);
    ui.label(
        RichText::new(body)
            .size(tokens::TYPE_UI.size)
            .color(pal.secondary),
    );
    if let Some(label) = button {
        ui.add_space(tokens::S4);
        if components::primary_button(ui, pal, label).clicked() {
            it.new_note = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(rel: &str, mtime: i64) -> NoteRow {
        NoteRow {
            rel: rel.to_string(),
            name: stem_of(rel).to_string(),
            folder: folder_of(rel).to_string(),
            mtime,
        }
    }

    fn sample() -> Vec<NoteRow> {
        vec![
            row("Ideas.md", 300),
            row("Projects/Billing UI.md", 100),
            row("Projects/Archive/Old pitch.md", 200),
            row("Skills/Figma.md", 400),
        ]
    }

    #[test]
    fn folder_filter_recursive_and_root_exact() {
        let rows = sample();
        let rels = |filter: Option<&str>| {
            view_rows(&rows, filter, None, SortCol::Name, true)
                .iter()
                .map(|&i| rows[i].rel.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(rels(None).len(), 4);
        assert_eq!(rels(Some("")), vec!["Ideas.md"]);
        // Recursive: Projects includes Archive.
        assert_eq!(
            rels(Some("Projects")),
            vec!["Projects/Billing UI.md", "Projects/Archive/Old pitch.md"]
        );
        assert_eq!(rels(Some("Projects/Archive")), vec!["Projects/Archive/Old pitch.md"]);
        assert!(rels(Some("Nope")).is_empty());
    }

    #[test]
    fn sort_columns_both_directions() {
        let rows = sample();
        let names = |sort: SortCol, asc: bool| {
            view_rows(&rows, None, None, sort, asc)
                .iter()
                .map(|&i| rows[i].name.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(names(SortCol::Name, true)[0], "Billing UI");
        assert_eq!(names(SortCol::Name, false)[0], "Old pitch");
        assert_eq!(names(SortCol::Edited, false)[0], "Figma");
        assert_eq!(names(SortCol::Edited, true)[0], "Billing UI");
        // Folder: root first ascending, then Projects, Skills.
        assert_eq!(names(SortCol::Folder, true)[0], "Ideas");
        assert_eq!(names(SortCol::Folder, false)[0], "Figma");
    }

    #[test]
    fn search_set_intersects_folder_filter() {
        let rows = sample();
        let mut search = HashMap::new();
        search.insert("Projects/Billing UI.md".to_string(), "line".to_string());
        search.insert("Skills/Figma.md".to_string(), "line".to_string());
        let out = view_rows(&rows, Some("Projects"), Some(&search), SortCol::Name, true);
        assert_eq!(out.len(), 1);
        assert_eq!(rows[out[0]].name, "Billing UI");
    }

    #[test]
    fn counts_match_recursive_filter() {
        let rows = sample();
        let folders = vec![
            "Projects".to_string(),
            "Projects/Archive".to_string(),
            "Skills".to_string(),
        ];
        let counts = folder_counts(&rows, &folders);
        assert_eq!(counts[""], 1);
        assert_eq!(counts["Projects"], 2);
        assert_eq!(counts["Projects/Archive"], 1);
        assert_eq!(counts["Skills"], 1);
    }

    #[test]
    fn chips_wrap_and_more_reserves_room() {
        // Ten 100px chips, 320px rows, 8 gap: 3 per row.
        let widths = vec![100.0; 10];
        // Two rows hold 6, but More (60) must fit in row 2:
        // 5 chips + More.
        assert_eq!(chips_visible(&widths, 320.0, 8.0, 2, 60.0), 5);
        // Everything fits: no More.
        assert_eq!(chips_visible(&widths[..6], 320.0, 8.0, 2, 60.0), 6);
        assert_eq!(chips_visible(&[], 320.0, 8.0, 2, 60.0), 0);
        // Full-width chips: one plus More in two rows.
        assert_eq!(chips_visible(&[320.0, 320.0, 320.0], 320.0, 8.0, 2, 60.0), 1);
    }

    #[test]
    fn selection_moves_and_clamps() {
        assert_eq!(move_selection(None, 1, 5), Some(0));
        assert_eq!(move_selection(None, -1, 5), Some(4));
        assert_eq!(move_selection(Some(4), 1, 5), Some(4));
        assert_eq!(move_selection(Some(0), -1, 5), Some(0));
        assert_eq!(move_selection(Some(2), 10, 5), Some(4));
        assert_eq!(move_selection(Some(0), 1, 0), None);
    }

    #[test]
    fn edited_labels_today_yesterday_bs() {
        let today = today_days();
        let secs = |days: i64| days * 86_400 + 3600;
        assert_eq!(edited_labels(secs(today), today).0, "Today");
        assert_eq!(edited_labels(secs(today - 1), today).0, "Yesterday");
        // 2026-12-30 AD = 15 Poush 2083 BS.
        let days = crate::schedule::days_from_civil(2026, 12, 30);
        let (label, tip) = edited_labels(secs(days), days + 30);
        assert_eq!(label, "15 Poush 2083");
        assert!(tip.contains("30 Dec 2026"), "{tip}");
        assert_eq!(edited_labels(0, today).0, "—");
    }

    #[test]
    fn collect_index_includes_subfolders() {
        let tree = vec![
            VaultEntry::Folder {
                name: "A".into(),
                rel_path: "A".into(),
                children: vec![
                    VaultEntry::Folder {
                        name: "B".into(),
                        rel_path: "A/B".into(),
                        children: vec![VaultEntry::Note {
                            name: "Deep".into(),
                            rel_path: "A/B/Deep.md".into(),
                        }],
                    },
                    VaultEntry::Note {
                        name: "Top".into(),
                        rel_path: "A/Top.md".into(),
                    },
                ],
            },
            VaultEntry::Note {
                name: "Root".into(),
                rel_path: "Root.md".into(),
            },
        ];
        let (notes, folders) = collect_index(&tree);
        assert_eq!(folders, vec!["A", "A/B"]);
        assert_eq!(notes.len(), 3);
        assert_eq!(notes[0].folder, "A/B");
    }
}
