//! Markdown vault: plain `.md` files on disk are the record for notes.
//! SQLite stays the engine for tasks/board/calendar and an index/cache;
//! deleting the database (or this app) never traps the notes.
//!
//! Rules enforced here:
//! - writes are atomic (temp file in the same folder + rename),
//! - nothing is ever overwritten silently (imports and creates take a
//!   numeric suffix on collision; the editor checks mtime before save),
//! - delete means move into `vault/.trash/`, never a hard delete,
//! - hidden folders (`.lifeos`, `.trash`, `.git`, …) stay out of the tree.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use sutra_db::Db;

#[derive(Debug, Clone, PartialEq)]
pub enum VaultEntry {
    Folder {
        name: String,
        /// Vault-relative path, `/`-separated on every platform.
        rel_path: String,
        children: Vec<VaultEntry>,
    },
    Note {
        /// File stem (no `.md`).
        name: String,
        rel_path: String,
    },
}

impl VaultEntry {
    pub fn rel_path(&self) -> &str {
        match self {
            VaultEntry::Folder { rel_path, .. } => rel_path,
            VaultEntry::Note { rel_path, .. } => rel_path,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Vault {
    pub root: PathBuf,
}

fn is_hidden(name: &str) -> bool {
    name.starts_with('.')
}

fn is_markdown(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("md"))
}

/// Make a title safe as a file/folder name on Windows and everywhere else.
pub fn sanitize_filename(title: &str) -> String {
    let mut out: String = title
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if (c as u32) < 0x20 => '-',
            c => c,
        })
        .collect();
    out = out.trim().trim_matches('.').trim().to_string();
    if out.chars().count() > 80 {
        out = out.chars().take(80).collect::<String>().trim_end().to_string();
    }
    if out.is_empty() {
        "Untitled".to_string()
    } else {
        out
    }
}

impl Vault {
    pub fn new(root: PathBuf) -> Vault {
        Vault { root }
    }

    pub fn exists(&self) -> bool {
        self.root.is_dir()
    }

