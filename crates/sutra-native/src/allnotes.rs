//! All notes page — Anytype object model (2026-12-31).
//!
//! Everything is an object (a note), linked to other
//! objects with `[[wikilinks]]`. There are **no folders in
//! this UI**: no folder items, chips, breadcrumb or
//! file-manager icon grid (waa rejected the Finder grid —
//! "looks like file manager thats not what i ment").
//! Folders on disk are untouched storage; a folder name may
//! appear only as a small collection/tag label on an
//! object, never as navigation. Frontmatter `tags:` win
//! when present.
//!
//! Views: **Gallery** (dark cards — icon+label header,
//! cover on top, title, preview, tag pills, link/date
//! meta, ⋮), **List** (Integrations style — icon tile
//! left, title, one-line muted description, chevron
//! right, two columns when wide) and **Table** (name,
//! collection, links, edited). Tabs: All / Pinned /
//! Recent / Unlinked, with search, sort and the view
//! switcher in one compact toolbar. Click opens the
//! object; Ctrl+click multi-selects. Relations come from
//! the existing wikilinks/backlinks (graph.rs parsing);
//! the ⋮ menu's "Links & backlinks" is the object detail.
//!
//! Fast with 2,000 objects: the index (names, times, tags,
//! links) rebuilds only on entry / tree change / own ops,
//! search runs off-thread debounced, and every layout is
//! virtualised — only visible objects paint. Hover, focus
//! and selection change colour only; every slot (cover,
//! pin, ⋮, chevron, tag pills) is reserved in advance so
//! nothing shifts.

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

/// Which objects the tab pill shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObjectTab {
    All,
    Pinned,
    Recent,
    Unlinked,
}

impl ObjectTab {
    pub fn name(self) -> &'static str {
        match self {
            ObjectTab::All => "all",
            ObjectTab::Pinned => "pinned",
            ObjectTab::Recent => "recent",
            ObjectTab::Unlinked => "unlinked",
        }
    }
    pub fn from_name(s: &str) -> Option<ObjectTab> {
        match s {
            "all" => Some(ObjectTab::All),
            "pinned" => Some(ObjectTab::Pinned),
            "recent" => Some(ObjectTab::Recent),
            "unlinked" => Some(ObjectTab::Unlinked),
            // The old Folders view is gone; a saved "folders"
            // choice lands on All objects.
            "folders" => Some(ObjectTab::All),
            _ => None,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            ObjectTab::All => "All",
            ObjectTab::Pinned => "Pinned",
            ObjectTab::Recent => "Recent",
            ObjectTab::Unlinked => "Unlinked",
        }
    }
}

/// Gallery / List / Table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotesLayout {
    Gallery,
    List,
    Table,
}

impl NotesLayout {
    pub fn name(self) -> &'static str {
        match self {
            NotesLayout::Gallery => "gallery",
            NotesLayout::List => "list",
            NotesLayout::Table => "table",
        }
    }
    pub fn from_name(s: &str) -> Option<NotesLayout> {
        match s {
            // "grid" was the rejected Finder grid; it now
            // means the object gallery.
            "gallery" | "grid" => Some(NotesLayout::Gallery),
            "list" => Some(NotesLayout::List),
            "table" => Some(NotesLayout::Table),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortCol {
    Name,
    Edited,
    Created,
    Links,
}

impl SortCol {
    pub fn name(self) -> &'static str {
        match self {
            SortCol::Name => "name",
            SortCol::Edited => "edited",
            SortCol::Created => "created",
            SortCol::Links => "links",
        }
    }
    pub fn from_name(s: &str) -> Option<SortCol> {
        match s {
            "name" => Some(SortCol::Name),
            "edited" => Some(SortCol::Edited),
            "created" => Some(SortCol::Created),
            "links" => Some(SortCol::Links),
            // Folder sort went with the folder UI.
            "folder" => Some(SortCol::Name),
            _ => None,
        }
    }
    /// Toolbar label, direction included.
    pub fn label(self, asc: bool) -> &'static str {
        match (self, asc) {
            (SortCol::Name, true) => "Name A–Z",
            (SortCol::Name, false) => "Name Z–A",
            (SortCol::Edited, true) => "Edited oldest",
            (SortCol::Edited, false) => "Edited newest",
            (SortCol::Created, true) => "Created oldest",
            (SortCol::Created, false) => "Created newest",
            (SortCol::Links, true) => "Links fewest",
            (SortCol::Links, false) => "Links most",
        }
    }
    /// Default direction when first picked: names A–Z,
    /// dates and link counts newest/most first.
    pub fn default_asc(self) -> bool {
        matches!(self, SortCol::Name)
    }
}

/// One object (note) in the index.
#[derive(Clone, Debug, Default)]
pub struct NoteRow {
    pub rel: String,
    pub name: String,
    /// Vault-relative folder on disk, "" for the root.
    /// Storage only — shown at most as a collection label.
    pub folder: String,
    /// File mtime, Unix seconds (0 when unknown).
    pub mtime: i64,
    /// File birth time, Unix seconds (falls back to mtime).
    pub ctime: i64,
    /// Frontmatter `tags:` (read-only).
    pub tags: Vec<String>,
    /// Resolved outgoing `[[wikilink]]` / .md link targets.
    pub links: Vec<String>,
    /// Objects that link to this one.
    pub backlinks: Vec<String>,
}

impl NoteRow {
    /// Distinct linked objects, both directions.
    pub fn link_count(&self) -> usize {
        let mut seen: HashSet<&str> = HashSet::new();
        for rel in self.links.iter().chain(self.backlinks.iter()) {
            if rel != &self.rel {
                seen.insert(rel.as_str());
            }
        }
        seen.len()
    }

    /// Small derived label for the card header: first tag,
    /// else the folder-as-collection name, else the type.
    pub fn collection_label(&self) -> String {
        if let Some(tag) = self.tags.first() {
            return tag.clone();
        }
        if self.folder.is_empty() {
            "Note".to_string()
        } else {
            stem_of(&self.folder).to_string()
        }
    }

    /// Tag pills: frontmatter tags, else the folder as one
    /// collection tag, else the object type.
    pub fn tag_labels(&self) -> Vec<String> {
        if !self.tags.is_empty() {
            return self.tags.clone();
        }
        vec![self.collection_label()]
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

/// Collect every object from the vault tree, wherever it
/// sits on disk. Folders themselves are not objects here.
pub fn collect_index(entries: &[VaultEntry]) -> Vec<NoteRow> {
    fn walk(entries: &[VaultEntry], notes: &mut Vec<NoteRow>) {
        for e in entries {
            match e {
                VaultEntry::Folder { children, .. } => walk(children, notes),
                VaultEntry::Note { name, rel_path } => notes.push(NoteRow {
                    rel: rel_path.clone(),
                    name: name.clone(),
                    folder: folder_of(rel_path).to_string(),
                    ..Default::default()
                }),
            }
        }
    }
    let mut notes = Vec::new();
    walk(entries, &mut notes);
    notes
}

/// Fill tags + relations from note texts (rel -> text),
/// reusing the graph's wikilink parsing/resolution so the
/// gallery, the graph and the editor agree on what a link
/// is. Missing targets are not objects, so they do not
/// count as links here.
pub fn build_relations(rows: &mut [NoteRow], texts: &HashMap<String, String>) {
    let rels: Vec<String> = rows.iter().map(|r| r.rel.clone()).collect();
    let note_set: HashSet<String> = rels.iter().cloned().collect();
    let mut backlinks: HashMap<String, Vec<String>> = HashMap::new();
    for row in rows.iter_mut() {
        row.links.clear();
        row.backlinks.clear();
        let Some(text) = texts.get(&row.rel) else {
            continue;
        };
        row.tags = crate::note_meta::parse_meta(text).tags;
        let (wiki, md) = crate::graph::parse_link_targets(text);
        let mut targets: Vec<String> = Vec::new();
        for target in wiki {
            if let Some(to) = crate::graph::resolve_wiki_target(&target, &rels, &row.rel) {
                if to != row.rel && !targets.contains(&to) {
                    targets.push(to);
                }
            }
        }
        for dest in md {
            if let Some(to) = crate::graph::resolve_md_dest(&dest, &row.rel, &note_set) {
                if to != row.rel && !targets.contains(&to) {
                    targets.push(to);
                }
            }
        }
        targets.sort_by_key(|r| stem_of(r).to_lowercase());
        for to in &targets {
            backlinks
                .entry(to.clone())
                .or_default()
                .push(row.rel.clone());
        }
        row.links = targets;
    }
    for row in rows.iter_mut() {
        if let Some(mut from) = backlinks.remove(&row.rel) {
            from.sort_by_key(|r| stem_of(r).to_lowercase());
            from.dedup();
            row.backlinks = from;
        }
    }
}

/// Recent = opened recently (recents list) or edited in
/// the last 30 days.
pub const RECENT_WINDOW_SECS: i64 = 30 * 86_400;

/// The objects one tab shows, in the chosen sort order.
/// `recents` are rel paths, most recent first.
#[allow(clippy::too_many_arguments)]
pub fn view_items(
    rows: &[NoteRow],
    tab: ObjectTab,
    pinned: &HashSet<String>,
    recents: &[String],
    search: Option<&HashMap<String, String>>,
    sort: SortCol,
    asc: bool,
    now_secs: i64,
) -> Vec<String> {
    let recent_set: HashSet<&str> = recents.iter().map(|r| r.as_str()).collect();
    let mut items: Vec<&NoteRow> = rows
        .iter()
        .filter(|r| match tab {
            ObjectTab::All => true,
            ObjectTab::Pinned => pinned.contains(&r.rel),
            ObjectTab::Recent => {
                recent_set.contains(r.rel.as_str())
                    || (r.mtime > 0 && now_secs - r.mtime <= RECENT_WINDOW_SECS)
            }
            ObjectTab::Unlinked => r.link_count() == 0,
        })
        .filter(|r| search.is_none_or(|s| s.contains_key(&r.rel)))
        .collect();
    items.sort_by(|a, b| {
        let ord = match sort {
            SortCol::Name => a
                .name
                .to_lowercase()
                .cmp(&b.name.to_lowercase())
                .then_with(|| a.rel.to_lowercase().cmp(&b.rel.to_lowercase())),
            SortCol::Edited => a
                .mtime
                .cmp(&b.mtime)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())),
            SortCol::Created => a
                .ctime
                .cmp(&b.ctime)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())),
            SortCol::Links => a
                .link_count()
                .cmp(&b.link_count())
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())),
        };
        if asc { ord } else { ord.reverse() }
    });
    items.into_iter().map(|r| r.rel.clone()).collect()
}

