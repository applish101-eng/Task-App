//! Sidebar widget state (Part C Steps 1-2), persisted in
//! `vault/.lifeos/widgets.json`. Losing the file only resets
//! the look (order/hidden/layout/fold/scroll/pins/limits) —
//! notes are never in it.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const DEFAULT_LIMIT: usize = 6;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct WidgetState {
    /// Widget id -> folded to header only.
    pub folded: HashMap<String, bool>,
    /// Widget id -> item limit (6/10/20; 0 = all). Step 2 UI.
    pub limits: HashMap<String, usize>,
    /// Widgets currently showing past their limit ("Show all").
    pub show_all: HashSet<String>,
    /// Pinned vault entries (note or folder rel paths), in order.
    pub pinned: Vec<String>,
    /// Collapsed subfolders inside tree widgets (rel paths).
    pub collapsed_folders: HashSet<String>,
    /// Outer widget-stack scroll offset (px).
    pub stack_scroll: f32,
    /// Per-widget inner scroll offset (px).
    pub inner_scroll: HashMap<String, f32>,
    /// Edit-widgets state: order, hidden set, layout per widget,
    /// and subfolders the user added as widgets of their own.
    /// Top-level folders are automatic and never listed here.
    pub order: Vec<String>,
    pub hidden: HashSet<String>,
    pub layouts: HashMap<String, String>,
    #[serde(default)]
    pub extra_folders: Vec<String>,
    /// Folder rel path -> icon value (`emoji:🚀`,
    /// `lucide:star:#d97757`, `image:assets/x.png`).
    /// Step 3: folders have no frontmatter of their own, so
    /// their icons live here in `.lifeos/`; losing this file
    /// resets the look, never the notes.
    #[serde(default)]
    pub folder_icons: HashMap<String, String>,
    /// Recently picked icon values, newest first (max 12).
    #[serde(default)]
    pub recent_icons: Vec<String>,
}

impl Default for WidgetState {
    fn default() -> Self {
        WidgetState {
            folded: HashMap::new(),
            limits: HashMap::new(),
            show_all: HashSet::new(),
            pinned: Vec::new(),
            collapsed_folders: HashSet::new(),
            stack_scroll: 0.0,
            inner_scroll: HashMap::new(),
            order: Vec::new(),
            hidden: HashSet::new(),
            layouts: HashMap::new(),
            extra_folders: Vec::new(),
            folder_icons: HashMap::new(),
            recent_icons: Vec::new(),
        }
    }
}

impl WidgetState {
    pub fn path(vault_root: &Path) -> PathBuf {
        vault_root.join(".lifeos").join("widgets.json")
    }