    pub fn display_name(&self) -> String {
        self.root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.root.display().to_string())
    }

    fn abs(&self, rel_path: &str) -> PathBuf {
        let mut p = self.root.clone();
        for part in rel_path.split('/').filter(|s| !s.is_empty()) {
            p.push(part);
        }
        p
    }

    /// Absolute path for a vault-relative path (image assets,
    /// metadata heads). Callers resolve links through
    /// note_meta::resolve_vault_link first, so this never
    /// escapes the vault.
    pub fn abs_path(&self, rel_path: &str) -> PathBuf {
        self.abs(rel_path)
    }

    pub fn entry_exists(&self, rel_path: &str) -> bool {
        self.abs(rel_path).exists()
    }

    /// Copy an uploaded image into `assets/` (Step 3: note
    /// icons, covers). Never overwrites: a name clash takes
    /// a numeric suffix. Returns the vault-relative path
    /// (`assets/<name>`). Only PNG/JPEG — the formats the
    /// image decoder is built with.
    pub fn copy_asset(&self, src: &Path) -> Result<String, String> {
        let ext = src
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        if !matches!(ext.as_str(), "png" | "jpg" | "jpeg") {
            return Err("Only PNG or JPEG images can be used here.".to_string());
        }
        let stem = src
            .file_stem()
            .map(|s| sanitize_filename(&s.to_string_lossy()))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "image".to_string());
        std::fs::create_dir_all(self.root.join("assets"))
            .map_err(|e| format!("Could not create assets folder: {e}"))?;
        let rel = self.unique_rel("assets", &stem, &format!(".{ext}"));
        let dest = self.abs(&rel);
        // Copy via a temp file in assets/ so a crash never
        // leaves a half-written image under its final name.
        let stamp = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let tmp = self
            .root
            .join("assets")
            .join(format!(".lifeos-tmp-{}-{stamp}", std::process::id()));
        let result = std::fs::copy(src, &tmp)
            .and_then(|_| std::fs::rename(&tmp, &dest));
        if result.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        result.map_err(|e| format!("Could not copy image into the vault: {e}"))?;
        Ok(rel)
    }

    /// Write image bytes into `assets/` (pasted images),
    /// never overwriting: a name clash takes a numeric
    /// suffix. Same temp-then-rename discipline as
    /// `copy_asset`. Returns the vault-relative path.
    pub fn write_asset_bytes(
        &self,
        stem: &str,
        ext: &str,
        bytes: &[u8],
    ) -> Result<String, String> {
        let ext = ext.to_ascii_lowercase();
        if !matches!(ext.as_str(), "png" | "jpg" | "jpeg") {
            return Err("Only PNG or JPEG images can be used here.".to_string());
        }
        let stem = sanitize_filename(stem);
        let stem = if stem.is_empty() { "image".to_string() } else { stem };
        std::fs::create_dir_all(self.root.join("assets"))
            .map_err(|e| format!("Could not create assets folder: {e}"))?;
        let rel = self.unique_rel("assets", &stem, &format!(".{ext}"));
        let dest = self.abs(&rel);
        let stamp = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let tmp = self
            .root
            .join("assets")
            .join(format!(".lifeos-tmp-{}-{stamp}", std::process::id()));
        let result = std::fs::write(&tmp, bytes)
            .and_then(|_| std::fs::rename(&tmp, &dest));
        if result.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        result.map_err(|e| format!("Could not save image into the vault: {e}"))?;
        Ok(rel)
    }

    pub fn note_exists(&self, rel_path: &str) -> bool {
        self.abs(rel_path).is_file()
    }

    /// Folder tree of the vault: folders first, then notes, each sorted
    /// by name (case-insensitive). Hidden folders and non-Markdown files
    /// are skipped; `assets/` shows as a folder like any other.
    pub fn scan(&self) -> Vec<VaultEntry> {
        self.scan_dir(&self.root, "")
    }

    fn scan_dir(&self, dir: &Path, rel_prefix: &str) -> Vec<VaultEntry> {
        let mut folders: Vec<VaultEntry> = Vec::new();
        let mut notes: Vec<VaultEntry> = Vec::new();
        let Ok(read) = std::fs::read_dir(dir) else {
            return Vec::new();
        };
        for entry in read.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if is_hidden(&name) {
                continue;
            }
            let path = entry.path();
            let rel = if rel_prefix.is_empty() {
                name.clone()
            } else {
                format!("{rel_prefix}/{name}")
            };
            if path.is_dir() {
                let children = self.scan_dir(&path, &rel);
                folders.push(VaultEntry::Folder { name, rel_path: rel, children });
            } else if path.is_file() && is_markdown(&path) {
                let stem = path
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| name.clone());
                notes.push(VaultEntry::Note { name: stem, rel_path: rel });
            }
        }
        let key = |e: &VaultEntry| match e {
            VaultEntry::Folder { name, .. } => name.to_lowercase(),
            VaultEntry::Note { name, .. } => name.to_lowercase(),
        };
        folders.sort_by_key(key);
        notes.sort_by_key(key);
        folders.extend(notes);
        folders
    }

    /// Read a note's text and modification time. Lossy UTF-8: a note
    /// with odd bytes still opens instead of erroring.
    pub fn read_note(&self, rel_path: &str) -> std::io::Result<(String, Option<SystemTime>)> {
        let path = self.abs(rel_path);
        let bytes = std::fs::read(&path)?;
        let mtime = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        Ok((String::from_utf8_lossy(&bytes).into_owned(), mtime))
    }

    pub fn note_mtime(&self, rel_path: &str) -> Option<SystemTime> {
        std::fs::metadata(self.abs(rel_path))
            .and_then(|m| m.modified())
            .ok()
    }

    /// Atomic write: temp file in the same folder, flushed, then renamed
    /// over the target — a crash mid-save never leaves a torn note.
    pub fn write_note_atomic(&self, rel_path: &str, text: &str) -> std::io::Result<()> {
        let path = self.abs(rel_path);
        let parent = path.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| self.root.clone());
        std::fs::create_dir_all(&parent)?;
        let stamp = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let tmp = parent.join(format!(".lifeos-tmp-{}-{stamp}", std::process::id()));
        let result = (|| -> std::io::Result<()> {
            use std::io::Write;
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(text.as_bytes())?;
            f.sync_all()?;
            drop(f);
            std::fs::rename(&tmp, &path)
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        result
    }

    /// First free `stem.ext` in a folder, taking " 2", " 3", … on
    /// collision. `ext` includes the dot, or is empty for folders.
    fn unique_rel(&self, folder_rel: &str, stem: &str, ext: &str) -> String {
        let mut candidate = format!("{stem}{ext}");
        let mut n = 2;
        while self.abs(&join_rel(folder_rel, &candidate)).exists() {
            candidate = format!("{stem} {n}{ext}");
            n += 1;
        }
        join_rel(folder_rel, &candidate)
    }

    /// Create a note with a `# Title` heading. Returns its rel path.
    pub fn create_note(&self, folder_rel: &str, title: &str) -> std::io::Result<String> {
        let stem = sanitize_filename(title);
        let rel = self.unique_rel(folder_rel, &stem, ".md");
        self.write_note_atomic(&rel, &format!("# {stem}\n\n"))?;
        Ok(rel)
    }

    pub fn create_folder(&self, parent_rel: &str, name: &str) -> std::io::Result<String> {
        let stem = sanitize_filename(name);
        let rel = self.unique_rel(parent_rel, &stem, "");
        std::fs::create_dir_all(self.abs(&rel))?;
        Ok(rel)
    }

    /// Rename a note or folder in place (same parent). Notes keep `.md`.
    /// Returns the new rel path.
    pub fn rename(&self, rel_path: &str, new_name: &str) -> std::io::Result<String> {
        let (parent_rel, _) = split_rel(rel_path);
        let is_note = self.abs(rel_path).is_file();
        let stem = sanitize_filename(new_name);
        let ext = if is_note { ".md" } else { "" };
        let target_rel = join_rel(parent_rel, &format!("{stem}{ext}"));
        if target_rel == rel_path {
            return Ok(rel_path.to_string());
        }
        let new_rel = self.unique_rel(parent_rel, &stem, ext);
        std::fs::rename(self.abs(rel_path), self.abs(&new_rel))?;
        Ok(new_rel)
    }

    /// Move a note or folder into `vault/.trash/` — recoverable, never
    /// a hard delete.
    pub fn delete_to_trash(&self, rel_path: &str) -> std::io::Result<()> {
        let trash = self.root.join(".trash");
        std::fs::create_dir_all(&trash)?;
        let name = rel_path.rsplit('/').next().unwrap_or(rel_path).to_string();
        let (stem, ext) = match name.rfind('.') {
            Some(i) if i > 0 => (name[..i].to_string(), name[i..].to_string()),
            _ => (name.clone(), String::new()),
        };
        let dest_rel = self.unique_rel(".trash", &stem, &ext);
        std::fs::rename(self.abs(rel_path), self.abs(&dest_rel))
    }

    /// Move a note or folder into `dest_folder_rel` ("" = root).
    /// Never overwrites: a name clash, a move into itself or a
    /// descendant, or a missing destination is refused with a
    /// message the UI can show. Returns the new rel path.
    pub fn move_entry(&self, rel_path: &str, dest_folder_rel: &str) -> Result<String, String> {
        let src = self.abs(rel_path);
        if !src.exists() {
            return Err(format!("\"{rel_path}\" no longer exists."));
        }
        if dest_folder_rel == rel_path
            || dest_folder_rel.starts_with(&format!("{rel_path}/"))
        {
            return Err("A folder cannot move inside itself.".to_string());
        }
        let (parent_rel, name) = split_rel(rel_path);
        if parent_rel == dest_folder_rel {
            return Ok(rel_path.to_string()); // already there: no-op
        }
        let dest_dir = self.abs(dest_folder_rel);
        if !dest_dir.is_dir() {
            return Err(format!("Destination folder \"{dest_folder_rel}\" does not exist."));
        }
        let dest_rel = join_rel(dest_folder_rel, name);
        if self.abs(&dest_rel).exists() {
            return Err(format!(
                "Not moved: \"{name}\" already exists in {}. Nothing was overwritten.",
                if dest_folder_rel.is_empty() { "the vault root" } else { dest_folder_rel }
            ));
        }
        std::fs::rename(&src, self.abs(&dest_rel))
            .map_err(|e| format!("Move failed: {e}"))?;
        Ok(dest_rel)
    }

    /// Top level of `.trash/`: (name, is_folder), folders first.
    /// The Part 2 Trash view lists these; restore moves them back.
    pub fn trash_entries(&self) -> Vec<(String, bool)> {
        let trash = self.root.join(".trash");
        let mut folders = Vec::new();
        let mut notes = Vec::new();
        if let Ok(read) = std::fs::read_dir(&trash) {
            for entry in read.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.starts_with(".lifeos-tmp") {
                    continue;
                }
                if entry.path().is_dir() {
                    folders.push((name, true));
                } else {
                    // Notes and removed attachments/files alike:
                    // one Trash lists everything in .trash/.
                    notes.push((name, false));
                }
            }
        }
        folders.sort();
        notes.sort();
        folders.extend(notes);
        folders
    }

    /// Restore a trashed entry into `dest_folder_rel` ("" = root).
    /// Never overwrites: a clash is refused with a message.
    pub fn restore_trash(&self, name: &str, dest_folder_rel: &str) -> Result<String, String> {
        let src = self.root.join(".trash").join(name);
        if !src.exists() {
            return Err(format!("\"{name}\" is no longer in Trash."));
        }
        let dest_rel = join_rel(dest_folder_rel, name);
        if self.abs(&dest_rel).exists() {
            return Err(format!(
                "Not restored: \"{name}\" already exists in {}. Nothing was overwritten.",
                if dest_folder_rel.is_empty() { "the vault root" } else { dest_folder_rel }
            ));
        }
        if !self.abs(dest_folder_rel).is_dir() {
            return Err(format!("Destination folder \"{dest_folder_rel}\" does not exist."));
        }
        std::fs::rename(&src, self.abs(&dest_rel))
            .map_err(|e| format!("Restore failed: {e}"))?;
        Ok(dest_rel)
    }

    /// Delete a trashed entry for good (Part 2 Trash view;
    /// Part 6 unifies Trash app-wide later). Only a top-level
    /// `.trash/` name is accepted — anything with a path
    /// separator or `..` is refused, so this can never reach
    /// outside `.trash/`. The caller confirms first.
    pub fn delete_trash_forever(&self, name: &str) -> Result<(), String> {
        if name.is_empty()
            || name.contains('/')
            || name.contains('\\')
            || name == "."
            || name == ".."
        {
            return Err(format!("\"{name}\" is not a Trash entry."));
        }
        let path = self.root.join(".trash").join(name);
        if !path.exists() {
            return Err(format!("\"{name}\" is no longer in Trash."));
        }
        let result = if path.is_dir() {
            std::fs::remove_dir_all(&path)
        } else {
            std::fs::remove_file(&path)
        };
        result.map_err(|e| format!("Delete forever failed: {e}"))
    }


    /// Part 6 duplicate: copy a note or folder beside itself as
    /// "<name> copy" (numeric suffix on clash, never overwrites).
    pub fn duplicate_entry(&self, rel_path: &str) -> Result<String, String> {
        let src = self.abs(rel_path);
        if !src.exists() { return Err(format!("\"{rel_path}\" no longer exists.")); }
        let (parent_rel, name) = split_rel(rel_path);
        let (stem, ext) = if src.is_file() {
            match name.rfind('.') {
                Some(i) if i > 0 => (&name[..i], &name[i..]),
                _ => (name, ""),
            }
        } else { (name, "") };
        let dest_rel = self.unique_rel(parent_rel, &format!("{stem} copy"), ext);
        fn copy_tree(src: &Path, dest: &Path) -> std::io::Result<()> {
            if src.is_dir() {
                std::fs::create_dir_all(dest)?;
                for e in std::fs::read_dir(src)?.flatten() {
                    copy_tree(&e.path(), &dest.join(e.file_name()))?;
                }
                Ok(())
            } else { std::fs::copy(src, dest).map(|_| ()) }
        }
        copy_tree(&src, &self.abs(&dest_rel)).map_err(|e| format!("Duplicate failed: {e}"))?;
        Ok(dest_rel)
    }

    /// Part 6: empty `.trash/` for good. Caller confirms first;
    /// only ever called from an explicit Empty Trash action.
    pub fn empty_trash(&self) -> Result<usize, String> {
        let mut n = 0;
        for (name, _) in self.trash_entries() {
            self.delete_trash_forever(&name)?;
            n += 1;
        }
        // Non-note files (attachments removed to Trash) too.
        let trash = self.root.join(".trash");
        if let Ok(read) = std::fs::read_dir(&trash) {
            for e in read.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if name.starts_with(".lifeos-tmp") { continue; }
                self.delete_trash_forever(&name)?;
                n += 1;
            }
        }
        Ok(n)
    }

    /// Part 6 attachments: every file under `assets/` (rel paths).
    pub fn list_assets(&self) -> Vec<String> {
        fn walk(dir: &Path, prefix: &str, out: &mut Vec<String>) {
            if let Ok(read) = std::fs::read_dir(dir) {
                for e in read.flatten() {
                    let name = e.file_name().to_string_lossy().into_owned();
                    if name.starts_with('.') { continue; }
                    let rel = format!("{prefix}/{name}");
                    if e.path().is_dir() { walk(&e.path(), &rel, out); }
                    else { out.push(rel); }
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.root.join("assets"), "assets", &mut out);
        out.sort();
        out
    }

    /// Assets no note references (by file name in any .md text,
    /// frontmatter included — covers/icons count as used).
    pub fn unused_assets(&self) -> Vec<String> {
        let mut texts = String::new();
        fn walk(dir: &Path, texts: &mut String) {
            if let Ok(read) = std::fs::read_dir(dir) {
                for e in read.flatten() {
                    let name = e.file_name().to_string_lossy().into_owned();
                    if name.starts_with('.') || name == "assets" { continue; }
                    if e.path().is_dir() { walk(&e.path(), texts); }
                    else if is_markdown(&e.path()) {
                        if let Ok(t) = std::fs::read_to_string(e.path()) {
                            texts.push_str(&t);
                            texts.push('\n');
                        }
                    }
                }
            }
        }
        walk(&self.root, &mut texts);
        self.list_assets().into_iter().filter(|rel| {
            let name = rel.rsplit('/').next().unwrap_or(rel);
            !texts.contains(name) && !texts.contains(rel.as_str())
        }).collect()
    }

    /// Rename an asset and rewrite every note link that named it
    /// (plain name and rel-path forms). Clash refused.
    pub fn rename_asset(&self, rel: &str, new_stem: &str) -> Result<String, String> {
        let src = self.abs(rel);
        if !src.is_file() { return Err(format!("\"{rel}\" no longer exists.")); }
        let (parent_rel, name) = split_rel(rel);
        let ext = name.rfind('.').map(|i| &name[i..]).unwrap_or("");
        let stem = sanitize_filename(new_stem);
        let dest_rel = join_rel(parent_rel, &format!("{stem}{ext}"));
        if dest_rel == rel { return Ok(rel.to_string()); }
        if self.abs(&dest_rel).exists() {
            return Err(format!("Not renamed: \"{stem}{ext}\" already exists. Nothing was overwritten."));
        }
        std::fs::rename(&src, self.abs(&dest_rel)).map_err(|e| format!("Rename failed: {e}"))?;
        self.rewrite_asset_links(rel, &dest_rel);
        Ok(dest_rel)
    }

    /// Replace an asset's bytes with another file's (same name,
    /// links keep working). Old bytes go to `.trash/` first.
    pub fn replace_asset(&self, rel: &str, src: &Path) -> Result<(), String> {
        let dest = self.abs(rel);
        if !dest.is_file() { return Err(format!("\"{rel}\" no longer exists.")); }
        let trash = self.root.join(".trash");
        std::fs::create_dir_all(&trash).map_err(|e| e.to_string())?;
        let name = rel.rsplit('/').next().unwrap_or(rel);
        let (stem, ext) = match name.rfind('.') {
            Some(i) if i > 0 => (&name[..i], &name[i..]),
            _ => (name, ""),
        };
        let backup_rel = self.unique_rel(".trash", &format!("{stem} replaced"), ext);
        std::fs::copy(&dest, self.abs(&backup_rel)).map_err(|e| format!("Replace failed: {e}"))?;
        std::fs::copy(src, &dest).map_err(|e| format!("Replace failed: {e}"))?;
        Ok(())
    }

    /// Remove an asset to Trash (recoverable, links untouched so
    /// Restore brings the image back exactly).
    pub fn remove_asset(&self, rel: &str) -> Result<(), String> {
        self.delete_to_trash(rel).map_err(|e| format!("Remove failed: {e}"))
    }

    fn rewrite_asset_links(&self, old_rel: &str, new_rel: &str) {
        let old_name = old_rel.rsplit('/').next().unwrap_or(old_rel);
        let new_name = new_rel.rsplit('/').next().unwrap_or(new_rel);
        fn walk(vault: &Vault, dir: &Path, old_rel: &str, new_rel: &str, old_name: &str, new_name: &str) {
            if let Ok(read) = std::fs::read_dir(dir) {
                for e in read.flatten() {
                    let name = e.file_name().to_string_lossy().into_owned();
                    if name.starts_with('.') || name == "assets" { continue; }
                    if e.path().is_dir() { walk(vault, &e.path(), old_rel, new_rel, old_name, new_name); }
                    else if is_markdown(&e.path()) {
                        if let Ok(text) = std::fs::read_to_string(e.path()) {
                            if text.contains(old_name) {
                                let next = text.replace(old_rel, new_rel).replace(old_name, new_name);
                                if next != text {
                                    let rel = e.path().strip_prefix(&vault.root).unwrap()
                                        .to_string_lossy().replace('\\', "/");
                                    let _ = vault.write_note_atomic(&rel, &next);
                                }
                            }
                        }
                    }
                }
            }
        }
        walk(self, &self.root.clone(), old_rel, new_rel, old_name, new_name);
    }

    /// Filename + content substring search, case-insensitive, capped.
    /// Returns (rel_path, snippet line) pairs.
    pub fn search(&self, query: &str) -> Vec<(String, String)> {
        self.search_capped(query, 50, false)
    }

    /// All-notes search (Part 2): every match, no 50 cap, so a
    /// 2,000-note vault lists all of them. A title-only match
    /// still carries a line to show under the result (the
    /// description, else the first body line).
    pub fn search_all(&self, query: &str) -> Vec<(String, String)> {
        self.search_capped(query, usize::MAX, true)
    }

    fn search_capped(
        &self,
        query: &str,
        cap: usize,
        snippet_fallback: bool,
    ) -> Vec<(String, String)> {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::new();
        self.search_dir(&self.root, "", &q, cap, snippet_fallback, &mut out);
        out.truncate(cap.min(out.len()));
        out
    }

    fn search_dir(
        &self,
        dir: &Path,
        rel_prefix: &str,
        q: &str,
        cap: usize,
        snippet_fallback: bool,
        out: &mut Vec<(String, String)>,
    ) {
        if out.len() >= cap {
            return;
        }
        let Ok(read) = std::fs::read_dir(dir) else {
            return;
        };
        let mut entries: Vec<_> = read.flatten().collect();
        entries.sort_by_key(|e| e.file_name().to_string_lossy().to_lowercase());
        for entry in entries {
            if out.len() >= cap {
                return;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if is_hidden(&name) {
                continue;
            }
            let path = entry.path();
            let rel = if rel_prefix.is_empty() {
                name.clone()
            } else {
                format!("{rel_prefix}/{name}")
            };
            if path.is_dir() {
                self.search_dir(&path, &rel, q, cap, snippet_fallback, out);
            } else if path.is_file() && is_markdown(&path) {
                let name_hit = name.to_lowercase().contains(q);
                let text = std::fs::read(&path)
                    .map(|b| String::from_utf8_lossy(&b).into_owned())
                    .unwrap_or_default();
                // Frontmatter is metadata, not content: search
                // the body, plus the description (which is the
                // note's own summary line).
                let meta = crate::note_meta::parse_meta(&text);
                let desc_hit = meta
                    .description
                    .as_ref()
                    .filter(|d| d.to_lowercase().contains(q))
                    .cloned();
                let line_hit = crate::note_meta::body_text(&text)
                    .lines()
                    .find(|l| l.to_lowercase().contains(q))
                    .map(|l| l.trim().chars().take(120).collect::<String>());
                if name_hit || line_hit.is_some() || desc_hit.is_some() {
                    let snippet = line_hit.or(desc_hit).unwrap_or_else(|| {
                        if snippet_fallback {
                            crate::note_meta::body_text(&text)
                                .lines()
                                .map(str::trim)
                                .find(|l| !l.is_empty())
                                .map(|l| {
                                    l.trim_start_matches('#')
                                        .trim()
                                        .chars()
                                        .take(120)
                                        .collect::<String>()
                                })
                                .unwrap_or_default()
                        } else {
                            String::new()
                        }
                    });
                    out.push((rel, snippet));
                }
            }
        }
    }

    /// Create the Career OS structure. Existing files are never touched;
    /// only missing folders/templates are added.
    pub fn seed_career_os(&self) -> std::io::Result<()> {
        for dir in [
            "00-Map",
            "01-Skills",
            "02-Projects",
            "03-Learning",
            "04-Jobs",
            "05-Decisions",
            "06-Weekly",
            "assets",
            ".lifeos",
        ] {
            std::fs::create_dir_all(self.root.join(dir))?;
        }
        let templates: &[(&str, &str)] = &[
            ("00-Map/Career-Map.md", include_str!("../assets/career-map-seed.md")),
            (
                "01-Skills/Skills.md",
                "# Skills\n\nWhat I can do, how well, and what to learn next.\n\n## Strong\n\n- \n\n## Learning\n\n- \n\n## Gaps\n\n- \n",
            ),
            (
                "02-Projects/Projects.md",
                "# Projects\n\nOne note per project in this folder: what it is, my role, links, screenshots in `../assets/`.\n\n- \n",
            ),
            (
                "03-Learning/Learning.md",
                "# Learning\n\nNotes from courses, articles and practice. One note per topic.\n\n- \n",
            ),
            (
                "04-Jobs/Jobs.md",
                "# Jobs\n\nRoles I am watching or applied to: company, role, link, date, status, next step.\n\n| Company | Role | Applied | Status | Next step |\n|---|---|---|---|---|\n|  |  |  |  |  |\n",
            ),
            (
                "05-Decisions/Decisions.md",
                "# Decisions\n\nBig calls and why I made them, newest first.\n\n## \n\n- Decision:\n- Why:\n- Date:\n",
            ),
            (
                "06-Weekly/Weekly.md",
                "# Weekly\n\nOne note per week in this folder (for example `2026-W52.md`): done, learned, next week.\n",
            ),
        ];
        for (rel, text) in templates {
            if !self.abs(rel).exists() {
                self.write_note_atomic(rel, text)?;
            }
        }
        Ok(())
    }

    /// Export every SQLite page to a `.md` file: ancestor titles become
    /// folders, the page title becomes the filename, block text becomes
    /// the body. Collisions take a numeric suffix — existing files are
    /// never overwritten. Returns how many notes were written.
    pub fn import_pages(&self, db: &Db, workspace_id: &str) -> Result<usize, String> {
        let pages = db
            .list_pages_full(workspace_id)
            .map_err(|e| format!("Could not read pages: {e}"))?;
        let titles: HashMap<&str, &str> =
            pages.iter().map(|p| (p.id.as_str(), p.title.as_str())).collect();
        let parents: HashMap<&str, Option<&str>> =
            pages.iter().map(|p| (p.id.as_str(), p.parent_id.as_deref())).collect();

        let folder_of = |page_id: &str| -> String {
            let mut chain: Vec<String> = Vec::new();
            let mut cur = parents.get(page_id).copied().flatten();
            let mut guard = 0;
            while let Some(pid) = cur {
                guard += 1;
                if guard > 32 {
                    break;
                }
                let title = titles.get(pid).copied().unwrap_or("Untitled");
                chain.push(sanitize_filename(if title.is_empty() { "Untitled" } else { title }));
                cur = parents.get(pid).copied().flatten();
            }
            chain.reverse();
            chain.join("/")
        };

        let mut written = 0;
        for page in &pages {
            let title = if page.title.trim().is_empty() {
                "Untitled".to_string()
            } else {
                page.title.clone()
            };
            let stem = sanitize_filename(&title);
            let rel = self.unique_rel(&folder_of(&page.id), &stem, ".md");
            let body = db
                .get_page_blocks(&page.id)
                .map(|blocks| {
                    blocks
                        .iter()
                        .map(|b| sutra_db::extract_text(&b.content_json))
                        .collect::<Vec<_>>()
                        .join("\n")
                })
                .unwrap_or_default();
            let text = if body.trim().is_empty() {
                format!("# {title}\n")
            } else if body.trim_start().starts_with('#') {
                format!("{body}\n")
            } else {
                format!("# {title}\n\n{body}\n")
            };
            self.write_note_atomic(&rel, &text)
                .map_err(|e| format!("Could not write {rel}: {e}"))?;
            written += 1;
        }
        Ok(written)
    }
}

fn join_rel(folder_rel: &str, name: &str) -> String {
    if folder_rel.is_empty() {
        name.to_string()
    } else {
        format!("{folder_rel}/{name}")
    }
}

fn split_rel(rel_path: &str) -> (&str, &str) {
    match rel_path.rfind('/') {
        Some(i) => (&rel_path[..i], &rel_path[i + 1..]),
        None => ("", rel_path),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn temp_vault() -> Vault {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let root = std::env::temp_dir().join(format!(
            "sutra-vault-test-{}-{n}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("create temp vault");
        Vault::new(root)
    }

    #[test]
    fn sanitize_strips_windows_illegal_chars() {
        assert_eq!(sanitize_filename("a/b\\c:d*e?f\"g<h>i|j"), "a-b-c-d-e-f-g-h-i-j");
        assert_eq!(sanitize_filename("  ...  "), "Untitled");
        assert_eq!(sanitize_filename(""), "Untitled");
        assert_eq!(sanitize_filename("Career Map"), "Career Map");
    }

    #[test]
    fn write_read_and_scan_round_trip() {
        let v = temp_vault();
        v.write_note_atomic("00-Map/Career-Map.md", "# Map\nhello\n").unwrap();
        v.write_note_atomic("notes.txt", "not markdown").unwrap();
        v.write_note_atomic(".lifeos/index.md", "hidden").unwrap();
        std::fs::create_dir_all(v.root.join("assets")).unwrap();

        let (text, mtime) = v.read_note("00-Map/Career-Map.md").unwrap();
        assert_eq!(text, "# Map\nhello\n");
        assert!(mtime.is_some());

        let tree = v.scan();
        // Folders first (00-Map, assets), .txt and .lifeos excluded.
        assert_eq!(tree.len(), 2);
        match &tree[0] {
            VaultEntry::Folder { name, children, .. } => {
                assert_eq!(name, "00-Map");
                assert_eq!(children.len(), 1);
                assert_eq!(children[0].rel_path(), "00-Map/Career-Map.md");
            }
            other => panic!("expected folder, got {other:?}"),
        }
        assert_eq!(tree[1].rel_path(), "assets");
        let _ = std::fs::remove_dir_all(&v.root);
    }

    #[test]
    fn create_note_suffixes_on_collision_and_search_finds_content() {
        let v = temp_vault();
        let a = v.create_note("", "Ideas").unwrap();
        let b = v.create_note("", "Ideas").unwrap();
        assert_eq!(a, "Ideas.md");
        assert_eq!(b, "Ideas 2.md");
        v.write_note_atomic("01-Skills/Skills.md", "# Skills\nFigma design systems\n")
            .unwrap();
        let hits = v.search("figma");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].0, "01-Skills/Skills.md");
        assert!(hits[0].1.contains("Figma"));
        assert_eq!(v.search("ideas").len(), 2);
        let _ = std::fs::remove_dir_all(&v.root);
    }

    #[test]
    fn rename_and_delete_to_trash() {
        let v = temp_vault();
        let rel = v.create_note("02-Projects", "ITTI").unwrap();
        let renamed = v.rename(&rel, "ITTI website").unwrap();
        assert_eq!(renamed, "02-Projects/ITTI website.md");
        assert!(v.note_exists(&renamed));
        v.delete_to_trash(&renamed).unwrap();
        assert!(!v.note_exists(&renamed));
        assert!(v.root.join(".trash/ITTI website.md").is_file());
        // Second delete of the same name suffixes inside .trash.
        let rel2 = v.create_note("", "ITTI website").unwrap();
        v.delete_to_trash(&rel2).unwrap();
        assert!(v.root.join(".trash/ITTI website 2.md").is_file());
        let _ = std::fs::remove_dir_all(&v.root);
    }

    #[test]
    fn seed_creates_structure_without_overwriting() {
        let v = temp_vault();
        v.seed_career_os().unwrap();
        assert!(v.note_exists("00-Map/Career-Map.md"));
        assert!(v.note_exists("04-Jobs/Jobs.md"));
        assert!(v.root.join("assets").is_dir());
        assert!(v.root.join(".lifeos").is_dir());
        let (map, _) = v.read_note("00-Map/Career-Map.md").unwrap();
        assert!(!map.trim().is_empty());
        // Edit, re-seed: the edit survives.
        v.write_note_atomic("00-Map/Career-Map.md", "my edit\n").unwrap();
        v.seed_career_os().unwrap();
        let (map2, _) = v.read_note("00-Map/Career-Map.md").unwrap();
        assert_eq!(map2, "my edit\n");
        let _ = std::fs::remove_dir_all(&v.root);
    }

    #[test]
    fn import_pages_nests_and_never_overwrites() {
        let v = temp_vault();
        let db = Db::open_in_memory().unwrap();
        db.migrate().unwrap();
        let ws = db.get_or_create_default_workspace("Personal").unwrap();
        let parent = db.create_page(&ws, None, "Projects").unwrap();
        let child = db.create_page(&ws, Some(&parent), "ITTI: website").unwrap();
        let blocks = vec![sutra_db::BlockIn {
            id: "b1".into(),
            block_type: "text".into(),
            content_json: "{\"text\":\"Hello vault\"}".into(),
            sort_key: "0000".into(),
        }];
        db.save_page_blocks(&child, &blocks).unwrap();

        // Pre-existing file with the child's target name must survive.
        v.write_note_atomic("Projects/ITTI- website.md", "keep me\n").unwrap();

        let n = v.import_pages(&db, &ws).unwrap();
        assert_eq!(n, 2);
        assert!(v.note_exists("Projects.md"));
        let (kept, _) = v.read_note("Projects/ITTI- website.md").unwrap();
        assert_eq!(kept, "keep me\n");
        let (imported, _) = v.read_note("Projects/ITTI- website 2.md").unwrap();
        assert!(imported.contains("# ITTI: website"));
        assert!(imported.contains("Hello vault"));
        let _ = std::fs::remove_dir_all(&v.root);
    }
    #[test]
    fn move_never_overwrites_and_trash_restores() {
        let v = temp_vault();
        v.create_note("A", "Ideas").unwrap();
        v.create_note("B", "Ideas").unwrap();
        // Clash in B: refused, both files untouched.
        let err = v.move_entry("A/Ideas.md", "B").unwrap_err();
        assert!(err.contains("already exists"), "{err}");
        assert!(v.note_exists("A/Ideas.md") && v.note_exists("B/Ideas.md"));
        // Into itself / descendant: refused.
        assert!(v.move_entry("A", "A").is_err());
        v.create_folder("A", "Sub").unwrap();
        assert!(v.move_entry("A", "A/Sub").is_err());
        // Same parent: no-op success.
        assert_eq!(v.move_entry("A/Ideas.md", "A").unwrap(), "A/Ideas.md");
        // Real move to root, then trash + restore.
        assert_eq!(v.move_entry("A/Ideas.md", "").unwrap(), "Ideas.md");
        v.delete_to_trash("Ideas.md").unwrap();
        assert_eq!(v.trash_entries(), vec![("Ideas.md".to_string(), false)]);
        assert_eq!(v.restore_trash("Ideas.md", "B").unwrap_err().contains("already exists"), true);
        assert_eq!(v.restore_trash("Ideas.md", "").unwrap(), "Ideas.md");
        assert!(v.trash_entries().is_empty());
        let _ = std::fs::remove_dir_all(&v.root);
    }

    #[test]
    fn external_edit_changes_mtime_for_conflict_guard() {
        // save_note refuses to overwrite when disk mtime differs
        // from load time; an external edit must move the mtime.
        let vault = temp_vault();
        vault.write_note_atomic("a.md", "one").unwrap();
        let (_, loaded_mtime) = vault.read_note("a.md").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(vault.abs("a.md"), "edited outside").unwrap();
        let disk_mtime = vault.note_mtime("a.md");
        assert!(disk_mtime.is_some());
        assert_ne!(disk_mtime, loaded_mtime);
    }
    #[test]
    fn copy_asset_never_overwrites_and_rejects_other_formats() {
        let v = temp_vault();
        let src_dir = v.root.join("src");
        std::fs::create_dir_all(&src_dir).unwrap();
        let src = src_dir.join("My Pic.png");
        std::fs::write(&src, b"png-bytes").unwrap();
        let first = v.copy_asset(&src).unwrap();
        assert_eq!(first, "assets/My Pic.png");
        std::fs::write(&src, b"other-bytes").unwrap();
        let second = v.copy_asset(&src).unwrap();
        assert_eq!(second, "assets/My Pic 2.png");
        assert_eq!(
            std::fs::read(v.abs_path(&first)).unwrap(),
            b"png-bytes",
            "first copy untouched"
        );
        let gif = src_dir.join("anim.gif");
        std::fs::write(&gif, b"gif").unwrap();
        assert!(v.copy_asset(&gif).is_err());
    }

    #[test]
    fn rename_keeps_frontmatter_and_search_uses_description() {
        let v = temp_vault();
        v.write_note_atomic(
            "02-Projects/Billing UI.md",
            "---\nicon: \"emoji:🚀\"\ndescription: \"Checkout redesign\"\n---\n# Billing UI\n\nBody.\n",
        )
        .unwrap();
        // Description is searchable; frontmatter keys are not.
        assert_eq!(v.search("checkout").len(), 1);
        assert_eq!(v.search("emoji:").len(), 0);
        let new_rel = v.rename("02-Projects/Billing UI.md", "Billing redesign").unwrap();
        assert_eq!(new_rel, "02-Projects/Billing redesign.md");
        let (text, _) = v.read_note(&new_rel).unwrap();
        assert!(text.contains("icon: \"emoji:🚀\""));
        assert!(text.contains("# Billing UI"));
    }

    #[test]
    fn write_asset_bytes_never_overwrites() {
        let v = temp_vault();
        let first = v.write_asset_bytes("pasted image", "png", b"one").unwrap();
        let second = v.write_asset_bytes("pasted image", "png", b"two").unwrap();
        assert_ne!(first, second);
        assert_eq!(std::fs::read(v.abs_path(&first)).unwrap(), b"one");
        assert_eq!(std::fs::read(v.abs_path(&second)).unwrap(), b"two");
        assert!(v.write_asset_bytes("x", "gif", b"").is_err());
    }
    #[test]
    fn search_all_is_uncapped_and_title_match_has_a_line() {
        let v = temp_vault();
        for i in 0..60 {
            v.write_note_atomic(&format!("Bulk/Note {i:02}.md"), "# T\nshared needle\n")
                .unwrap();
        }
        v.write_note_atomic("Needle title.md", "# Heading\nFirst body line\n")
            .unwrap();
        // Palette search stays capped at 50.
        assert_eq!(v.search("needle").len(), 50);
        let all = v.search_all("needle");
        assert_eq!(all.len(), 61);
        let title_only = all.iter().find(|(rel, _)| rel == "Needle title.md").unwrap();
        assert_eq!(title_only.1, "Heading");
        let _ = std::fs::remove_dir_all(&v.root);
    }

    #[test]
    fn delete_trash_forever_only_inside_trash() {
        let v = temp_vault();
        let rel = v.create_note("", "Gone").unwrap();
        v.delete_to_trash(&rel).unwrap();
        v.create_folder("", "Folder").unwrap();
        v.create_note("Folder", "Inside").unwrap();
        v.delete_to_trash("Folder").unwrap();
        // Path escapes are refused and touch nothing.
        assert!(v.delete_trash_forever("../Gone.md").is_err());
        assert!(v.delete_trash_forever("..").is_err());
        assert!(v.root.join(".trash/Gone.md").is_file());
        v.delete_trash_forever("Gone.md").unwrap();
        assert!(!v.root.join(".trash/Gone.md").exists());
        v.delete_trash_forever("Folder").unwrap();
        assert!(!v.root.join(".trash/Folder").exists());
        assert!(v.delete_trash_forever("Gone.md").is_err());
        let _ = std::fs::remove_dir_all(&v.root);
    }

    /// Perf proof (Part 2): 2,000 notes, search + scan timings.
    /// Ignored in the normal run; run with
    /// `cargo test --release -p sutra-native perf_2000 -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn perf_2000_notes_search_and_scan() {
        let v = temp_vault();
        for i in 0..2000 {
            let folder = format!("Folder {:02}", i % 40);
            v.write_note_atomic(
                &format!("{folder}/Note {i:04}.md"),
                &format!("# Note {i}\n\nBody line about design systems {i}.\nSecond line.\n"),
            )
            .unwrap();
        }
        let t = std::time::Instant::now();
        let tree = v.scan();
        let scan_ms = t.elapsed().as_secs_f64() * 1000.0;
        fn count(entries: &[VaultEntry]) -> usize {
            entries
                .iter()
                .map(|e| match e {
                    VaultEntry::Note { .. } => 1,
                    VaultEntry::Folder { children, .. } => count(children),
                })
                .sum()
        }
        assert_eq!(count(&tree), 2000);
        let t = std::time::Instant::now();
        let hits = v.search_all("design systems 1999");
        let search_ms = t.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(hits.len(), 1);
        let t = std::time::Instant::now();
        let hits = v.search_all("design systems");
        let search_all_ms = t.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(hits.len(), 2000);
        println!(
            "PERF2000 scan={scan_ms:.1}ms search_one={search_ms:.1}ms search_all2000={search_all_ms:.1}ms"
        );
        let _ = std::fs::remove_dir_all(&v.root);
    }


    #[test]
    fn part6_duplicate_assets_unused_and_empty_trash() {
        let v = temp_vault();
        let note = v.create_note("", "Alpha").unwrap();
        let copy = v.duplicate_entry(&note).unwrap();
        assert_eq!(copy, "Alpha copy.md");
        let folder = v.create_folder("", "Proj").unwrap();
        v.create_note(&folder, "Inside").unwrap();
        let fcopy = v.duplicate_entry(&folder).unwrap();
        assert!(v.abs(&format!("{fcopy}/Inside.md")).is_file());
        // assets: used vs unused, rename rewrites links, replace, remove
        std::fs::create_dir_all(v.root.join("assets")).unwrap();
        std::fs::write(v.root.join("assets/used.png"), b"one").unwrap();
        std::fs::write(v.root.join("assets/orphan.png"), b"two").unwrap();
        v.write_note_atomic(&note, "# Alpha\n\n![x](assets/used.png)\n").unwrap();
        assert_eq!(v.unused_assets(), vec!["assets/orphan.png".to_string()]);
        let renamed = v.rename_asset("assets/used.png", "hero").unwrap();
        assert_eq!(renamed, "assets/hero.png");
        assert!(v.read_note(&note).unwrap().0.contains("assets/hero.png"));
        let src = v.root.join("new-bytes.png");
        std::fs::write(&src, b"three").unwrap();
        v.replace_asset("assets/hero.png", &src).unwrap();
        assert_eq!(std::fs::read(v.root.join("assets/hero.png")).unwrap(), b"three");
        v.remove_asset("assets/orphan.png").unwrap();
        assert!(v.trash_entries().iter().any(|(n, _)| n == "orphan.png"));
        // empty trash only via explicit call
        v.delete_to_trash(&copy).unwrap();
        assert!(v.empty_trash().unwrap() >= 2);
        assert!(v.trash_entries().is_empty());
    }
}
