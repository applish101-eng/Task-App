//! Block controls UI (Part C Step 4, chunks 1-2): hover + /
//! drag-handle painting helpers, the slash menu, the handle
//! menu (Turn into / Duplicate / Copy / Delete / Move to
//! note) and the buffer actions behind them. Pure transforms
//! live in `blocks.rs`; `centre.rs` owns the editor state and
//! calls in here. Every action splices the buffer (untouched
//! bytes stay byte-identical), marks it dirty for autosave
//! and pushes one undo entry.

use std::ops::Range;
use std::time::Instant;

use eframe::egui::{self, Rect, Sense};

use crate::app::SutraApp;
use crate::blocks::{self, BlockKind, DocSnap, UndoEntry};
use crate::icons::Icon;
use crate::theme::Palette;
use crate::tokens;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SlashStage {
    #[default]
    Kinds,
    /// Picking the target note for "Link to note"; the
    /// editor text after `/` is the filter.
    Notes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuView {
    Root,
    TurnInto,
    MoveTo,
    LinkTo,
}

#[derive(Clone, Debug)]
pub struct BlockMenu {
    pub range: Range<usize>,
    pub anchor: egui::Pos2,
    pub view: MenuView,
    pub sel: usize,
    pub filter: String,
    pub filter_focus: bool,
}

/// Keyboard intent for the open handle menu, consumed by
/// centre.rs before the editor widgets see the keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuKey {
    Up,
    Down,
    Enter,
    Escape,
    Back,
}

/// An in-progress drag reorder (chunk 2). `vis` are the
/// visible-block indices being dragged (one, or the whole
/// multi-selection); `drop_before` is the visible index the
/// drop line sits before (None = after the last block).
#[derive(Clone, Debug)]
pub struct DragState {
    pub vis: Vec<usize>,
    pub ranges: Vec<Range<usize>>,
    pub drop_before: Option<usize>,
    pub active: bool,
}

/// Inline link prompt in the selection toolbar: the
/// captured selection (char indices in the editing block)
/// survives the URL field taking focus.
#[derive(Clone, Debug, Default)]
pub struct LinkPrompt {
    pub lo: usize,
    pub hi: usize,
    pub url: String,
    pub focus: bool,
}

#[derive(Clone, Default)]
pub struct BlockUiState {
    pub menu: Option<BlockMenu>,
    pub menu_rect: Option<Rect>,
    pub menu_key: Option<MenuKey>,
    pub slash_stage: SlashStage,
    pub slash_sel: usize,
    pub slash_query_seen: String,
    pub slash_dismissed: Option<String>,
    /// "+" insert opened the slash menu on an empty block
    /// before the user typed `/`.
    pub slash_forced: bool,
    /// The last change was a block action, so Ctrl+Z means
    /// block undo (not TextEdit's typing undo) until the
    /// next keystroke.
    pub undo_armed: bool,
    pub qa_done: bool,
    // --- chunk 2 ---
    pub drag: Option<DragState>,
    /// Grip pressed but drag threshold not yet crossed:
    /// keep its controls interacted or egui never reports
    /// drag_started once the pointer leaves the block.
    pub drag_pending: Option<usize>,
    /// Multi-selected visible-block indices, sorted.
    pub selected: Vec<usize>,
    pub select_anchor: Option<usize>,
    pub multi_turn_open: bool,
    /// Folded heading keys (level + raw text + occurrence).
    /// View-only temp state; the file never changes.
    pub folded: std::collections::HashSet<String>,
    pub link_prompt: Option<LinkPrompt>,
    /// Last non-empty text selection in the editing block,
    /// so a toolbar click (which may move focus) still
    /// knows what to wrap.
    pub toolbar_sel: Option<(usize, usize)>,
    /// Measured block heights by (raw-block hash, width) for
    /// visible-only rendering of long notes (C8).
    pub height_cache: std::collections::HashMap<(u64, u32), f32>,
    pub perf_frames: u64,
    pub perf_total_ms: f64,
    pub perf_max_ms: f64,
    pub qa2_done: bool,
    pub multi_rect: Option<Rect>,
    pub toolbar_rect: Option<Rect>,
}

/// What a menu action asks centre.rs to do with the editor.
pub enum MenuOutcome {
    None,
    CloseEditor,
    FocusBlock {
        start: usize,
        text: String,
        cursor: usize,
    },
}

pub fn kind_icon(kind: BlockKind) -> Option<Icon> {
    Some(match kind {
        BlockKind::Text => Icon::Type,
        BlockKind::H1 | BlockKind::H2 | BlockKind::H3 => return None,
        BlockKind::Bullet => Icon::List,
        BlockKind::Numbered => Icon::ListOrdered,
        BlockKind::Checkbox => Icon::ListChecks,
        BlockKind::Toggle => Icon::ChevronRight,
        BlockKind::Quote => Icon::Quote,
        BlockKind::Code => Icon::Code,
        BlockKind::Divider => Icon::Minus,
        BlockKind::Table => Icon::Table,
        BlockKind::Image => Icon::Image,
        BlockKind::LinkNote => Icon::Link,
    })
}