    /// Missing or unreadable file = defaults (look resets only).
    pub fn load(vault_root: &Path) -> WidgetState {
        std::fs::read_to_string(Self::path(vault_root))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    /// Atomic-ish write: temp file in .lifeos + rename.
    pub fn save(&self, vault_root: &Path) -> std::io::Result<()> {
        let dir = vault_root.join(".lifeos");
        std::fs::create_dir_all(&dir)?;
        let tmp = dir.join(format!(".widgets-tmp-{}", std::process::id()));
        let json = serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".into());
        std::fs::write(&tmp, json)?;
        std::fs::rename(&tmp, Self::path(vault_root))
    }

    pub fn is_folded(&self, id: &str) -> bool {
        self.folded.get(id).copied().unwrap_or(false)
    }

    pub fn limit(&self, id: &str) -> usize {
        self.limits.get(id).copied().unwrap_or(DEFAULT_LIMIT)
    }

    /// Rows to render: limit, unless showing all or limit is 0.
    pub fn visible_cap(&self, id: &str) -> usize {
        let limit = self.limit(id);
        if limit == 0 || self.show_all.contains(id) {
            usize::MAX
        } else {
            limit
        }
    }

    pub fn layout(&self, id: &str) -> WidgetLayout {
        self.layouts
            .get(id)
            .and_then(|v| WidgetLayout::from_str(v))
            .unwrap_or(WidgetLayout::Tree)
    }

    pub fn set_layout(&mut self, id: &str, layout: WidgetLayout) {
        if layout == WidgetLayout::Tree {
            self.layouts.remove(id);
        } else {
            self.layouts.insert(id.to_string(), layout.as_str().to_string());
        }
    }

    pub fn set_limit(&mut self, id: &str, limit: usize) {
        if limit == DEFAULT_LIMIT {
            self.limits.remove(id);
        } else {
            self.limits.insert(id.to_string(), limit);
        }
        // A fresh limit starts capped again; "Show all" is the
        // temporary expansion past it.
        self.show_all.remove(id);
    }

    /// Reconcile the saved order with the widgets that exist
    /// now. Saved order wins; a widget that is new (a fresh
    /// top-level folder, an added subfolder) slots in at its
    /// default position, before the next default widget that
    /// is already placed. Stale ids drop out.
    pub fn ordered_ids(&self, defaults: &[String]) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for id in &self.order {
            if defaults.contains(id) && !out.contains(id) {
                out.push(id.clone());
            }
        }
        for (i, id) in defaults.iter().enumerate() {
            if out.contains(id) {
                continue;
            }
            // Insert before the first already-placed widget
            // that follows this one in the default order.
            // Anchor on the nearest following default that is
            // placed (not the earliest-placed later widget: a
            // widget dragged to the top must not pull every
            // newcomer above it).
            let pos = defaults[i + 1..]
                .iter()
                .find_map(|later| out.iter().position(|x| x == later))
                .unwrap_or(out.len());
            out.insert(pos, id.clone());
        }
        out
    }

    /// Move `id` to sit at `index` in the reconciled order
    /// (edit-mode drag). Index is clamped.
    pub fn move_in_order(&mut self, defaults: &[String], id: &str, index: usize) {
        let mut order = self.ordered_ids(defaults);
        if let Some(from) = order.iter().position(|x| x == id) {
            let item = order.remove(from);
            let to = index.min(order.len());
            order.insert(to, item);
            self.order = order;
        }
    }

    pub fn toggle_hidden(&mut self, id: &str) -> bool {
        if self.hidden.remove(id) {
            false
        } else {
            self.hidden.insert(id.to_string());
            true
        }
    }

    /// Add a subfolder as its own widget (edit mode). Returns
    /// false when it already is one.
    pub fn add_extra_folder(&mut self, rel: &str) -> bool {
        if self.extra_folders.iter().any(|f| f == rel) {
            return false;
        }
        self.extra_folders.push(rel.to_string());
        self.hidden.remove(&folder_widget_id(rel));
        true
    }

    /// Remove a user-added subfolder widget. The folder and
    /// its notes are untouched; only the widget goes.
    pub fn remove_extra_folder(&mut self, rel: &str) {
        self.extra_folders.retain(|f| f != rel);
        let id = folder_widget_id(rel);
        self.order.retain(|x| x != &id);
        self.hidden.remove(&id);
        self.layouts.remove(&id);
        self.limits.remove(&id);
        self.folded.remove(&id);
        self.show_all.remove(&id);
        self.inner_scroll.remove(&id);
    }

    /// Remember a picked icon value for the picker's
    /// Recent row (newest first, deduplicated, capped).
    pub fn note_recent_icon(&mut self, value: &str) {
        self.recent_icons.retain(|v| v != value);
        self.recent_icons.insert(0, value.to_string());
        self.recent_icons.truncate(12);
    }

    /// Reset to the default widget arrangement. Pins,
    /// collapsed subfolders, folder icons and recent icons
    /// are the user's organisation, not arrangement, so
    /// they stay.
    pub fn reset_to_default(&mut self) {
        self.order.clear();
        self.hidden.clear();
        self.layouts.clear();
        self.limits.clear();
        self.folded.clear();
        self.show_all.clear();
        self.extra_folders.clear();
        self.stack_scroll = 0.0;
        self.inner_scroll.clear();
    }

