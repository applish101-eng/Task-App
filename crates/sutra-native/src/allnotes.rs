//! All notes page (Polish Part 5): two views behind one
//! pill switch — **Folders** (folders as items with note
//! counts; open one to see its subfolders and notes, with a
//! breadcrumb path back; new / rename / move / delete here;
//! this replaces the old folder chips) and **All notes**
//! (every note in one place). Both offer Grid (cover or
//! icon, title, first lines), List (title, preview, date)
//! and Table (name, folder, edited, sortable), with search
//! and sort (name / edited / created / folder, either
//! direction) in one toolbar. View, layout and sort choices
//! are remembered (`ui.layout`). Menus are the themed,
//! grouped popups from Polish Part 3 (shared components).
//!
//! Fast with 2,000 notes: the index (names, folders, times)
//! is built once per vault-tree change, search runs
//! off-thread debounced, and every layout is virtualised —
//! only visible items paint (and only they register
//! note-icon / preview / cover metadata interest).
//! Hover, focus and selection change colour only; every
//! slot (cover, pin, chevron, breadcrumb) is reserved in
//! advance so nothing shifts.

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

/// Which of the two views the pill switch shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotesView {
    Folders,
    All,
}

impl NotesView {
    pub fn name(self) -> &'static str {
        match self {
            NotesView::Folders => "folders",
            NotesView::All => "all",
        }
    }
    pub fn from_name(s: &str) -> Option<NotesView> {
        match s {
            "folders" => Some(NotesView::Folders),
            "all" => Some(NotesView::All),
            _ => None,
        }
    }
}

/// Grid / List / Table, shared by both views.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotesLayout {
    Grid,
    List,
    Table,
}

impl NotesLayout {
    pub fn name(self) -> &'static str {
        match self {
            NotesLayout::Grid => "grid",
            NotesLayout::List => "list",
            NotesLayout::Table => "table",
        }
    }
    pub fn from_name(s: &str) -> Option<NotesLayout> {
        match s {
            "grid" => Some(NotesLayout::Grid),
            "list" => Some(NotesLayout::List),
            "table" => Some(NotesLayout::Table),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortCol {
    Name,
    Folder,
    Edited,
    Created,
}

impl SortCol {
    pub fn name(self) -> &'static str {
        match self {
            SortCol::Name => "name",
            SortCol::Folder => "folder",
            SortCol::Edited => "edited",
            SortCol::Created => "created",
        }
    }
    pub fn from_name(s: &str) -> Option<SortCol> {
        match s {
            "name" => Some(SortCol::Name),
            "folder" => Some(SortCol::Folder),
            "edited" => Some(SortCol::Edited),
            "created" => Some(SortCol::Created),
            _ => None,
        }
    }
    /// Toolbar label, direction included.
    pub fn label(self, asc: bool) -> &'static str {
        match (self, asc) {
            (SortCol::Name, true) => "Name A–Z",
            (SortCol::Name, false) => "Name Z–A",
            (SortCol::Folder, true) => "Folder A–Z",
            (SortCol::Folder, false) => "Folder Z–A",
            (SortCol::Edited, true) => "Edited oldest",
            (SortCol::Edited, false) => "Edited newest",
            (SortCol::Created, true) => "Created oldest",
            (SortCol::Created, false) => "Created newest",
        }
    }
    /// Default direction when first picked: names A–Z,
    /// dates newest first.
    pub fn default_asc(self) -> bool {
        matches!(self, SortCol::Name | SortCol::Folder)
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
    /// File birth time, Unix seconds (falls back to mtime
    /// where the filesystem does not report one).
    pub ctime: i64,
}

/// One folder as an item in the Folders view.
#[derive(Clone, Debug)]
pub struct FolderRow {
    pub rel: String,
    pub name: String,
    /// Parent folder rel, "" for a top-level folder.
    pub parent: String,
    /// Notes in this folder and its subfolders.
    pub count: usize,
    /// Newest note edit inside (folder mtime when empty).
    pub mtime: i64,
    /// Folder birth time (oldest note inside as fallback).
    pub ctime: i64,
}

/// One visible item: a folder to open or a note to read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    Folder(String),
    Note(String),
}