/// One 32px menu row: icon (or H1/H2/H3 glyph), label,
/// quiet hint / chevron at the right. Selected = raised
/// fill (skill §8); hover selects too.
#[allow(clippy::too_many_arguments)]
fn menu_row(
    ui: &mut egui::Ui,
    pal: &Palette,
    icon: Option<Icon>,
    glyph: Option<&str>,
    label: &str,
    hint: &str,
    selected: bool,
    danger: bool,
    chevron: bool,
    check: bool,
) -> egui::Response {
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2(width, tokens::ROW_H),
        Sense::click(),
    );
    if selected || resp.hovered() {
        ui.painter()
            .rect_filled(rect, tokens::RADIUS_CONTROL, pal.accent_bg);
    }
    let color = if danger { pal.error } else { pal.text };
    let icon_rect = Rect::from_center_size(
        egui::pos2(
            rect.left() + tokens::S3 + crate::icons::ICON_SM / 2.0,
            rect.center().y,
        ),
        egui::vec2(crate::icons::ICON_SM, crate::icons::ICON_SM),
    );
    if let Some(icon) = icon {
        crate::icons::paint(ui.painter(), icon, icon_rect, pal.secondary);
    } else if let Some(glyph) = glyph {
        ui.painter().text(
            icon_rect.center(),
            egui::Align2::CENTER_CENTER,
            glyph,
            egui::FontId::new(
                tokens::TYPE_CAPTION.size,
                egui::FontFamily::Name("Paragraph-Bold".into()),
            ),
            pal.secondary,
        );
    }
    let label_x = rect.left() + tokens::S3 + crate::icons::ICON_SM + tokens::S2;
    ui.painter().text(
        egui::pos2(label_x, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        tokens::TYPE_UI.font_id(),
        color,
    );
    if check {
        ui.painter().text(
            egui::pos2(rect.right() - tokens::S3, rect.center().y),
            egui::Align2::RIGHT_CENTER,
            "✓",
            tokens::TYPE_UI.font_id(),
            pal.accent,
        );
    } else if chevron {
        let chev = Rect::from_center_size(
            egui::pos2(
                rect.right() - tokens::S3 - crate::icons::ICON_SM / 2.0,
                rect.center().y,
            ),
            egui::vec2(crate::icons::ICON_SM, crate::icons::ICON_SM),
        );
        crate::icons::paint(ui.painter(), Icon::ChevronRight, chev, pal.muted);
    } else if !hint.is_empty() {
        ui.painter().text(
            egui::pos2(rect.right() - tokens::S3, rect.center().y),
            egui::Align2::RIGHT_CENTER,
            hint,
            tokens::TYPE_CAPTION.font_id(),
            pal.muted,
        );
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

fn kind_row(
    ui: &mut egui::Ui,
    pal: &Palette,
    kind: BlockKind,
    selected: bool,
    check: bool,
) -> egui::Response {
    let glyph = match kind {
        BlockKind::H1 => Some("H1"),
        BlockKind::H2 => Some("H2"),
        BlockKind::H3 => Some("H3"),
        _ => None,
    };
    menu_row(
        ui,
        pal,
        kind_icon(kind),
        glyph,
        kind.label(),
        kind.hint(),
        selected,
        false,
        false,
        check,
    )
}

/// Popover shell: raised surface, divider border, soft
/// shadow, 12px radius, 4px inner padding so row hover
/// fills never touch the edge (skill §7/§9.1).
fn menu_area(
    ctx: &egui::Context,
    pal: &Palette,
    id: &str,
    pos: egui::Pos2,
    body: impl FnOnce(&mut egui::Ui),
) -> Rect {
    popover_area(ctx, pal, id, pos, tokens::BLOCK_MENU_W, body)
}

/// Popover shell at an explicit width (menus, selection
/// toolbar, multi-select bar share the raised look).
fn popover_area(
    ctx: &egui::Context,
    pal: &Palette,
    id: &str,
    pos: egui::Pos2,
    width: f32,
    body: impl FnOnce(&mut egui::Ui),
) -> Rect {
    let screen = ctx.screen_rect();
    let pos = egui::pos2(
        pos.x.min(screen.right() - width - tokens::S2).max(screen.left() + tokens::S2),
        pos.y.min(screen.bottom() - tokens::S2),
    );
    let area = egui::Area::new(egui::Id::new(id))
        .order(egui::Order::Foreground)
        .fixed_pos(pos)
        .show(ctx, |ui| {
            egui::Frame::none()
                .fill(pal.elevated)
                .stroke(egui::Stroke::new(1.0, pal.border))
                .rounding(tokens::RADIUS_CARD)
                .inner_margin(egui::Margin::same(tokens::S1))
                .shadow(egui::epaint::Shadow {
                    offset: egui::vec2(0.0, 4.0),
                    blur: 16.0,
                    spread: 0.0,
                    color: egui::Color32::from_black_alpha(90),
                })
                .show(ui, |ui| {
                    ui.set_width(width - tokens::S2);
                    ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
                    body(ui);
                });
        });
    // If it still runs past the bottom, the Area is already
    // placed; egui clips. Callers anchor above the block
    // when space below is short (see centre.rs).
    area.response.rect
}

impl SutraApp {
    /// Every vault note as (rel, title), title-sorted,
    /// excluding the open note (move/link targets).
    pub fn vault_note_targets(&self) -> Vec<(String, String)> {
        fn walk(
            entries: &[crate::vault::VaultEntry],
            out: &mut Vec<(String, String)>,
        ) {
            for entry in entries {
                match entry {
                    crate::vault::VaultEntry::Note { name, rel_path } => {
                        out.push((rel_path.clone(), name.clone()));
                    }
                    crate::vault::VaultEntry::Folder { children, .. } => {
                        walk(children, out);
                    }
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.vault_tree, &mut out);
        if let Some(open) = &self.open_note {
            out.retain(|(rel, _)| rel != open);
        }
        out.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));
        out
    }

    fn current_rel(&self) -> Option<String> {
        self.open_note.clone()
    }

    /// Apply a new buffer as one undoable block action.
    fn apply_block_action(&mut self, label: &str, before: String, after: String) {
        self.block_undo.push(UndoEntry {
            label: label.to_string(),
            docs: vec![DocSnap {
                rel: self.current_rel(),
                before,
                after: after.clone(),
            }],
        });
        self.body_buf = after;
        self.dirty = true;
        self.last_edit = Some(Instant::now());
    }

    /// Push one undo entry for an in-editor transform
    /// (toolbar wrap, Tab nest, Ctrl+B) whose before/after
    /// buffers the caller already computed.
    pub fn push_undo_entry(&mut self, label: &str, before: String, after: String) {
        self.block_undo.push(UndoEntry {
            label: label.to_string(),
            docs: vec![DocSnap {
                rel: self.current_rel(),
                before,
                after,
            }],
        });
    }

    pub fn block_delete(&mut self, range: Range<usize>) {
        let before = self.body_buf.clone();
        let after = blocks::delete_block(&before, range);
        self.apply_block_action("Delete block", before, after);
        self.status = "Block deleted — Ctrl+Z to undo".to_string();
    }

    pub fn block_duplicate(&mut self, range: Range<usize>) {
        let Some(raw) = self.body_buf.get(range.clone()).map(|s| s.to_string()) else {
            return;
        };
        let before = self.body_buf.clone();
        let (after, _) = blocks::insert_after(&before, range, &raw);
        self.apply_block_action("Duplicate block", before, after);
        self.status = "Block duplicated — Ctrl+Z to undo".to_string();
    }

    /// Convert in place; returns (start, new text, cursor)
    /// for refocusing the editor on the converted block.
    pub fn block_convert(
        &mut self,
        range: Range<usize>,
        kind: BlockKind,
        extra: Option<&str>,
    ) -> Option<(usize, String, usize)> {
        let raw = self.body_buf.get(range.clone())?.to_string();
        let (new_raw, cursor) = blocks::convert_block(&raw, kind, extra);
        if new_raw == raw {
            return Some((range.start, new_raw, cursor));
        }
        let before = self.body_buf.clone();
        let after = crate::liveedit::splice(&before, range.clone(), &new_raw);
        self.apply_block_action(
            &format!("Turn into {}", kind.label().to_lowercase()),
            before,
            after,
        );
        Some((range.start, new_raw, cursor))
    }

    /// "+" insert: empty block below, returns its start.
    pub fn block_insert_below(&mut self, range: Range<usize>) -> usize {
        let before = self.body_buf.clone();
        let (after, inserted) = blocks::insert_after(&before, range, "");
        let start = inserted.start;
        self.apply_block_action("Insert block", before, after);
        start
    }

    // --- chunk 2 actions (each one undo entry) ---

    /// Drag / Alt+arrow / multi move: reorder blocks before
    /// byte `insert_before` (None = end). False = no-op.
    pub fn block_move_ranges(
        &mut self,
        ranges: &[Range<usize>],
        insert_before: Option<usize>,
    ) -> bool {
        let before = self.body_buf.clone();
        let after = blocks::move_blocks(&before, ranges, insert_before);
        if after == before {
            return false;
        }
        let label = if ranges.len() > 1 {
            "Move blocks"
        } else {
            "Move block"
        };
        self.apply_block_action(label, before, after);
        self.status = format!("{label} — Ctrl+Z to undo");
        true
    }

    pub fn block_delete_ranges(&mut self, ranges: &[Range<usize>]) -> bool {
        if ranges.is_empty() {
            return false;
        }
        let before = self.body_buf.clone();
        let after = blocks::delete_blocks(&before, ranges);
        if after == before {
            return false;
        }
        self.apply_block_action("Delete blocks", before, after);
        self.status = format!("{} blocks deleted — Ctrl+Z to undo", ranges.len());
        true
    }

    pub fn block_convert_ranges(
        &mut self,
        ranges: &[Range<usize>],
        kind: BlockKind,
    ) -> bool {
        let before = self.body_buf.clone();
        let after = blocks::convert_blocks(&before, ranges, kind);
        if after == before {
            return false;
        }
        self.apply_block_action(
            &format!("Turn blocks into {}", kind.label().to_lowercase()),
            before,
            after,
        );
        self.status = format!(
            "{} blocks turned into {} — Ctrl+Z to undo",
            ranges.len(),
            kind.label().to_lowercase()
        );
        true
    }

    /// Tab / Shift+Tab nest or unnest the given blocks.
    pub fn block_indent_ranges(
        &mut self,
        ranges: &[Range<usize>],
        outdent: bool,
    ) -> bool {
        let before = self.body_buf.clone();
        let Some(after) = blocks::indent_blocks(&before, ranges, outdent) else {
            self.status = if outdent {
                "Nothing to unnest here.".to_string()
            } else {
                "This block kind cannot nest (headings, code, tables stay put)."
                    .to_string()
            };
            return false;
        };
        self.apply_block_action(
            if outdent { "Unnest blocks" } else { "Nest blocks" },
            before,
            after,
        );
        true
    }

    /// Insert an image block after `range` (drop / paste),
    /// link already vault-relative from the open note.
    pub fn block_insert_image_after(
        &mut self,
        range: Range<usize>,
        alt: &str,
        link: &str,
    ) {
        let md = format!("![{alt}](<{link}>)");
        let before = self.body_buf.clone();
        let (after, _) = blocks::insert_after(&before, range, &md);
        self.apply_block_action("Insert image", before, after);
        self.status = "Image added to assets/ — Ctrl+Z to undo".to_string();
    }

    /// Copy a dropped image file into `assets/` and return
    /// the link as written from the open note.
    pub fn block_copy_dropped_image(
        &mut self,
        path: &std::path::Path,
    ) -> Option<String> {
        let vault = self.vault.clone()?;
        match vault.copy_asset(path) {
            Ok(asset) => {
                self.image_tex_cache.retain(|key, _| {
                    key.split_once('|').is_none_or(|(r, _)| r != asset)
                });
                let from = self
                    .open_note
                    .as_deref()
                    .map(crate::note_meta::note_dir)
                    .unwrap_or("");
                Some(crate::note_meta::relative_link(from, &asset))
            }
            Err(message) => {
                self.status = message;
                None
            }
        }
    }

    /// Save pasted clipboard image bytes (PNG) into
    /// `assets/` and return the link from the open note.
    pub fn block_save_pasted_image(&mut self, png: &[u8]) -> Option<String> {
        let vault = self.vault.clone()?;
        match vault.write_asset_bytes("pasted image", "png", png) {
            Ok(asset) => {
                let from = self
                    .open_note
                    .as_deref()
                    .map(crate::note_meta::note_dir)
                    .unwrap_or("");
                Some(crate::note_meta::relative_link(from, &asset))
            }
            Err(message) => {
                self.status = message;
                None
            }
        }
    }

    /// Move a block to another note: append there first
    /// (atomic write, mtime-guarded, never overwrites), then
    /// remove here. A crash between the two duplicates the
    /// block instead of losing it.
    pub fn block_move_to(&mut self, range: Range<usize>, target_rel: &str) -> bool {
        let Some(vault) = self.vault.clone() else {
            self.status = "Open a vault first.".to_string();
            return false;
        };
        let Some(raw) = self.body_buf.get(range.clone()).map(|s| s.to_string()) else {
            return false;
        };
        let (target_before, mtime) = match vault.read_note(target_rel) {
            Ok(v) => v,
            Err(e) => {
                self.status = format!("Could not read that note: {e}");
                return false;
            }
        };
        if vault.note_mtime(target_rel) != mtime {
            self.status = "That note changed on disk — try again.".to_string();
            return false;
        }
        let target_after = blocks::append_block(&target_before, &raw);
        if let Err(e) = vault.write_note_atomic(target_rel, &target_after) {
            self.status = format!("Could not write that note: {e}");
            return false;
        }
        let before = self.body_buf.clone();
        let after = blocks::delete_block(&before, range);
        self.block_undo.push(UndoEntry {
            label: "Move block".to_string(),
            docs: vec![
                DocSnap {
                    rel: self.current_rel(),
                    before,
                    after: after.clone(),
                },
                DocSnap {
                    rel: Some(target_rel.to_string()),
                    before: target_before,
                    after: target_after,
                },
            ],
        });
        self.body_buf = after;
        self.dirty = true;
        self.last_edit = Some(Instant::now());
        let title = target_rel
            .rsplit('/')
            .next()
            .unwrap_or(target_rel)
            .trim_end_matches(".md");
        self.status = format!("Block moved to {title} — Ctrl+Z to undo");
        true
    }

    /// Image picker for slash / Turn into: copy into vault
    /// `assets/` (never overwrites) and return the link as
    /// written from the open note. None = cancelled / error
    /// (status says which, quietly for cancel).
    pub fn block_pick_image_link(&mut self) -> Option<String> {
        match self.pick_and_copy_image() {
            Ok(asset) => {
                let from = self
                    .open_note
                    .as_deref()
                    .map(crate::note_meta::note_dir)
                    .unwrap_or("");
                Some(crate::note_meta::relative_link(from, &asset))
            }
            Err(message) => {
                if message != "No image chosen." {
                    self.status = message;
                }
                None
            }
        }
    }

    pub fn block_note_link(&self, target_rel: &str) -> String {
        let from = self
            .open_note
            .as_deref()
            .map(crate::note_meta::note_dir)
            .unwrap_or("");
        crate::note_meta::relative_link(from, target_rel)
    }

    /// Undo/redo one block action. Every touched document is
    /// checked before anything is written: the open buffer
    /// must still hold the action's result (or its before
    /// state, when autosave had not landed), and other notes
    /// must match on disk — an external edit refuses the
    /// undo instead of being overwritten.
    pub fn block_undo_redo(&mut self, redo: bool) -> bool {
        let entry = if redo {
            self.block_undo.take_redo()
        } else {
            self.block_undo.take_undo()
        };
        let Some(entry) = entry else {
            return false;
        };
        let restore = |app: &mut SutraApp, entry: UndoEntry| {
            if redo {
                app.block_undo.restore_redo(entry);
            } else {
                app.block_undo.restore_undo(entry);
            }
        };
        // Guard pass.
        for doc in &entry.docs {
            let (want_current, _target) = if redo {
                (&doc.before, &doc.after)
            } else {
                (&doc.after, &doc.before)
            };
            let is_open = match (&doc.rel, &self.open_note) {
                (Some(rel), Some(open)) => rel == open,
                (None, None) => self.open_page_id.is_some(),
                _ => false,
            };
            if is_open {
                if &self.body_buf != want_current
                    && &self.body_buf != if redo { &doc.after } else { &doc.before }
                {
                    self.status =
                        "Note changed since that block action — undo skipped.".to_string();
                    restore(self, entry);
                    return false;
                }
            } else if let Some(rel) = &doc.rel {
                let Some(vault) = self.vault.clone() else {
                    restore(self, entry);
                    return false;
                };
                match vault.read_note(rel) {
                    Ok((disk, _)) if &disk == want_current || &disk == if redo { &doc.after } else { &doc.before } => {}
                    _ => {
                        self.status =
                            "Another note changed on disk — undo skipped.".to_string();
                        restore(self, entry);
                        return false;
                    }
                }
            } else {
                self.status = "Open that page to undo this.".to_string();
                restore(self, entry);
                return false;
            }
        }
        // Apply pass.
        for doc in &entry.docs {
            let target = if redo { &doc.after } else { &doc.before };
            let is_open = match (&doc.rel, &self.open_note) {
                (Some(rel), Some(open)) => rel == open,
                (None, None) => self.open_page_id.is_some(),
                _ => false,
            };
            if is_open {
                self.body_buf = target.clone();
                self.dirty = true;
                self.last_edit = Some(Instant::now());
            } else if let (Some(rel), Some(vault)) = (&doc.rel, self.vault.clone()) {
                if let Err(e) = vault.write_note_atomic(rel, target) {
                    self.status = format!("Undo could not write {rel}: {e}");
                    restore(self, entry);
                    return false;
                }
                self.widget_detail_cache.remove(rel);
            }
        }
        self.status = if redo {
            format!("Redid: {}", entry.label.to_lowercase())
        } else {
            format!("Undid: {}", entry.label.to_lowercase())
        };
        if redo {
            self.block_undo.commit_redo(entry);
        } else {
            self.block_undo.commit_undo(entry);
        }
        true
    }

    /// Slash menu popup. `query` is the editor text after
    /// `/`; in the Notes stage it filters note titles.
    /// Returns the clicked choice, if any (keyboard choice
    /// is centre.rs, which owns the editor text).
    pub fn slash_menu(
        &mut self,
        ctx: &egui::Context,
        pal: &Palette,
        state: &mut BlockUiState,
        anchor: egui::Pos2,
        query: &str,
    ) -> Option<SlashChoice> {
        let mut choice = None;
        let stage = state.slash_stage;
        let kinds = blocks::filtered_kinds(query);
        let notes: Vec<(String, String)> = if stage == SlashStage::Notes {
            let q = query.to_lowercase();
            self.vault_note_targets()
                .into_iter()
                .filter(|(rel, title)| {
                    q.split_whitespace()
                        .all(|w| title.to_lowercase().contains(w) || rel.to_lowercase().contains(w))
                })
                .collect()
        } else {
            Vec::new()
        };
        let count = match stage {
            SlashStage::Kinds => kinds.len(),
            SlashStage::Notes => notes.len(),
        };
        if count > 0 {
            state.slash_sel = state.slash_sel.min(count - 1);
        }
        let sel = state.slash_sel;
        menu_area(ctx, pal, "lifeos_slash_menu", anchor, |ui| {
            if stage == SlashStage::Notes {
                ui.label(
                    egui::RichText::new("Link to note")
                        .size(tokens::TYPE_CAPTION.size)
                        .color(pal.muted),
                );
                ui.add_space(tokens::S1);
            }
            egui::ScrollArea::vertical()
                .id_salt("lifeos_slash_scroll")
                .max_height(tokens::BLOCK_MENU_MAX_H)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
                    match stage {
                        SlashStage::Kinds => {
                            if kinds.is_empty() {
                                ui.label(
                                    egui::RichText::new("No block matches")
                                        .size(tokens::TYPE_UI.size)
                                        .color(pal.muted),
                                );
                            }
                            for (i, kind) in kinds.iter().enumerate() {
                                let resp = kind_row(ui, pal, *kind, i == sel, false);
                                if resp.hovered() {
                                    state.slash_sel = i;
                                }
                                if resp.clicked() {
                                    choice = Some(SlashChoice::Kind(*kind));
                                }
                            }
                        }
                        SlashStage::Notes => {
                            if notes.is_empty() {
                                ui.label(
                                    egui::RichText::new("No note matches")
                                        .size(tokens::TYPE_UI.size)
                                        .color(pal.muted),
                                );
                            }
                            for (i, (rel, title)) in notes.iter().enumerate() {
                                let folder = rel.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
                                let resp = menu_row(
                                    ui,
                                    pal,
                                    Some(Icon::Page),
                                    None,
                                    title,
                                    folder,
                                    i == sel,
                                    false,
                                    false,
                                    false,
                                );
                                if resp.hovered() {
                                    state.slash_sel = i;
                                }
                                if resp.clicked() {
                                    choice = Some(SlashChoice::Note(rel.clone()));
                                }
                            }
                        }
                    }
                });
        });
        choice
    }

    /// Handle menu popup (root / Turn into / pickers).
    /// Performs the chosen action; centre.rs applies the
    /// returned editor outcome.
    pub fn block_menu(
        &mut self,
        ctx: &egui::Context,
        pal: &Palette,
        state: &mut BlockUiState,
    ) -> MenuOutcome {
        let Some(mut menu) = state.menu.clone() else {
            return MenuOutcome::None;
        };
        let raw = self
            .body_buf
            .get(menu.range.clone())
            .map(|s| s.to_string())
            .unwrap_or_default();
        let current_kind = blocks::detect_kind(&raw);
        let key = state.menu_key.take();
        let mut outcome = MenuOutcome::None;
        let mut close = false;
        let mut clicked: Option<MenuPick> = None;

        // Row counts per view, for keyboard selection.
        let notes = if matches!(menu.view, MenuView::MoveTo | MenuView::LinkTo) {
            let q = menu.filter.to_lowercase();
            self.vault_note_targets()
                .into_iter()
                .filter(|(rel, title)| {
                    q.split_whitespace().all(|w| {
                        title.to_lowercase().contains(w) || rel.to_lowercase().contains(w)
                    })
                })
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        let row_count = match menu.view {
            MenuView::Root => 5,
            MenuView::TurnInto => BlockKind::ALL.len(),
            MenuView::MoveTo | MenuView::LinkTo => notes.len(),
        };
        if let Some(key) = key {
            match key {
                MenuKey::Up => menu.sel = menu.sel.saturating_sub(1),
                MenuKey::Down => {
                    if row_count > 0 {
                        menu.sel = (menu.sel + 1).min(row_count - 1);
                    }
                }
                MenuKey::Escape => close = true,
                MenuKey::Back => {
                    if menu.view != MenuView::Root {
                        menu.view = MenuView::Root;
                        menu.sel = 0;
                    } else {
                        close = true;
                    }
                }
                MenuKey::Enter => {
                    clicked = Some(match menu.view {
                        MenuView::Root => MenuPick::Root(menu.sel),
                        MenuView::TurnInto => {
                            MenuPick::Kind(BlockKind::ALL[menu.sel.min(13)])
                        }
                        MenuView::MoveTo | MenuView::LinkTo => match notes.get(menu.sel) {
                            Some((rel, _)) => MenuPick::Note(rel.clone()),
                            None => MenuPick::None,
                        },
                    });
                }
            }
        }

        let anchor = menu.anchor;
        let rect = menu_area(ctx, pal, "lifeos_block_menu", anchor, |ui| {
            match menu.view {
                MenuView::Root => {
                    let rows: [(Option<Icon>, &str, bool, bool); 5] = [
                        (Some(Icon::Type), "Turn into", true, false),
                        (Some(Icon::CopyPlus), "Duplicate", false, false),
                        (Some(Icon::Copy), "Copy", false, false),
                        (Some(Icon::Folder), "Move to note", true, false),
                        (Some(Icon::Trash), "Delete", false, true),
                    ];
                    for (i, (icon, label, chevron, danger)) in rows.iter().enumerate() {
                        let resp = menu_row(
                            ui,
                            pal,
                            *icon,
                            None,
                            label,
                            "",
                            i == menu.sel,
                            *danger,
                            *chevron,
                            false,
                        );
                        if resp.hovered() {
                            menu.sel = i;
                        }
                        if resp.clicked() {
                            clicked = Some(MenuPick::Root(i));
                        }
                    }
                }
                MenuView::TurnInto => {
                    let back = menu_row(
                        ui,
                        pal,
                        Some(Icon::ChevronLeft),
                        None,
                        "Turn into",
                        "",
                        false,
                        false,
                        false,
                        false,
                    );
                    if back.clicked() {
                        clicked = Some(MenuPick::Back);
                    }
                    egui::ScrollArea::vertical()
                        .id_salt("lifeos_turn_scroll")
                        .max_height(tokens::BLOCK_MENU_MAX_H)
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
                            for (i, kind) in BlockKind::ALL.iter().enumerate() {
                                let resp = kind_row(
                                    ui,
                                    pal,
                                    *kind,
                                    i == menu.sel,
                                    current_kind == Some(*kind),
                                );
                                if resp.hovered() {
                                    menu.sel = i;
                                }
                                if resp.clicked() {
                                    clicked = Some(MenuPick::Kind(*kind));
                                }
                            }
                        });
                }
                MenuView::MoveTo | MenuView::LinkTo => {
                    let title = if menu.view == MenuView::MoveTo {
                        "Move to note"
                    } else {
                        "Link to note"
                    };
                    let back = menu_row(
                        ui,
                        pal,
                        Some(Icon::ChevronLeft),
                        None,
                        title,
                        "",
                        false,
                        false,
                        false,
                        false,
                    );
                    if back.clicked() {
                        clicked = Some(MenuPick::Back);
                    }
                    let resp = crate::components::text_input(
                        ui,
                        pal,
                        &mut menu.filter,
                        "Filter notes…",
                        tokens::BLOCK_MENU_W - tokens::S2,
                    );
                    if menu.filter_focus {
                        resp.request_focus();
                        menu.filter_focus = false;
                    }
                    if resp.changed() {
                        menu.sel = 0;
                    }
                    ui.add_space(tokens::S1);
                    egui::ScrollArea::vertical()
                        .id_salt("lifeos_move_scroll")
                        .max_height(tokens::BLOCK_MENU_MAX_H - tokens::ROW_H * 2.0)
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
                            if notes.is_empty() {
                                ui.label(
                                    egui::RichText::new("No other notes in this vault")
                                        .size(tokens::TYPE_UI.size)
                                        .color(pal.muted),
                                );
                            }
                            for (i, (rel, title)) in notes.iter().enumerate() {
                                let folder =
                                    rel.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
                                let resp = menu_row(
                                    ui,
                                    pal,
                                    Some(Icon::Page),
                                    None,
                                    title,
                                    folder,
                                    i == menu.sel,
                                    false,
                                    false,
                                    false,
                                );
                                if resp.hovered() {
                                    menu.sel = i;
                                }
                                if resp.clicked() {
                                    clicked = Some(MenuPick::Note(rel.clone()));
                                }
                            }
                        });
                }
            }
        });
        state.menu_rect = Some(rect);

        match clicked {
            Some(MenuPick::Back) => {
                menu.view = MenuView::Root;
                menu.sel = 0;
            }
            Some(MenuPick::Root(i)) => match i {
                0 => {
                    menu.view = MenuView::TurnInto;
                    menu.sel = BlockKind::ALL
                        .iter()
                        .position(|k| Some(*k) == current_kind)
                        .unwrap_or(0);
                }
                1 => {
                    self.block_duplicate(menu.range.clone());
                    state.undo_armed = true;
                    close = true;
                }
                2 => {
                    ctx.copy_text(raw);
                    self.status = "Block copied".to_string();
                    close = true;
                }
                3 => {
                    menu.view = MenuView::MoveTo;
                    menu.sel = 0;
                    menu.filter.clear();
                    menu.filter_focus = true;
                }
                _ => {
                    self.block_delete(menu.range.clone());
                    state.undo_armed = true;
                    outcome = MenuOutcome::CloseEditor;
                    close = true;
                }
            },
            Some(MenuPick::Kind(kind)) => {
                if kind == BlockKind::Image {
                    if let Some(link) = self.block_pick_image_link() {
                        if let Some((start, text, cursor)) =
                            self.block_convert(menu.range.clone(), kind, Some(&link))
                        {
                            outcome = MenuOutcome::FocusBlock { start, text, cursor };
                            state.undo_armed = true;
                        }
                    }
                    close = true;
                } else if kind == BlockKind::LinkNote {
                    menu.view = MenuView::LinkTo;
                    menu.sel = 0;
                    menu.filter.clear();
                    menu.filter_focus = true;
                } else {
                    if let Some((start, text, cursor)) =
                        self.block_convert(menu.range.clone(), kind, None)
                    {
                        outcome = MenuOutcome::FocusBlock { start, text, cursor };
                        state.undo_armed = true;
                    }
                    close = true;
                }
            }
            Some(MenuPick::Note(rel)) => {
                if menu.view == MenuView::MoveTo {
                    if self.block_move_to(menu.range.clone(), &rel) {
                        state.undo_armed = true;
                        outcome = MenuOutcome::CloseEditor;
                    }
                } else {
                    let link = self.block_note_link(&rel);
                    if let Some((start, text, cursor)) = self.block_convert(
                        menu.range.clone(),
                        BlockKind::LinkNote,
                        Some(&link),
                    ) {
                        outcome = MenuOutcome::FocusBlock { start, text, cursor };
                        state.undo_armed = true;
                    }
                }
                close = true;
            }
            Some(MenuPick::None) | None => {}
        }

        state.menu = if close { None } else { Some(menu) };
        if close {
            state.menu_rect = None;
        }
        outcome
    }
}