    pub fn is_pinned(&self, rel: &str) -> bool {
        self.pinned.iter().any(|p| p == rel)
    }

    /// Toggle pin; returns the new pinned state.
    pub fn toggle_pin(&mut self, rel: &str) -> bool {
        if let Some(i) = self.pinned.iter().position(|p| p == rel) {
            self.pinned.remove(i);
            false
        } else {
            self.pinned.push(rel.to_string());
            true
        }
    }

    /// After a rename/move: rewrite `old` and everything under it.
    pub fn remap_prefix(&mut self, old: &str, new: &str) {
        let map = |s: &str| -> Option<String> {
            if s == old {
                Some(new.to_string())
            } else {
                s.strip_prefix(&format!("{old}/"))
                    .map(|rest| format!("{new}/{rest}"))
            }
        };
        for p in self.pinned.iter_mut() {
            if let Some(n) = map(p) {
                *p = n;
            }
        }
        self.collapsed_folders = self
            .collapsed_folders
            .iter()
            .map(|s| map(s).unwrap_or_else(|| s.clone()))
            .collect();
        // Widget ids for folders are `folder:<rel>`; every
        // per-widget map/set/list follows, including added
        // subfolder widgets nested under the renamed folder.
        fn remap_id(map: &dyn Fn(&str) -> Option<String>, id: &str) -> Option<String> {
            id.strip_prefix("folder:")
                .and_then(|rel| map(rel))
                .map(|n| folder_widget_id(&n))
        }
        fn remap_keys<V>(map: &dyn Fn(&str) -> Option<String>, m: &mut HashMap<String, V>) {
            let keys: Vec<String> = m.keys().cloned().collect();
            for k in keys {
                if let Some(n) = remap_id(map, &k) {
                    if let Some(v) = m.remove(&k) {
                        m.insert(n, v);
                    }
                }
            }
        }
        fn remap_set(map: &dyn Fn(&str) -> Option<String>, set: &mut HashSet<String>) {
            *set = set
                .iter()
                .map(|id| remap_id(map, id).unwrap_or_else(|| id.clone()))
                .collect();
        }
        remap_keys(&map, &mut self.folded);
        remap_keys(&map, &mut self.limits);
        remap_keys(&map, &mut self.inner_scroll);
        remap_keys(&map, &mut self.layouts);
        remap_set(&map, &mut self.show_all);
        remap_set(&map, &mut self.hidden);
        for id in self.order.iter_mut() {
            if let Some(n) = remap_id(&map, id) {
                *id = n;
            }
        }
        for f in self.extra_folders.iter_mut() {
            if let Some(n) = map(f) {
                *f = n;
            }
        }
        let icon_keys: Vec<String> = self.folder_icons.keys().cloned().collect();
        for k in icon_keys {
            if let Some(n) = map(&k) {
                if let Some(v) = self.folder_icons.remove(&k) {
                    self.folder_icons.insert(n, v);
                }
            }
        }
    }

    /// After a delete: drop pins/collapsed state under `rel`.
    pub fn forget_prefix(&mut self, rel: &str) {
        let under = |s: &str| s == rel || s.starts_with(&format!("{rel}/"));
        self.pinned.retain(|p| !under(p));
        self.collapsed_folders.retain(|s| !under(s));
        self.extra_folders.retain(|f| !under(f));
        let dead = |id: &String| {
            id.strip_prefix("folder:").is_some_and(|r| under(r))
        };
        self.order.retain(|id| !dead(id));
        self.hidden.retain(|id| !dead(id));
        self.layouts.retain(|id, _| !dead(id));
        self.limits.retain(|id, _| !dead(id));
        self.folded.retain(|id, _| !dead(id));
        self.show_all.retain(|id| !dead(id));
        self.inner_scroll.retain(|id, _| !dead(id));
        self.folder_icons.retain(|rel_path, _| !under(rel_path));
    }
}

/// Per-widget layout (Part C Step 2). Tree is the default
/// for folders; Compact/Detailed flatten a folder's notes;
/// Link is the header only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WidgetLayout {
    Tree,
    Compact,
    Detailed,
    Link,
}

