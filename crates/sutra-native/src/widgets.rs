//! Saved sidebar/vault look state, persisted in
//! `vault/.lifeos/widgets.json` (the file name stays for
//! compatibility). Sidebar Part 1 removed the folder
//! widgets; what still lives here is pins, folder icons and
//! recent icon picks, plus the old widget arrangement fields
//! kept so an existing file round-trips untouched. Losing
//! the file only resets pins/icons — notes are never in it.


use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};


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
                .map(|n| format!("folder:{n}"))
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

/// (mtime secs, mtime nanos, byte length) stamp for cache
/// invalidation (note metadata reads).
pub fn detail_stamp(path: &Path) -> Option<(u64, u32, u64)> {
    let meta = std::fs::metadata(path).ok()?;
    let modified = meta.modified().ok()?;
    let dur = modified.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some((dur.as_secs(), dur.subsec_nanos(), meta.len()))
}

/// Read at most 16 KiB: a first line never needs the whole

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_round_trip_and_remap() {
        let dir = std::env::temp_dir().join(format!("lifeos-widgets-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut st = WidgetState::default();
        st.toggle_pin("02-Projects/ITTI.md");
        st.folded.insert("folder:02-Projects".into(), true);
        st.save(&dir).unwrap();
        let mut loaded = WidgetState::load(&dir);
        assert!(loaded.is_pinned("02-Projects/ITTI.md"));
        assert_eq!(loaded.folded.get("folder:Projects"), None);
        loaded.remap_prefix("02-Projects", "Projects");
        assert!(loaded.is_pinned("Projects/ITTI.md"));
        assert_eq!(loaded.folded.get("folder:Projects"), Some(&true));
        loaded.forget_prefix("Projects");
        assert!(loaded.pinned.is_empty());
        // Missing file = defaults, never an error.
        let empty = WidgetState::load(&dir.join("nope"));
        assert!(empty.pinned.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