pub enum SlashChoice {
    Kind(BlockKind),
    Note(String),
}

enum MenuPick {
    None,
    Back,
    Root(usize),
    Kind(BlockKind),
    Note(String),
}

// ---------- chunk 2: selection toolbar + multi bar ----------

pub enum ToolbarAction {
    None,
    Wrap(&'static str),
    OpenLink,
    ApplyLink(String),
    CancelLink,
}

/// One 28px toolbar button: painted glyph, hover fill,
/// Sense::click only — it must not take keyboard focus
/// from the editor (the captured selection would be lost).
fn toolbar_btn(
    ui: &mut egui::Ui,
    pal: &Palette,
    glyph: &str,
    family: &str,
    strike: bool,
    tip: &str,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2(tokens::BLOCK_TOOLBAR_BTN, tokens::BLOCK_TOOLBAR_BTN),
        Sense::click(),
    );
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, tokens::RADIUS_CONTROL, pal.hover);
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if glyph == "close" || glyph == "check" {
        // Painted strokes: ✕/✓ are missing from Paragraph.
        let c = rect.center();
        let stroke = egui::Stroke::new(1.6, pal.text);
        if glyph == "close" {
            ui.painter().line_segment(
                [c + egui::vec2(-4.0, -4.0), c + egui::vec2(4.0, 4.0)],
                stroke,
            );
            ui.painter().line_segment(
                [c + egui::vec2(4.0, -4.0), c + egui::vec2(-4.0, 4.0)],
                stroke,
            );
        } else {
            ui.painter().line_segment(
                [c + egui::vec2(-5.0, 0.0), c + egui::vec2(-1.5, 3.5)],
                stroke,
            );
            ui.painter().line_segment(
                [c + egui::vec2(-1.5, 3.5), c + egui::vec2(5.0, -3.5)],
                stroke,
            );
        }
    } else if glyph == "link" {
        let icon_rect = Rect::from_center_size(
            rect.center(),
            egui::vec2(crate::icons::ICON_SM, crate::icons::ICON_SM),
        );
        crate::icons::paint(ui.painter(), Icon::Link, icon_rect, pal.text);
    } else {
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            glyph,
            egui::FontId::new(
                tokens::TYPE_UI.size,
                egui::FontFamily::Name(family.into()),
            ),
            pal.text,
        );
        if strike {
            let y = rect.center().y;
            ui.painter().hline(
                rect.center().x - 5.0..=rect.center().x + 5.0,
                y,
                egui::Stroke::new(1.0, pal.text),
            );
        }
    }
    resp.clone().on_hover_text(tip);
    resp.clicked()
}