impl WidgetLayout {
    pub const ALL: [WidgetLayout; 4] = [
        WidgetLayout::Tree,
        WidgetLayout::Compact,
        WidgetLayout::Detailed,
        WidgetLayout::Link,
    ];
    pub fn as_str(&self) -> &'static str {
        match self {
            WidgetLayout::Tree => "tree",
            WidgetLayout::Compact => "compact",
            WidgetLayout::Detailed => "detailed",
            WidgetLayout::Link => "link",
        }
    }
    pub fn from_str(s: &str) -> Option<WidgetLayout> {
        WidgetLayout::ALL.iter().copied().find(|l| l.as_str() == s)
    }
    pub fn label(&self) -> &'static str {
        match self {
            WidgetLayout::Tree => "Tree",
            WidgetLayout::Compact => "Compact",
            WidgetLayout::Detailed => "Detailed",
            WidgetLayout::Link => "Link",
        }
    }
}

/// Item-limit choices in the widget menu (0 = all).
pub const LIMIT_CHOICES: [usize; 4] = [6, 10, 20, 0];

/// Widget ids: stable strings so Step 2 order/hidden/layout
/// state survives folder renames via remap_prefix.
pub fn folder_widget_id(rel: &str) -> String {
    format!("folder:{rel}")
}
pub const PINNED_ID: &str = "pinned";
pub const RECENT_ID: &str = "recent";
pub const NOTES_ID: &str = "notes";
pub const TRASH_ID: &str = "trash";

/// Count rows a tree would show (respecting collapsed folders)
/// without allocating — the "Show all (N)" label needs the total
/// even when rendering is capped at the limit.
pub fn count_visible_rows(
    entries: &[crate::vault::VaultEntry],
    collapsed: &HashSet<String>,
) -> usize {
    let mut n = 0;
    for e in entries {
        n += 1;
        if let crate::vault::VaultEntry::Folder { rel_path, children, .. } = e {
            if !collapsed.contains(rel_path) {
                n += count_visible_rows(children, collapsed);
            }
        }
    }
    n
}

/// Flatten a tree into (entry, depth) rows, stopping after
/// `cap` rows so a 2,000-note vault never builds 2,000 rows
/// for a widget that only shows 6.
pub fn flatten_rows<'a>(
    entries: &'a [crate::vault::VaultEntry],
    collapsed: &HashSet<String>,
    cap: usize,
) -> Vec<(&'a crate::vault::VaultEntry, usize)> {
    let mut out = Vec::new();
    flatten_into(entries, 0, collapsed, cap, &mut out);
    out
}

fn flatten_into<'a>(
    entries: &'a [crate::vault::VaultEntry],
    depth: usize,
    collapsed: &HashSet<String>,
    cap: usize,
    out: &mut Vec<(&'a crate::vault::VaultEntry, usize)>,
) {
    for e in entries {
        if out.len() >= cap {
            return;
        }
        out.push((e, depth));
        if let crate::vault::VaultEntry::Folder { rel_path, children, .. } = e {
            if !collapsed.contains(rel_path) {
                flatten_into(children, depth + 1, collapsed, cap, out);
            }
        }
    }
}

/// Flatten a tree to its notes only (Compact/Detailed
/// layouts), stopping after `cap` so a huge folder never
/// builds rows nobody sees. Returns (rows, total notes).
pub fn flatten_notes<'a>(
    entries: &'a [crate::vault::VaultEntry],
    cap: usize,
) -> (Vec<&'a crate::vault::VaultEntry>, usize) {
    fn walk<'a>(
        entries: &'a [crate::vault::VaultEntry],
        cap: usize,
        out: &mut Vec<&'a crate::vault::VaultEntry>,
        total: &mut usize,
    ) {
        for e in entries {
            match e {
                crate::vault::VaultEntry::Note { .. } => {
                    *total += 1;
                    if out.len() < cap {
                        out.push(e);
                    }
                }
                crate::vault::VaultEntry::Folder { children, .. } => {
                    walk(children, cap, out, total)
                }
            }
        }
    }
    let mut out = Vec::new();
    let mut total = 0;
    walk(entries, cap, &mut out, &mut total);
    (out, total)
}