impl Item {
    pub fn rel(&self) -> &str {
        match self {
            Item::Folder(rel) | Item::Note(rel) => rel,
        }
    }
    pub fn is_folder(&self) -> bool {
        matches!(self, Item::Folder(_))
    }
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

/// Collect note rows (times filled by the caller) and every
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
                    ctime: 0,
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

/// Recursive counts: a folder counts notes in it and its
/// subfolders, so the number on the folder item always
/// matches what opening it (and its subfolders) holds.
/// Root ("") counts root notes only.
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

/// Is `folder` the current folder or inside it?
fn in_subtree(folder: &str, current: &str) -> bool {
    current.is_empty() || folder == current || folder.starts_with(&format!("{current}/"))
}

/// The items one view shows, folders first, each group in
/// the chosen sort order.
///
/// - Folders, no search: direct subfolders of `current`
///   plus the notes directly in `current`.
/// - Folders, searching: notes matching anywhere under
///   `current`, plus subfolders under `current` whose name
///   matches the query (so a folder can be jumped to).
/// - All notes: every note (search-filtered when searching);
///   no folder items.
pub fn view_items(
    rows: &[NoteRow],
    folders: &[FolderRow],
    view: NotesView,
    current: &str,
    search: Option<&HashMap<String, String>>,
    query: &str,
    sort: SortCol,
    asc: bool,
) -> Vec<Item> {
    let searching = search.is_some();
    let q = query.trim().to_lowercase();
    let mut folder_items: Vec<&FolderRow> = match view {
        NotesView::All => Vec::new(),
        NotesView::Folders if searching => folders
            .iter()
            .filter(|f| f.rel != current && in_subtree(&f.rel, current))
            .filter(|f| !q.is_empty() && f.name.to_lowercase().contains(&q))
            .collect(),
        NotesView::Folders => folders
            .iter()
            .filter(|f| f.parent == current)
            .collect(),
    };
    let mut note_items: Vec<&NoteRow> = rows
        .iter()
        .filter(|r| match view {
            NotesView::All => true,
            NotesView::Folders if searching => in_subtree(&r.folder, current),
            NotesView::Folders => r.folder == current,
        })
        .filter(|r| search.is_none_or(|s| s.contains_key(&r.rel)))
        .collect();

    let cmp = |a_name: &str,
               a_folder: &str,
               a_mtime: i64,
               a_ctime: i64,
               b_name: &str,
               b_folder: &str,
               b_mtime: i64,
               b_ctime: i64| {
        let ord = match sort {
            SortCol::Name => a_name
                .to_lowercase()
                .cmp(&b_name.to_lowercase())
                .then_with(|| a_folder.to_lowercase().cmp(&b_folder.to_lowercase())),
            SortCol::Folder => a_folder
                .to_lowercase()
                .cmp(&b_folder.to_lowercase())
                .then_with(|| a_name.to_lowercase().cmp(&b_name.to_lowercase())),
            SortCol::Edited => a_mtime
                .cmp(&b_mtime)
                .then_with(|| a_name.to_lowercase().cmp(&b_name.to_lowercase())),
            SortCol::Created => a_ctime
                .cmp(&b_ctime)
                .then_with(|| a_name.to_lowercase().cmp(&b_name.to_lowercase())),
        };
        if asc { ord } else { ord.reverse() }
    };
    folder_items.sort_by(|a, b| {
        cmp(
            &a.name, &a.parent, a.mtime, a.ctime, &b.name, &b.parent, b.mtime, b.ctime,
        )
    });
    note_items.sort_by(|a, b| {
        cmp(
            &a.name, &a.folder, a.mtime, a.ctime, &b.name, &b.folder, b.mtime, b.ctime,
        )
    });
    folder_items
        .into_iter()
        .map(|f| Item::Folder(f.rel.clone()))
        .chain(note_items.into_iter().map(|r| Item::Note(r.rel.clone())))
        .collect()
}

/// Breadcrumb segments for `current`: ("", "Vault root")
/// first, then one (rel, name) per path part.
pub fn breadcrumb(current: &str) -> Vec<(String, String)> {
    let mut out = vec![(String::new(), "Vault root".to_string())];
    if current.is_empty() {
        return out;
    }
    let mut rel = String::new();
    for part in current.split('/') {
        if !rel.is_empty() {
            rel.push('/');
        }
        rel.push_str(part);
        out.push((rel.clone(), part.to_string()));
    }
    out
}

/// Breadcrumb segments as shown in the compact toolbar:
/// deep paths collapse the middle (root … last two) so the
/// path never starves search; None is the ellipsis slot.
fn breadcrumb_segments(current: &str) -> Vec<Option<(String, String)>> {
    let all = breadcrumb(current);
    if all.len() > 3 {
        let mut shown: Vec<Option<(String, String)>> = vec![Some(all[0].clone()), None];
        shown.extend(all[all.len() - 2..].iter().cloned().map(Some));
        shown
    } else {
        all.into_iter().map(Some).collect()
    }
}

/// Width the breadcrumb will take in the toolbar row
/// (mirrors all_notes_breadcrumb's allocations), so the
/// header can decide one row vs two before drawing.
fn breadcrumb_width(ui: &egui::Ui, st: &AllNotesState) -> f32 {
    let at_root = st.current_folder.is_empty();
    let segments = breadcrumb_segments(&st.current_folder);
    let mut w = if at_root {
        0.0
    } else {
        tokens::COMPACT_CONTROL_H + tokens::S1 // back button + gap
    };
    for (i, segment) in segments.iter().enumerate() {
        if i > 0 {
            w += tokens::S1 + tokens::ICON_SM + tokens::S1; // gap + chevron + gap
        }
        match segment {
            None => w += tokens::S1 + tokens::S4 + tokens::S1,
            Some((_, name)) => {
                let natural = ui.fonts(|f| {
                    f.layout_no_wrap(
                        name.clone(),
                        tokens::TYPE_C_CONTROL.font_id(),
                        egui::Color32::WHITE,
                    )
                    .size()
                    .x
                });
                let pad_l = if i == 0 && at_root { 0.0 } else { tokens::S2 };
                w += pad_l + natural.min(tokens::BREADCRUMB_LABEL_MAX_W) + tokens::S2;
            }
        }
    }
    w
}

/// Grid columns for a content width: as many fixed
/// 112px Finder cells as fit, gaps included, never fewer
/// than one.
pub fn grid_columns(avail: f32, gap: f32) -> usize {
    let target = tokens::GRID_CELL_W;
    (((avail + gap) / (target + gap)).floor() as usize).max(1)
}

/// Move a selection index by `delta`, clamped (no wrap: the
/// list ends are ends). None selects the first/last item.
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
    row_index: HashMap<String, usize>,
    folders: Vec<String>,
    folder_rows: Vec<FolderRow>,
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
    // View / layout / sort (remembered in ui.layout)
    pub view_mode: NotesView,
    pub layout: NotesLayout,
    pub sort_col: SortCol,
    pub sort_asc: bool,
    /// Folder open in the Folders view ("" = vault root).
    current_folder: String,
    selected: Option<Item>,
    /// Part 6 multi-select (Ctrl+click notes): move/delete
    /// together.
    checked: HashSet<String>,
    scroll_to_selected: bool,
    list_offset: f32,
    list_h: f32,
    /// Geometry of the last render, for keyboard paging and
    /// scroll-into-view (grid columns, one row's height).
    grid_cols: usize,
    item_row_h: f32,
    view_cache: Vec<Item>,
    view_dirty: bool,
    // Drag an item onto a folder item / breadcrumb segment
    drag_item: Option<Item>,
    /// This frame's drop targets (breadcrumb + folder items).
    drop_rects: Vec<(String, Rect)>,
    /// Last frame's, for the drop highlight while drawing.
    prev_drop_rects: Vec<(String, Rect)>,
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
            row_index: HashMap::new(),
            folders: Vec::new(),
            folder_rows: Vec::new(),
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
            view_mode: NotesView::Folders,
            layout: NotesLayout::Grid,
            sort_col: SortCol::Name,
            sort_asc: true,
            current_folder: String::new(),
            selected: None,
            checked: HashSet::new(),
            scroll_to_selected: false,
            list_offset: 0.0,
            list_h: 0.0,
            grid_cols: 1,
            item_row_h: tokens::COMPACT_ROW_H,
            view_cache: Vec::new(),
            view_dirty: true,
            drag_item: None,
            drop_rects: Vec::new(),
            prev_drop_rects: Vec::new(),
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
        // QA hooks (dev only): prefill view / layout / folder
        // / search / Trash for screenshots.
        if let Ok(q) = std::env::var("SUTRA_QA_ALLNOTES_QUERY") {
            st.query = q;
        }
        if std::env::var("SUTRA_QA_ALLNOTES_TRASH").as_deref() == Ok("1") {
            st.show_trash = true;
        }
        if let Ok(v) = std::env::var("SUTRA_QA_ALLNOTES_VIEW") {
            if let Some(view) = NotesView::from_name(&v) {
                st.view_mode = view;
            }
        }
        if let Ok(v) = std::env::var("SUTRA_QA_ALLNOTES_LAYOUT") {
            if let Some(layout) = NotesLayout::from_name(&v) {
                st.layout = layout;
            }
        }
        if let Ok(f) = std::env::var("SUTRA_QA_ALLNOTES_FOLDER") {
            st.view_mode = NotesView::Folders;
            st.current_folder = if f == "root" { String::new() } else { f };
        }
        if let Ok(v) = std::env::var("SUTRA_QA_ALLNOTES_SORT") {
            let (name, asc) = match v.rsplit_once(':') {
                Some((name, "asc")) => (name, true),
                Some((name, "desc")) => (name, false),
                _ => (v.as_str(), true),
            };
            if let Some(col) = SortCol::from_name(name) {
                st.sort_col = col;
                st.sort_asc = asc;
            }
        }
        st
    }

    fn rebuild_index(&mut self, app: &SutraApp) {
        let start = Instant::now();
        let (mut rows, folders) = collect_index(&app.vault_tree);
        let mut folder_times: HashMap<String, (i64, i64)> = HashMap::new();
        if let Some(vault) = &app.vault {
            let times = |rel: &str| -> (i64, i64) {
                let meta = std::fs::metadata(vault.abs_path(rel)).ok();
                let secs = |t: Option<SystemTime>| {
                    t.and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                        .map(|d| d.as_secs() as i64)
                        .unwrap_or(0)
                };
                let mtime = secs(meta.as_ref().and_then(|m| m.modified().ok()));
                let ctime = secs(meta.as_ref().and_then(|m| m.created().ok()));
                (mtime, if ctime > 0 { ctime } else { mtime })
            };
            for row in &mut rows {
                let (mtime, ctime) = times(&row.rel);
                row.mtime = mtime;
                row.ctime = ctime;
            }
            for folder in &folders {
                folder_times.insert(folder.clone(), times(folder));
            }
            self.index_root = Some(vault.root.clone());
        } else {
            self.index_root = None;
        }
        self.counts = folder_counts(&rows, &folders);
        self.folder_rows = folders
            .iter()
            .map(|rel| {
                let prefix = format!("{rel}/");
                let inside: Vec<&NoteRow> = rows
                    .iter()
                    .filter(|r| r.folder == *rel || r.folder.starts_with(&prefix))
                    .collect();
                let (dir_mtime, dir_ctime) =
                    folder_times.get(rel).copied().unwrap_or((0, 0));
                FolderRow {
                    rel: rel.clone(),
                    name: stem_of(rel).to_string(),
                    parent: folder_of(rel).to_string(),
                    count: inside.len(),
                    mtime: inside
                        .iter()
                        .map(|r| r.mtime)
                        .max()
                        .unwrap_or(dir_mtime),
                    ctime: if dir_ctime > 0 {
                        dir_ctime
                    } else {
                        inside.iter().map(|r| r.ctime).min().unwrap_or(0)
                    },
                }
            })
            .collect();
        self.row_index = rows
            .iter()
            .enumerate()
            .map(|(i, r)| (r.rel.clone(), i))
            .collect();
        self.rows = rows;
        self.folders = folders;
        self.index_stale = false;
        self.view_dirty = true;
        self.index_ms = start.elapsed().as_secs_f64() * 1000.0;
        // A current folder that is gone (deleted or renamed
        // elsewhere) falls back to the vault root.
        if !self.current_folder.is_empty()
            && !self.folders.iter().any(|x| x == &self.current_folder)
        {
            self.current_folder = String::new();
        }
        if let Some(sel) = &self.selected {
            let exists = match sel {
                Item::Folder(rel) => self.folders.iter().any(|x| x == rel),
                Item::Note(rel) => self.row_index.contains_key(rel),
            };
            if !exists {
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

    fn refresh_view(&mut self) {
        if self.view_dirty {
            self.view_cache = view_items(
                &self.rows,
                &self.folder_rows,
                self.view_mode,
                &self.current_folder,
                self.search_results.as_ref(),
                &self.query,
                self.sort_col,
                self.sort_asc,
            );
            self.view_dirty = false;
        }
    }

    fn open_folder(&mut self, rel: &str) {
        self.current_folder = rel.to_string();
        self.selected = None;
        // Navigating the path is browsing: a search that led
        // here must not filter the folder just opened.
        self.query.clear();
        self.view_dirty = true;
        self.scroll_to_selected = false;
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
    move_item: Option<(String, String)>,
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
        // Page margin floor (spacing round §2): left and right
        // equal, at least PAGE_MARGIN_MIN. The centre-margin
        // slider may widen the margin, never narrow this page
        // under the floor.
        let extra = (tokens::PAGE_MARGIN_MIN - self.centre_margin).max(0.0);
        if extra > 0.0 {
            egui::Frame::none()
                .inner_margin(egui::Margin::symmetric(extra, 0.0))
                .show(ui, |ui| self.all_notes_page(ui));
            return;
        }
        self.all_notes_page(ui);
    }

    fn all_notes_page(&mut self, ui: &mut egui::Ui) {
        // Exact gaps only: every vertical gap on this page is
        // an explicit token add_space, with no hidden item
        // spacing added between rows.
        ui.spacing_mut().item_spacing.y = 0.0;
        let pal = self.pal();
        let mut st = std::mem::take(&mut self.all_notes);
        let mut it = Intents::default();

        // Index: rebuild on entry, on tree change, after own
        // ops. Entry rescans the vault so notes added or
        // edited outside LifeOS show with fresh times.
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
        st.refresh_view();

        let total = st.rows.len();
        let has_vault = self.vault.is_some();
        let shown_notes = st
            .view_cache
            .iter()
            .filter(|i| !i.is_folder())
            .count();
        let shown_folders = st.view_cache.len() - shown_notes;
        let searching = st.search_results.is_some();

        ui.add_space(tokens::PAGE_TOP);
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
        } else if searching {
            match st.view_mode {
                NotesView::All => format!("{shown_notes} of {total} notes"),
                NotesView::Folders if st.current_folder.is_empty() => {
                    format!("{shown_notes} matching notes in the vault")
                }
                NotesView::Folders => format!(
                    "{shown_notes} matching notes in \u{201c}{}\u{201d} and its subfolders",
                    stem_of(&st.current_folder)
                ),
            }
        } else {
            match st.view_mode {
                NotesView::All => {
                    if total == 1 {
                        "1 note".to_string()
                    } else {
                        format!("{total} notes")
                    }
                }
                NotesView::Folders => {
                    let folders_part = if shown_folders == 1 {
                        "1 folder".to_string()
                    } else {
                        format!("{shown_folders} folders")
                    };
                    let notes_part = if shown_notes == 1 {
                        "1 note".to_string()
                    } else {
                        format!("{shown_notes} notes")
                    };
                    format!("{folders_part} \u{b7} {notes_part}")
                }
            }
        };
        // ---- One compact toolbar row (28px): pill,
        // breadcrumb, search, sort, view, New folder,
        // New note, ⋮ menu. Narrow centres wrap to two
        // tidy rows (pill/breadcrumb/actions, then
        // search/sort/view). The count sits in small muted
        // text below the items, not in the header.
        st.prev_drop_rects = std::mem::take(&mut st.drop_rects);
        let header_top = ui.cursor().min.y;
        if st.show_trash {
            components::split_row(
                ui,
                |ui| {
                    ui.label(
                        RichText::new("Trash")
                            .size(tokens::TYPE_C_TITLE.size)
                            .strong()
                            .color(pal.text),
                    );
                },
                |ui| {
                    if components::secondary_button_c(ui, &pal, "Back to notes").clicked() {
                        st.show_trash = false;
                    }
                },
            );
            ui.add_space(tokens::S2);
            ui.label(
                RichText::new(&subtitle)
                    .size(tokens::TYPE_C_META.size)
                    .color(pal.muted),
            );
        } else if has_vault {
            self.all_notes_header_toolbar(ui, &pal, &mut st, &mut it);
        } else {
            ui.label(
                RichText::new(&subtitle)
                    .size(tokens::TYPE_C_META.size)
                    .color(pal.muted),
            );
        }
        crate::layout_debug::record(
            ui.ctx(),
            format!(
                "header toolbar h{} top {} margin {}",
                (ui.cursor().min.y - header_top - tokens::S1) as i32,
                tokens::PAGE_TOP as i32,
                tokens::PAGE_MARGIN_MIN as i32
            ),
            egui::Rect::from_min_max(
                egui::pos2(ui.cursor().min.x, header_top),
                ui.cursor().min + egui::vec2(ui.available_width(), 0.0),
            ),
        );

        // ---- Message banner (move clash, restored, \u{2026}) ----
        if let Some(msg) = st.message.clone() {
            ui.add_space(tokens::S2);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = tokens::S2;
                let (bar, _) =
                    ui.allocate_exact_size(egui::vec2(tokens::ACCENT_BAR_W, tokens::COMPACT_ROW_H), Sense::hover());
                ui.painter().rect_filled(bar, 1.0, pal.accent);
                ui.label(
                    RichText::new(&msg)
                        .size(tokens::TYPE_C_BODY.size)
                        .color(pal.secondary),
                );
                if components::ghost_button_c(ui, &pal, "Dismiss").clicked() {
                    st.message = None;
                }
            });
        }

        if !has_vault {
            ui.add_space(tokens::S5);
            ui.label(
                RichText::new("Open or create a vault to see your notes here.")
                    .size(tokens::TYPE_C_TITLE.size)
                    .strong()
                    .color(pal.text),
            );
            ui.add_space(tokens::S2);
            ui.label(
                RichText::new(
                    "Use the vault row at the bottom of the sidebar to open or create one.",
                )
                .size(tokens::TYPE_C_BODY.size)
                .color(pal.secondary),
            );
            self.all_notes = st;
            return;
        }

        if st.show_trash {
            ui.add_space(tokens::S3);
            self.all_notes_trash(ui, &pal, &mut st, &mut it);
            ui.spacing_mut().item_spacing.y = tokens::S1;
            self.all_notes_dialogs(ui, &pal, &mut st, &mut it);
            self.all_notes_apply(&mut st, it);
            self.all_notes = st;
            return;
        }

        // ---- Part 6 multi-select toolbar ----
        if !st.checked.is_empty() {
            ui.add_space(tokens::S2);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = tokens::S2;
                ui.label(RichText::new(format!("{} selected", st.checked.len())).size(tokens::TYPE_C_BODY.size).color(pal.text));
                let checked: Vec<String> = st.checked.iter().cloned().collect();
                components::popup_menu_button_c(ui, &pal, "Move selected to…", |ui, pal| {
                    let mut dests: Vec<(String, String)> = vec![(String::new(), "Vault root".to_string())];
                    for f in &st.folders {
                        dests.push((f.clone(), f.clone()));
                    }
                    for (dest, label) in dests {
                        if components::menu_item_c(ui, pal, Icon::Folder, &label).clicked() {
                            it.move_many = Some((checked.clone(), dest));
                        }
                    }
                });
                if components::danger_button_c(ui, &pal, "Delete selected…").clicked() {
                    st.dialog = Some(Dialog::DeleteMany { rels: checked.clone() });
                    st.dialog_error = None;
                }
                if components::ghost_button_c(ui, &pal, "Clear selection").clicked() {
                    st.checked.clear();
                }
            });
        }

        // ---- Items / empty states, count below them ----
        // Toolbar to content 8; with the multi-select row
        // open it splits 8 + row + 8. A fixed count strip
        // (8 gap + one 11px meta line) is reserved under
        // the items so the count never moves the grid.
        ui.add_space(tokens::TOOLBAR_CONTENT_GAP);
        st.refresh_view();
        let count_strip = tokens::S2 + tokens::TYPE_C_META.line_height;
        let items_h = (ui.available_height() - count_strip).max(80.0);
        let items_w = ui.available_width();
        ui.allocate_ui_with_layout(
            egui::vec2(items_w, items_h),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if st.view_cache.is_empty() {
                    self.all_notes_empty(ui, &pal, &mut st, &mut it, total);
                } else {
                    match st.layout {
                        NotesLayout::Grid => self.all_notes_grid(ui, &pal, &mut st, &mut it),
                        NotesLayout::List => self.all_notes_list(ui, &pal, &mut st, &mut it),
                        NotesLayout::Table => self.all_notes_table(ui, &pal, &mut st, &mut it),
                    }
                }
            },
        );
        ui.add_space(tokens::S2);
        let count = if st.search_pending_query.is_some() {
            format!("{subtitle} \u{b7} Searching\u{2026}")
        } else {
            subtitle.clone()
        };
        let count_rect = egui::Rect::from_min_size(
            ui.cursor().min,
            egui::vec2(items_w, tokens::TYPE_C_META.line_height),
        );
        ui.label(
            RichText::new(count)
                .size(tokens::TYPE_C_META.size)
                .color(pal.muted),
        );
        crate::layout_debug::record(ui.ctx(), "count meta11 below items", count_rect);

        // Drag ghost follows the pointer.
        if let Some(item) = &st.drag_item {
            if let Some(pos) = ui.ctx().pointer_latest_pos() {
                let label = stem_of(item.rel()).to_string();
                let w = ui
                    .fonts(|f| {
                        f.layout_no_wrap(label.clone(), tokens::TYPE_C_BODY.font_id(), pal.text)
                            .size()
                            .x
                    })
                    + tokens::S6;
                let rect = Rect::from_min_size(
                    pos + egui::vec2(tokens::S3, tokens::S3),
                    egui::vec2(w, tokens::COMPACT_ROW_H),
                );
                let painter = ui.ctx().layer_painter(egui::LayerId::new(
                    egui::Order::Foreground,
                    egui::Id::new("all_notes_drag_ghost"),
                ));
                painter.rect(
                    rect,
                    tokens::COMPACT_RADIUS,
                    pal.elevated,
                    Stroke::new(1.0_f32, pal.accent),
                );
                painter.text(
                    egui::pos2(rect.left() + tokens::S3, rect.center().y),
                    Align2::LEFT_CENTER,
                    label,
                    tokens::TYPE_C_BODY.font_id(),
                    pal.text,
                );
            }
        }
        // Drag released outside an item (pointer let go over
        // a folder / breadcrumb): the item's drag_stopped may
        // not fire, so a global release also ends the drag.
        if st.drag_item.is_some()
            && ui.ctx().input(|i| i.pointer.any_released())
            && it.move_item.is_none()
        {
            if let Some(item) = st.drag_item.take() {
                if let Some(pos) = ui.ctx().pointer_latest_pos() {
                    if let Some(dest) = drop_target(&st, &item, pos) {
                        it.move_item = Some((item.rel().to_string(), dest));
                    }
                }
            }
        }

        ui.spacing_mut().item_spacing.y = tokens::S1;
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

    /// The one compact header toolbar row: pill,
    /// breadcrumb (Folders), search, sort, view switch,
    /// New folder, New note, ⋮ menu — all 28px, 8px gaps.
    /// Search takes what remains; when it would fall under
    /// SEARCH_MIN_W the header wraps to two tidy rows
    /// (pill/breadcrumb/actions, then search/sort/view).
    /// Width-driven only, never hover, so nothing shifts.
    fn all_notes_header_toolbar(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        st: &mut AllNotesState,
        it: &mut Intents,
    ) {
        let avail = ui.available_width();
        let in_folders = st.view_mode == NotesView::Folders;
        let crumb_w = if in_folders {
            breadcrumb_width(ui, st)
        } else {
            0.0
        };
        let label_w = |ui: &egui::Ui, label: &str| {
            ui.fonts(|f| {
                f.layout_no_wrap(label.to_string(), tokens::TYPE_C_CONTROL.font_id(), pal.text)
                    .size()
                    .x
            }) + 2.0 * tokens::COMPACT_PAD_X
        };
        let new_folder_w = label_w(ui, "New folder");
        let new_note_w = label_w(ui, "New note");
        let fixed = tokens::PILL_SWITCH_W
            + crumb_w
            + tokens::SORT_W
            + tokens::COMPACT_CONTROL_H * 3.0 // view switch
            + new_folder_w
            + new_note_w
            + tokens::COMPACT_ICON_BTN // ⋮ menu
            + tokens::S2 * if in_folders { 7.0 } else { 6.0 };
        let search_w = avail - fixed;
        if search_w >= tokens::SEARCH_MIN_W {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = tokens::S2;
                self.all_notes_pill(ui, pal, st);
                if in_folders {
                    self.all_notes_breadcrumb(ui, pal, st);
                }
                self.all_notes_search(ui, pal, st, search_w);
                self.all_notes_sort_menu(ui, pal, st, tokens::SORT_W);
                self.all_notes_layout_switch(ui, pal, st);
                self.all_notes_new_buttons(ui, pal, st, it);
            });
        } else {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = tokens::S2;
                self.all_notes_pill(ui, pal, st);
                if in_folders {
                    self.all_notes_breadcrumb(ui, pal, st);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = tokens::S2;
                    // Right-to-left: menu, New note, New folder
                    // read left-to-right as folder/note/menu.
                    self.all_notes_header_menu(ui, pal, st, it);
                    self.all_notes_new_note_button(ui, pal, it);
                    self.all_notes_new_folder_button(ui, pal, st);
                });
            });
            ui.add_space(tokens::S2);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = tokens::S2;
                let w = (avail
                    - tokens::SORT_W
                    - tokens::COMPACT_CONTROL_H * 3.0
                    - 2.0 * tokens::S2)
                    .max(80.0);
                self.all_notes_search(ui, pal, st, w);
                self.all_notes_sort_menu(ui, pal, st, tokens::SORT_W);
                self.all_notes_layout_switch(ui, pal, st);
            });
        }
    }

    fn all_notes_pill(&mut self, ui: &mut egui::Ui, pal: &Palette, st: &mut AllNotesState) {
        let selected = match st.view_mode {
            NotesView::Folders => 0,
            NotesView::All => 1,
        };
        if let Some(picked) = components::pill_switch_c(
            ui,
            pal,
            &["Folders", "All notes"],
            selected,
            tokens::PILL_SWITCH_W,
        ) {
            let view = if picked == 0 {
                NotesView::Folders
            } else {
                NotesView::All
            };
            if view != st.view_mode {
                st.view_mode = view;
                st.selected = None;
                st.view_dirty = true;
                self.layout_dirty = true; // choice remembered
            }
        }
    }

    /// Search box: the Clear action sits inside the box's
    /// right end (reserved padding, shown only with a
    /// query) so the one-row header fits at 1365px and
    /// typing never moves anything.
    fn all_notes_search(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        st: &mut AllNotesState,
        width: f32,
    ) {
        let top_left = ui.cursor().min;
        let resp = components::text_input_c(ui, pal, &mut st.query, "Search…", width);
        st.search_focused = resp.has_focus();
        if !st.query.is_empty() {
            let clear_rect = Rect::from_min_size(
                egui::pos2(
                    top_left.x + width - tokens::SEARCH_CLEAR_W,
                    top_left.y,
                ),
                egui::vec2(tokens::SEARCH_CLEAR_W, tokens::COMPACT_CONTROL_H),
            );
            let clear_resp = ui.interact(
                clear_rect,
                ui.id().with("all_notes_search_clear"),
                Sense::click(),
            );
            ui.painter().rect_filled(
                clear_rect.shrink2(egui::vec2(2.0, 2.0)),
                tokens::COMPACT_RADIUS,
                if clear_resp.hovered() { pal.hover } else { pal.well },
            );
            ui.painter().text(
                clear_rect.center(),
                Align2::CENTER_CENTER,
                "Clear",
                tokens::TYPE_C_CONTROL.font_id(),
                pal.secondary,
            );
            if clear_resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if clear_resp.clicked() {
                st.query.clear();
            }
        }
    }

    fn all_notes_new_folder_button(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        st: &mut AllNotesState,
    ) {
        if components::secondary_button_c(ui, pal, "New folder").clicked() {
            st.dialog = Some(Dialog::NewFolder {
                parent: if st.view_mode == NotesView::Folders {
                    st.current_folder.clone()
                } else {
                    String::new()
                },
                buf: String::new(),
            });
            st.dialog_focus = true;
            st.dialog_error = None;
        }
    }

    fn all_notes_new_note_button(&mut self, ui: &mut egui::Ui, pal: &Palette, it: &mut Intents) {
        if components::primary_button_c(ui, pal, "New note").clicked() {
            it.new_note = true;
        }
    }

    /// New folder, New note, ⋮ in reading order.
    fn all_notes_new_buttons(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        st: &mut AllNotesState,
        it: &mut Intents,
    ) {
        self.all_notes_new_folder_button(ui, pal, st);
        self.all_notes_new_note_button(ui, pal, it);
        self.all_notes_header_menu(ui, pal, st, it);
    }

    fn all_notes_header_menu(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        st: &mut AllNotesState,
        it: &mut Intents,
    ) {
        let current = st.current_folder.clone();
        let in_folders = st.view_mode == NotesView::Folders;
        components::more_menu_button(ui, pal, "More actions", |ui, pal| {
            if components::menu_item_c(ui, pal, Icon::FolderPlus, "New folder…").clicked() {
                st.dialog = Some(Dialog::NewFolder {
                    parent: if in_folders {
                        current.clone()
                    } else {
                        String::new()
                    },
                    buf: String::new(),
                });
                st.dialog_focus = true;
                st.dialog_error = None;
                ui.close_menu();
            }
            if in_folders && !current.is_empty() {
                if components::menu_item_c(ui, pal, Icon::Pencil, "Rename this folder…").clicked()
                {
                    st.dialog = Some(Dialog::Rename {
                        rel: current.clone(),
                        is_folder: true,
                        buf: stem_of(&current).to_string(),
                    });
                    st.dialog_focus = true;
                    st.dialog_error = None;
                    ui.close_menu();
                }
                if components::menu_item_c(ui, pal, Icon::Sparkles, "Change folder icon").clicked()
                {
                    it.change_folder_icon = Some(current.clone());
                    ui.close_menu();
                }
            }
            components::menu_divider(ui, pal);
            if components::menu_item_c(ui, pal, Icon::Trash, "Trash").clicked() {
                st.show_trash = true;
                ui.close_menu();
            }
            if components::menu_item_c(ui, pal, Icon::Sync, "Refresh list").clicked() {
                it.refresh = true;
                ui.close_menu();
            }
            if in_folders && !current.is_empty() {
                components::menu_divider(ui, pal);
                if components::menu_item_c_danger(ui, pal, Icon::Trash, "Delete this folder…")
                    .clicked()
                {
                    st.dialog = Some(Dialog::DeleteFolder {
                        rel: current.clone(),
                    });
                    st.dialog_error = None;
                    ui.close_menu();
                }
            }
        });
    }

    fn all_notes_sort_menu(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        st: &mut AllNotesState,
        width: f32,
    ) {
        let shown = format!("Sort: {}", st.sort_col.label(st.sort_asc));
        let current = (st.sort_col, st.sort_asc);
        let mut picked: Option<(SortCol, bool)> = None;
        components::dropdown_c(ui, pal, "all_notes_sort", &shown, width, |ui, pal| {
            let groups: [(Icon, &[(SortCol, bool)]); 4] = [
                (Icon::Type, &[(SortCol::Name, true), (SortCol::Name, false)]),
                (
                    Icon::Clock,
                    &[(SortCol::Edited, false), (SortCol::Edited, true)],
                ),
                (
                    Icon::Calendar,
                    &[(SortCol::Created, false), (SortCol::Created, true)],
                ),
                (
                    Icon::Folder,
                    &[(SortCol::Folder, true), (SortCol::Folder, false)],
                ),
            ];
            for (gi, (icon, options)) in groups.iter().enumerate() {
                if gi > 0 {
                    components::menu_divider(ui, pal);
                }
                for &(col, asc) in *options {
                    if components::check_menu_button_c(
                        ui,
                        pal,
                        *icon,
                        current == (col, asc),
                        col.label(asc),
                        true,
                    )
                    .clicked()
                    {
                        picked = Some((col, asc));
                    }
                }
            }
        });
        if let Some((col, asc)) = picked {
            if (st.sort_col, st.sort_asc) != (col, asc) {
                st.sort_col = col;
                st.sort_asc = asc;
                st.view_dirty = true;
                st.scroll_to_selected = st.selected.is_some();
                self.layout_dirty = true; // sort choice remembered
            }
        }
    }

    fn all_notes_layout_switch(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        st: &mut AllNotesState,
    ) {
        let selected = match st.layout {
            NotesLayout::Grid => 0,
            NotesLayout::List => 1,
            NotesLayout::Table => 2,
        };
        if let Some(picked) = components::icon_segmented_c(
            ui,
            pal,
            &[
                (Icon::LayoutGrid, "Grid"),
                (Icon::List, "List"),
                (Icon::Table, "Table"),
            ],
            selected,
        ) {
            let layout = [NotesLayout::Grid, NotesLayout::List, NotesLayout::Table][picked];
            if layout != st.layout {
                st.layout = layout;
                st.scroll_to_selected = st.selected.is_some();
                self.layout_dirty = true; // layout choice remembered
            }
        }
    }

    /// Breadcrumb path back through the folders, count on
    /// the right edge (spacing round §3.3). The row starts
    /// on the same left edge as search and cards: at the
    /// root there is no back arrow at all; inside a folder
    /// the back arrow takes the left edge and the path
    /// follows it. Segments are drop targets (drag a note
    /// or folder onto a segment to move it there). Tooltips
    /// only for a truncated segment or the back icon button.
    fn all_notes_breadcrumb(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        st: &mut AllNotesState,
    ) {
        let segments = breadcrumb_segments(&st.current_folder);
        let pointer = ui.ctx().pointer_latest_pos();
        let prev_drops = st.prev_drop_rects.clone();
        let at_root = st.current_folder.is_empty();
        let mut navigate: Option<String> = None;
        let row = ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = tokens::S1;
            if !at_root {
                let (back_rect, back_resp) = ui.allocate_exact_size(
                    egui::vec2(tokens::COMPACT_CONTROL_H, tokens::COMPACT_CONTROL_H),
                    Sense::click(),
                );
                if back_resp.hovered() {
                    ui.painter()
                        .rect_filled(back_rect, tokens::COMPACT_RADIUS, pal.hover);
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                icons::paint(
                    ui.painter(),
                    Icon::ArrowLeft,
                    Rect::from_center_size(
                        back_rect.center(),
                        egui::vec2(tokens::ICON_MD, tokens::ICON_MD),
                    ),
                    pal.secondary,
                );
                if back_resp.clicked() {
                    navigate = Some(folder_of(&st.current_folder).to_string());
                }
                back_resp.on_hover_text("Back to the parent folder");
            }
            for (i, segment) in segments.iter().enumerate() {
                let Some((rel, name)) = segment else {
                    let (chev, _) = ui.allocate_exact_size(
                        egui::vec2(tokens::ICON_SM, tokens::COMPACT_CONTROL_H),
                        Sense::hover(),
                    );
                    icons::paint(
                        ui.painter(),
                        Icon::ChevronRight,
                        Rect::from_center_size(
                            chev.center(),
                            egui::vec2(tokens::ICON_SM, tokens::ICON_SM),
                        ),
                        pal.muted,
                    );
                    let (dots, _) = ui.allocate_exact_size(
                        egui::vec2(tokens::S4, tokens::COMPACT_CONTROL_H),
                        Sense::hover(),
                    );
                    ui.painter().text(
                        dots.center(),
                        Align2::CENTER_CENTER,
                        "\u{2026}",
                        tokens::TYPE_C_CONTROL.font_id(),
                        pal.muted,
                    );
                    continue;
                };
                if i > 0 {
                    let (chev, _) = ui.allocate_exact_size(
                        egui::vec2(tokens::ICON_SM, tokens::COMPACT_CONTROL_H),
                        Sense::hover(),
                    );
                    icons::paint(
                        ui.painter(),
                        Icon::ChevronRight,
                        Rect::from_center_size(
                            chev.center(),
                            egui::vec2(tokens::ICON_SM, tokens::ICON_SM),
                        ),
                        pal.muted,
                    );
                }
                let is_current = i + 1 == segments.len();
                // First segment at the root starts flush on
                // the page left edge (no left padding); other
                // segments keep S2 inner padding both sides.
                let pad_l = if i == 0 && at_root { 0.0 } else { tokens::S2 };
                let natural_w = ui.fonts(|f| {
                    f.layout_no_wrap(name.clone(), tokens::TYPE_C_CONTROL.font_id(), pal.text)
                        .size()
                        .x
                });
                let label_w = natural_w.min(tokens::BREADCRUMB_LABEL_MAX_W);
                let (rect, resp) = ui.allocate_exact_size(
                    egui::vec2(pad_l + label_w + tokens::S2, tokens::COMPACT_CONTROL_H),
                    Sense::click(),
                );
                let drop_target = st.drag_item.is_some()
                    && pointer.is_some_and(|pos| {
                        prev_drops
                            .iter()
                            .any(|(dest, r)| dest == rel && r.contains(pos))
                    });
                if drop_target {
                    ui.painter().rect(
                        rect,
                        tokens::COMPACT_RADIUS,
                        pal.accent_bg,
                        Stroke::new(1.5_f32, pal.accent),
                    );
                } else if resp.hovered() && !is_current {
                    ui.painter()
                        .rect_filled(rect, tokens::COMPACT_RADIUS, pal.hover);
                }
                if resp.hovered() && !is_current {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                let mut job = egui::text::LayoutJob::default();
                job.append(
                    name,
                    0.0,
                    egui::TextFormat {
                        font_id: tokens::TYPE_C_CONTROL.font_id(),
                        line_height: Some(tokens::TYPE_C_CONTROL.line_height),
                        color: if is_current { pal.text } else { pal.secondary },
                        ..Default::default()
                    },
                );
                job.wrap.max_width = label_w;
                job.wrap.max_rows = 1;
                job.wrap.overflow_character = Some('\u{2026}');
                let galley = ui.fonts(|f| f.layout_job(job));
                ui.painter().galley(
                    egui::pos2(
                        rect.left() + pad_l,
                        rect.center().y - tokens::TYPE_C_CONTROL.line_height / 2.0,
                    ),
                    galley,
                    pal.text,
                );
                st.drop_rects.push((rel.clone(), rect));
                if resp.clicked() && !is_current {
                    navigate = Some(rel.clone());
                }
                if natural_w > label_w {
                    resp.on_hover_text(name.clone());
                }
            }
        });
        if let Some(rel) = navigate {
            st.open_folder(&rel);
        }
    }

    fn all_notes_empty(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        st: &mut AllNotesState,
        it: &mut Intents,
        total: usize,
    ) {
        let searching = !st.query.trim().is_empty();
        if searching {
            ui.add_space(tokens::S5);
            ui.label(
                RichText::new(format!("No notes match “{}”", st.query.trim()))
                    .size(tokens::TYPE_C_TITLE.size)
                    .strong()
                    .color(pal.text),
            );
            ui.add_space(tokens::S2);
            ui.label(
                RichText::new(match st.view_mode {
                    NotesView::All => "Try a shorter search, or clear it to see every note.",
                    NotesView::Folders if st.current_folder.is_empty() => {
                        "Try a shorter search, or clear it to see every folder and note."
                    }
                    NotesView::Folders => {
                        "Search here covers this folder and its subfolders. Try a shorter search, clear it, or go back up the path."
                    }
                })
                .size(tokens::TYPE_C_BODY.size)
                .color(pal.secondary),
            );
            ui.add_space(tokens::S4);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = tokens::S2;
                if components::secondary_button_c(ui, pal, "Clear search").clicked() {
                    st.query.clear();
                }
                if st.view_mode == NotesView::Folders && !st.current_folder.is_empty() {
                    if components::ghost_button_c(ui, pal, "Back to vault root").clicked() {
                        st.open_folder("");
                    }
                }
            });
            return;
        }
        match st.view_mode {
            NotesView::All => {
                empty_state(
                    ui,
                    pal,
                    "No notes yet",
                    "Write your first note — it is a plain .md file in your vault.",
                    Some("New note"),
                    it,
                );
            }
            NotesView::Folders if st.current_folder.is_empty() && total == 0 => {
                ui.add_space(tokens::S5);
                ui.label(
                    RichText::new("No notes or folders yet")
                        .size(tokens::TYPE_C_TITLE.size)
                        .strong()
                        .color(pal.text),
                );
                ui.add_space(tokens::S2);
                ui.label(
                    RichText::new(
                        "Write your first note, or make a folder to keep notes together.",
                    )
                    .size(tokens::TYPE_C_BODY.size)
                    .color(pal.secondary),
                );
                ui.add_space(tokens::S4);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = tokens::S2;
                    if components::primary_button_c(ui, pal, "New note").clicked() {
                        it.new_note = true;
                    }
                    if components::secondary_button_c(ui, pal, "New folder").clicked() {
                        st.dialog = Some(Dialog::NewFolder {
                            parent: String::new(),
                            buf: String::new(),
                        });
                        st.dialog_focus = true;
                        st.dialog_error = None;
                    }
                });
            }
            NotesView::Folders => {
                let label = if st.current_folder.is_empty() {
                    "the vault root".to_string()
                } else {
                    format!("“{}”", stem_of(&st.current_folder))
                };
                ui.add_space(tokens::S5);
                ui.label(
                    RichText::new(format!("Nothing in {label} yet"))
                        .size(tokens::TYPE_C_TITLE.size)
                        .strong()
                        .color(pal.text),
                );
                ui.add_space(tokens::S2);
                ui.label(
                    RichText::new(
                        "Create a note or subfolder here, or drag one onto this folder from the path above.",
                    )
                    .size(tokens::TYPE_C_BODY.size)
                    .color(pal.secondary),
                );
                ui.add_space(tokens::S4);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = tokens::S2;
                    if components::primary_button_c(ui, pal, "New note").clicked() {
                        it.new_note = true;
                    }
                    if components::secondary_button_c(ui, pal, "New folder").clicked() {
                        st.dialog = Some(Dialog::NewFolder {
                            parent: st.current_folder.clone(),
                            buf: String::new(),
                        });
                        st.dialog_focus = true;
                        st.dialog_error = None;
                    }
                    if !st.current_folder.is_empty()
                        && components::ghost_button_c(ui, pal, "Back").clicked()
                    {
                        let parent = folder_of(&st.current_folder).to_string();
                        st.open_folder(&parent);
                    }
                });
            }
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
        let cols = if st.layout == NotesLayout::Grid {
            st.grid_cols.max(1) as i32
        } else {
            1
        };
        let (down, up, left, right, page_down, page_up, home, end, enter, delete, esc, back) =
            ui.ctx().input_mut(|i| {
                (
                    i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                    i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
                    // Left/right move the text cursor while
                    // typing in search; in Grid they move items.
                    if st.search_focused {
                        false
                    } else {
                        i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft)
                    },
                    if st.search_focused {
                        false
                    } else {
                        i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight)
                    },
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
                    if st.search_focused {
                        false
                    } else {
                        i.consume_key(egui::Modifiers::NONE, egui::Key::Backspace)
                    },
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
        if back
            && st.view_mode == NotesView::Folders
            && !st.current_folder.is_empty()
        {
            let parent = folder_of(&st.current_folder).to_string();
            st.open_folder(&parent);
            return;
        }
        st.refresh_view();
        let len = st.view_cache.len();
        if len == 0 {
            return;
        }
        let current = st
            .selected
            .as_ref()
            .and_then(|sel| st.view_cache.iter().position(|item| item == sel));
        let page_rows = ((st.list_h / st.item_row_h.max(1.0)).floor() as i32).max(1);
        let delta = if down {
            Some(cols)
        } else if up {
            Some(-cols)
        } else if right {
            Some(1)
        } else if left {
            Some(-1)
        } else if page_down {
            Some(page_rows * cols)
        } else if page_up {
            Some(-page_rows * cols)
        } else if home {
            Some(-(len as i32))
        } else if end {
            Some(len as i32)
        } else {
            None
        };
        if let Some(delta) = delta {
            if let Some(next) = move_selection(current, delta, len) {
                st.selected = Some(st.view_cache[next].clone());
                st.scroll_to_selected = true;
            }
            return;
        }
        if enter {
            let item = st
                .selected
                .clone()
                .or_else(|| st.view_cache.first().cloned());
            match item {
                Some(Item::Folder(rel)) => st.open_folder(&rel),
                Some(Item::Note(rel)) => it.open_note = Some(rel),
                None => {}
            }
        }
        if delete {
            match &st.selected {
                Some(Item::Note(rel)) => {
                    st.dialog = Some(Dialog::DeleteNote { rel: rel.clone() });
                    st.dialog_error = None;
                }
                Some(Item::Folder(rel)) => {
                    st.dialog = Some(Dialog::DeleteFolder { rel: rel.clone() });
                    st.dialog_error = None;
                }
                None => {}
            }
        }
    }
}

