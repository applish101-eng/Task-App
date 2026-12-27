//! Sidebar widget state (Part C Step 1), persisted in
//! `vault/.lifeos/widgets.json`. Losing the file only resets
//! the look (fold/scroll/pins/limits) — notes are never in it.
//! Step 2 (edit widgets + layouts) builds on `order`, `hidden`
//! and `layouts`, which are stored now but not yet editable.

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
    /// Step 2: widget order / hidden set / layout per widget.
    pub order: Vec<String>,
    pub hidden: HashSet<String>,
    pub layouts: HashMap<String, String>,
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
        // Widget ids for folders are `folder:<rel>`.
        let old_id = format!("folder:{old}");
        let new_id = format!("folder:{new}");
        if let Some(v) = self.folded.remove(&old_id) {
            self.folded.insert(new_id.clone(), v);
        }
        if let Some(v) = self.limits.remove(&old_id) {
            self.limits.insert(new_id.clone(), v);
        }
        if self.show_all.remove(&old_id) {
            self.show_all.insert(new_id.clone());
        }
        if let Some(v) = self.inner_scroll.remove(&old_id) {
            self.inner_scroll.insert(new_id, v);
        }
    }

    /// After a delete: drop pins/collapsed state under `rel`.
    pub fn forget_prefix(&mut self, rel: &str) {
        let under = |s: &str| s == rel || s.starts_with(&format!("{rel}/"));
        self.pinned.retain(|p| !under(p));
        self.collapsed_folders.retain(|s| !under(s));
    }
}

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

/// Does this widget's tree contain the active note (for the
/// clay dot on a folded block)?
pub fn tree_contains(entries: &[crate::vault::VaultEntry], rel: &str) -> bool {
    entries.iter().any(|e| match e {
        crate::vault::VaultEntry::Note { rel_path, .. } => rel_path == rel,
        crate::vault::VaultEntry::Folder { children, .. } => tree_contains(children, rel),
    })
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
}