/// Selection toolbar above the editing block: bold, italic,
/// strikethrough, code, link. With the link prompt open it
/// becomes an inline URL field (Enter applies, Esc cancels).
/// Ctrl+K is never touched — it stays search.
pub fn selection_toolbar(
    ctx: &egui::Context,
    pal: &Palette,
    state: &mut BlockUiState,
    anchor: egui::Pos2,
) -> (ToolbarAction, Rect) {
    let mut action = ToolbarAction::None;
    if state.link_prompt.is_some() {
        let width = 300.0;
        let rect = popover_area(ctx, pal, "lifeos_sel_toolbar", anchor, width, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = tokens::S1;
                let prompt = state.link_prompt.as_mut().expect("checked");
                let resp = crate::components::text_input(
                    ui,
                    pal,
                    &mut prompt.url,
                    "Paste or type a link…",
                    width - 96.0,
                );
                if prompt.focus {
                    resp.request_focus();
                    prompt.focus = false;
                }
                let enter = ui.input(|i| {
                    i.key_pressed(egui::Key::Enter)
                }) && resp.has_focus();
                if enter && !prompt.url.trim().is_empty() {
                    action = ToolbarAction::ApplyLink(prompt.url.trim().to_string());
                }
                if toolbar_btn(ui, pal, "check", "Paragraph", false, "Apply link (Enter)") {
                    if !prompt.url.trim().is_empty() {
                        action =
                            ToolbarAction::ApplyLink(prompt.url.trim().to_string());
                    }
                }
                if toolbar_btn(ui, pal, "close", "Paragraph", false, "Cancel (Esc)") {
                    action = ToolbarAction::CancelLink;
                }
            });
        });
        return (action, rect);
    }
    let width = 5.0 * tokens::BLOCK_TOOLBAR_BTN + tokens::S2 + 4.0 * tokens::S1;
    let rect = popover_area(ctx, pal, "lifeos_sel_toolbar", anchor, width, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = tokens::S1;
            if toolbar_btn(ui, pal, "B", "Paragraph-Bold", false, "Bold (Ctrl+B)") {
                action = ToolbarAction::Wrap("**");
            }
            if toolbar_btn(ui, pal, "I", "Paragraph-Italic", false, "Italic") {
                action = ToolbarAction::Wrap("*");
            }
            if toolbar_btn(ui, pal, "S", "Paragraph", true, "Strikethrough") {
                action = ToolbarAction::Wrap("~~");
            }
            if toolbar_btn(ui, pal, "</>", "Paragraph", false, "Code") {
                action = ToolbarAction::Wrap("`");
            }
            if toolbar_btn(ui, pal, "link", "Paragraph", false, "Link") {
                action = ToolbarAction::OpenLink;
            }
        });
    });
    (action, rect)
}