/// Does this widget's tree contain the active note (for the
/// clay dot on a folded block)?
pub fn tree_contains(entries: &[crate::vault::VaultEntry], rel: &str) -> bool {
    entries.iter().any(|e| match e {
        crate::vault::VaultEntry::Note { rel_path, .. } => rel_path == rel,
        crate::vault::VaultEntry::Folder { children, .. } => tree_contains(children, rel),
    })
}

/// Detailed-layout preview for one note: first meaningful
/// line + edited label. Read on a background thread for
/// visible rows only and cached by (mtime, length); the
/// sidebar never reads note bodies on the UI thread.
#[derive(Debug, Clone, PartialEq)]
pub struct NoteDetail {
    pub first_line: String,
    pub edited: String,
    /// (mtime secs, mtime nanos, byte length) at read time.
    pub stamp: (u64, u32, u64),
}

pub fn detail_stamp(path: &Path) -> Option<(u64, u32, u64)> {
    let meta = std::fs::metadata(path).ok()?;
    let modified = meta.modified().ok()?;
    let dur = modified.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some((dur.as_secs(), dur.subsec_nanos(), meta.len()))
}

/// Read at most 16 KiB: a first line never needs the whole
/// note, and a 1,000-block note must not stall the sidebar.
pub fn read_note_detail(vault_root: &Path, rel: &str) -> Option<NoteDetail> {
    use std::io::Read;
    let mut path = vault_root.to_path_buf();
    for part in rel.split('/').filter(|p| !p.is_empty()) {
        path.push(part);
    }
    let stamp = detail_stamp(&path)?;
    let mut buf = Vec::new();
    std::fs::File::open(&path)
        .ok()?
        .take(16 * 1024)
        .read_to_end(&mut buf)
        .ok()?;
    let text = String::from_utf8_lossy(&buf);
    // A description is the note's own summary: it wins over
    // the first body line in Detailed rows (Step 3).
    let first_line = crate::note_meta::parse_meta(&text)
        .description
        .filter(|d| !d.trim().is_empty())
        .unwrap_or_else(|| first_meaningful_line(&text));
    Some(NoteDetail {
        first_line,
        edited: edited_label(stamp.0),
        stamp,
    })
}

/// First line worth previewing: skip frontmatter, blanks and
/// headings (the row already shows the title); strip the
/// Markdown that would read as noise at caption size.
pub fn first_meaningful_line(text: &str) -> String {
    let mut lines = text.lines();
    let mut first_heading: Option<String> = None;
    // Frontmatter: only when the file opens with ---.
    let mut peekable = lines.by_ref().peekable();
    if peekable.peek().is_some_and(|l| l.trim() == "---") {
        peekable.next();
        for line in peekable.by_ref() {
            if line.trim() == "---" || line.trim() == "..." {
                break;
            }
        }
    }
    for raw in peekable {
        let line = raw.trim();
        if line.is_empty() || line == "---" || line.starts_with("```") {
            continue;
        }
        if let Some(rest) = line.strip_prefix('#') {
            if first_heading.is_none() {
                let h = rest.trim_start_matches('#').trim();
                if !h.is_empty() {
                    first_heading = Some(clean_inline(h));
                }
            }
            continue;
        }
        let cleaned = clean_inline(line);
        if !cleaned.is_empty() {
            return cleaned;
        }
    }
    first_heading.unwrap_or_default()
}