/// Gallery columns for a content width: cards aim for
/// OBJECT_CARD_TARGET_W and stretch equally to fill.
pub fn gallery_columns(avail: f32) -> usize {
    let gap = tokens::OBJECT_CARD_GAP;
    (((avail + gap) / (tokens::OBJECT_CARD_TARGET_W + gap)).floor() as usize).max(1)
}

/// Move a selection index by `delta`, clamped (no wrap).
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
/// (BS first) with the AD date in the tooltip.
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

pub(crate) fn today_days() -> i64 {
    let t = today_ad();
    crate::schedule::days_from_civil(t.year, t.month, t.day)
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub(crate) fn links_label(count: usize) -> String {
    match count {
        0 => "No links".to_string(),
        1 => "1 link".to_string(),
        n => format!("{n} links"),
    }
}

// ---------------------------------------------------------------------------
// State
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
enum Dialog {
    Rename { rel: String, buf: String },
    DeleteNote { rel: String },
    DeleteForever { name: String },
    EmptyTrash,
    DeleteMany { rels: Vec<String> },
    DeleteDbForever { kind: String, id: String, title: String },
    /// Object detail: outgoing links + backlinks.
    Relations { rel: String },
}

type SearchMsg = (u64, String, Vec<(String, String)>, f64);

pub struct AllNotesState {
    // Index cache
    rows: Vec<NoteRow>,
    row_index: HashMap<String, usize>,
    index_fingerprint: u64,
    index_root: Option<std::path::PathBuf>,
    pub(crate) index_stale: bool,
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
    // Tab / layout / sort (remembered in ui.layout)
    pub tab: ObjectTab,
    /// Home collection card filter (overhaul Pass 1): only
    /// objects carrying one of these tag/collection labels
    /// show (a bucket like Daily may span daily+journal).
    /// Cleared from the toolbar chip; not persisted.
    pub collection_filter: Option<Vec<String>>,
    /// Display name for the active collection filter.
    pub collection_label: Option<String>,
    pub layout: NotesLayout,
    pub sort_col: SortCol,
    pub sort_asc: bool,
    selected: Option<String>,
    /// Multi-select (Ctrl+click): delete together.
    checked: HashSet<String>,
    scroll_to_selected: bool,
    list_offset: f32,
    list_h: f32,
    /// Geometry of the last render, for keyboard paging.
    grid_cols: usize,
    item_row_h: f32,
    view_cache: Vec<String>,
    view_dirty: bool,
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
            tab: ObjectTab::All,
            collection_filter: None,
            collection_label: None,
            layout: NotesLayout::Gallery,
            sort_col: SortCol::Edited,
            sort_asc: false,
            selected: None,
            checked: HashSet::new(),
            scroll_to_selected: false,
            list_offset: 0.0,
            list_h: 0.0,
            grid_cols: 1,
            item_row_h: tokens::OBJECT_CARD_H,
            view_cache: Vec::new(),
            view_dirty: true,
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
        // QA hooks (dev only): prefill tab / layout /
        // search / Trash for screenshots.
        if let Ok(q) = std::env::var("SUTRA_QA_ALLNOTES_QUERY") {
            st.query = q;
        }
        if std::env::var("SUTRA_QA_ALLNOTES_TRASH").as_deref() == Ok("1") {
            st.show_trash = true;
        }
        if let Ok(v) = std::env::var("SUTRA_QA_ALLNOTES_VIEW") {
            if let Some(tab) = ObjectTab::from_name(&v) {
                st.tab = tab;
            }
        }
        if let Ok(v) = std::env::var("SUTRA_QA_ALLNOTES_LAYOUT") {
            if let Some(layout) = NotesLayout::from_name(&v) {
                st.layout = layout;
            }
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
        let mut rows = collect_index(&app.vault_tree);
        if let Some(vault) = &app.vault {
            let mut texts: HashMap<String, String> = HashMap::new();
            for row in &mut rows {
                let path = vault.abs_path(&row.rel);
                let meta = std::fs::metadata(&path).ok();
                let secs = |t: Option<SystemTime>| {
                    t.and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                        .map(|d| d.as_secs() as i64)
                        .unwrap_or(0)
                };
                row.mtime = secs(meta.as_ref().and_then(|m| m.modified().ok()));
                let ctime = secs(meta.as_ref().and_then(|m| m.created().ok()));
                row.ctime = if ctime > 0 { ctime } else { row.mtime };
                if let Ok(text) = std::fs::read_to_string(&path) {
                    texts.insert(row.rel.clone(), text);
                }
            }
            build_relations(&mut rows, &texts);
            self.index_root = Some(vault.root.clone());
        } else {
            self.index_root = None;
        }
        self.row_index = rows
            .iter()
            .enumerate()
            .map(|(i, r)| (r.rel.clone(), i))
            .collect();
        self.rows = rows;
        self.index_stale = false;
        self.view_dirty = true;
        self.index_ms = start.elapsed().as_secs_f64() * 1000.0;
        if let Some(sel) = &self.selected {
            if !self.row_index.contains_key(sel) {
                self.selected = None;
            }
        }
        self.checked.retain(|rel| self.row_index.contains_key(rel));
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

    fn refresh_view(&mut self, pinned: &HashSet<String>, recents: &[String]) {
        if self.view_dirty {
            let mut items = view_items(
                &self.rows,
                self.tab,
                pinned,
                recents,
                self.search_results.as_ref(),
                self.sort_col,
                self.sort_asc,
                now_secs(),
            );
            if let Some(labels) = &self.collection_filter {
                let labels: Vec<String> =
                    labels.iter().map(|l| l.to_lowercase()).collect();
                items.retain(|rel| {
                    self.row(rel).is_some_and(|r| {
                        r.tag_labels().iter().any(|t| {
                            labels.contains(&t.to_lowercase())
                        })
                    })
                });
            }
            self.view_cache = items;
            self.view_dirty = false;
        }
    }

    fn row(&self, rel: &str) -> Option<&NoteRow> {
        self.row_index.get(rel).map(|&i| &self.rows[i])
    }
}

#[derive(Default)]
struct Intents {
    open_note: Option<String>,
    change_icon: Option<String>,
    duplicate: Option<String>,
    export: Option<String>,
    local_graph: Option<String>,
    restore_db: Option<(String, String)>,
    new_note: bool,
    pin_toggle: Option<String>,
    restore_trash: Option<String>,
    refresh: bool,
}

// ---------------------------------------------------------------------------
// View
// ---------------------------------------------------------------------------

impl SutraApp {
    /// The shared object index (rows with tags/links/mtimes),
    /// rebuilt only when the vault tree changed — the same
    /// index All notes uses, so Home collections and the
    /// middle column agree with the gallery. Cloned out so
    /// callers can paint while holding `&mut self`.
    pub fn object_index(&mut self) -> Vec<NoteRow> {
        let mut st = std::mem::take(&mut self.all_notes);
        let fp = AllNotesState::fingerprint(self);
        if st.index_stale || fp != st.index_fingerprint {
            st.index_fingerprint = fp;
            st.rebuild_index(self);
        }
        let rows = st.rows.clone();
        self.all_notes = st;
        rows
    }

    /// Home collection card click: All notes filtered to
    /// one tag/collection label (overhaul Pass 1).
    pub fn open_collection(&mut self, label: &str, labels: &[String]) {
        self.all_notes.collection_filter = Some(labels.to_vec());
        self.all_notes.collection_label = Some(label.to_string());
        self.all_notes.tab = ObjectTab::All;
        self.all_notes.view_dirty = true;
        self.open_view(TabView::AllNotes);
    }

    /// Home Pinned/Recent/Unlinked card click.
    pub fn open_objects_tab(&mut self, tab: ObjectTab) {
        self.all_notes.collection_filter = None;
        self.all_notes.collection_label = None;
        self.all_notes.tab = tab;
        self.all_notes.view_dirty = true;
        self.open_view(TabView::AllNotes);
    }

    pub fn all_notes_view(&mut self, ui: &mut egui::Ui) {
        // Page margin floor: left and right equal, at least
        // PAGE_MARGIN_MIN. The centre-margin slider may
        // widen it, never narrow this page under the floor.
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
        ui.spacing_mut().item_spacing.y = 0.0;
        let pal = self.pal();
        let mut st = std::mem::take(&mut self.all_notes);
        let mut it = Intents::default();

        // Index: rebuild on entry, on tree change, after
        // own ops. Entry rescans the vault so objects added
        // or edited outside LifeOS show fresh.
        if !st.was_active && self.vault.is_some() {
            self.rescan_vault();
        }
        let fp = AllNotesState::fingerprint(self);
        if !st.was_active || st.index_stale || fp != st.index_fingerprint {
            st.index_fingerprint = fp;
            st.rebuild_index(self);
        }
        st.was_active = true;

        let pinned: HashSet<String> = self.widgets.pinned.iter().cloned().collect();
        let recents: Vec<String> = self
            .recents
            .iter()
            .filter_map(|r| r.strip_prefix("note:").map(|s| s.to_string()))
            .collect();

        self.all_notes_poll_search(ui, &mut st);
        self.all_notes_keyboard(ui, &mut st, &mut it);
        st.refresh_view(&pinned, &recents);

        let total = st.rows.len();
        let shown = st.view_cache.len();
        let has_vault = self.vault.is_some();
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
        } else if searching || st.collection_filter.is_some() {
            format!("{shown} of {total} objects")
        } else {
            match st.tab {
                ObjectTab::All => {
                    if total == 1 {
                        "1 object".to_string()
                    } else {
                        format!("{total} objects")
                    }
                }
                ObjectTab::Pinned => format!("{shown} pinned objects"),
                ObjectTab::Recent => format!("{shown} recent objects"),
                ObjectTab::Unlinked => format!("{shown} unlinked objects"),
            }
        };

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
                    if components::secondary_button_c(ui, &pal, "Back to objects").clicked() {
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
            self.all_notes_toolbar(ui, &pal, &mut st, &mut it, &subtitle);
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
                "object toolbar h{} top {} margin {}",
                (ui.cursor().min.y - header_top - tokens::S1) as i32,
                tokens::PAGE_TOP as i32,
                tokens::PAGE_MARGIN_MIN as i32
            ),
            egui::Rect::from_min_max(
                egui::pos2(ui.cursor().min.x, header_top),
                ui.cursor().min + egui::vec2(ui.available_width(), 0.0),
            ),
        );

        // Message banner (restored, duplicated, …)
        if let Some(msg) = st.message.clone() {
            ui.add_space(tokens::S2);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = tokens::S2;
                let (bar, _) = ui.allocate_exact_size(
                    egui::vec2(tokens::ACCENT_BAR_W, tokens::COMPACT_ROW_H),
                    Sense::hover(),
                );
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
                RichText::new("Open or create a vault to see your objects here.")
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

        // Multi-select toolbar
        if !st.checked.is_empty() {
            ui.add_space(tokens::S2);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = tokens::S2;
                ui.label(
                    RichText::new(format!("{} selected", st.checked.len()))
                        .size(tokens::TYPE_C_BODY.size)
                        .color(pal.text),
                );
                let checked: Vec<String> = st.checked.iter().cloned().collect();
                if components::danger_button_c(ui, &pal, "Delete selected…").clicked() {
                    st.dialog = Some(Dialog::DeleteMany { rels: checked });
                    st.dialog_error = None;
                }
                if components::ghost_button_c(ui, &pal, "Clear selection").clicked() {
                    st.checked.clear();
                }
            });
        }

        // Items / empty states. The count sits in the
        // toolbar tabs row, next to the tabs it counts.
        ui.add_space(tokens::TOOLBAR_CONTENT_GAP);
        st.refresh_view(&pinned, &recents);
        let items_h = ui.available_height().max(80.0);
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
                        NotesLayout::Gallery => {
                            self.all_notes_gallery(ui, &pal, &mut st, &mut it, &pinned)
                        }
                        NotesLayout::List => {
                            self.all_notes_list(ui, &pal, &mut st, &mut it, &pinned)
                        }
                        NotesLayout::Table => {
                            self.all_notes_table(ui, &pal, &mut st, &mut it, &pinned)
                        }
                    }
                }
            },
        );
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

    /// One compact toolbar block, two tidy 28px rows:
    /// title + search + New object + ⋮, then the object
    /// tabs with sort + view switcher on the right.
    fn all_notes_toolbar(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        st: &mut AllNotesState,
        it: &mut Intents,
        subtitle: &str,
    ) {
        let avail = ui.available_width();
        let label_w = |ui: &egui::Ui, label: &str, ty: tokens::TypeRole| {
            ui.fonts(|f| f.layout_no_wrap(label.to_string(), ty.font_id(), pal.text).size().x)
        };
        let title_w = label_w(ui, "All notes", tokens::TYPE_C_TITLE);
        let new_w = label_w(ui, "New object", tokens::TYPE_C_CONTROL)
            + 2.0 * tokens::COMPACT_PAD_X;
        let search_w = (avail
            - title_w
            - new_w
            - tokens::COMPACT_ICON_BTN
            - 3.0 * tokens::S2)
            .max(80.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = tokens::S2;
            ui.allocate_ui_with_layout(
                egui::vec2(title_w, tokens::COMPACT_CONTROL_H),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.label(
                        RichText::new("All notes")
                            .size(tokens::TYPE_C_TITLE.size)
                            .strong()
                            .color(pal.text),
                    );
                },
            );
            self.all_notes_search(ui, pal, st, search_w);
            if components::primary_button_c(ui, pal, "New object").clicked() {
                it.new_note = true;
            }
            components::more_menu_button(ui, pal, "More actions", |ui, pal| {
                if components::menu_item_c(ui, pal, Icon::Trash, "Trash").clicked() {
                    st.show_trash = true;
                    ui.close_menu();
                }
                if components::menu_item_c(ui, pal, Icon::Sync, "Refresh list").clicked() {
                    it.refresh = true;
                    ui.close_menu();
                }
            });
        });
        ui.add_space(tokens::S2);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = tokens::S2;
            let tabs = [
                ObjectTab::All,
                ObjectTab::Pinned,
                ObjectTab::Recent,
                ObjectTab::Unlinked,
            ];
            let selected = tabs.iter().position(|t| *t == st.tab).unwrap_or(0);
            let labels: Vec<&str> = tabs.iter().map(|t| t.label()).collect();
            if let Some(picked) = components::pill_switch_c(
                ui,
                pal,
                &labels,
                selected,
                tokens::OBJECT_TAB_PILL_W,
            ) {
                let tab = tabs[picked];
                if tab != st.tab {
                    st.tab = tab;
                    st.selected = None;
                    st.view_dirty = true;
                    if tab == ObjectTab::Recent {
                        st.sort_col = SortCol::Edited;
                        st.sort_asc = false;
                    }
                    self.layout_dirty = true;
                }
            }
            let count = if st.search_pending_query.is_some() {
                format!("{subtitle} · Searching…")
            } else {
                subtitle.to_string()
            };
            ui.label(
                RichText::new(count)
                    .size(tokens::TYPE_C_META.size)
                    .color(pal.muted),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = tokens::S2;
                // Right-to-left: view switch, then sort —
                // reading order is sort, then view.
                self.all_notes_layout_switch(ui, pal, st);
                self.all_notes_sort_menu(ui, pal, st, tokens::SORT_W);
            });
        });
        // Home collection filter (overhaul Pass 1): one
        // quiet row naming the filter, with its clear
        // action. Only present while filtered.
        if let Some(label) = st.collection_label.clone() {
            ui.add_space(tokens::S2);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = tokens::S2;
                ui.label(
                    RichText::new(format!("Collection: {label}"))
                        .size(tokens::TYPE_C_BODY.size)
                        .strong()
                        .color(pal.text),
                );
                if components::ghost_button_c(ui, pal, "Clear filter").clicked() {
                    st.collection_filter = None;
                    st.collection_label = None;
                    st.view_dirty = true;
                }
            });
        }
    }

    fn all_notes_search(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        st: &mut AllNotesState,
        width: f32,
    ) {
        let top_left = ui.cursor().min;
        let resp = components::text_input_c(ui, pal, &mut st.query, "Search objects…", width);
        st.search_focused = resp.has_focus();
        if !st.query.is_empty() {
            let clear_rect = Rect::from_min_size(
                egui::pos2(top_left.x + width - tokens::SEARCH_CLEAR_W, top_left.y),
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
                    Icon::Link,
                    &[(SortCol::Links, false), (SortCol::Links, true)],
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
                self.layout_dirty = true;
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
            NotesLayout::Gallery => 0,
            NotesLayout::List => 1,
            NotesLayout::Table => 2,
        };
        if let Some(picked) = components::icon_segmented_c(
            ui,
            pal,
            &[
                (Icon::LayoutGrid, "Gallery"),
                (Icon::List, "List"),
                (Icon::Table, "Table"),
            ],
            selected,
        ) {
            let layout = [NotesLayout::Gallery, NotesLayout::List, NotesLayout::Table][picked];
            if layout != st.layout {
                st.layout = layout;
                st.scroll_to_selected = st.selected.is_some();
                self.layout_dirty = true;
            }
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
        let (title, body, button): (String, String, Option<&str>) = if searching {
            (
                format!("No objects match “{}”", st.query.trim()),
                "Try a shorter search, or clear it to see every object.".to_string(),
                Some("Clear search"),
            )
        } else if total == 0 {
            (
                "No objects yet".to_string(),
                "Write your first object — it is a plain .md file in your vault, \
                 and [[links]] connect it to other objects."
                    .to_string(),
                Some("New object"),
            )
        } else {
            match st.tab {
                ObjectTab::Pinned => (
                    "Nothing pinned yet".to_string(),
                    "Pin an object from its ⋮ menu and it will live here.".to_string(),
                    None,
                ),
                ObjectTab::Recent => (
                    "Nothing recent".to_string(),
                    "Objects you open or edit will show up here.".to_string(),
                    None,
                ),
                ObjectTab::Unlinked => (
                    "Everything is linked".to_string(),
                    "Every object links to at least one other object.".to_string(),
                    None,
                ),
                ObjectTab::All => (
                    "No objects yet".to_string(),
                    "Write your first object.".to_string(),
                    Some("New object"),
                ),
            }
        };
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
            ui.add_space(tokens::S3);
            if components::primary_button_c(ui, pal, label).clicked() {
                if searching {
                    st.query.clear();
                } else {
                    it.new_note = true;
                }
            }
        }
    }

    /// Debounced off-thread search; stale generations drop.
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
                st.search_gen += 1;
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
        if ui.ctx().wants_keyboard_input() && !st.search_focused {
            return;
        }
        let cols = match st.layout {
            NotesLayout::Table => 1,
            _ => st.grid_cols.max(1) as i32,
        };
        let (down, up, left, right, page_down, page_up, home, end, enter, delete, esc) =
            ui.ctx().input_mut(|i| {
                (
                    i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                    i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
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
                st.checked.clear();
            }
            return;
        }
        let len = st.view_cache.len();
        if len == 0 {
            return;
        }
        let current = st
            .selected
            .as_ref()
            .and_then(|sel| st.view_cache.iter().position(|rel| rel == sel));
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
            if let Some(rel) = st
                .selected
                .clone()
                .or_else(|| st.view_cache.first().cloned())
            {
                it.open_note = Some(rel);
            }
        }
        if delete {
            if let Some(rel) = &st.selected {
                st.dialog = Some(Dialog::DeleteNote { rel: rel.clone() });
                st.dialog_error = None;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Layouts: Gallery / List / Table (all virtualised)
// ---------------------------------------------------------------------------

/// Paint one text run, truncated to `max_rows`, optionally
/// highlighting the search query. The slot is the caller's
/// reserved rect, so text never moves it.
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
    job.wrap.break_anywhere = false;
    let galley = ui.fonts(|f| f.layout_job(job));
    ui.painter().galley(pos, galley, color);
}

fn text_width(ui: &egui::Ui, text: &str, ty: tokens::TypeRole) -> f32 {
    ui.fonts(|f| {
        f.layout_no_wrap(text.to_string(), ty.font_id(), egui::Color32::WHITE)
            .size()
            .x
    })
}

/// Scroll area that keeps the keyboard selection in view.
fn items_scroll(st: &mut AllNotesState, row_h: f32, cols: usize) -> egui::ScrollArea {
    let mut area = egui::ScrollArea::vertical()
        .id_salt(("all_notes_items", st.layout.name()))
        .auto_shrink([false, false]);
    if st.scroll_to_selected {
        if let Some(sel) = &st.selected {
            if let Some(pos) = st.view_cache.iter().position(|rel| rel == sel) {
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

/// One object's menu, shared by right-click and the ⋮
/// button: open/pin first, relations, then edit actions,
/// destructive last.
fn object_menu(
    ui: &mut egui::Ui,
    pal: &Palette,
    st: &mut AllNotesState,
    it: &mut Intents,
    rel: &str,
    pinned: &HashSet<String>,
) {
    let rel = rel.to_string();
    let is_pinned = pinned.contains(&rel);
    if components::menu_item_c(ui, pal, Icon::Page, "Open").clicked() {
        it.open_note = Some(rel.clone());
        ui.close_menu();
    }
    if components::menu_item_c(ui, pal, Icon::Pin, if is_pinned { "Unpin" } else { "Pin" })
        .clicked()
    {
        it.pin_toggle = Some(rel.clone());
        ui.close_menu();
    }
    components::menu_divider(ui, pal);
    if components::menu_item_c(ui, pal, Icon::Link, "Links & backlinks").clicked() {
        st.dialog = Some(Dialog::Relations { rel: rel.clone() });
        st.dialog_error = None;
        ui.close_menu();
    }
    if components::menu_item_c(ui, pal, Icon::Share, "Local graph").clicked() {
        it.local_graph = Some(rel.clone());
        ui.close_menu();
    }
    components::menu_divider(ui, pal);
    if components::menu_item_c(ui, pal, Icon::Pencil, "Rename…").clicked() {
        st.dialog = Some(Dialog::Rename {
            rel: rel.clone(),
            buf: stem_of(&rel).to_string(),
        });
        st.dialog_focus = true;
        st.dialog_error = None;
        ui.close_menu();
    }
    if components::menu_item_c(ui, pal, Icon::CopyPlus, "Duplicate").clicked() {
        it.duplicate = Some(rel.clone());
        ui.close_menu();
    }
    if components::menu_item_c(ui, pal, Icon::Download, "Export a copy as .md").clicked() {
        it.export = Some(rel.clone());
        ui.close_menu();
    }
    if components::menu_item_c(
        ui,
        pal,
        Icon::ListChecks,
        "Select for delete (Ctrl+click)",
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

impl SutraApp {
    /// Shared object interaction: click opens the object,
    /// Ctrl+click multi-selects, right-click and the ⋮
    /// button open the same menu. Clicks on the ⋮ slot
    /// never open the object under it.
    fn object_interact(
        &mut self,
        ui: &egui::Ui,
        pal: &Palette,
        st: &mut AllNotesState,
        it: &mut Intents,
        rel: &str,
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
        if resp.clicked() && !on_menu {
            let ctrl = ui.input(|i| i.modifiers.ctrl || i.modifiers.command);
            st.selected = Some(rel.to_string());
            if ctrl {
                if !st.checked.remove(rel) {
                    st.checked.insert(rel.to_string());
                }
            } else {
                it.open_note = Some(rel.to_string());
            }
        }
        resp.context_menu(|ui| {
            object_menu(ui, pal, st, it, rel, pinned);
        });
    }

    /// The ⋮ button in its reserved slot; glyph shows on
    /// hover/selection/open, menu opens beside it clamped
    /// inside the window.
    fn object_menu_button(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        st: &mut AllNotesState,
        it: &mut Intents,
        rel: &str,
        pinned: &HashSet<String>,
        cell: Rect,
        menu_rect: Rect,
    ) {
        let pointer_in_cell = ui
            .ctx()
            .pointer_latest_pos()
            .is_some_and(|pos| cell.contains(pos));
        let paint = pointer_in_cell
            || st.selected.as_deref() == Some(rel)
            || st.checked.contains(rel);
        components::more_menu_button_at(
            ui,
            pal,
            menu_rect,
            rel,
            "More actions",
            paint,
            |ui, pal| {
                object_menu(ui, pal, st, it, rel, pinned);
            },
        );
    }

    fn paint_checked_badge(&self, ui: &egui::Ui, pal: &Palette, centre: egui::Pos2) {
        let badge = Rect::from_center_size(centre, egui::vec2(tokens::S4, tokens::S4));
        ui.painter()
            .rect_filled(badge, badge.width() / 2.0, pal.accent);
        icons::paint(ui.painter(), Icon::Check, badge.shrink(2.0), pal.bg);
    }

    /// Anytype card gallery: dark cards with an
    /// icon+label header, cover on top (the object's cover
    /// when set, else a warm gradient + its icon — never a
    /// grey box), title below, two-line preview, tag
    /// pills, and link/date meta. Fixed card height, equal
    /// widths, hover changes fill/stroke only.
    fn all_notes_gallery(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        st: &mut AllNotesState,
        it: &mut Intents,
        pinned: &HashSet<String>,
    ) {
        let gap = tokens::OBJECT_CARD_GAP;
        let avail = ui.available_width();
        let cols = gallery_columns(avail);
        let card_w = (avail - (cols - 1) as f32 * gap) / cols as f32;
        let card_h = tokens::OBJECT_CARD_H;
        let row_h = card_h + gap;
        st.grid_cols = cols;
        st.item_row_h = row_h;
        let items = st.view_cache.clone();
        let n_rows = items.len().div_ceil(cols);
        let query = st.query.trim().to_string();
        let searching = st.search_results.is_some();
        let today = today_days();
        let area = items_scroll(st, row_h, cols);
        ui.set_width(avail + tokens::SCROLL_GUTTER);
        let out = area.show_rows(ui, row_h, n_rows, |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let first_row = range.start;
            for row in range {
                let (row_rect, _) =
                    ui.allocate_exact_size(egui::vec2(avail, row_h), Sense::hover());
                for col in 0..cols {
                    let Some(rel) = items.get(row * cols + col) else {
                        break;
                    };
                    let Some(data) = st.row(rel).cloned() else {
                        continue;
                    };
                    let rect = Rect::from_min_size(
                        egui::pos2(
                            row_rect.left() + col as f32 * (card_w + gap),
                            row_rect.top(),
                        ),
                        egui::vec2(card_w, card_h),
                    );
                    let resp = ui.interact(
                        rect,
                        ui.id().with(("all_notes_card", rel.as_str())),
                        Sense::click(),
                    );
                    let selected = st.selected.as_deref() == Some(rel.as_str());
                    let checked = st.checked.contains(rel);
                    // Frosted card; hover/selection change
                    // fill tone/glow only, never geometry,
                    // no border (v0.1.12).
                    let state = if selected || checked {
                        crate::popup::CardState::Selected
                    } else if ui.rect_contains_pointer(rect) {
                        crate::popup::CardState::Hover
                    } else {
                        crate::popup::CardState::Rest
                    };
                    crate::popup::paint_card_surface(
                        ui,
                        pal,
                        rect,
                        egui::Rounding::same(tokens::RADIUS_CARD),
                        state,
                    );

                    let inner = rect.shrink(tokens::OBJECT_CARD_PAD);
                    // Cover on top; no type-label header row.
                    let cover = Rect::from_min_size(
                        inner.min,
                        egui::vec2(inner.width(), tokens::OBJECT_COVER_H),
                    );
                    if !self.paint_note_cover_thumb(ui, cover, rel, pal) {
                        self.paint_object_cover_placeholder(ui, cover, rel, pal);
                    }
                    // Icon bottom-left of the cover, real
                    // cover or placeholder alike.
                    let badge = self.paint_object_icon_badge(ui, cover, rel, pal);
                    // Clicking the icon changes it directly
                    // (v0.1.12): picker opens, note does not.
                    let badge_resp = ui.interact(
                        badge,
                        ui.id().with(("all_notes_icon", rel.as_str())),
                        Sense::click(),
                    );
                    if badge_resp.hovered() {
                        ui.ctx()
                            .set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    let badge_clicked = badge_resp.clicked();
                    if badge_clicked {
                        it.change_icon = Some(rel.clone());
                    }
                    badge_resp.on_hover_text("Change icon");
                    // Title row below the cover: title left,
                    // pin mark and ⋮ reserved right, so the
                    // title truncates before them and hover
                    // never shifts anything.
                    let title_y = cover.bottom() + tokens::S2;
                    let title_cy = title_y + tokens::TYPE_C_BODY.line_height / 2.0;
                    let menu_rect = Rect::from_center_size(
                        egui::pos2(
                            inner.right() - tokens::COMPACT_ICON_BTN / 2.0,
                            title_cy,
                        ),
                        egui::vec2(tokens::COMPACT_ICON_BTN, tokens::COMPACT_ICON_BTN),
                    );
                    let pin_slot_w = tokens::ICON_SM + tokens::S1;
                    let title_avail =
                        (inner.width() - tokens::COMPACT_ICON_BTN - tokens::S1 - pin_slot_w)
                            .max(40.0);
                    let title_w = text_width(ui, &data.name, tokens::TYPE_C_BODY);
                    paint_text(
                        ui,
                        egui::pos2(inner.left(), title_y),
                        &data.name,
                        tokens::TYPE_C_BODY,
                        pal.text,
                        pal.accent,
                        title_avail,
                        1,
                        &query,
                    );
                    if title_w > title_avail {
                        resp.clone().on_hover_text(data.name.clone());
                    }
                    if pinned.contains(rel) {
                        icons::paint(
                            ui.painter(),
                            Icon::Pin,
                            Rect::from_center_size(
                                egui::pos2(
                                    menu_rect.left() - tokens::S1 - tokens::ICON_SM / 2.0,
                                    title_cy,
                                ),
                                egui::vec2(tokens::ICON_SM, tokens::ICON_SM),
                            ),
                            pal.secondary,
                        );
                    }
                    // Preview (search snippet while
                    // searching), one reserved line.
                    let preview = if searching {
                        st.search_results
                            .as_ref()
                            .and_then(|s| s.get(rel))
                            .map(|line| strip_markdown(line))
                    } else {
                        self.note_preview_text(rel)
                    }
                    .unwrap_or_default();
                    paint_text(
                        ui,
                        egui::pos2(
                            inner.left(),
                            title_y + tokens::TYPE_C_BODY.line_height + tokens::S1,
                        ),
                        &preview,
                        tokens::TYPE_C_META,
                        pal.secondary,
                        pal.accent,
                        inner.width(),
                        1,
                        if searching { &query } else { "" },
                    );
                    // Tag pills, one reserved row.
                    let pills_y = rect.bottom()
                        - tokens::OBJECT_CARD_PAD
                        - tokens::TYPE_C_META.line_height
                        - tokens::S2
                        - tokens::OBJECT_TAG_PILL_H;
                    let tags = data.tag_labels();
                    let mut pill_x = inner.left();
                    let mut shown_tags = 0usize;
                    for tag in &tags {
                        if shown_tags >= 3 {
                            break;
                        }
                        let w = text_width(ui, tag, tokens::TYPE_C_META)
                            + 2.0 * tokens::S2;
                        if pill_x + w > inner.right() && shown_tags > 0 {
                            break;
                        }
                        let pill = Rect::from_min_size(
                            egui::pos2(pill_x, pills_y),
                            egui::vec2(w.min(inner.width()), tokens::OBJECT_TAG_PILL_H),
                        );
                        let pill_colors = tokens::tag_pill(pal.dark);
                        ui.painter().rect_filled(
                            pill,
                            tokens::OBJECT_TAG_PILL_H / 2.0,
                            pill_colors.bg,
                        );
                        paint_text(
                            ui,
                            egui::pos2(
                                pill.left() + tokens::S2,
                                pill.center().y - tokens::TYPE_C_META.line_height / 2.0,
                            ),
                            tag,
                            tokens::TYPE_C_META,
                            pill_colors.fg,
                            pal.accent,
                            (pill.width() - 2.0 * tokens::S2).max(8.0),
                            1,
                            "",
                        );
                        pill_x += w + tokens::S1;
                        shown_tags += 1;
                    }
                    if tags.len() > shown_tags {
                        let more = format!("+{}", tags.len() - shown_tags);
                        let w = text_width(ui, &more, tokens::TYPE_C_META)
                            + 2.0 * tokens::S2;
                        if pill_x + w <= inner.right() {
                            let pill = Rect::from_min_size(
                                egui::pos2(pill_x, pills_y),
                                egui::vec2(w, tokens::OBJECT_TAG_PILL_H),
                            );
                            let pill_colors = tokens::tag_pill(pal.dark);
                            ui.painter().rect_filled(
                                pill,
                                tokens::OBJECT_TAG_PILL_H / 2.0,
                                pill_colors.bg,
                            );
                            ui.painter().text(
                                pill.center(),
                                Align2::CENTER_CENTER,
                                more,
                                tokens::TYPE_C_META.font_id(),
                                pill_colors.fg,
                            );
                        }
                    }
                    // Meta: link count · edited date.
                    let (date, _tip) = edited_labels(data.mtime, today);
                    let meta_y = rect.bottom()
                        - tokens::OBJECT_CARD_PAD
                        - tokens::TYPE_C_META.line_height;
                    icons::paint(
                        ui.painter(),
                        Icon::Link,
                        Rect::from_center_size(
                            egui::pos2(
                                inner.left() + tokens::ICON_SM / 2.0,
                                meta_y + tokens::TYPE_C_META.line_height / 2.0,
                            ),
                            egui::vec2(tokens::ICON_SM, tokens::ICON_SM),
                        ),
                        pal.secondary,
                    );
                    paint_text(
                        ui,
                        egui::pos2(inner.left() + tokens::ICON_SM + tokens::S1, meta_y),
                        &format!("{} · {date}", links_label(data.link_count())),
                        tokens::TYPE_C_META,
                        pal.secondary,
                        pal.accent,
                        (inner.width() - tokens::ICON_SM - tokens::S1).max(24.0),
                        1,
                        "",
                    );
                    if checked {
                        self.paint_checked_badge(
                            ui,
                            pal,
                            egui::pos2(rect.left() + tokens::S3, rect.top() + tokens::S3),
                        );
                    }
                    if row == first_row && col == 0 {
                        crate::layout_debug::record(
                            ui.ctx(),
                            format!(
                                "object card {}x{} cover {} cols {}",
                                card_w as i32,
                                card_h as i32,
                                tokens::OBJECT_COVER_H as i32,
                                cols
                            ),
                            rect,
                        );
                        crate::layout_debug::outline(ui.ctx(), cover);
                    } else {
                        crate::layout_debug::outline(ui.ctx(), rect);
                    }
                    self.object_menu_button(ui, pal, st, it, rel, pinned, rect, menu_rect);
                    if !badge_clicked {
                        self.object_interact(ui, pal, st, it, rel, &resp, pinned, menu_rect);
                    }
                }
            }
        });
        ui.set_width(avail);
        st.list_offset = out.state.offset.y;
        st.list_h = out.inner_rect.height();
    }

    /// Integrations-style object list: icon tile left,
    /// title + one-line muted description, links/date
    /// meta, ⋮ slot, chevron right. Two columns when the
    /// centre is wide enough, one when narrow.
    fn all_notes_list(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        st: &mut AllNotesState,
        it: &mut Intents,
        pinned: &HashSet<String>,
    ) {
        let avail = ui.available_width();
        let cols = if avail >= tokens::OBJECT_LIST_TWO_COL_MIN_W {
            2
        } else {
            1
        };
        let gap = tokens::OBJECT_CARD_GAP;
        let col_w = (avail - (cols - 1) as f32 * gap) / cols as f32;
        let row_h = tokens::OBJECT_ROW_H + tokens::S1;
        st.grid_cols = cols;
        st.item_row_h = row_h;
        let items = st.view_cache.clone();
        let n_rows = items.len().div_ceil(cols);
        let query = st.query.trim().to_string();
        let searching = st.search_results.is_some();
        let today = today_days();
        let area = items_scroll(st, row_h, cols);
        ui.set_width(avail + tokens::SCROLL_GUTTER);
        let out = area.show_rows(ui, row_h, n_rows, |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for row in range {
                let (row_rect, _) =
                    ui.allocate_exact_size(egui::vec2(avail, row_h), Sense::hover());
                for col in 0..cols {
                    let Some(rel) = items.get(row * cols + col) else {
                        break;
                    };
                    let Some(data) = st.row(rel).cloned() else {
                        continue;
                    };
                    let rect = Rect::from_min_size(
                        egui::pos2(
                            row_rect.left() + col as f32 * (col_w + gap),
                            row_rect.top(),
                        ),
                        egui::vec2(col_w, tokens::OBJECT_ROW_H),
                    );
                    let resp = ui.interact(
                        rect,
                        ui.id().with(("all_notes_row", rel.as_str())),
                        Sense::click(),
                    );
                    let selected = st.selected.as_deref() == Some(rel.as_str());
                    let checked = st.checked.contains(rel);
                    if selected || checked {
                        ui.painter()
                            .rect_filled(rect, tokens::RADIUS_CONTROL, pal.accent_bg);
                        let bar = Rect::from_min_size(
                            egui::pos2(rect.left() + 2.0, rect.center().y - tokens::S2),
                            egui::vec2(tokens::ACCENT_BAR_W, tokens::S4),
                        );
                        ui.painter().rect_filled(bar, 1.0, pal.accent);
                    } else if resp.hovered() {
                        ui.painter()
                            .rect_filled(rect, tokens::RADIUS_CONTROL, pal.hover);
                    }
                    // Icon tile left.
                    let tile = Rect::from_center_size(
                        egui::pos2(
                            rect.left() + tokens::S2 + tokens::OBJECT_ROW_ICON_TILE / 2.0,
                            rect.center().y,
                        ),
                        egui::vec2(
                            tokens::OBJECT_ROW_ICON_TILE,
                            tokens::OBJECT_ROW_ICON_TILE,
                        ),
                    );
                    crate::popup::paint_card_surface(
                        ui,
                        pal,
                        tile,
                        egui::Rounding::same(tokens::RADIUS_CONTROL),
                        crate::popup::CardState::Rest,
                    );
                    self.paint_note_icon(
                        ui,
                        Rect::from_center_size(
                            tile.center(),
                            egui::vec2(tokens::ICON_MD, tokens::ICON_MD),
                        ),
                        rel,
                        pal.secondary,
                    );
                    // Icon tile click changes the icon
                    // directly (v0.1.12), like the card badge.
                    let tile_resp = ui.interact(
                        tile,
                        ui.id().with(("all_notes_row_icon", rel.as_str())),
                        Sense::click(),
                    );
                    if tile_resp.hovered() {
                        ui.ctx()
                            .set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    let tile_clicked = tile_resp.clicked();
                    if tile_clicked {
                        it.change_icon = Some(rel.clone());
                    }
                    tile_resp.on_hover_text("Change icon");
                    // Chevron right, ⋮ slot before it, meta
                    // column before that — all reserved.
                    let chev_rect = Rect::from_center_size(
                        egui::pos2(rect.right() - tokens::S2 - tokens::ICON_SM / 2.0, rect.center().y),
                        egui::vec2(tokens::ICON_SM, tokens::ICON_SM),
                    );
                    icons::paint(ui.painter(), Icon::ChevronRight, chev_rect, pal.muted);
                    let menu_rect = Rect::from_min_size(
                        egui::pos2(
                            chev_rect.left() - tokens::S1 - tokens::COMPACT_ICON_BTN,
                            rect.center().y - tokens::COMPACT_ICON_BTN / 2.0,
                        ),
                        egui::vec2(tokens::COMPACT_ICON_BTN, tokens::COMPACT_ICON_BTN),
                    );
                    let (date, _tip) = edited_labels(data.mtime, today);
                    let meta_w = tokens::LIST_META_W.min(col_w * 0.32);
                    let meta_x = menu_rect.left() - tokens::S2 - meta_w;
                    paint_text(
                        ui,
                        egui::pos2(meta_x, rect.top() + tokens::S2),
                        &links_label(data.link_count()),
                        tokens::TYPE_C_META,
                        pal.secondary,
                        pal.accent,
                        meta_w,
                        1,
                        "",
                    );
                    paint_text(
                        ui,
                        egui::pos2(
                            meta_x,
                            rect.top() + tokens::S2 + tokens::TYPE_C_META.line_height,
                        ),
                        &date,
                        tokens::TYPE_C_META,
                        pal.secondary,
                        pal.accent,
                        meta_w,
                        1,
                        "",
                    );

                    // Title + one-line description.
                    let text_x = tile.right() + tokens::S3;
                    let text_w = (meta_x - tokens::S4 - text_x).max(60.0);
                    paint_text(
                        ui,
                        egui::pos2(text_x, rect.top() + tokens::S2),
                        &data.name,
                        tokens::TYPE_C_BODY,
                        pal.text,
                        pal.accent,
                        text_w,
                        1,
                        &query,
                    );
                    if pinned.contains(rel) {
                        let title_text_w =
                            text_width(ui, &data.name, tokens::TYPE_C_BODY).min(text_w);
                        icons::paint(
                            ui.painter(),
                            Icon::Pin,
                            Rect::from_center_size(
                                egui::pos2(
                                    text_x + title_text_w + tokens::S2 + tokens::ICON_SM / 2.0,
                                    rect.top() + tokens::S2
                                        + tokens::TYPE_C_BODY.line_height / 2.0,
                                ),
                                egui::vec2(tokens::ICON_SM, tokens::ICON_SM),
                            ),
                            pal.secondary,
                        );
                    }
                    let desc = if searching {
                        st.search_results
                            .as_ref()
                            .and_then(|s| s.get(rel))
                            .map(|line| strip_markdown(line))
                    } else {
                        self.note_preview_text(rel)
                    }
                    .unwrap_or_else(|| data.collection_label());
                    paint_text(
                        ui,
                        egui::pos2(
                            text_x,
                            rect.top() + tokens::S2 + tokens::TYPE_C_BODY.line_height,
                        ),
                        &desc,
                        tokens::TYPE_C_META,
                        pal.secondary,
                        pal.accent,
                        text_w,
                        1,
                        if searching { &query } else { "" },
                    );
                    if text_width(ui, &data.name, tokens::TYPE_C_BODY) > text_w {
                        resp.clone().on_hover_text(data.name.clone());
                    }
                    if checked {
                        self.paint_checked_badge(
                            ui,
                            pal,
                            egui::pos2(rect.left() + tokens::S3, rect.top() + tokens::S3),
                        );
                    }
                    crate::layout_debug::outline(ui.ctx(), rect);
                    self.object_menu_button(ui, pal, st, it, rel, pinned, rect, menu_rect);
                    if !tile_clicked {
                        self.object_interact(ui, pal, st, it, rel, &resp, pinned, menu_rect);
                    }
                }
            }
        });
        ui.set_width(avail);
        st.list_offset = out.state.offset.y;
        st.list_h = out.inner_rect.height();
    }

    /// Table: name, collection (tag label), links,
    /// edited. Headers sort; rows open on click.
    fn all_notes_table(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        st: &mut AllNotesState,
        it: &mut Intents,
        pinned: &HashSet<String>,
    ) {
        let avail = ui.available_width();
        let (name_w, tag_w, links_w, edited_w) = column_widths(avail);
        self.all_notes_table_header(ui, pal, st, name_w, tag_w, links_w, edited_w);
        let searching = st.search_results.is_some();
        let row_h = if searching {
            tokens::COMPACT_ROW_H + tokens::S4
        } else {
            tokens::COMPACT_ROW_H
        };
        st.grid_cols = 1;
        st.item_row_h = row_h;
        let items = st.view_cache.clone();
        let query = st.query.trim().to_string();
        let today = today_days();
        let area = items_scroll(st, row_h, 1);
        ui.set_width(avail + tokens::SCROLL_GUTTER);
        let out = area.show_rows(ui, row_h, items.len(), |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (row_idx, rel) in items[range.clone()].iter().enumerate() {
                let row_idx = range.start + row_idx;
                let Some(data) = st.row(rel).cloned() else {
                    continue;
                };
                let (rect, resp) =
                    ui.allocate_exact_size(egui::vec2(avail, row_h), Sense::click());
                let selected = st.selected.as_deref() == Some(rel.as_str());
                let checked = st.checked.contains(rel);
                if selected || checked {
                    ui.painter()
                        .rect_filled(rect, tokens::COMPACT_RADIUS, pal.accent_bg);
                    let bar = Rect::from_min_size(
                        egui::pos2(rect.left() + 2.0, rect.center().y - tokens::S2),
                        egui::vec2(tokens::ACCENT_BAR_W, tokens::S4),
                    );
                    ui.painter().rect_filled(bar, 1.0, pal.accent);
                } else if resp.hovered() {
                    ui.painter()
                        .rect_filled(rect, tokens::COMPACT_RADIUS, pal.hover);
                } else if row_idx % 2 == 1 {
                    // Alternating tonal row fill replaces
                    // cell borders (v0.1.12).
                    ui.painter()
                        .rect_filled(rect, tokens::COMPACT_RADIUS, pal.faint);
                }
                let name_y = if searching {
                    rect.top() + tokens::S1 + tokens::TYPE_C_BODY.line_height / 2.0
                } else {
                    rect.center().y
                };
                self.paint_note_icon(
                    ui,
                    Rect::from_center_size(
                        egui::pos2(rect.left() + tokens::S2 + tokens::ICON_MD / 2.0, name_y),
                        egui::vec2(tokens::ICON_MD, tokens::ICON_MD),
                    ),
                    rel,
                    pal.secondary,
                );
                let pin_w = if pinned.contains(rel) {
                    tokens::ICON_SM + tokens::S2
                } else {
                    0.0
                };
                let name_avail = (name_w - tokens::S8 - pin_w - tokens::S2).max(40.0);
                paint_text(
                    ui,
                    egui::pos2(
                        rect.left() + tokens::S8,
                        name_y - tokens::TYPE_C_BODY.line_height / 2.0,
                    ),
                    &data.name,
                    tokens::TYPE_C_BODY,
                    pal.text,
                    pal.accent,
                    name_avail,
                    1,
                    &query,
                );
                if pinned.contains(rel) {
                    let name_text_w =
                        text_width(ui, &data.name, tokens::TYPE_C_BODY).min(name_avail);
                    icons::paint(
                        ui.painter(),
                        Icon::Pin,
                        Rect::from_center_size(
                            egui::pos2(
                                rect.left() + tokens::S8 + name_text_w + tokens::S2
                                    + tokens::ICON_SM / 2.0,
                                name_y,
                            ),
                            egui::vec2(tokens::ICON_SM, tokens::ICON_SM),
                        ),
                        pal.muted,
                    );
                }
                if searching {
                    if let Some(snippet) =
                        st.search_results.as_ref().and_then(|s| s.get(rel))
                    {
                        paint_text(
                            ui,
                            egui::pos2(
                                rect.left() + tokens::S8,
                                rect.top() + tokens::S1 + tokens::TYPE_C_BODY.line_height,
                            ),
                            &strip_markdown(snippet),
                            tokens::TYPE_C_META,
                            pal.muted,
                            pal.accent,
                            (name_w + tag_w - tokens::S8).max(40.0),
                            1,
                            &query,
                        );
                    }
                }
                paint_text(
                    ui,
                    egui::pos2(
                        rect.left() + name_w + tokens::S2,
                        name_y - tokens::TYPE_C_META.line_height / 2.0,
                    ),
                    &data.tag_labels().join(", "),
                    tokens::TYPE_C_META,
                    pal.secondary,
                    pal.accent,
                    (tag_w - tokens::S4).max(24.0),
                    1,
                    "",
                );
                ui.painter().text(
                    egui::pos2(rect.left() + name_w + tag_w + links_w - tokens::S2, name_y),
                    Align2::RIGHT_CENTER,
                    data.link_count().to_string(),
                    tokens::TYPE_C_META.font_id(),
                    pal.secondary,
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
                    pal.secondary,
                );
                if text_width(ui, &data.name, tokens::TYPE_C_BODY) > name_avail {
                    resp.clone().on_hover_text(data.name.clone());
                }
                crate::layout_debug::outline(ui.ctx(), rect);
                let menu_rect = Rect::from_min_size(
                    egui::pos2(rect.right() - tokens::COMPACT_ICON_BTN, rect.top()),
                    egui::vec2(tokens::COMPACT_ICON_BTN, tokens::COMPACT_ICON_BTN),
                );
                self.object_menu_button(ui, pal, st, it, rel, pinned, rect, menu_rect);
                self.object_interact(ui, pal, st, it, rel, &resp, pinned, menu_rect);
            }
        });
        ui.set_width(avail);
        st.list_offset = out.state.offset.y;
        st.list_h = out.inner_rect.height();
    }

    fn all_notes_table_header(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        st: &mut AllNotesState,
        name_w: f32,
        tag_w: f32,
        links_w: f32,
        edited_w: f32,
    ) {
        let (rect, _) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), tokens::COMPACT_ROW_H),
            Sense::hover(),
        );
        // Header separates by a tonal fill, not a rule.
        ui.painter()
            .rect_filled(rect, tokens::COMPACT_RADIUS, pal.faint);
        // (sort column if sortable, label, x, width, right-aligned)
        let cols: [(Option<SortCol>, &str, f32, f32, bool); 4] = [
            (Some(SortCol::Name), "Name", rect.left(), name_w, false),
            (None, "Collection", rect.left() + name_w, tag_w, false),
            (
                Some(SortCol::Links),
                "Links",
                rect.left() + name_w + tag_w,
                links_w,
                true,
            ),
            (
                Some(SortCol::Edited),
                "Last edited",
                rect.left() + name_w + tag_w + links_w,
                edited_w,
                true,
            ),
        ];
        for (col, label, x, w, right) in cols {
            let seg = Rect::from_min_size(egui::pos2(x, rect.top()), egui::vec2(w, rect.height()));
            let active = col.is_some_and(|c| st.sort_col == c);
            let text_x = if right {
                seg.right()
                    - if label == "Last edited" {
                        tokens::COMPACT_ICON_BTN + tokens::S2
                    } else {
                        tokens::S2
                    }
            } else if label == "Name" {
                seg.left() + tokens::S8
            } else {
                seg.left() + tokens::S2
            };
            let align = if right {
                Align2::RIGHT_CENTER
            } else {
                Align2::LEFT_CENTER
            };
            if let Some(col) = col {
                let resp =
                    ui.interact(seg, ui.id().with(("all_notes_sort", label)), Sense::click());
                if resp.hovered() {
                    ui.painter()
                        .rect_filled(seg, tokens::COMPACT_RADIUS, pal.hover);
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                let color = if active || resp.hovered() {
                    pal.text
                } else {
                    pal.secondary
                };
                ui.painter().text(
                    egui::pos2(text_x, seg.center().y),
                    align,
                    label,
                    tokens::TYPE_C_META.font_id(),
                    color,
                );
                if active {
                    let label_w = text_width(ui, label, tokens::TYPE_C_META);
                    let chev_x = if right {
                        text_x - label_w - tokens::S2 - tokens::ICON_SM / 2.0
                    } else {
                        text_x + label_w + tokens::S2 + tokens::ICON_SM / 2.0
                    };
                    icons::paint(
                        ui.painter(),
                        if st.sort_asc {
                            Icon::ChevronUp
                        } else {
                            Icon::ChevronDown
                        },
                        Rect::from_center_size(
                            egui::pos2(chev_x, seg.center().y),
                            egui::vec2(tokens::ICON_SM, tokens::ICON_SM),
                        ),
                        pal.accent,
                    );
                }
                if resp.clicked() {
                    if st.sort_col == col {
                        st.sort_asc = !st.sort_asc;
                    } else {
                        st.sort_col = col;
                        st.sort_asc = col.default_asc();
                    }
                    st.view_dirty = true;
                    st.scroll_to_selected = st.selected.is_some();
                    self.layout_dirty = true;
                }
            } else {
                ui.painter().text(
                    egui::pos2(text_x, seg.center().y),
                    align,
                    label,
                    tokens::TYPE_C_META.font_id(),
                    pal.secondary,
                );
            }
        }
        // No header rule: the faint fill is the separation.
    }
}

fn column_widths(total: f32) -> (f32, f32, f32, f32) {
    let edited_w = tokens::TABLE_EDITED_W.min(total * 0.3);
    let links_w = tokens::TABLE_LINKS_W;
    let tag_w = (total * 0.24).clamp(tokens::TABLE_TAG_MIN_W, tokens::TABLE_TAG_MAX_W);
    let name_w = (total - tag_w - links_w - edited_w).max(tokens::TABLE_NAME_MIN_W);
    (name_w, tag_w, links_w, edited_w)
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
                    "Objects you delete land here first, so nothing is lost by accident.",
                )
                .size(tokens::TYPE_C_BODY.size)
                .color(pal.secondary),
            );
            ui.add_space(tokens::S3);
            if components::secondary_button_c(ui, pal, "Back to objects").clicked() {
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

}

impl SutraApp {
    fn all_notes_dialogs(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        st: &mut AllNotesState,
        it: &mut Intents,
    ) {
        let Some(dialog) = st.dialog.clone() else {
            return;
        };
        // Object detail: links & backlinks, click to open.
        if let Dialog::Relations { rel } = &dialog {
            self.all_notes_relations(ui, pal, st, it, rel);
            return;
        }
        let mut close = ui.ctx().input(|i| i.key_pressed(egui::Key::Escape));
        let mut submit = false;
        let (title, body): (String, String) = match &dialog {
            Dialog::Rename { .. } => (
                "Rename object".to_string(),
                "A name that already exists here is refused — nothing is overwritten."
                    .to_string(),
            ),
            Dialog::DeleteNote { rel } => (
                "Delete this object?".to_string(),
                format!(
                    "“{}” moves to the vault Trash (.trash/). Nothing is deleted for good.",
                    stem_of(rel)
                ),
            ),
            Dialog::EmptyTrash => (
                "Empty Trash?".to_string(),
                "Every object, file, to-do and event in Trash is deleted forever. This cannot be undone.".to_string(),
            ),
            Dialog::DeleteMany { rels } => (
                format!("Delete {} objects?", rels.len()),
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
            Dialog::Relations { .. } => unreachable!(),
        };
        let submit_label = match &dialog {
            Dialog::Rename { .. } => "Rename",
            Dialog::DeleteNote { .. } | Dialog::DeleteMany { .. } => "Move to Trash",
            Dialog::DeleteForever { .. } | Dialog::DeleteDbForever { .. } => "Delete forever",
            Dialog::EmptyTrash => "Empty Trash",
            Dialog::Relations { .. } => "",
        };
        let danger = matches!(
            dialog,
            Dialog::DeleteNote { .. }
                | Dialog::DeleteForever { .. }
                | Dialog::EmptyTrash
                | Dialog::DeleteMany { .. }
                | Dialog::DeleteDbForever { .. }
        );
        let has_input = matches!(dialog, Dialog::Rename { .. });
        let (fade, rise) =
            crate::motion::popup_t(ui.ctx(), egui::Id::new("all_notes_dialog"));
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
                        ui.add_space(tokens::S3);
                        if let Some(Dialog::Rename { buf, .. }) = &mut st.dialog {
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
                    ui.add_space(tokens::S3);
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

    /// Links & backlinks for one object (object detail):
    /// outgoing `[[wikilinks]]` and the objects linking
    /// back, each row opens that object.
    fn all_notes_relations(
        &mut self,
        ui: &egui::Ui,
        pal: &Palette,
        st: &mut AllNotesState,
        it: &mut Intents,
        rel: &str,
    ) {
        let Some(data) = st.row(rel).cloned() else {
            st.dialog = None;
            return;
        };
        let mut close = ui.ctx().input(|i| i.key_pressed(egui::Key::Escape));
        let (fade, rise) =
            crate::motion::popup_t(ui.ctx(), egui::Id::new("all_notes_relations"));
        ui.ctx()
            .layer_painter(egui::LayerId::new(
                egui::Order::Middle,
                egui::Id::new("all_notes_relations_scrim"),
            ))
            .rect_filled(
                ui.ctx().screen_rect(),
                0.0,
                egui::Color32::from_black_alpha((115.0 * fade) as u8),
            );
        let mut open = true;
        let mut open_rel: Option<String> = None;
        let mut local_graph = false;
        egui::Window::new("")
            .id(egui::Id::new("all_notes_relations"))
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
                        RichText::new(&data.name)
                            .size(tokens::TYPE_C_TITLE.size)
                            .strong()
                            .color(pal.text),
                    );
                    ui.add_space(tokens::S1);
                    ui.label(
                        RichText::new(format!(
                            "{} · {}",
                            data.collection_label(),
                            links_label(data.link_count())
                        ))
                        .size(tokens::TYPE_C_META.size)
                        .color(pal.muted),
                    );
                    let section = |ui: &mut egui::Ui,
                                   title: &str,
                                   rels: &[String],
                                   empty: &str,
                                   open_rel: &mut Option<String>| {
                        ui.add_space(tokens::S3);
                        ui.label(
                            RichText::new(title)
                                .size(tokens::TYPE_C_BODY.size)
                                .strong()
                                .color(pal.text),
                        );
                        ui.add_space(tokens::S2);
                        if rels.is_empty() {
                            ui.label(
                                RichText::new(empty)
                                    .size(tokens::TYPE_C_META.size)
                                    .color(pal.muted),
                            );
                        }
                        for target in rels {
                            let label = st
                                .row(target)
                                .map(|r| {
                                    format!("{} · {}", r.name, r.collection_label())
                                })
                                .unwrap_or_else(|| stem_of(target).to_string());
                            if components::ghost_button_c_wide(
                                ui,
                                pal,
                                &label,
                                ui.available_width(),
                            )
                            .clicked()
                            {
                                *open_rel = Some(target.clone());
                            }
                        }
                    };
                    section(
                        ui,
                        "Links",
                        &data.links,
                        "No outgoing links. Link with [[another object]].",
                        &mut open_rel,
                    );
                    section(
                        ui,
                        "Backlinks",
                        &data.backlinks,
                        "Nothing links here yet.",
                        &mut open_rel,
                    );
                    ui.add_space(tokens::S3);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = tokens::S2;
                        if components::secondary_button_c(ui, pal, "Close").clicked() {
                            close = true;
                        }
                        ui.with_layout(
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                if components::ghost_button_c(ui, pal, "Local graph").clicked()
                                {
                                    local_graph = true;
                                }
                            },
                        );
                    });
                });
            });
        if let Some(target) = open_rel {
            it.open_note = Some(target);
            st.dialog = None;
        } else if local_graph {
            it.local_graph = Some(rel.to_string());
            st.dialog = None;
        } else if close || !open {
            st.dialog = None;
        }
    }

    fn all_notes_dialog_submit(
        &mut self,
        st: &mut AllNotesState,
        dialog: &Dialog,
    ) -> Result<Option<String>, String> {
        match dialog {
            Dialog::Rename { rel, buf } => {
                let new_rel = self.vault_rename_entry(rel, buf)?;
                if st.selected.as_deref() == Some(rel.as_str()) {
                    st.selected = Some(new_rel.clone());
                }
                if st.checked.remove(rel) {
                    st.checked.insert(new_rel.clone());
                }
                st.index_stale = true;
                st.view_dirty = true;
                Ok(Some(format!("Renamed to “{}”." , stem_of(&new_rel))))
            }
            Dialog::DeleteNote { rel } => {
                let msg = self.vault_delete(rel);
                if st.selected.as_deref() == Some(rel.as_str()) {
                    st.selected = None;
                }
                st.checked.remove(rel);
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
                Ok(Some(format!("{n} object(s) moved to Trash.")))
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
            Dialog::Relations { .. } => Ok(None),
        }
    }

    fn all_notes_apply(&mut self, st: &mut AllNotesState, it: Intents) {
        if it.refresh {
            self.rescan_vault();
            st.index_stale = true;
            st.message = Some("List refreshed.".to_string());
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
                            label: format!("Duplicated object “{rel}”"),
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
            st.view_dirty = true;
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
            // New objects land in the vault root; folders
            // are storage, not a place the user picks here.
            self.vault_new_note("");
        }
        if let Some(rel) = it.change_icon {
            self.open_icon_picker(crate::app::IconTarget::Note(rel));
        }
        if let Some(rel) = it.open_note {
            self.open_view(TabView::Note(rel));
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
            ..Default::default()
        }
    }

    fn sample() -> Vec<NoteRow> {
        let mut rows = vec![
            row("Ideas.md", 300),
            row("Projects/Billing UI.md", 100),
            row("Projects/Archive/Old pitch.md", 200),
            row("Skills/Figma.md", 400),
        ];
        let texts: HashMap<String, String> = [
            (
                "Ideas.md".to_string(),
                "---\ntags: [design, career]\n---\nSee [[Billing UI]] and [[Figma]].\n"
                    .to_string(),
            ),
            (
                "Projects/Billing UI.md".to_string(),
                "Links back to [[Ideas]].\n".to_string(),
            ),
            (
                "Skills/Figma.md".to_string(),
                "No links here. `[[Ideas]]` in code does not count.\n".to_string(),
            ),
        ]
        .into_iter()
        .collect();
        build_relations(&mut rows, &texts);
        rows
    }

    fn names(items: &[String]) -> Vec<String> {
        items.iter().map(|r| stem_of(r).to_string()).collect()
    }

    #[test]
    fn relations_tags_and_link_counts() {
        let rows = sample();
        let ideas = &rows[0];
        assert_eq!(ideas.tags, vec!["design", "career"]);
        assert_eq!(ideas.collection_label(), "design");
        assert_eq!(ideas.links.len(), 2);
        // Billing UI links back; Figma is linked from Ideas.
        assert_eq!(ideas.backlinks, vec!["Projects/Billing UI.md"]);
        assert_eq!(ideas.link_count(), 2);
        let billing = &rows[1];
        assert_eq!(billing.collection_label(), "Projects");
        assert_eq!(billing.tag_labels(), vec!["Projects"]);
        assert_eq!(billing.link_count(), 1);
        let figma = &rows[3];
        assert!(figma.links.is_empty());
        assert_eq!(figma.backlinks, vec!["Ideas.md"]);
        assert_eq!(rows[2].link_count(), 0);
        assert_eq!(rows[2].collection_label(), "Archive");
    }

    #[test]
    fn tabs_filter_objects_without_folders() {
        let rows = sample();
        let pinned: HashSet<String> = ["Skills/Figma.md".to_string()].into_iter().collect();
        let all = view_items(
            &rows,
            ObjectTab::All,
            &pinned,
            &[],
            None,
            SortCol::Name,
            true,
            1000,
        );
        assert_eq!(all.len(), 4);
        let pinned_items = view_items(
            &rows,
            ObjectTab::Pinned,
            &pinned,
            &[],
            None,
            SortCol::Name,
            true,
            1000,
        );
        assert_eq!(names(&pinned_items), vec!["Figma"]);
        let unlinked = view_items(
            &rows,
            ObjectTab::Unlinked,
            &pinned,
            &[],
            None,
            SortCol::Name,
            true,
            1000,
        );
        assert_eq!(names(&unlinked), vec!["Old pitch"]);
        // Recent: opened recents plus edited in the window.
        let now = 400 + RECENT_WINDOW_SECS + 10;
        let recent = view_items(
            &rows,
            ObjectTab::Recent,
            &pinned,
            &["Projects/Archive/Old pitch.md".to_string()],
            None,
            SortCol::Edited,
            false,
            now,
        );
        assert_eq!(names(&recent), vec!["Old pitch"]);
    }

    #[test]
    fn search_and_sort_both_directions() {
        let rows = sample();
        let pinned = HashSet::new();
        let mut search = HashMap::new();
        search.insert("Projects/Billing UI.md".to_string(), "line".to_string());
        search.insert("Skills/Figma.md".to_string(), "line".to_string());
        let hits = view_items(
            &rows,
            ObjectTab::All,
            &pinned,
            &[],
            Some(&search),
            SortCol::Name,
            true,
            1000,
        );
        assert_eq!(names(&hits), vec!["Billing UI", "Figma"]);
        let by_links = view_items(
            &rows,
            ObjectTab::All,
            &pinned,
            &[],
            None,
            SortCol::Links,
            false,
            1000,
        );
        assert_eq!(names(&by_links)[0], "Ideas");
        assert_eq!(names(&by_links)[3], "Old pitch");
        let by_edited = view_items(
            &rows,
            ObjectTab::All,
            &pinned,
            &[],
            None,
            SortCol::Edited,
            false,
            1000,
        );
        assert_eq!(names(&by_edited)[0], "Figma");
    }

    #[test]
    fn gallery_columns_fit_width() {
        // 176px target cards, 8px gaps, cards stretch.
        assert_eq!(gallery_columns(200.0), 1);
        assert_eq!(gallery_columns(360.0), 2);
        assert_eq!(gallery_columns(664.0), 3);
        assert_eq!(gallery_columns(805.0), 4);
        assert_eq!(gallery_columns(1200.0), 6);
    }

    #[test]
    fn tab_layout_sort_names_round_trip_and_migrate() {
        for tab in [
            ObjectTab::All,
            ObjectTab::Pinned,
            ObjectTab::Recent,
            ObjectTab::Unlinked,
        ] {
            assert_eq!(ObjectTab::from_name(tab.name()), Some(tab));
        }
        // Saved folder-era choices migrate, never break.
        assert_eq!(ObjectTab::from_name("folders"), Some(ObjectTab::All));
        assert_eq!(NotesLayout::from_name("grid"), Some(NotesLayout::Gallery));
        assert_eq!(SortCol::from_name("folder"), Some(SortCol::Name));
        for layout in [NotesLayout::Gallery, NotesLayout::List, NotesLayout::Table] {
            assert_eq!(NotesLayout::from_name(layout.name()), Some(layout));
        }
        for col in [SortCol::Name, SortCol::Edited, SortCol::Created, SortCol::Links] {
            assert_eq!(SortCol::from_name(col.name()), Some(col));
        }
        assert_eq!(ObjectTab::from_name("chips"), None);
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
    fn collect_index_flattens_every_folder() {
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
        let notes = collect_index(&tree);
        assert_eq!(notes.len(), 3);
        assert_eq!(notes[0].folder, "A/B");
        assert_eq!(notes[0].collection_label(), "B");
        assert_eq!(notes[2].collection_label(), "Note");
    }
}