pub enum MultiAction {
    None,
    Up,
    Down,
    Delete,
    TurnInto(BlockKind),
    Clear,
}

/// Multi-select bar: count, move up/down, Turn into (kinds
/// that need no picker), Delete, clear. Anchored by the
/// caller at the editor's bottom centre.
pub fn multi_bar(
    ctx: &egui::Context,
    pal: &Palette,
    state: &mut BlockUiState,
    anchor: egui::Pos2,
) -> (MultiAction, Rect) {
    let mut action = MultiAction::None;
    let count = state.selected.len();
    let width = 340.0;
    let rect = popover_area(ctx, pal, "lifeos_multi_bar", anchor, width, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = tokens::S1;
            ui.label(
                egui::RichText::new(format!("{count} blocks"))
                    .size(tokens::TYPE_UI.size)
                    .color(pal.text),
            );
            ui.add_space(tokens::S1);
            if toolbar_btn(ui, pal, "↑", "Paragraph", false, "Move up (Alt+↑)") {
                action = MultiAction::Up;
            }
            if toolbar_btn(ui, pal, "↓", "Paragraph", false, "Move down (Alt+↓)") {
                action = MultiAction::Down;
            }
            let turn = crate::components::ghost_button(ui, pal, "Turn into");
            if turn.clicked() {
                state.multi_turn_open = !state.multi_turn_open;
            }
            let del = crate::components::ghost_button(ui, pal, "Delete");
            if del.clicked() {
                action = MultiAction::Delete;
            }
            if toolbar_btn(ui, pal, "close", "Paragraph", false, "Clear selection (Esc)") {
                action = MultiAction::Clear;
            }
        });
    });
    if state.multi_turn_open {
        // Kind list above the bar; Image / Link to note need
        // a picker per block, so they are not offered here.
        let kinds: Vec<BlockKind> = BlockKind::ALL
            .into_iter()
            .filter(|k| !k.needs_picker())
            .collect();
        let menu_h = kinds.len() as f32 * tokens::ROW_H + tokens::S2;
        let pos = egui::pos2(rect.left(), (rect.top() - menu_h - tokens::S1).max(8.0));
        menu_area(ctx, pal, "lifeos_multi_turn", pos, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("lifeos_multi_turn_scroll")
                .max_height(tokens::BLOCK_MENU_MAX_H)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
                    for kind in kinds {
                        let resp = kind_row(ui, pal, kind, false, false);
                        if resp.clicked() {
                            action = MultiAction::TurnInto(kind);
                            state.multi_turn_open = false;
                        }
                    }
                });
        });
    }
    (action, rect)
}