/// Drop destination under the pointer, if the dragged item
/// may land there (never into itself or its own subtree).
fn drop_target(st: &AllNotesState, item: &Item, pos: egui::Pos2) -> Option<String> {
    st.drop_rects
        .iter()
        .find(|(_, r)| r.contains(pos))
        .map(|(dest, _)| dest.clone())
        .filter(|dest| {
            !(item.is_folder()
                && (dest == item.rel() || dest.starts_with(&format!("{}/", item.rel()))))
        })
}

// ---------------------------------------------------------------------------
// Layouts: Grid / List / Table (all virtualised)
// ---------------------------------------------------------------------------

/// Resolved display data for one item.
struct ItemData {
    item: Item,
    name: String,
    /// Folder label for Table/List meta ("Vault root" at top).
    folder_label: String,
    mtime: i64,
    /// Note count for folders.
    count: Option<usize>,
}

fn item_data(st: &AllNotesState, item: &Item) -> Option<ItemData> {
    match item {
        Item::Folder(rel) => st
            .folder_rows
            .iter()
            .find(|f| &f.rel == rel)
            .map(|f| ItemData {
                item: item.clone(),
                name: f.name.clone(),
                folder_label: if f.parent.is_empty() {
                    "Vault root".to_string()
                } else {
                    f.parent.clone()
                },
                mtime: f.mtime,
                count: Some(f.count),
            }),
        Item::Note(rel) => st.row_index.get(rel).map(|&i| {
            let row = &st.rows[i];
            ItemData {
                item: item.clone(),
                name: row.name.clone(),
                folder_label: if row.folder.is_empty() {
                    "Vault root".to_string()
                } else {
                    row.folder.clone()
                },
                mtime: row.mtime,
                count: None,
            }
        }),
    }
}