fn clean_inline(line: &str) -> String {
    let mut s = line.trim().to_string();
    for prefix in ["> ", "- [ ] ", "- [x] ", "- [X] ", "- ", "* ", "+ "] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest.trim().to_string();
            break;
        }
    }
    // Numbered list marker.
    if let Some((n, rest)) = s.split_once(". ") {
        if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) {
            s = rest.trim().to_string();
        }
    }
    // Images vanish; links keep their text.
    while let Some(start) = s.find("![") {
        if let Some(end) = s[start..].find("](") {
            if let Some(close) = s[start + end..].find(')') {
                s.replace_range(start..start + end + close + 1, "");
                continue;
            }
        }
        break;
    }
    while let Some(start) = s.find('[') {
        if let Some(mid) = s[start..].find("](") {
            if let Some(close) = s[start + mid..].find(')') {
                let label = s[start + 1..start + mid].to_string();
                s.replace_range(start..start + mid + close + 1, &label);
                continue;
            }
        }
        break;
    }
    s = s.replace("**", "").replace("__", "").replace('`', "");
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Short edited label for the narrow sidebar: "Today /
/// Yesterday / 3d ago / 12 Dec 2025" (UTC days, matching
/// today_ad's basis). The row tooltip carries the name.
pub fn edited_label(mtime_secs: u64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (now / 86_400) as i64 - (mtime_secs / 86_400) as i64;
    match days {
        i64::MIN..=0 => "Today".to_string(),
        1 => "Yesterday".to_string(),
        2..=30 => format!("{days}d ago"),
        _ => {
            let (y, m, d) = civil_from_unix_days((mtime_secs / 86_400) as i64);
            const MONTHS: [&str; 12] = [
                "Jan", "Feb", "Mar", "Apr", "May", "Jun",
                "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
            ];
            format!("{d} {} {y}", MONTHS[(m - 1) as usize])
        }
    }
}

fn civil_from_unix_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::VaultEntry;

    fn note(rel: &str) -> VaultEntry {
        VaultEntry::Note {
            name: rel.trim_end_matches(".md").into(),
            rel_path: rel.into(),
        }
    }
    fn folder(rel: &str, children: Vec<VaultEntry>) -> VaultEntry {
        VaultEntry::Folder {
            name: rel.into(),
            rel_path: rel.into(),
            children,
        }
    }

    #[test]
    fn flatten_caps_and_respects_collapsed() {
        let tree = vec![
            folder("A", vec![note("A/1.md"), note("A/2.md"), folder("A/B", vec![note("A/B/3.md")])]),
            note("root.md"),
        ];
        let none = HashSet::new();
        assert_eq!(count_visible_rows(&tree, &none), 6);
        assert_eq!(flatten_rows(&tree, &none, 3).len(), 3);
        let mut collapsed = HashSet::new();
        collapsed.insert("A".to_string());
        assert_eq!(count_visible_rows(&tree, &collapsed), 2);
        let rows = flatten_rows(&tree, &collapsed, usize::MAX);
        assert_eq!(rows.len(), 2);
        assert!(tree_contains(&tree, "A/B/3.md"));
        assert!(!tree_contains(&tree, "A/nope.md"));
    }

    #[test]
    fn state_round_trip_and_remap() {
        let dir = std::env::temp_dir().join(format!("lifeos-widgets-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut st = WidgetState::default();
        assert_eq!(st.limit("pinned"), DEFAULT_LIMIT);
        assert_eq!(st.visible_cap("pinned"), DEFAULT_LIMIT);
        st.show_all.insert("pinned".into());
        assert_eq!(st.visible_cap("pinned"), usize::MAX);
        st.toggle_pin("02-Projects/ITTI.md");
        st.folded.insert("folder:02-Projects".into(), true);
        st.save(&dir).unwrap();
        let mut loaded = WidgetState::load(&dir);
        assert!(loaded.is_pinned("02-Projects/ITTI.md"));
        assert!(loaded.is_folded("folder:02-Projects"));
        loaded.remap_prefix("02-Projects", "Projects");
        assert!(loaded.is_pinned("Projects/ITTI.md"));
        assert!(loaded.is_folded("folder:Projects"));
        loaded.forget_prefix("Projects");
        assert!(loaded.pinned.is_empty());
        // Missing file = defaults, never an error.
        let empty = WidgetState::load(&dir.join("nope"));
        assert!(empty.pinned.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn order_hidden_layout_limit_and_reset() {
        let defaults: Vec<String> = ["pinned", "recent", "folder:A", "notes", "trash"]
            .iter().map(|s| s.to_string()).collect();
        let mut st = WidgetState::default();
        assert_eq!(st.ordered_ids(&defaults), defaults);
        // Drag Trash to the top; a new top-level folder then
        // slots in at its default place (before Notes).
        st.move_in_order(&defaults, "trash", 0);
        assert_eq!(st.order[0], "trash");
        let mut defaults2 = defaults.clone();
        defaults2.insert(3, "folder:B".into());
        let ordered = st.ordered_ids(&defaults2);
        assert_eq!(ordered[0], "trash");
        assert!(ordered.iter().position(|x| x == "folder:B").unwrap()
            < ordered.iter().position(|x| x == "notes").unwrap());
        // Stale ids drop out.
        st.order.push("folder:Gone".into());
        assert!(!st.ordered_ids(&defaults).contains(&"folder:Gone".to_string()));
        // Layout + limit round-trip through the stored forms.
        st.set_layout("folder:A", WidgetLayout::Detailed);
        assert_eq!(st.layout("folder:A"), WidgetLayout::Detailed);
        st.set_layout("folder:A", WidgetLayout::Tree);
        assert!(!st.layouts.contains_key("folder:A"));
        st.show_all.insert("folder:A".into());
        st.set_limit("folder:A", 20);
        assert_eq!(st.limit("folder:A"), 20);
        assert!(!st.show_all.contains("folder:A"), "new limit re-caps");
        st.set_limit("folder:A", 0);
        assert_eq!(st.visible_cap("folder:A"), usize::MAX);
        // Extra subfolder widget + hide + rename remap.
        assert!(st.add_extra_folder("A/Sub"));
        assert!(!st.add_extra_folder("A/Sub"));
        st.set_layout("folder:A/Sub", WidgetLayout::Compact);
        assert!(st.toggle_hidden("folder:A/Sub"));
        st.remap_prefix("A", "Alpha");
        assert_eq!(st.extra_folders, vec!["Alpha/Sub".to_string()]);
        assert_eq!(st.layout("folder:Alpha/Sub"), WidgetLayout::Compact);
        assert!(st.hidden.contains("folder:Alpha/Sub"));
        st.remove_extra_folder("Alpha/Sub");
        assert!(st.extra_folders.is_empty());
        assert!(!st.hidden.contains("folder:Alpha/Sub"));
        // Reset clears arrangement, keeps pins.
        st.toggle_pin("Alpha/x.md");
        st.toggle_hidden("recent");
        st.reset_to_default();
        assert!(st.order.is_empty() && st.hidden.is_empty() && st.layouts.is_empty());
        assert!(st.is_pinned("Alpha/x.md"));
        // Delete forgets nested widget state.
        st.add_extra_folder("Alpha/Sub");
        st.forget_prefix("Alpha");
        assert!(st.extra_folders.is_empty());
    }

    #[test]
    fn flatten_notes_caps_and_counts() {
        let tree = vec![
            folder("A", vec![note("A/1.md"), folder("A/B", vec![note("A/B/2.md")])]),
            note("root.md"),
        ];
        let (rows, total) = flatten_notes(&tree, 2);
        assert_eq!(total, 3);
        assert_eq!(rows.len(), 2);
    }

    #[test]
    fn first_line_skips_frontmatter_and_markup() {
        assert_eq!(
            first_meaningful_line("---\nicon: x\n---\n# Title\n\n- [ ] Ship **Billing UI** [docs](https://x)\n"),
            "Ship Billing UI docs"
        );
        assert_eq!(first_meaningful_line("# Only heading\n"), "Only heading");
        assert_eq!(first_meaningful_line("\n\n> quoted line\n"), "quoted line");
        assert_eq!(first_meaningful_line(""), "");
        assert_eq!(civil_from_unix_days(0), (1970, 1, 1));
        assert_eq!(civil_from_unix_days(20_000), (2024, 10, 4));
    }

}