fn count_label(count: usize) -> String {
    if count == 1 {
        "1 note".to_string()
    } else {
        format!("{count} notes")
    }
}

/// Paint one text run, truncated to `max_rows`, optionally
/// highlighting the search query. Returns nothing: the slot
/// is the caller's reserved rect, so text never moves it.
#[allow(clippy::too_many_arguments)]
fn paint_text(
    ui: &egui::Ui,
    pos: egui::Pos2,
    text: &str,
    ty: tokens::TypeRole,
    color: egui::Color32,
    accent: egui::Color32,
    max_w: f32,
    max_rows: usize,
    query: &str,
) {
    if text.is_empty() || max_w <= 8.0 {
        return;
    }
    let mut job = highlighted_job(text, query, ty, color, accent, max_w);
    job.wrap.max_rows = max_rows;
    // Wrap on word boundaries: previews must not break
    // "project" into "proj / ect".
    job.wrap.break_anywhere = false;
    let galley = ui.fonts(|f| f.layout_job(job));
    ui.painter().galley(pos, galley, color);
}

/// Scroll area that keeps the keyboard selection in view.
/// `cols` is 1 for List/Table, the grid column count else.
fn items_scroll(st: &mut AllNotesState, row_h: f32, cols: usize) -> egui::ScrollArea {
    let mut area = egui::ScrollArea::vertical()
        .id_salt(("all_notes_items", st.layout.name()))
        .auto_shrink([false, false]);
    if st.scroll_to_selected {
        if let Some(sel) = &st.selected {
            if let Some(pos) = st.view_cache.iter().position(|item| item == sel) {
                let top = (pos / cols.max(1)) as f32 * row_h;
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
    area
}

/// One item's menu, shared by right-click and the ⋮
/// button so both offer exactly the same actions.
fn item_menu(
    ui: &mut egui::Ui,
    pal: &Palette,
    st: &mut AllNotesState,
    it: &mut Intents,
    data: &ItemData,
    pinned: &HashSet<String>,
) {
let folders = st.folders.clone();
let rel = data.item.rel().to_string();
let is_pinned = pinned.contains(&rel);
match &data.item {
    Item::Note(_) => {
            if components::menu_item_c(ui, pal, Icon::Page, "Open").clicked() {
                it.open_note = Some(rel.clone());
                ui.close_menu();
            }
            if components::menu_item_c(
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
            if components::menu_item_c(ui, pal, Icon::Pencil, "Rename…").clicked() {
                st.dialog = Some(Dialog::Rename {
                    rel: rel.clone(),
                    is_folder: false,
                    buf: stem_of(&rel).to_string(),
                });
                st.dialog_focus = true;
                st.dialog_error = None;
                ui.close_menu();
            }
            move_to_submenu(ui, pal, &rel, false, &folders, it);
            if components::menu_item_c(ui, pal, Icon::CopyPlus, "Duplicate").clicked() {
                it.duplicate = Some(rel.clone());
                ui.close_menu();
            }
            if components::menu_item_c(ui, pal, Icon::Download, "Export a copy as .md")
                .clicked()
            {
                it.export = Some(rel.clone());
                ui.close_menu();
            }
            if components::menu_item_c(ui, pal, Icon::Share, "Local graph").clicked() {
                it.local_graph = Some(rel.clone());
                ui.close_menu();
            }
            if components::menu_item_c(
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
            if components::menu_item_c_danger(ui, pal, Icon::Trash, "Delete…").clicked() {
                st.dialog = Some(Dialog::DeleteNote { rel: rel.clone() });
                st.dialog_error = None;
                ui.close_menu();
            }
    }
    Item::Folder(_) => {
            if components::menu_item_c(ui, pal, Icon::FolderOpen, "Open").clicked() {
                st.open_folder(&rel);
                ui.close_menu();
            }
            if components::menu_item_c(ui, pal, Icon::FolderPlus, "New subfolder…")
                .clicked()
            {
                st.dialog = Some(Dialog::NewFolder {
                    parent: rel.clone(),
                    buf: String::new(),
                });
                st.dialog_focus = true;
                st.dialog_error = None;
                ui.close_menu();
            }
            if components::menu_item_c(ui, pal, Icon::Page, "New note in this folder")
                .clicked()
            {
                st.open_folder(&rel);
                it.new_note = true;
                ui.close_menu();
            }
            components::menu_divider(ui, pal);
            if components::menu_item_c(ui, pal, Icon::Pencil, "Rename folder…").clicked()
            {
                st.dialog = Some(Dialog::Rename {
                    rel: rel.clone(),
                    is_folder: true,
                    buf: stem_of(&rel).to_string(),
                });
                st.dialog_focus = true;
                st.dialog_error = None;
                ui.close_menu();
            }
            move_to_submenu(ui, pal, &rel, true, &folders, it);
            if components::menu_item_c(ui, pal, Icon::CopyPlus, "Duplicate folder")
                .clicked()
            {
                it.duplicate = Some(rel.clone());
                ui.close_menu();
            }
            if components::menu_item_c(ui, pal, Icon::Sparkles, "Change folder icon")
                .clicked()
            {
                it.change_folder_icon = Some(rel.clone());
                ui.close_menu();
            }
            components::menu_divider(ui, pal);
            if components::menu_item_c_danger(ui, pal, Icon::Trash, "Delete folder…")
                .clicked()
            {
                st.dialog = Some(Dialog::DeleteFolder { rel: rel.clone() });
                st.dialog_error = None;
                ui.close_menu();
            }
    }
}
}

impl SutraApp {
    /// Shared item interaction (Finder behaviour): click
    /// selects, double-click or Enter opens, Ctrl+click
    /// multi-selects notes, drag moves onto a folder item /
    /// breadcrumb segment, right-click and the ⋮ button
    /// open the same menu. Clicks on the ⋮ slot never
    /// select/open/drag the item under it.
    fn all_notes_item_interact(
        &mut self,
        ui: &egui::Ui,
        pal: &Palette,
        st: &mut AllNotesState,
        it: &mut Intents,
        data: &ItemData,
        resp: &egui::Response,
        pinned: &HashSet<String>,
        menu_rect: Rect,
    ) {
        let on_menu = resp
            .interact_pointer_pos()
            .is_some_and(|pos| menu_rect.contains(pos));
        if resp.hovered() && !on_menu {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if resp.double_clicked() && !on_menu {
            st.selected = Some(data.item.clone());
            match &data.item {
                Item::Note(rel) => it.open_note = Some(rel.clone()),
                Item::Folder(rel) => st.open_folder(rel),
            }
        } else if resp.clicked() && !on_menu {
            let ctrl = ui.input(|i| i.modifiers.ctrl || i.modifiers.command);
            if let Item::Note(rel) = &data.item {
                if ctrl && !st.checked.remove(rel) {
                    st.checked.insert(rel.clone());
                }
            }
            st.selected = Some(data.item.clone());
        }
        if resp.drag_started() && !on_menu {
            st.selected = Some(data.item.clone());
            st.drag_item = Some(data.item.clone());
        }
        if resp.drag_stopped() {
            if let Some(item) = st.drag_item.take() {
                if let Some(pos) = ui.ctx().pointer_latest_pos() {
                    if let Some(dest) = drop_target(st, &item, pos) {
                        it.move_item = Some((item.rel().to_string(), dest));
                    }
                }
            }
        }
        resp.context_menu(|ui| {
            item_menu(ui, pal, st, it, data, pinned);
        });
    }

    /// The ⋮ menu button in its reserved slot (grid cell
    /// corner / row end): 28x28, glyph shows on hover,
    /// selection or while open; menu opens beside it,
    /// clamped inside the window.
    fn all_notes_item_menu_button(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        st: &mut AllNotesState,
        it: &mut Intents,
        data: &ItemData,
        pinned: &HashSet<String>,
        cell: Rect,
        menu_rect: Rect,
    ) {
        let pointer_in_cell = ui
            .ctx()
            .pointer_latest_pos()
            .is_some_and(|pos| cell.contains(pos));
        let paint = pointer_in_cell
            || st.selected.as_ref() == Some(&data.item)
            || st.checked.contains(data.item.rel());
        components::more_menu_button_at(
            ui,
            pal,
            menu_rect,
            data.item.rel(),
            "More actions",
            paint,
            |ui, pal| {
                item_menu(ui, pal, st, it, data, pinned);
            },
        );
    }

    /// Is this folder item the current drag's drop target?
    fn drop_highlight(&self, ui: &egui::Ui, st: &AllNotesState, dest: &str) -> bool {
        let Some(dragged) = &st.drag_item else {
            return false;
        };
        if dragged.is_folder()
            && (dest == dragged.rel() || dest.starts_with(&format!("{}/", dragged.rel())))
        {
            return false;
        }
        ui.ctx().pointer_latest_pos().is_some_and(|pos| {
            st.prev_drop_rects
                .iter()
                .any(|(d, r)| d == dest && r.contains(pos))
        })
    }

    /// Finder grid: fixed 112x100 cells, 8px gaps, as many
    /// per row as fit. No big cards, borders or grey
    /// thumbnail boxes — a 48px folder/note icon (custom
    /// emoji/folder icons at 48 too; a note cover paints as
    /// a 48px thumb), the name centred under it on up to
    /// two lines, then the count/date in small muted text.
    /// Hover is a faint fill, selection a stronger fill;
    /// click selects, double-click/Enter opens.
    fn all_notes_grid(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        st: &mut AllNotesState,
        it: &mut Intents,
    ) {
        let gap = tokens::GRID_GAP;
        let avail = ui.available_width();
        let cols = grid_columns(avail, gap);
        let cell_w = tokens::GRID_CELL_W;
        let cell_h = tokens::GRID_CELL_H;
        let row_h = cell_h + gap;
        st.grid_cols = cols;
        st.item_row_h = row_h;
        let items = st.view_cache.clone();
        let n_rows = items.len().div_ceil(cols);
        let pinned: HashSet<String> = self.widgets.pinned.iter().cloned().collect();
        let query = st.query.trim().to_string();
        let searching = st.search_results.is_some();
        let today = today_days();
        let area = items_scroll(st, row_h, cols);
        // Scrollbar gutter: the scroll area extends into the
        // page margin so the bar sits SCROLLBAR_CLEAR right
        // of the cells, never on a cell edge.
        ui.set_width(avail + tokens::SCROLL_GUTTER);
        let out = area.show_rows(ui, row_h, n_rows, |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let first_row = range.start;
            for row in range {
                let (row_rect, _) =
                    ui.allocate_exact_size(egui::vec2(avail, row_h), Sense::hover());
                for col in 0..cols {
                    let Some(item) = items.get(row * cols + col) else {
                        break;
                    };
                    let Some(data) = item_data(st, item) else {
                        continue;
                    };
                    let rect = Rect::from_min_size(
                        egui::pos2(
                            row_rect.left() + col as f32 * (cell_w + gap),
                            row_rect.top(),
                        ),
                        egui::vec2(cell_w, cell_h),
                    );
                    let menu_rect = Rect::from_min_size(
                        egui::pos2(rect.right() - tokens::COMPACT_ICON_BTN, rect.top()),
                        egui::vec2(tokens::COMPACT_ICON_BTN, tokens::COMPACT_ICON_BTN),
                    );
                    let resp = ui.interact(
                        rect,
                        ui.id().with(("all_notes_cell", data.item.rel())),
                        Sense::click_and_drag(),
                    );
                    let selected = st.selected.as_ref() == Some(&data.item);
                    let checked = st.checked.contains(data.item.rel());
                    let dragging = st.drag_item.as_ref() == Some(&data.item);
                    let drop_hl =
                        data.item.is_folder() && self.drop_highlight(ui, st, data.item.rel());
                    // Faint hover fill, stronger selected fill;
                    // colour only, the cell never moves.
                    if selected || checked || dragging || drop_hl {
                        ui.painter()
                            .rect_filled(rect, tokens::COMPACT_RADIUS, pal.accent_bg);
                        ui.painter().rect_stroke(
                            rect,
                            tokens::COMPACT_RADIUS,
                            Stroke::new(1.0_f32, pal.accent),
                        );
                    } else if resp.hovered() {
                        ui.painter()
                            .rect_filled(rect, tokens::COMPACT_RADIUS, pal.hover);
                    }
                    // 48px icon centred at the top of the cell.
                    let icon_rect = Rect::from_center_size(
                        egui::pos2(rect.center().x, rect.top() + 2.0 + tokens::GRID_ICON / 2.0),
                        egui::vec2(tokens::GRID_ICON, tokens::GRID_ICON),
                    );
                    match &data.item {
                        Item::Folder(rel) => {
                            self.paint_folder_icon(ui, icon_rect, rel, pal.secondary)
                        }
                        Item::Note(rel) => {
                            if !self.paint_note_cover_thumb(ui, icon_rect, rel, pal) {
                                self.paint_note_icon(ui, icon_rect, rel, pal.secondary);
                            }
                        }
                    }
                    if checked {
                        let badge = Rect::from_center_size(
                            egui::pos2(rect.left() + tokens::S3, rect.top() + tokens::S3),
                            egui::vec2(tokens::S4, tokens::S4),
                        );
                        ui.painter()
                            .rect_filled(badge, badge.width() / 2.0, pal.accent);
                        icons::paint(
                            ui.painter(),
                            Icon::Check,
                            badge.shrink(2.0),
                            pal.bg,
                        );
                    }
                    if pinned.contains(data.item.rel()) {
                        icons::paint(
                            ui.painter(),
                            Icon::Pin,
                            Rect::from_center_size(
                                egui::pos2(
                                    rect.left() + if checked { 32.0 } else { tokens::S3 },
                                    rect.top() + tokens::S3,
                                ),
                                egui::vec2(tokens::ICON_SM, tokens::ICON_SM),
                            ),
                            pal.muted,
                        );
                    }
                    // Name centred, up to two lines; tooltip
                    // only when it is actually cut.
                    let name_rect = Rect::from_min_size(
                        egui::pos2(rect.left() + tokens::S1, icon_rect.bottom() + 2.0),
                        egui::vec2(
                            cell_w - 2.0 * tokens::S1,
                            2.0 * tokens::TYPE_C_BODY.line_height,
                        ),
                    );
                    let mut job = highlighted_job(
                        &data.name,
                        &query,
                        tokens::TYPE_C_BODY,
                        pal.text,
                        pal.accent,
                        name_rect.width(),
                    );
                    job.halign = egui::Align::Center;
                    job.wrap.max_rows = 2;
                    job.wrap.break_anywhere = false;
                    let galley = ui.fonts(|f| f.layout_job(job));
                    let name_cut = galley
                        .rows
                        .iter()
                        .any(|r| r.glyphs.iter().any(|g| g.chr == '…'));
                    // egui halign::Center centres rows
                    // around x=0, so paint at the cell centre.
                    ui.painter().galley(
                        egui::pos2(rect.center().x, name_rect.top()),
                        galley,
                        pal.text,
                    );
                    if name_cut {
                        resp.clone().on_hover_text(data.name.clone());
                    }
                    // Count / date, small and muted, in its
                    // reserved slot at the cell bottom.
                    let (date, _tip) = edited_labels(data.mtime, today);
                    let meta = match &data.item {
                        Item::Folder(_) => count_label(data.count.unwrap_or(0)),
                        Item::Note(rel) if searching => st
                            .search_results
                            .as_ref()
                            .and_then(|s| s.get(rel))
                            .map(|line| strip_markdown(line))
                            .unwrap_or_else(|| date.clone()),
                        Item::Note(_) => {
                            if st.view_mode == NotesView::All {
                                format!("{} \u{b7} {date}", stem_of(&data.folder_label))
                            } else {
                                date
                            }
                        }
                    };
                    let meta_rect = Rect::from_min_size(
                        egui::pos2(
                            rect.left() + tokens::S1,
                            rect.bottom() - tokens::TYPE_C_META.line_height - 2.0,
                        ),
                        egui::vec2(cell_w - 2.0 * tokens::S1, tokens::TYPE_C_META.line_height),
                    );
                    let mut mjob = highlighted_job(
                        &meta,
                        if searching { &query } else { "" },
                        tokens::TYPE_C_META,
                        pal.muted,
                        pal.accent,
                        meta_rect.width(),
                    );
                    mjob.halign = egui::Align::Center;
                    mjob.wrap.max_rows = 1;
                    let mgalley = ui.fonts(|f| f.layout_job(mjob));
                    ui.painter().galley(
                        egui::pos2(rect.center().x, meta_rect.top()),
                        mgalley,
                        pal.muted,
                    );
                    if row == first_row && col == 0 {
                        crate::layout_debug::record(
                            ui.ctx(),
                            format!(
                                "cell {}x{} icon {} gap {} name2lines meta11",
                                cell_w as i32,
                                cell_h as i32,
                                tokens::GRID_ICON as i32,
                                gap as i32
                            ),
                            rect,
                        );
                        crate::layout_debug::outline(ui.ctx(), icon_rect);
                        crate::layout_debug::outline(ui.ctx(), name_rect);
                        crate::layout_debug::outline(ui.ctx(), meta_rect);
                    } else {
                        crate::layout_debug::outline(ui.ctx(), rect);
                    }
                    if data.item.is_folder() {
                        st.drop_rects.push((data.item.rel().to_string(), rect));
                    }
                    self.all_notes_item_menu_button(
                        ui, pal, st, it, &data, &pinned, rect, menu_rect,
                    );
                    self.all_notes_item_interact(
                        ui, pal, st, it, &data, &resp, &pinned, menu_rect,
                    );
                }
            }
        });
        ui.set_width(avail);
        st.list_offset = out.state.offset.y;
        st.list_h = out.inner_rect.height();
    }

    fn all_notes_list(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        st: &mut AllNotesState,
        it: &mut Intents,
    ) {
        // List rows (compact): 28px, 8px inner padding,
        // 16px icon + 13px title left, one 11px meta line
        // right, menu slot reserved at the row end. While
        // searching, the matching line takes a second line
        // (44px) so the snippet stays readable.
        let searching = st.search_results.is_some();
        let row_h = if searching {
            tokens::COMPACT_ROW_H + tokens::S4
        } else {
            tokens::COMPACT_ROW_H
        };
        st.grid_cols = 1;
        st.item_row_h = row_h;
        let avail = ui.available_width();
        let items = st.view_cache.clone();
        let pinned: HashSet<String> = self.widgets.pinned.iter().cloned().collect();
        let query = st.query.trim().to_string();
        let today = today_days();
        let area = items_scroll(st, row_h, 1);
        ui.set_width(avail + tokens::SCROLL_GUTTER);
        let out = area.show_rows(ui, row_h, items.len(), |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for item in &items[range] {
                let Some(data) = item_data(st, item) else {
                    continue;
                };
                let (rect, resp) = ui.allocate_exact_size(
                    egui::vec2(avail, row_h),
                    Sense::click_and_drag(),
                );
                self.paint_item_row_bg(ui, pal, st, &data, rect, &resp);
                let title_y = if searching {
                    rect.top() + tokens::S1
                } else {
                    rect.center().y - tokens::TYPE_C_BODY.line_height / 2.0
                };
                let icon_rect = Rect::from_center_size(
                    egui::pos2(
                        rect.left() + tokens::S2 + tokens::ICON_MD / 2.0,
                        title_y + tokens::TYPE_C_BODY.line_height / 2.0,
                    ),
                    egui::vec2(tokens::ICON_MD, tokens::ICON_MD),
                );
                match &data.item {
                    Item::Folder(rel) => {
                        self.paint_folder_icon(ui, icon_rect, rel, pal.secondary)
                    }
                    Item::Note(rel) => {
                        self.paint_note_icon(ui, icon_rect, rel, pal.secondary)
                    }
                }
                let (date, _tip) = edited_labels(data.mtime, today);
                let meta = match &data.item {
                    Item::Folder(_) => {
                        format!("{} \u{b7} {date}", count_label(data.count.unwrap_or(0)))
                    }
                    Item::Note(_) => {
                        if st.view_mode == NotesView::All || searching {
                            format!("{} \u{b7} {date}", data.folder_label)
                        } else {
                            date
                        }
                    }
                };
                // Fixed meta slot: title width and the pin
                // never move with the meta text.
                let text_x = rect.left() + tokens::S8;
                let text_w = (rect.width()
                    - tokens::S8
                    - tokens::LIST_META_W
                    - tokens::S4
                    - tokens::COMPACT_ICON_BTN
                    - tokens::S2)
                    .max(60.0);
                paint_text(
                    ui,
                    egui::pos2(text_x, title_y),
                    &data.name,
                    tokens::TYPE_C_BODY,
                    pal.text,
                    pal.accent,
                    text_w,
                    1,
                    &query,
                );
                if pinned.contains(data.item.rel()) {
                    icons::paint(
                        ui.painter(),
                        Icon::Pin,
                        Rect::from_center_size(
                            egui::pos2(
                                rect.right()
                                    - tokens::COMPACT_ICON_BTN
                                    - tokens::S2
                                    - tokens::LIST_META_W
                                    - tokens::S3,
                                title_y + tokens::TYPE_C_BODY.line_height / 2.0,
                            ),
                            egui::vec2(tokens::ICON_SM, tokens::ICON_SM),
                        ),
                        pal.muted,
                    );
                }
                if searching {
                    if let Item::Note(rel) = &data.item {
                        let line = st
                            .search_results
                            .as_ref()
                            .and_then(|s| s.get(rel))
                            .map(|l| strip_markdown(l))
                            .unwrap_or_default();
                        paint_text(
                            ui,
                            egui::pos2(text_x, title_y + tokens::TYPE_C_BODY.line_height),
                            &line,
                            tokens::TYPE_C_META,
                            pal.muted,
                            pal.accent,
                            text_w + tokens::LIST_META_W,
                            1,
                            &query,
                        );
                    }
                }
                paint_text(
                    ui,
                    egui::pos2(
                        rect.right()
                            - tokens::COMPACT_ICON_BTN
                            - tokens::S2
                            - tokens::LIST_META_W,
                        title_y + (tokens::TYPE_C_BODY.line_height - tokens::TYPE_C_META.line_height) / 2.0,
                    ),
                    &meta,
                    tokens::TYPE_C_META,
                    pal.muted,
                    pal.accent,
                    tokens::LIST_META_W,
                    1,
                    "",
                );
                let title_w = ui.fonts(|f| {
                    f.layout_no_wrap(data.name.clone(), tokens::TYPE_C_BODY.font_id(), pal.text)
                        .size()
                        .x
                });
                if title_w > text_w {
                    resp.clone().on_hover_text(data.name.clone());
                }
                crate::layout_debug::outline(ui.ctx(), rect);
                if data.item.is_folder() {
                    st.drop_rects.push((data.item.rel().to_string(), rect));
                }
                let menu_rect = Rect::from_min_size(
                    egui::pos2(rect.right() - tokens::COMPACT_ICON_BTN, rect.top()),
                    egui::vec2(tokens::COMPACT_ICON_BTN, tokens::COMPACT_ICON_BTN),
                );
                self.all_notes_item_menu_button(ui, pal, st, it, &data, &pinned, rect, menu_rect);
                self.all_notes_item_interact(ui, pal, st, it, &data, &resp, &pinned, menu_rect);
            }
        });
        ui.set_width(avail);
        st.list_offset = out.state.offset.y;
        st.list_h = out.inner_rect.height();
    }

    fn all_notes_table(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        st: &mut AllNotesState,
        it: &mut Intents,
    ) {
        let (name_w, folder_w, edited_w) = column_widths(ui.available_width());
        self.all_notes_header(ui, pal, st, name_w, folder_w, edited_w);
        let searching = st.search_results.is_some();
        let row_h = if searching {
            tokens::COMPACT_ROW_H + tokens::S4
        } else {
            tokens::COMPACT_ROW_H
        };
        st.grid_cols = 1;
        st.item_row_h = row_h;
        let items = st.view_cache.clone();
        let pinned: HashSet<String> = self.widgets.pinned.iter().cloned().collect();
        let query = st.query.trim().to_string();
        let today = today_days();
        let avail = ui.available_width();
        let area = items_scroll(st, row_h, 1);
        ui.set_width(avail + tokens::SCROLL_GUTTER);
        let out = area.show_rows(ui, row_h, items.len(), |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for item in &items[range] {
                let Some(data) = item_data(st, item) else {
                    continue;
                };
                let (rect, resp) = ui.allocate_exact_size(
                    egui::vec2(avail, row_h),
                    Sense::click_and_drag(),
                );
                self.paint_item_row_bg(ui, pal, st, &data, rect, &resp);
                let name_y = if searching {
                    rect.top() + tokens::S1 + tokens::TYPE_C_BODY.line_height / 2.0
                } else {
                    rect.center().y
                };
                let icon_rect = Rect::from_center_size(
                    egui::pos2(rect.left() + tokens::S2 + tokens::ICON_MD / 2.0, name_y),
                    egui::vec2(tokens::ICON_MD, tokens::ICON_MD),
                );
                match &data.item {
                    Item::Folder(rel) => {
                        self.paint_folder_icon(ui, icon_rect, rel, pal.secondary)
                    }
                    Item::Note(rel) => {
                        self.paint_note_icon(ui, icon_rect, rel, pal.secondary)
                    }
                }
                let pin_w = if pinned.contains(data.item.rel()) {
                    tokens::ICON_SM + tokens::S2
                } else {
                    0.0
                };
                let count_suffix = data
                    .count
                    .map(|c| format!(" · {}", count_label(c)))
                    .unwrap_or_default();
                let name_avail = (name_w - tokens::S8 - pin_w - tokens::S2).max(40.0);
                paint_text(
                    ui,
                    egui::pos2(
                        rect.left() + tokens::S8,
                        name_y - tokens::TYPE_C_BODY.line_height / 2.0,
                    ),
                    &format!("{}{count_suffix}", data.name),
                    tokens::TYPE_C_BODY,
                    pal.text,
                    pal.accent,
                    name_avail,
                    1,
                    &query,
                );
                if pinned.contains(data.item.rel()) {
                    icons::paint(
                        ui.painter(),
                        Icon::Pin,
                        Rect::from_center_size(
                            egui::pos2(
                                rect.left() + name_w - tokens::S2 - tokens::ICON_SM / 2.0,
                                name_y,
                            ),
                            egui::vec2(tokens::ICON_SM, tokens::ICON_SM),
                        ),
                        pal.muted,
                    );
                }
                // Matching line under the result.
                if searching {
                    if let Item::Note(rel) = &data.item {
                        if let Some(snippet) =
                            st.search_results.as_ref().and_then(|s| s.get(rel))
                        {
                            let line = strip_markdown(snippet);
                            paint_text(
                                ui,
                                egui::pos2(
                                    rect.left() + tokens::S8,
                                    rect.top() + tokens::S1 + tokens::TYPE_C_BODY.line_height,
                                ),
                                &line,
                                tokens::TYPE_C_META,
                                pal.muted,
                                pal.accent,
                                (name_w + folder_w - tokens::S8).max(40.0),
                                1,
                                &query,
                            );
                        }
                    }
                }
                paint_text(
                    ui,
                    egui::pos2(
                        rect.left() + name_w + tokens::S2,
                        name_y - tokens::TYPE_C_META.line_height / 2.0,
                    ),
                    &data.folder_label,
                    tokens::TYPE_C_META,
                    pal.muted,
                    pal.accent,
                    (folder_w - tokens::S4).max(24.0),
                    1,
                    "",
                );
                let (label, _tip) = edited_labels(data.mtime, today);
                ui.painter().text(
                    egui::pos2(
                        rect.right() - tokens::COMPACT_ICON_BTN - tokens::S2,
                        name_y,
                    ),
                    Align2::RIGHT_CENTER,
                    label,
                    tokens::TYPE_C_META.font_id(),
                    pal.muted,
                );
                let _ = edited_w;
                let title_w = ui.fonts(|f| {
                    f.layout_no_wrap(
                        format!("{}{count_suffix}", data.name),
                        tokens::TYPE_C_BODY.font_id(),
                        pal.text,
                    )
                    .size()
                    .x
                });
                if title_w > name_avail {
                    resp.clone().on_hover_text(data.name.clone());
                }
                crate::layout_debug::outline(ui.ctx(), rect);
                if data.item.is_folder() {
                    st.drop_rects.push((data.item.rel().to_string(), rect));
                }
                let menu_rect = Rect::from_min_size(
                    egui::pos2(rect.right() - tokens::COMPACT_ICON_BTN, rect.top()),
                    egui::vec2(tokens::COMPACT_ICON_BTN, tokens::COMPACT_ICON_BTN),
                );
                self.all_notes_item_menu_button(ui, pal, st, it, &data, &pinned, rect, menu_rect);
                self.all_notes_item_interact(ui, pal, st, it, &data, &resp, &pinned, menu_rect);
            }
        });
        st.list_offset = out.state.offset.y;
        st.list_h = out.inner_rect.height();
    }

    /// Row background for List/Table: selected/checked/drag/
    /// drop fills, hover fade — colour only, rect fixed.
    fn paint_item_row_bg(
        &self,
        ui: &egui::Ui,
        pal: &Palette,
        st: &AllNotesState,
        data: &ItemData,
        rect: Rect,
        resp: &egui::Response,
    ) {
        let selected = st.selected.as_ref() == Some(&data.item);
        let checked = st.checked.contains(data.item.rel());
        let dragging = st.drag_item.as_ref() == Some(&data.item);
        let drop_hl =
            data.item.is_folder() && self.drop_highlight(ui, st, data.item.rel());
        if selected || checked || dragging || drop_hl {
            ui.painter()
                .rect_filled(rect, tokens::COMPACT_RADIUS, pal.accent_bg);
            let bar = Rect::from_min_size(
                egui::pos2(rect.left() + 2.0, rect.center().y - tokens::S2),
                egui::vec2(tokens::ACCENT_BAR_W, tokens::S4),
            );
            ui.painter().rect_filled(bar, 1.0, pal.accent);
            if drop_hl {
                ui.painter().rect_stroke(
                    rect,
                    tokens::COMPACT_RADIUS,
                    Stroke::new(1.5_f32, pal.accent),
                );
            }
        } else {
            let t = crate::motion::hover_t(ui, resp.id, resp.hovered());
            if t > 0.0 {
                ui.painter().rect_filled(
                    rect,
                    tokens::COMPACT_RADIUS,
                    crate::motion::lerp(egui::Color32::TRANSPARENT, pal.hover, t),
                );
            }
        }
        if checked {
            // Left of the date slot, never over the date text.
            icons::paint(
                ui.painter(),
                Icon::Check,
                Rect::from_center_size(
                    egui::pos2(rect.right() - 196.0, rect.center().y),
                    egui::vec2(tokens::ICON_SM, tokens::ICON_SM),
                ),
                pal.accent,
            );
        }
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
            egui::vec2(ui.available_width(), tokens::COMPACT_ROW_H),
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
                ui.painter().rect_filled(seg, tokens::COMPACT_RADIUS, pal.hover);
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            let color = if active || resp.hovered() {
                pal.text
            } else {
                pal.secondary
            };
            let text_x = if right {
                seg.right() - tokens::COMPACT_ICON_BTN - tokens::S2 - tokens::S4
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
                tokens::TYPE_C_META.font_id(),
                color,
            );
            if active {
                let chev = Rect::from_center_size(
                    egui::pos2(
                        if right {
                            seg.right() - tokens::COMPACT_ICON_BTN - tokens::S2 - tokens::ICON_SM / 2.0
                        } else {
                            text_x
                                + ui.fonts(|f| {
                                    f.layout_no_wrap(
                                        label.to_string(),
                                        tokens::TYPE_C_META.font_id(),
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
                    st.sort_asc = col.default_asc();
                }
                st.view_dirty = true;
                st.scroll_to_selected = st.selected.is_some();
                self.layout_dirty = true; // sort choice remembered
            }
        }
        ui.painter().hline(
            rect.left()..=rect.right(),
            rect.bottom(),
            Stroke::new(1.0_f32, pal.border),
        );
    }
}

/// "Move to…" submenu: vault root + every folder, current
/// parent marked; a folder never offers itself or its own
/// subfolders. A name clash is refused by the move itself.
fn move_to_submenu(
    ui: &mut egui::Ui,
    pal: &Palette,
    rel: &str,
    is_folder: bool,
    folders: &[String],
    it: &mut Intents,
) {
    let current_folder = folder_of(rel).to_string();
    components::submenu_item_c(ui, pal, Icon::Folder, "Move to…", |ui, pal| {
        egui::ScrollArea::vertical()
            .id_salt(("all_notes_move", rel))
            .max_height(320.0)
            .show(ui, |ui| {
                ui.with_layout(
                    egui::Layout::top_down_justified(egui::Align::LEFT),
                    |ui| {
                        let mut dests: Vec<(String, String)> =
                            vec![(String::new(), "Vault root".to_string())];
                        for f in folders {
                            if is_folder
                                && (f == rel || f.starts_with(&format!("{rel}/")))
                            {
                                continue;
                            }
                            dests.push((f.clone(), f.clone()));
                        }
                        for (dest, label) in dests {
                            let here = dest == current_folder;
                            if components::check_menu_button_c(
                                ui,
                                pal,
                                Icon::Folder,
                                here,
                                &label,
                                !here,
                            )
                            .clicked()
                            {
                                it.move_item = Some((rel.to_string(), dest));
                                ui.close_menu();
                            }
                        }
                    },
                );
            });
    });
}

impl SutraApp {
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
                ui.label(RichText::new("Notes, files, to-dos and events share this Trash.").size(tokens::TYPE_C_META.size).color(pal.muted));
                if components::ghost_button_c(ui, pal, "Empty Trash…").clicked() {
                    st.dialog = Some(Dialog::EmptyTrash);
                    st.dialog_error = None;
                }
            });
            ui.add_space(tokens::S2);
            for item in &db_items {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = tokens::S2;
                    let kind_label = if item.kind == "todo" { "To-do" } else { "Event" };
                    ui.label(RichText::new(format!("{kind_label}: {}", item.title)).size(tokens::TYPE_C_BODY.size).color(pal.secondary));
                    if components::ghost_button_c_wide(ui, pal, "Restore", tokens::TRASH_RESTORE_W).clicked() {
                        it.restore_db = Some((item.kind.clone(), item.id.clone()));
                    }
                    if components::danger_button_c(ui, pal, "Delete forever…").clicked() {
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
            ui.add_space(tokens::S5);
            ui.label(
                RichText::new("Trash is empty")
                    .size(tokens::TYPE_C_TITLE.size)
                    .strong()
                    .color(pal.text),
            );
            ui.add_space(tokens::S2);
            ui.label(
                RichText::new(
                    "Notes and folders you delete land here first, so nothing is lost by accident.",
                )
                .size(tokens::TYPE_C_BODY.size)
                .color(pal.secondary),
            );
            ui.add_space(tokens::S4);
            if components::secondary_button_c(ui, pal, "Back to notes").clicked() {
                st.show_trash = false;
            }
            return;
        }
        let today = today_days();
        egui::ScrollArea::vertical()
            .id_salt("all_notes_trash")
            .auto_shrink([false, false])
            .show_rows(ui, tokens::COMPACT_ROW_H, entries.len(), |ui, range| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for (name, is_folder) in &entries[range] {
                    let (rect, resp) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width(), tokens::COMPACT_ROW_H),
                        Sense::hover(),
                    );
                    let t = crate::motion::hover_t(ui, resp.id, resp.hovered());
                    if t > 0.0 {
                        ui.painter().rect_filled(
                            rect,
                            tokens::COMPACT_RADIUS,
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
                    let buttons_w = tokens::TRASH_RESTORE_W + tokens::S2 + tokens::TRASH_DELETE_W + tokens::S2;
                    let name_avail =
                        (rect.width() - tokens::S8 - buttons_w - 120.0).max(60.0);
                    let mut job = egui::text::LayoutJob::default();
                    job.append(
                        &display,
                        0.0,
                        egui::TextFormat {
                            font_id: tokens::TYPE_C_BODY.font_id(),
                            line_height: Some(tokens::TYPE_C_BODY.line_height),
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
                            rect.center().y - tokens::TYPE_C_BODY.line_height / 2.0,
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
                            tokens::TYPE_C_META.font_id(),
                            pal.muted,
                        );
                    }
                    let restore_rect = Rect::from_min_size(
                        egui::pos2(
                            rect.right() - buttons_w + tokens::S2,
                            rect.center().y - tokens::COMPACT_CONTROL_H / 2.0,
                        ),
                        egui::vec2(tokens::TRASH_RESTORE_W, tokens::COMPACT_CONTROL_H),
                    );
                    let forever_rect = Rect::from_min_size(
                        egui::pos2(
                            restore_rect.right() + tokens::S2,
                            restore_rect.top(),
                        ),
                        egui::vec2(tokens::TRASH_DELETE_W, tokens::COMPACT_CONTROL_H),
                    );
                    let name_owned = name.clone();
                    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(restore_rect), |ui| {
                        if components::ghost_button_c_wide(ui, pal, "Restore", tokens::TRASH_RESTORE_W).clicked() {
                            it.restore_trash = Some(name_owned.clone());
                        }
                    });
                    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(forever_rect), |ui| {
                        if components::danger_button_c(ui, pal, "Delete forever…").clicked() {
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
            .fixed_size(egui::vec2(tokens::DIALOG_W, 0.0))
            .frame(egui::Frame::none())
            .open(&mut open)
            .show(ui.ctx(), |ui| {
                ui.set_opacity(fade);
                crate::popup::popup_frame(ui, pal, egui::Margin::same(tokens::S6), |ui, pal| {
                ui.label(
                    RichText::new(title)
                        .size(tokens::TYPE_C_TITLE.size)
                        .strong()
                        .color(pal.text),
                );
                ui.add_space(tokens::S2);
                ui.label(
                    RichText::new(body)
                        .size(tokens::TYPE_C_BODY.size)
                        .color(pal.secondary),
                );
                if has_input {
                    ui.add_space(tokens::S4);
                    if let Some(Dialog::NewFolder { buf, .. } | Dialog::Rename { buf, .. }) =
                        &mut st.dialog
                    {
                        let resp =
                            components::text_input_c(ui, pal, buf, "Name", f32::INFINITY);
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
                            .size(tokens::TYPE_C_BODY.size)
                            .color(pal.error),
                    );
                }
                ui.add_space(tokens::S4);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = tokens::S2;
                    if components::secondary_button_c(ui, pal, "Cancel").clicked() {
                        close = true;
                    }
                    ui.with_layout(
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            let clicked = if danger {
                                components::danger_button_c(ui, pal, submit_label).clicked()
                            } else {
                                components::primary_button_c(ui, pal, submit_label).clicked()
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
                // Stay where the folder was made so the new
                // folder shows as an item, selected.
                st.selected = Some(Item::Folder(created.clone()));
                st.view_dirty = true;
                Ok(Some(format!("Folder “{created}” created.")))
            }
            Dialog::Rename { rel, buf, .. } => {
                let new_rel = self.vault_rename_entry(rel, buf)?;
                // Current folder / selection follow a rename.
                let remap = |s: &str| -> Option<String> {
                    if s == rel {
                        Some(new_rel.clone())
                    } else {
                        s.strip_prefix(&format!("{rel}/"))
                            .map(|rest| format!("{new_rel}/{rest}"))
                    }
                };
                if let Some(n) = remap(&st.current_folder.clone()) {
                    st.current_folder = n;
                }
                if let Some(sel) = st.selected.clone() {
                    if let Some(n) = remap(sel.rel()) {
                        st.selected = Some(match sel {
                            Item::Folder(_) => Item::Folder(n),
                            Item::Note(_) => Item::Note(n),
                        });
                    }
                }
                st.index_stale = true;
                st.view_dirty = true;
                Ok(Some(format!("Renamed to “{}”.", stem_of(&new_rel))))
            }
            Dialog::DeleteNote { rel } => {
                let msg = self.vault_delete(rel);
                if st.selected.as_ref().is_some_and(|sel| sel.rel() == rel) {
                    st.selected = None;
                }
                st.index_stale = true;
                st.view_dirty = true;
                Ok(Some(msg))
            }
            Dialog::DeleteFolder { rel } => {
                let msg = self.vault_delete(rel);
                if st.current_folder == *rel
                    || st.current_folder.starts_with(&format!("{rel}/"))
                {
                    // Back to the deleted folder's parent.
                    st.current_folder = folder_of(rel).to_string();
                }
                if st.selected.as_ref().is_some_and(|sel| {
                    sel.rel() == rel || sel.rel().starts_with(&format!("{rel}/"))
                }) {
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
        if let Some((rel, dest)) = it.move_item {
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
                let was_folder = st.folders.iter().any(|f| f == &rel);
                let (msg, new_rel) = self.vault_move(&rel, &dest);
                if let Some(new_rel) = new_rel {
                    // Current folder follows a moved folder.
                    if st.current_folder == rel
                        || st.current_folder.starts_with(&format!("{rel}/"))
                    {
                        st.current_folder = format!(
                            "{new_rel}{}",
                            &st.current_folder[rel.len()..]
                        );
                    }
                    st.selected = Some(if was_folder {
                        Item::Folder(new_rel)
                    } else {
                        Item::Note(new_rel)
                    });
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
            // New notes land in the open folder (Folders
            // view) or the vault root (All notes view).
            let folder = match st.view_mode {
                NotesView::Folders => st.current_folder.clone(),
                NotesView::All => String::new(),
            };
            self.vault_new_note(&folder);
        }
        if let Some(rel) = it.open_note {
            self.open_view(TabView::Note(rel));
        }
    }
}

fn column_widths(total: f32) -> (f32, f32, f32) {
    let edited_w = tokens::TABLE_EDITED_W.min(total * 0.3);
    let folder_w = (total * 0.28).clamp(tokens::TABLE_FOLDER_MIN_W, tokens::TABLE_FOLDER_MAX_W);
    let name_w = (total - folder_w - edited_w).max(tokens::TABLE_NAME_MIN_W);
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
    ui.add_space(tokens::S5);
    ui.label(
        RichText::new(title)
            .size(tokens::TYPE_C_TITLE.size)
            .strong()
            .color(pal.text),
    );
    ui.add_space(tokens::S2);
    ui.label(
        RichText::new(body)
            .size(tokens::TYPE_C_BODY.size)
            .color(pal.secondary),
    );
    if let Some(label) = button {
        ui.add_space(tokens::S4);
        if components::primary_button_c(ui, pal, label).clicked() {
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
            ctime: mtime + 1000,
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

    fn folder_rows(rows: &[NoteRow]) -> Vec<FolderRow> {
        ["Projects", "Projects/Archive", "Skills"]
            .iter()
            .map(|rel| {
                let prefix = format!("{rel}/");
                let inside: Vec<&NoteRow> = rows
                    .iter()
                    .filter(|r| r.folder == *rel || r.folder.starts_with(&prefix))
                    .collect();
                FolderRow {
                    rel: rel.to_string(),
                    name: stem_of(rel).to_string(),
                    parent: folder_of(rel).to_string(),
                    count: inside.len(),
                    mtime: inside.iter().map(|r| r.mtime).max().unwrap_or(0),
                    ctime: inside.iter().map(|r| r.ctime).min().unwrap_or(0),
                }
            })
            .collect()
    }

    fn rels(items: &[Item]) -> Vec<String> {
        items
            .iter()
            .map(|i| match i {
                Item::Folder(rel) => format!("folder:{rel}"),
                Item::Note(rel) => rel.clone(),
            })
            .collect()
    }

    #[test]
    fn folders_view_root_and_opened_folder() {
        let rows = sample();
        let folders = folder_rows(&rows);
        // Root: top-level folders first (with counts), then
        // root notes. Subfolders do not leak to the root.
        let root = view_items(
            &rows, &folders, NotesView::Folders, "", None, "", SortCol::Name, true,
        );
        assert_eq!(
            rels(&root),
            vec!["folder:Projects", "folder:Skills", "Ideas.md"]
        );
        // Opened folder: its subfolders + its direct notes.
        let opened = view_items(
            &rows,
            &folders,
            NotesView::Folders,
            "Projects",
            None,
            "",
            SortCol::Name,
            true,
        );
        assert_eq!(
            rels(&opened),
            vec!["folder:Projects/Archive", "Projects/Billing UI.md"]
        );
        // Counts are recursive.
        assert_eq!(folders[0].count, 2);
        assert_eq!(folders[1].count, 1);
    }

    #[test]
    fn all_notes_view_every_note_no_folders() {
        let rows = sample();
        let folders = folder_rows(&rows);
        let all = view_items(
            &rows, &folders, NotesView::All, "Projects", None, "", SortCol::Name, true,
        );
        assert_eq!(all.len(), 4);
        assert!(all.iter().all(|i| !i.is_folder()));
    }

    #[test]
    fn search_scopes_to_open_folder_and_matches_folder_names() {
        let rows = sample();
        let folders = folder_rows(&rows);
        let mut search = HashMap::new();
        search.insert("Projects/Billing UI.md".to_string(), "line".to_string());
        search.insert("Skills/Figma.md".to_string(), "line".to_string());
        // In Projects, the Skills hit is out of scope.
        let scoped = view_items(
            &rows,
            &folders,
            NotesView::Folders,
            "Projects",
            Some(&search),
            "billing",
            SortCol::Name,
            true,
        );
        assert_eq!(rels(&scoped), vec!["Projects/Billing UI.md"]);
        // A folder whose name matches shows as a jump target.
        let jump = view_items(
            &rows,
            &folders,
            NotesView::Folders,
            "",
            Some(&search),
            "skills",
            SortCol::Name,
            true,
        );
        assert_eq!(
            rels(&jump),
            vec!["folder:Skills", "Projects/Billing UI.md", "Skills/Figma.md"]
        );
        // All notes searches everywhere.
        let everywhere = view_items(
            &rows,
            &folders,
            NotesView::All,
            "",
            Some(&search),
            "x",
            SortCol::Name,
            true,
        );
        assert_eq!(everywhere.len(), 2);
    }

    #[test]
    fn sort_columns_both_directions() {
        let rows = sample();
        let folders = folder_rows(&rows);
        let names = |sort: SortCol, asc: bool| {
            view_items(&rows, &folders, NotesView::All, "", None, "", sort, asc)
                .iter()
                .map(|i| stem_of(i.rel()).to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(names(SortCol::Name, true)[0], "Billing UI");
        assert_eq!(names(SortCol::Name, false)[0], "Old pitch");
        assert_eq!(names(SortCol::Edited, false)[0], "Figma");
        assert_eq!(names(SortCol::Edited, true)[0], "Billing UI");
        // Created follows ctime (mtime + 1000 in the sample).
        assert_eq!(names(SortCol::Created, false)[0], "Figma");
        assert_eq!(names(SortCol::Created, true)[0], "Billing UI");
        // Folder: root first ascending, then Projects, Skills.
        assert_eq!(names(SortCol::Folder, true)[0], "Ideas");
        assert_eq!(names(SortCol::Folder, false)[0], "Figma");
        // Folders stay first even when sorting descending.
        let root = view_items(
            &rows, &folders, NotesView::Folders, "", None, "", SortCol::Name, false,
        );
        assert!(root[0].is_folder() && root[1].is_folder());
    }

    #[test]
    fn breadcrumb_path_segments() {
        assert_eq!(breadcrumb(""), vec![(String::new(), "Vault root".to_string())]);
        assert_eq!(
            breadcrumb("Projects/Archive"),
            vec![
                (String::new(), "Vault root".to_string()),
                ("Projects".to_string(), "Projects".to_string()),
                ("Projects/Archive".to_string(), "Archive".to_string()),
            ]
        );
    }

    #[test]
    fn grid_columns_fit_width() {
        // 112px cells, 8px gaps: n cells need n*112+(n-1)*8.
        assert_eq!(grid_columns(100.0, 8.0), 1);
        assert_eq!(grid_columns(232.0, 8.0), 2);
        assert_eq!(grid_columns(805.0, 8.0), 6);
        assert_eq!(grid_columns(1200.0, 8.0), 10);
    }

    #[test]
    fn view_layout_sort_names_round_trip() {
        for view in [NotesView::Folders, NotesView::All] {
            assert_eq!(NotesView::from_name(view.name()), Some(view));
        }
        for layout in [NotesLayout::Grid, NotesLayout::List, NotesLayout::Table] {
            assert_eq!(NotesLayout::from_name(layout.name()), Some(layout));
        }
        for col in [
            SortCol::Name,
            SortCol::Folder,
            SortCol::Edited,
            SortCol::Created,
        ] {
            assert_eq!(SortCol::from_name(col.name()), Some(col));
        }
        assert_eq!(NotesView::from_name("chips"), None);
    }

    #[test]
    fn counts_match_recursive_contents() {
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
