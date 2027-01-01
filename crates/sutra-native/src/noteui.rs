//! Note icon / cover / description UI (Part C Step 3):
//! the note-page header (cover, overlapping icon, title,
//! description, hover add-actions), the icon and cover
//! pickers, and the background metadata/image caches that
//! let sidebar, tabs, search and Recent paint note icons
//! without reading files while drawing.
//!
//! Storage rules live in note_meta.rs: icon/cover/cover_y/
//! description in frontmatter only when set, body untouched,
//! uploaded images copied into vault `assets/` with
//! relative links, folder icons in `.lifeos/`. A missing or
//! corrupt image always falls back quietly.

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use eframe::egui::{self, Align2, Rect, RichText, Sense, Stroke};

use crate::app::{CoverPicker, IconPicker, IconTarget, MetaCacheEntry, SutraApp, TexCacheEntry};
use crate::components;
use crate::icons::{self, Icon};
use crate::note_meta::{self, CoverValue, IconValue};
use crate::theme::Palette;
use crate::tokens;

/// Thumbnail buckets: icons are tiny, covers and inline
/// images decode at about 2x their display size.
const ICON_TEX: (u32, u32) = (128, 128);
const COVER_TEX: (u32, u32) = (1600, 1200);
pub const INLINE_TEX: (u32, u32) = (1360, 1080);

fn tex_key(rel: &str, max: (u32, u32)) -> String {
    format!("{rel}|{}x{}", max.0, max.1)
}

/// UV rect that fills `rect` with an image of `size`,
/// cropping the overflow. `cover_y` (0 top, 1 bottom)
/// picks the vertical window for tall images; wide images
/// crop symmetrically.
pub fn cover_uv(rect: Rect, size: [usize; 2], cover_y: f32) -> Rect {
    let (iw, ih) = (size[0].max(1) as f32, size[1].max(1) as f32);
    let img_aspect = iw / ih;
    let rect_aspect = rect.width() / rect.height().max(1.0);
    if img_aspect > rect_aspect {
        let visible = rect_aspect / img_aspect;
        let x0 = (1.0 - visible) / 2.0;
        Rect::from_min_max(egui::pos2(x0, 0.0), egui::pos2(x0 + visible, 1.0))
    } else {
        let visible = img_aspect / rect_aspect;
        let y0 = (1.0 - visible) * cover_y.clamp(0.0, 1.0);
        Rect::from_min_max(egui::pos2(0.0, y0), egui::pos2(1.0, y0 + visible))
    }
}

/// Paint a texture filling `rect` (crop, rounded corners).
pub fn paint_texture_cover(
    painter: &egui::Painter,
    rect: Rect,
    tex: &egui::TextureHandle,
    size: [usize; 2],
    cover_y: f32,
    rounding: f32,
) {
    painter.add(egui::Shape::Rect(egui::epaint::RectShape {
        rect,
        rounding: egui::Rounding::same(rounding),
        fill: egui::Color32::WHITE,
        stroke: Stroke::NONE,
        blur_width: 0.0,
        fill_texture_id: tex.id(),
        uv: cover_uv(rect, size, cover_y),
    }));
}

/// Paint a texture inside `rect` preserving aspect (emoji).
pub fn paint_texture_contain(
    painter: &egui::Painter,
    rect: Rect,
    tex: &egui::TextureHandle,
    size: [usize; 2],
) {
    let (iw, ih) = (size[0].max(1) as f32, size[1].max(1) as f32);
    let scale = (rect.width() / iw).min(rect.height() / ih);
    let fitted = Rect::from_center_size(
        rect.center(),
        egui::vec2(iw * scale, ih * scale),
    );
    painter.image(
        tex.id(),
        fitted,
        Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
        egui::Color32::WHITE,
    );
}

/// Snapshot for the sidebar's free render functions: icon
/// values + already-decoded textures, cloned per frame so
/// rows never borrow the app. Missing entries register in
/// the wanted sets and appear once the background read
/// lands (a frame or two later).
pub struct IconSnapshot {
    pub note_icons: HashMap<String, String>,
    pub folder_icons: HashMap<String, String>,
    /// `emoji:<emoji>` or vault-relative image path -> tex.
    pub textures: HashMap<String, (egui::TextureHandle, [usize; 2])>,
}

/// Paint one icon value into `rect` from a snapshot.
/// Returns false when the fallback glyph was painted.
#[allow(clippy::too_many_arguments)]
pub fn paint_icon_snapshot(
    ui: &egui::Ui,
    rect: Rect,
    value: Option<&str>,
    owner_rel: Option<&str>,
    snap: &IconSnapshot,
    fallback: Icon,
    fallback_color: egui::Color32,
    wanted_images: &mut HashSet<(String, u32, u32)>,
) -> bool {
    let parsed = value.and_then(note_meta::parse_icon);
    match parsed {
        Some(IconValue::Emoji(emoji)) => {
            if let Some((tex, size)) = snap.textures.get(&format!("emoji:{emoji}")) {
                paint_texture_contain(ui.painter(), rect, tex, *size);
                return true;
            }
            icons::paint(ui.painter(), fallback, rect, fallback_color);
            false
        }
        Some(IconValue::Lucide { name, color }) => {
            if let Some(icon) = Icon::from_name(&name) {
                let stroke = (rect.width() / 14.0).clamp(1.3, 3.0);
                icons::paint_sized(ui.painter(), icon, rect, color, Some(stroke));
                return true;
            }
            icons::paint(ui.painter(), fallback, rect, fallback_color);
            false
        }
        Some(IconValue::Image(path)) => {
            if let Some(rel) = note_meta::resolve_vault_link(owner_rel, &path) {
                wanted_images.insert((rel.clone(), ICON_TEX.0, ICON_TEX.1));
                if let Some((tex, size)) = snap.textures.get(&rel) {
                    paint_texture_cover(
                        ui.painter(),
                        rect,
                        tex,
                        *size,
                        0.5,
                        tokens::RADIUS_CHIP,
                    );
                    return true;
                }
            }
            icons::paint(ui.painter(), fallback, rect, fallback_color);
            false
        }
        None => {
            icons::paint(ui.painter(), fallback, rect, fallback_color);
            false
        }
    }
}

impl SutraApp {
    /// Drain finished metadata/image reads and spawn new
    /// ones for whatever rows asked for last frame. Called
    /// from main.rs before the panels draw. Stamp checks
    /// are throttled; a first sighting reads immediately.
    pub fn poll_note_meta_images(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.note_meta_rx {
            while let Ok(batch) = rx.try_recv() {
                for (rel, stamp, meta) in batch {
                    self.note_meta_pending.remove(&rel);
                    self.note_meta_cache
                        .insert(rel, MetaCacheEntry { stamp, meta });
                }
                ctx.request_repaint();
            }
        }
        if let Some(rx) = &self.image_tex_rx {
            while let Ok(batch) = rx.try_recv() {
                for (key, stamp, decoded) in batch {
                    self.image_tex_pending.remove(&key);
                    let (tex, size) = match decoded {
                        Some((image, size)) => (
                            Some(ctx.load_texture(
                                key.clone(),
                                image,
                                egui::TextureOptions::LINEAR,
                            )),
                            size,
                        ),
                        None => (None, [0, 0]),
                    };
                    self.image_tex_cache
                        .insert(key, TexCacheEntry { stamp, tex, size });
                }
                ctx.request_repaint();
            }
        }
        let Some(vault) = self.vault.clone() else {
            self.note_meta_wanted.clear();
            self.image_wanted.clear();
            return;
        };
        let due = self
            .note_meta_checked
            .is_none_or(|t| t.elapsed() >= std::time::Duration::from_millis(400));
        let meta_wanted: Vec<String> = self.note_meta_wanted.drain().collect();
        let mut meta_want: Vec<String> = Vec::new();
        for rel in meta_wanted {
            if self.note_meta_pending.contains(&rel) {
                continue;
            }
            match self.note_meta_cache.get(&rel) {
                None => meta_want.push(rel),
                Some(entry) if due => {
                    let stamp =
                        note_meta::file_stamp(&vault.abs_path(&rel));
                    if stamp != entry.stamp {
                        meta_want.push(rel);
                    }
                }
                Some(_) => {}
            }
        }
        if !meta_want.is_empty() {
            for rel in &meta_want {
                self.note_meta_pending.insert(rel.clone());
            }
            let root = vault.root.clone();
            if self.note_meta_tx.is_none() {
                let (tx, rx) = std::sync::mpsc::channel();
                self.note_meta_tx = Some(tx);
                self.note_meta_rx = Some(rx);
            }
            let tx = self.note_meta_tx.clone().expect("channel just set");
            std::thread::spawn(move || {
                let batch: Vec<_> = meta_want
                    .iter()
                    .map(|rel| {
                        let path = note_meta::vault_abs(&root, rel);
                        let stamp = note_meta::file_stamp(&path);
                        let meta = note_meta::read_meta_head(&path)
                            .unwrap_or_default();
                        (rel.clone(), stamp, meta)
                    })
                    .collect();
                let _ = tx.send(batch);
            });
            ctx.request_repaint_after(std::time::Duration::from_millis(60));
        }
        let image_wanted: Vec<(String, u32, u32)> =
            self.image_wanted.drain().collect();
        let mut image_want: Vec<(String, u32, u32)> = Vec::new();
        for (rel, max_w, max_h) in image_wanted {
            let key = tex_key(&rel, (max_w, max_h));
            if self.image_tex_pending.contains(&key) {
                continue;
            }
            match self.image_tex_cache.get(&key) {
                None => image_want.push((rel, max_w, max_h)),
                Some(entry) if due => {
                    let stamp =
                        note_meta::file_stamp(&vault.abs_path(&rel));
                    if stamp != entry.stamp {
                        image_want.push((rel, max_w, max_h));
                    }
                }
                Some(_) => {}
            }
        }
        if !image_want.is_empty() {
            for (rel, max_w, max_h) in &image_want {
                self.image_tex_pending
                    .insert(tex_key(rel, (*max_w, *max_h)));
            }
            let root = vault.root.clone();
            if self.image_tex_tx.is_none() {
                let (tx, rx) = std::sync::mpsc::channel();
                self.image_tex_tx = Some(tx);
                self.image_tex_rx = Some(rx);
            }
            let tx = self.image_tex_tx.clone().expect("channel just set");
            std::thread::spawn(move || {
                let batch: Vec<_> = image_want
                    .iter()
                    .map(|(rel, max_w, max_h)| {
                        let path = note_meta::vault_abs(&root, rel);
                        let stamp = note_meta::file_stamp(&path);
                        let decoded =
                            note_meta::decode_image_file(&path, *max_w, *max_h);
                        (tex_key(rel, (*max_w, *max_h)), stamp, decoded)
                    })
                    .collect();
                let _ = tx.send(batch);
            });
            ctx.request_repaint_after(std::time::Duration::from_millis(60));
        }
        if due {
            self.note_meta_checked = Some(Instant::now());
        }
    }

    /// Emoji texture, decoded on demand from the bundled
    /// subset (80px PNG, ~2.4 KB each). None when the emoji
    /// is outside the curated set.
    pub fn emoji_texture(
        &mut self,
        ctx: &egui::Context,
        emoji: &str,
    ) -> Option<egui::TextureHandle> {
        if let Some(tex) = self.emoji_tex_cache.get(emoji) {
            return tex.clone();
        }
        let tex = note_meta::emoji_def(emoji).and_then(|def| {
            note_meta::decode_image_bytes(def.png, 80, 80).map(|(image, _)| {
                ctx.load_texture(
                    format!("emoji:{emoji}"),
                    image,
                    egui::TextureOptions::LINEAR,
                )
            })
        });
        self.emoji_tex_cache.insert(emoji.to_string(), tex.clone());
        tex
    }

    /// Decoded image texture for a vault-relative path, or
    /// None while loading / when missing or corrupt.
    pub fn image_texture(
        &mut self,
        rel: &str,
        max: (u32, u32),
    ) -> Option<(egui::TextureHandle, [usize; 2])> {
        self.image_wanted.insert((rel.to_string(), max.0, max.1));
        let entry = self.image_tex_cache.get(&tex_key(rel, max))?;
        entry.tex.clone().map(|tex| (tex, entry.size))
    }

    /// True once loading has ended and the image is missing
    /// or corrupt (v0.1.7 Part B item 7): a finished decode
    /// with no texture and nothing pending. While the first
    /// decode is still in flight this is false, so the UI
    /// can say "loading" and only then "Image missing".
    pub fn image_missing(&mut self, rel: &str, max: (u32, u32)) -> bool {
        self.image_wanted.insert((rel.to_string(), max.0, max.1));
        let key = tex_key(rel, max);
        if self.image_tex_pending.contains(&key) {
            return false;
        }
        matches!(self.image_tex_cache.get(&key), Some(entry) if entry.tex.is_none())
    }

    /// Icon value for a note: the open note reads its live
    /// buffer; others come from the background cache.
    pub fn note_icon_value(&mut self, rel: &str) -> Option<String> {
        if self.open_note.as_deref() == Some(rel) {
            return note_meta::parse_meta(&self.body_buf).icon;
        }
        self.note_meta_wanted.insert(rel.to_string());
        self.note_meta_cache
            .get(rel)
            .and_then(|e| e.meta.icon.clone())
    }

    /// Preview line for Grid/List cards (Polish Part 5):
    /// the description when set, else the first body lines.
    /// Registers background metadata interest for visible
    /// rows only; None while loading or for an empty note.
    pub fn note_preview_text(&mut self, rel: &str) -> Option<String> {
        if self.open_note.as_deref() == Some(rel) {
            let meta = note_meta::parse_meta(&self.body_buf);
            return meta
                .description
                .filter(|d| !d.trim().is_empty())
                .or_else(|| note_meta::preview_from_body(&self.body_buf));
        }
        self.note_meta_wanted.insert(rel.to_string());
        let entry = self.note_meta_cache.get(rel)?;
        entry
            .meta
            .description
            .clone()
            .filter(|d| !d.trim().is_empty())
            .or_else(|| entry.meta.preview.clone())
    }

    /// Paint a note's cover into a card thumbnail rect
    /// (Polish Part 5 Grid). Returns false when the note
    /// has no cover (or it is still loading) so the caller
    /// can paint the icon instead; the rect is reserved
    /// either way, so nothing shifts when it lands.
    pub fn paint_note_cover_thumb(
        &mut self,
        ui: &egui::Ui,
        rect: Rect,
        rel: &str,
        pal: &Palette,
    ) -> bool {
        let (cover, cover_y) = if self.open_note.as_deref() == Some(rel) {
            let meta = note_meta::parse_meta(&self.body_buf);
            (meta.cover, meta.cover_y)
        } else {
            self.note_meta_wanted.insert(rel.to_string());
            match self.note_meta_cache.get(rel) {
                Some(entry) => (entry.meta.cover.clone(), entry.meta.cover_y),
                None => return false,
            }
        };
        match cover.as_deref().and_then(note_meta::parse_cover) {
            Some(CoverValue::Color(color)) => {
                ui.painter().rect_filled(rect, tokens::COMPACT_RADIUS, color);
                true
            }
            Some(CoverValue::Gradient { name, .. }) => {
                self.paint_gradient_rounded(ui, rect, &name);
                true
            }
            Some(CoverValue::Image(path)) => {
                let tex = note_meta::resolve_vault_link(Some(rel), &path)
                    .and_then(|asset| self.image_texture(&asset, (640, 480)));
                match tex {
                    Some((tex, size)) => {
                        paint_texture_cover(
                            ui.painter(),
                            rect,
                            &tex,
                            size,
                            cover_y.unwrap_or(0.5),
                            tokens::COMPACT_RADIUS,
                        );
                        true
                    }
                    None => {
                        ui.painter().rect_filled(rect, tokens::COMPACT_RADIUS, pal.faint);
                        true
                    }
                }
            }
            None => false,
        }
    }

    /// Tasteful cover placeholder for an object with no
    /// cover set (Anytype gallery): a warm gradient picked
    /// deterministically from the object name. Never a grey
    /// thumbnail box. The object icon is NOT centred here:
    /// callers paint `paint_object_icon_badge` at the
    /// cover's bottom-left, same as over a real cover
    /// (2026-12-31 fix round).
    pub fn paint_object_cover_placeholder(
        &mut self,
        ui: &egui::Ui,
        rect: Rect,
        rel: &str,
        _pal: &Palette,
    ) {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        rel.hash(&mut h);
        let def = &note_meta::GRADIENTS
            [(h.finish() % note_meta::GRADIENTS.len() as u64) as usize];
        self.paint_gradient_rounded(ui, rect, def.name);
    }

    /// Object icon at the cover's bottom-left (2026-12-31
    /// fix round): one badge language everywhere — card
    /// cover (OBJECT_ICON_BADGE, inset S2) and note page
    /// (NOTE_ICON overlapping the cover's bottom edge at
    /// the title's left edge). Neutral warm-grey badge so
    /// the icon reads over any cover/background.
    pub fn paint_object_icon_badge(
        &mut self,
        ui: &egui::Ui,
        cover: Rect,
        rel: &str,
        pal: &Palette,
    ) {
        let badge = Rect::from_min_size(
            egui::pos2(
                cover.left() + tokens::S2,
                cover.bottom() - tokens::S2 - tokens::OBJECT_ICON_BADGE,
            ),
            egui::vec2(tokens::OBJECT_ICON_BADGE, tokens::OBJECT_ICON_BADGE),
        );
        let pill = tokens::tag_pill(pal.dark);
        // Badge separates by its neutral fill + shadow.
        ui.painter().add(
            egui::epaint::Shadow {
                offset: egui::vec2(0.0, 1.0),
                blur: 6.0,
                spread: 0.0,
                color: egui::Color32::from_black_alpha(70),
            }
            .as_shape(badge, egui::Rounding::same(tokens::RADIUS_CONTROL)),
        );
        ui.painter()
            .rect_filled(badge, tokens::RADIUS_CONTROL, pill.bg);
        let glyph = Rect::from_center_size(
            badge.center(),
            egui::vec2(
                tokens::OBJECT_ICON_BADGE_GLYPH,
                tokens::OBJECT_ICON_BADGE_GLYPH,
            ),
        );
        self.paint_note_icon(ui, glyph, rel, pill.fg);
    }

    pub fn folder_icon_value(&self, rel: &str) -> Option<String> {
        self.widgets.folder_icons.get(rel).cloned()
    }

    /// Paint a note's icon (or the Page fallback) in `rect`.
    pub fn paint_note_icon(
        &mut self,
        ui: &egui::Ui,
        rect: Rect,
        rel: &str,
        fallback_color: egui::Color32,
    ) {
        let value = self.note_icon_value(rel);
        self.paint_icon_value(
            ui,
            rect,
            value.as_deref(),
            Some(rel),
            Icon::Page,
            fallback_color,
        );
    }

    /// Paint a folder's icon (or the Folder fallback).
    pub fn paint_folder_icon(
        &mut self,
        ui: &egui::Ui,
        rect: Rect,
        rel: &str,
        fallback_color: egui::Color32,
    ) {
        let value = self.folder_icon_value(rel);
        self.paint_icon_value(
            ui,
            rect,
            value.as_deref(),
            None,
            Icon::Folder,
            fallback_color,
        );
    }

    /// Paint one icon value; emoji/image textures resolve
    /// through the caches, everything else falls back.
    pub fn paint_icon_value(
        &mut self,
        ui: &egui::Ui,
        rect: Rect,
        value: Option<&str>,
        owner_rel: Option<&str>,
        fallback: Icon,
        fallback_color: egui::Color32,
    ) -> bool {
        match value.and_then(note_meta::parse_icon) {
            Some(IconValue::Emoji(emoji)) => {
                match self.emoji_texture(ui.ctx(), &emoji) {
                    Some(tex) => {
                        paint_texture_contain(ui.painter(), rect, &tex, [80, 80]);
                        true
                    }
                    None => {
                        icons::paint(ui.painter(), fallback, rect, fallback_color);
                        false
                    }
                }
            }
            Some(IconValue::Lucide { name, color }) => {
                match Icon::from_name(&name) {
                    Some(icon) => {
                        let stroke = (rect.width() / 14.0).clamp(1.3, 3.0);
                        icons::paint_sized(
                            ui.painter(),
                            icon,
                            rect,
                            color,
                            Some(stroke),
                        );
                        true
                    }
                    None => {
                        icons::paint(ui.painter(), fallback, rect, fallback_color);
                        false
                    }
                }
            }
            Some(IconValue::Image(path)) => {
                let tex = note_meta::resolve_vault_link(owner_rel, &path)
                    .and_then(|rel| self.image_texture(&rel, ICON_TEX));
                match tex {
                    Some((tex, size)) => {
                        paint_texture_cover(
                            ui.painter(),
                            rect,
                            &tex,
                            size,
                            0.5,
                            tokens::RADIUS_CHIP,
                        );
                        true
                    }
                    None => {
                        icons::paint(ui.painter(), fallback, rect, fallback_color);
                        false
                    }
                }
            }
            None => {
                icons::paint(ui.painter(), fallback, rect, fallback_color);
                false
            }
        }
    }

    /// Snapshot for sidebar rows. Emoji textures for icons
    /// in use are decoded here (on demand, cached); image
    /// textures come from the background cache.
    pub fn icon_snapshot(&mut self, ctx: &egui::Context) -> IconSnapshot {
        let mut note_icons: HashMap<String, String> = HashMap::new();
        for (rel, entry) in &self.note_meta_cache {
            if let Some(icon) = &entry.meta.icon {
                note_icons.insert(rel.clone(), icon.clone());
            }
        }
        if let Some(open) = self.open_note.clone() {
            match note_meta::parse_meta(&self.body_buf).icon {
                Some(icon) => {
                    note_icons.insert(open, icon);
                }
                None => {
                    note_icons.remove(&open);
                }
            }
        }
        let folder_icons = self.widgets.folder_icons.clone();
        // Decode emoji textures for every icon in use.
        let mut emojis: Vec<String> = Vec::new();
        for value in note_icons.values().chain(folder_icons.values()) {
            if let Some(IconValue::Emoji(e)) = note_meta::parse_icon(value) {
                if !emojis.contains(&e) {
                    emojis.push(e);
                }
            }
        }
        for emoji in &emojis {
            self.emoji_texture(ctx, emoji);
        }
        let mut textures: HashMap<String, (egui::TextureHandle, [usize; 2])> =
            HashMap::new();
        for (emoji, tex) in &self.emoji_tex_cache {
            if let Some(tex) = tex {
                textures.insert(format!("emoji:{emoji}"), (tex.clone(), [80, 80]));
            }
        }
        for (key, entry) in &self.image_tex_cache {
            if let (Some((rel, bucket)), Some(tex)) =
                (key.split_once('|'), &entry.tex)
            {
                if bucket == format!("{}x{}", ICON_TEX.0, ICON_TEX.1) {
                    textures.insert(rel.to_string(), (tex.clone(), entry.size));
                }
            }
        }
        IconSnapshot { note_icons, folder_icons, textures }
    }
}

impl SutraApp {
    /// Current icon value for a picker target.
    pub fn icon_value_of(&mut self, target: &IconTarget) -> Option<String> {
        match target {
            IconTarget::Note(rel) => self.note_icon_value(rel),
            IconTarget::Folder(rel) => self.folder_icon_value(rel),
        }
    }

    /// Set/remove an icon. Notes write frontmatter (the open
    /// note through its buffer + autosave, others by
    /// read-modify-write); folders write `.lifeos/`.
    pub fn apply_icon(&mut self, target: &IconTarget, value: Option<String>) {
        match target {
            IconTarget::Folder(rel) => {
                match &value {
                    Some(v) => {
                        self.widgets
                            .folder_icons
                            .insert(rel.clone(), v.clone());
                        self.widgets.note_recent_icon(v);
                    }
                    None => {
                        self.widgets.folder_icons.remove(rel);
                    }
                }
                self.widgets_dirty = true;
                self.save_widgets(true);
            }
            IconTarget::Note(rel) => {
                if let Some(v) = &value {
                    self.widgets.note_recent_icon(v);
                    self.widgets_dirty = true;
                }
                if self.open_note.as_deref() == Some(rel.as_str()) {
                    self.body_buf = note_meta::set_meta_string(
                        &self.body_buf,
                        "icon",
                        value.as_deref(),
                    );
                    self.dirty = true;
                    self.last_edit = Some(Instant::now());
                    self.save_current();
                } else if let Some(vault) = self.vault.clone() {
                    match vault.read_note(rel) {
                        Ok((text, _)) => {
                            let text = note_meta::set_meta_string(
                                &text,
                                "icon",
                                value.as_deref(),
                            );
                            match vault.write_note_atomic(rel, &text) {
                                Ok(()) => {
                                    self.note_meta_cache.remove(rel);
                                    self.note_meta_wanted.insert(rel.clone());
                                }
                                Err(e) => {
                                    self.status =
                                        format!("Could not save icon: {e}");
                                }
                            }
                        }
                        Err(e) => {
                            self.status = format!("Could not open note: {e}");
                        }
                    }
                }
            }
        }
    }

    /// Set/remove the open note's cover. Removing the cover
    /// also removes cover_y (it means nothing alone).
    pub fn apply_cover(&mut self, rel: &str, value: Option<String>) {
        if self.open_note.as_deref() != Some(rel) {
            return;
        }
        self.body_buf =
            note_meta::set_meta_string(&self.body_buf, "cover", value.as_deref());
        if value.is_none() {
            self.body_buf = note_meta::set_cover_y(&self.body_buf, None);
        }
        self.dirty = true;
        self.last_edit = Some(Instant::now());
        self.save_current();
    }

    /// Live cover_y while dragging; autosave debounces the
    /// write until the drag settles.
    pub fn set_cover_y_live(&mut self, rel: &str, y: f32) {
        if self.open_note.as_deref() != Some(rel) {
            return;
        }
        self.body_buf = note_meta::set_cover_y(&self.body_buf, Some(y));
        self.dirty = true;
        self.last_edit = Some(Instant::now());
    }

    /// Description buffer -> frontmatter. Called by
    /// save_current before every note save, so autosave,
    /// tab switches and exit all carry it. One line only;
    /// empty removes the key.
    pub fn commit_description_buffer(&mut self) {
        let Some(rel) = self.open_note.clone() else {
            return;
        };
        if self.note_desc_for.as_deref() != Some(rel.as_str()) {
            return;
        }
        let value: String = self
            .note_desc_buf
            .chars()
            .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
            .collect();
        let value = value.trim().to_string();
        if value == self.note_desc_saved {
            return;
        }
        self.body_buf = note_meta::set_meta_string(
            &self.body_buf,
            "description",
            if value.is_empty() { None } else { Some(&value) },
        );
        self.note_desc_saved = value;
        self.dirty = true;
    }

    /// Commit a typed-but-uncommitted header title (rename
    /// the file). No-op when the buffer still shows the
    /// current stem.
    pub fn flush_note_title(&mut self) {
        let Some(rel) = self.open_note.clone() else {
            return;
        };
        if self.note_title_for.as_deref() != Some(rel.as_str()) {
            return;
        }
        let stem = rel
            .rsplit('/')
            .next()
            .unwrap_or(&rel)
            .trim_end_matches(".md")
            .to_string();
        if self.note_title_buf.trim() != stem {
            self.rename_open_note();
        }
    }

    /// Rename the open note's file to the header title.
    /// Refuses a name that already exists (never a silent
    /// suffix, never an overwrite); a matching leading H1
    /// follows. Returns true when the rename landed.
    pub fn rename_open_note(&mut self) -> bool {
        let Some(rel) = self.open_note.clone() else {
            return false;
        };
        let Some(vault) = self.vault.clone() else {
            return false;
        };
        let old_stem = rel
            .rsplit('/')
            .next()
            .unwrap_or(&rel)
            .trim_end_matches(".md")
            .to_string();
        let new_stem = crate::vault::sanitize_filename(self.note_title_buf.trim());
        if new_stem.is_empty() || new_stem == old_stem {
            self.note_title_buf = old_stem;
            return false;
        }
        let parent = note_meta::note_dir(&rel).to_string();
        let target = if parent.is_empty() {
            format!("{new_stem}.md")
        } else {
            format!("{parent}/{new_stem}.md")
        };
        // Case-only rename is the same file on Windows/macOS.
        if target.to_lowercase() != rel.to_lowercase()
            && vault.entry_exists(&target)
        {
            self.status = format!("A note named \"{new_stem}\" already exists here.");
            self.note_title_buf = old_stem;
            return false;
        }
        // Persist pending edits (and the description) under
        // the old name first, H1 included.
        self.commit_description_buffer();
        if let Some(text) =
            note_meta::replace_leading_h1(&self.body_buf, &old_stem, &new_stem)
        {
            self.body_buf = text;
            self.dirty = true;
        }
        if self.dirty {
            self.save_note();
            if self.note_conflict {
                self.note_title_buf = old_stem;
                return false;
            }
        }
        match vault.rename(&rel, &new_stem) {
            Ok(new_rel) => {
                self.remap_note_refs(&rel, &new_rel);
                self.note_mtime = vault.note_mtime(&new_rel);
                self.note_title_buf = new_stem.clone();
                self.note_title_for = Some(new_rel.clone());
                self.note_desc_for = Some(new_rel.clone());
                self.rescan_vault();
                // [[wikilinks]] follow the rename everywhere.
                self.rewrite_wikilinks_in_vault(
                    &old_stem,
                    &new_stem,
                    rel.trim_end_matches(".md"),
                    new_rel.trim_end_matches(".md"),
                    false,
                );
                if self.dirty {
                    self.save_note();
                }
                true
            }
            Err(e) => {
                self.status = format!("Rename failed: {e}");
                self.note_title_buf = old_stem;
                false
            }
        }
    }

    /// Vault-relative paths of every note at or under `rel`
    /// (the note itself, or a folder's notes recursively).
    pub fn notes_under(&self, rel: &str) -> Vec<String> {
        fn collect(
            entries: &[crate::vault::VaultEntry],
            rel: &str,
            out: &mut Vec<String>,
        ) {
            for e in entries {
                match e {
                    crate::vault::VaultEntry::Note { rel_path, .. } => {
                        if rel_path == rel
                            || rel_path.starts_with(&format!("{rel}/"))
                        {
                            out.push(rel_path.clone());
                        }
                    }
                    crate::vault::VaultEntry::Folder {
                        rel_path,
                        children,
                        ..
                    } => {
                        if rel_path == rel
                            || rel_path.starts_with(&format!("{rel}/"))
                            || rel.starts_with(&format!("{rel_path}/"))
                        {
                            collect(children, rel, out);
                        }
                    }
                }
            }
        }
        let mut out = Vec::new();
        collect(&self.vault_tree, rel, &mut out);
        out
    }

    /// After a rename/move, rewrite relative asset links
    /// (icon, cover, inline images) in the moved notes so
    /// they keep pointing at the same vault files. Only
    /// link destinations change; everything else is exact.
    pub fn rewrite_asset_links(
        &mut self,
        old_prefix: &str,
        new_prefix: &str,
        old_notes: &[String],
    ) {
        if note_meta::note_dir(old_prefix) == note_meta::note_dir(new_prefix)
            && !old_notes.iter().any(|n| {
                note_meta::note_dir(n)
                    != note_meta::note_dir(
                        &n.replacen(old_prefix, new_prefix, 1),
                    )
            })
        {
            return;
        }
        let Some(vault) = self.vault.clone() else {
            return;
        };
        for old_rel in old_notes {
            let Some(rest) = old_rel.strip_prefix(old_prefix) else {
                continue;
            };
            let new_rel = format!("{new_prefix}{rest}");
            if note_meta::note_dir(old_rel) == note_meta::note_dir(&new_rel) {
                continue;
            }
            let is_open = self.open_note.as_deref() == Some(new_rel.as_str());
            let text = if is_open {
                self.body_buf.clone()
            } else {
                match vault.read_note(&new_rel) {
                    Ok((text, _)) => text,
                    Err(_) => continue,
                }
            };
            let meta = note_meta::parse_meta(&text);
            let mut out = text.clone();
            for (key, value) in
                [("icon", &meta.icon), ("cover", &meta.cover)]
            {
                if let Some(IconValue::Image(path)) =
                    value.as_deref().and_then(note_meta::parse_icon)
                {
                    if let Some(asset) =
                        note_meta::resolve_vault_link(Some(old_rel), &path)
                    {
                        let link = note_meta::relative_link(
                            note_meta::note_dir(&new_rel),
                            &asset,
                        );
                        out = note_meta::set_meta_string(
                            &out,
                            key,
                            Some(&format!("image:{link}")),
                        );
                    }
                }
                if key == "cover" {
                    if let Some(CoverValue::Image(path)) =
                        value.as_deref().and_then(note_meta::parse_cover)
                    {
                        if let Some(asset) =
                            note_meta::resolve_vault_link(Some(old_rel), &path)
                        {
                            let link = note_meta::relative_link(
                                note_meta::note_dir(&new_rel),
                                &asset,
                            );
                            out = note_meta::set_meta_string(
                                &out,
                                key,
                                Some(&format!("image:{link}")),
                            );
                        }
                    }
                }
            }
            out = note_meta::rewrite_body_image_links(&out, old_rel, &new_rel);
            if out == text {
                continue;
            }
            if is_open {
                self.body_buf = out;
                self.dirty = true;
                self.last_edit = Some(Instant::now());
                self.save_current();
            } else if vault.write_note_atomic(&new_rel, &out).is_ok() {
                self.note_meta_cache.remove(&new_rel);
                self.note_meta_wanted.insert(new_rel);
            }
        }
    }

    pub fn open_icon_picker(&mut self, target: IconTarget) {
        self.cover_picker = None;
        self.icon_picker = Some(IconPicker {
            target,
            tab: 0,
            query: String::new(),
            category: None,
            lucide_color: tokens::color::WARM_CLAY,
            focus_search: true,
            error: None,
        });
    }

    pub fn open_cover_picker(&mut self, rel: &str) {
        self.icon_picker = None;
        self.cover_picker = Some(CoverPicker {
            rel: rel.to_string(),
            tab: 0,
            custom_hex: String::new(),
            error: None,
        });
    }
}

impl SutraApp {
    /// Gradient cover as a small generated texture so the
    /// corners round like an image cover (a mesh cannot
    /// clip to a rounded rect).
    pub(crate) fn paint_gradient_rounded(
        &mut self,
        ui: &egui::Ui,
        rect: egui::Rect,
        name: &str,
    ) {
        let key = format!("gradient:{name}");
        if !self.emoji_tex_cache.contains_key(&key) {
            let Some(def) =
                note_meta::GRADIENTS.iter().find(|g| g.name == name)
            else {
                return;
            };
            let (w, h) = (512usize, 128usize);
            let radius = 10.0f32;
            let mut pixels = Vec::with_capacity(w * h);
            for y in 0..h {
                for x in 0..w {
                    let t = x as f32 / (w - 1) as f32;
                    let mix = |a: u8, b: u8| {
                        (a as f32 + (b as f32 - a as f32) * t) as u8
                    };
                    let dx = (radius - x as f32)
                        .max(x as f32 - (w as f32 - 1.0 - radius))
                        .max(0.0);
                    let dy = (radius - y as f32)
                        .max(y as f32 - (h as f32 - 1.0 - radius))
                        .max(0.0);
                    let d = (dx * dx + dy * dy).sqrt();
                    let alpha = if d <= radius {
                        255
                    } else if d >= radius + 1.5 {
                        0
                    } else {
                        ((radius + 1.5 - d) / 1.5 * 255.0) as u8
                    };
                    pixels.push(egui::Color32::from_rgba_unmultiplied(
                        mix(def.from.r(), def.to.r()),
                        mix(def.from.g(), def.to.g()),
                        mix(def.from.b(), def.to.b()),
                        alpha,
                    ));
                }
            }
            let tex = ui.ctx().load_texture(
                key.clone(),
                egui::ColorImage { size: [w, h], pixels },
                egui::TextureOptions::LINEAR,
            );
            self.emoji_tex_cache.insert(key.clone(), Some(tex));
        }
        if let Some(Some(tex)) = self.emoji_tex_cache.get(&key) {
            ui.painter().image(
                tex.id(),
                rect,
                egui::Rect::from_min_max(
                    egui::pos2(0.0, 0.0),
                    egui::pos2(1.0, 1.0),
                ),
                egui::Color32::WHITE,
            );
        }
    }
}

impl SutraApp {
    /// Note-page header (C5): optional 200px cover, 56px
    /// icon overlapping it, hover add-actions, editable
    /// title (renames the file), optional one-line
    /// description. One centred column, one title — the
    /// body's leading H1 stays hidden in Rendered/Split.
    pub fn note_header(&mut self, ui: &mut egui::Ui, pal: &Palette, rel: &str) {
        let header_top = ui.cursor().top();
        // QA hooks: open a picker on the first note shown.
        if !self.picker_qa_done {
            self.picker_qa_done = true;
            if let Ok(v) = std::env::var("SUTRA_ICON_PICKER") {
                self.open_icon_picker(IconTarget::Note(rel.to_string()));
                if let Some(p) = &mut self.icon_picker {
                    p.tab = match v.as_str() {
                        "upload" => 2,
                        _ if v == "icons"
                            || v.starts_with("icons:")
                            || v.starts_with("search:") =>
                        {
                            1
                        }
                        _ => 0,
                    };
                    if let Some(cat) = v.strip_prefix("icons:") {
                        p.category = note_meta::LUCIDE_CATEGORIES
                            .iter()
                            .find(|c| **c == cat)
                            .copied();
                    }
                    if let Some(q) = v.strip_prefix("search:") {
                        p.query = q.to_string();
                    }
                }
            }
            if let Ok(v) = std::env::var("SUTRA_COVER_PICKER") {
                self.open_cover_picker(rel);
                if let Some(p) = &mut self.cover_picker {
                    p.tab = match v.as_str() {
                        "gradient" => 1,
                        "image" => 2,
                        _ => 0,
                    };
                }
            }
        }
        let meta = note_meta::parse_meta(&self.body_buf);
        // Description buffer follows external/source edits
        // while the user is not mid-edit.
        if self.note_desc_for.as_deref() == Some(rel)
            && self.note_desc_buf == self.note_desc_saved
        {
            let saved = meta.description.clone().unwrap_or_default();
            if saved != self.note_desc_saved {
                self.note_desc_buf = saved.clone();
                self.note_desc_saved = saved;
            }
        }
        let cover = meta.cover.as_deref().and_then(note_meta::parse_cover);
        let icon = meta.icon.clone();
        let has_cover = cover.is_some();
        let has_icon = icon.is_some();
        let has_desc =
            meta.description.is_some() || self.note_desc_editing;
        let width = ui.available_width();
        let left = ui.cursor().left();
        let top = ui.cursor().top();
        let cover_h = if has_cover { tokens::NOTE_COVER_H } else { 0.0 };
        // Space the icon reserves below the cover / at the top.
        // The hover add-row (or a plain gap when everything is
        // already added) sits between icon and title, so the
        // icon-to-title distance stays clear in every state.
        let icon_block_h = if has_icon {
            if has_cover {
                tokens::NOTE_ICON / 2.0
            } else {
                tokens::NOTE_ICON
            }
        } else {
            0.0
        };
        // Hover add-actions + header ⋮ get a reserved 28px row (skill
        // §9.3): appearing on hover never shifts title/body,
        // and the row is never clipped at the top of the note
        // (v0.1.7 Part B — the old overlay row sat 16px above
        // the scroll area and its text was cut off).
        let show_add_row = !has_icon || !has_cover || !has_desc;
        // Always reserved (Pass 2): the ⋮ lives here even
        // when every add-action is already present.
        let add_row_h = tokens::CONTROL_H;
        let desc_h = if has_desc {
            tokens::TYPE_UI.line_height + tokens::S1
        } else {
            0.0
        };
        let header_h = cover_h
            + icon_block_h
            + add_row_h
            + tokens::TYPE_TITLE.line_height
            + desc_h
            + tokens::S2;
        let header_rect =
            Rect::from_min_size(egui::pos2(left, top), egui::vec2(width, header_h));
        let pointer = ui.ctx().pointer_latest_pos();
        let hovered = pointer.is_some_and(|p| header_rect.contains(p))
            || std::env::var("SUTRA_HEADER_HOVER").as_deref() == Ok("1");

        // Frosted note surface behind icon/title/description
        // (2026-12-31 fix round): the submenu's subtle
        // transparency over a picture background, a tinted
        // surface on plain themes — never opaque black.
        // Painted first; cover and icon sit over its top
        // edge. Title wrap estimate keeps the block under a
        // wrapped title.
        {
            let title_lines = {
                let w = ui
                    .fonts(|f| {
                        f.layout_no_wrap(
                            self.note_title_buf.clone(),
                            egui::FontId::new(
                                tokens::TYPE_TITLE.size,
                                egui::FontFamily::Name("Title-Bold".into()),
                            ),
                            pal.text,
                        )
                        .size()
                        .x
                    });
                ((w / width.max(1.0)).ceil() as usize).clamp(1, 4)
            };
            let extra = (title_lines - 1) as f32 * tokens::TYPE_TITLE.line_height;
            let block_top = if has_cover { top + cover_h } else { top };
            let block = Rect::from_min_max(
                egui::pos2(left - tokens::S2, block_top),
                egui::pos2(
                    left + width + tokens::S2,
                    top + header_h + extra + tokens::S3,
                ),
            );
            crate::popup::paint_card_surface(
                ui,
                pal,
                block,
                egui::Rounding::same(tokens::RADIUS_CARD),
                crate::popup::CardState::Rest,
            );
        }

        // No extra top space: the reserved add-row is the
        // first thing in the header when there is no cover,
        // fully inside the scroll area.
        // ---- cover ----
        if let Some(cover) = &cover {
            let (rect, resp) = ui.allocate_exact_size(
                egui::vec2(width, tokens::NOTE_COVER_H),
                Sense::click_and_drag(),
            );
            let mut image_size: Option<[usize; 2]> = None;
            match cover {
                CoverValue::Color(color) => {
                    ui.painter().rect_filled(rect, tokens::RADIUS_CARD, *color);
                }
                CoverValue::Gradient { name, .. } => {
                    let name = name.clone();
                    self.paint_gradient_rounded(ui, rect, &name);
                }
                CoverValue::Image(path) => {
                    let tex = note_meta::resolve_vault_link(Some(rel), path)
                        .and_then(|asset| self.image_texture(&asset, COVER_TEX));
                    match tex {
                        Some((tex, size)) => {
                            image_size = Some(size);
                            paint_texture_cover(
                                ui.painter(),
                                rect,
                                &tex,
                                size,
                                meta.cover_y.unwrap_or(0.5),
                                tokens::RADIUS_CARD,
                            );
                        }
                        None => {
                            // Missing/loading image: quiet warm
                            // placeholder, never a broken note.
                            ui.painter().rect_filled(
                                rect,
                                tokens::RADIUS_CARD,
                                pal.faint,
                            );
                            icons::paint(
                                ui.painter(),
                                Icon::Image,
                                Rect::from_center_size(
                                    rect.center(),
                                    egui::vec2(tokens::ICON_LG, tokens::ICON_LG),
                                ),
                                pal.muted,
                            );
                        }
                    }
                }
            }
            // Drag to reposition an image cover (cover_y).
            if let Some(size) = image_size {
                let displayed_h =
                    rect.width() * size[1].max(1) as f32 / size[0].max(1) as f32;
                let overflow = displayed_h - rect.height();
                if overflow > 1.0 {
                    if resp.drag_started() {
                        let y = pointer.map(|p| p.y).unwrap_or(rect.center().y);
                        self.cover_drag = Some((
                            rel.to_string(),
                            y,
                            meta.cover_y.unwrap_or(0.5),
                        ));
                    }
                    if resp.dragged() {
                        if let (Some((drag_rel, start_y, start_cover_y)), Some(p)) =
                            (self.cover_drag.clone(), pointer)
                        {
                            if drag_rel == rel {
                                let y = (start_cover_y
                                    - (p.y - start_y) / overflow)
                                    .clamp(0.0, 1.0);
                                self.set_cover_y_live(rel, y);
                                ui.ctx().set_cursor_icon(
                                    egui::CursorIcon::ResizeVertical,
                                );
                            }
                        }
                    }
                    if resp.drag_stopped() {
                        self.cover_drag = None;
                        if self.dirty {
                            self.save_current();
                        }
                    }
                    if hovered && !resp.dragged() {
                        let label = "Drag to reposition";
                        let galley = ui.fonts(|f| {
                            f.layout_no_wrap(
                                label.to_string(),
                                tokens::TYPE_CAPTION.font_id(),
                                pal.text,
                            )
                        });
                        let pill = Rect::from_min_size(
                            egui::pos2(
                                rect.right() - tokens::S3 - galley.size().x
                                    - tokens::S4,
                                rect.bottom() - tokens::S3
                                    - tokens::TYPE_CAPTION.line_height
                                    - tokens::S2,
                            ),
                            egui::vec2(
                                galley.size().x + tokens::S4,
                                tokens::TYPE_CAPTION.line_height + tokens::S2,
                            ),
                        );
                        ui.painter().rect_filled(
                            pill,
                            tokens::RADIUS_CONTROL,
                            egui::Color32::from_black_alpha(140),
                        );
                        ui.painter().galley(
                            pill.min + egui::vec2(tokens::S2, tokens::S1),
                            galley,
                            egui::Color32::WHITE,
                        );
                    }
                }
            }
            if hovered {
                // Change cover, top-right over the cover.
                let btn_rect = Rect::from_min_size(
                    egui::pos2(rect.right() - 132.0 - tokens::S3, rect.top() + tokens::S3),
                    egui::vec2(132.0, tokens::CONTROL_H),
                );
                let mut change = false;
                // new_child, not allocate_new_ui: the latter
                // advances the parent cursor to the child's
                // rect, rewinding the header layout.
                let mut child = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(btn_rect)
                        .layout(egui::Layout::right_to_left(
                            egui::Align::Center,
                        )),
                );
                if components::secondary_button(&mut child, pal, "Change cover")
                    .clicked()
                {
                    change = true;
                }
                if change {
                    self.open_cover_picker(rel);
                }
            }
            let rel_owned = rel.to_string();
            resp.context_menu(|ui| {
                if components::menu_item(ui, &pal, Icon::Image, "Change cover").clicked() {
                    self.open_cover_picker(&rel_owned);
                    ui.close_menu();
                }
                components::menu_divider(ui, &pal);
                if components::menu_item_danger(ui, &pal, Icon::Trash, "Remove cover")
                    .clicked()
                {
                    self.apply_cover(&rel_owned, None);
                    ui.close_menu();
                }
            });
        }

        // ---- icon (overlaps the cover's bottom edge) ----
        if has_icon {
            let icon_top = if has_cover {
                top + cover_h - tokens::NOTE_ICON / 2.0
            } else {
                top
            };
            let icon_rect = Rect::from_min_size(
                egui::pos2(left, icon_top),
                egui::vec2(tokens::NOTE_ICON, tokens::NOTE_ICON),
            );
            // Reserve the space below the cover / at the top.
            ui.allocate_exact_size(
                egui::vec2(width, icon_block_h),
                Sense::hover(),
            );
            let resp = ui.interact(
                icon_rect,
                egui::Id::new(("note_icon", rel)),
                Sense::click(),
            );
            if has_cover {
                // Frosted backing (same subtle surface as
                // the cards) so the icon reads over any
                // cover — bottom-left, overlapping the
                // cover's bottom edge, like the card badge.
                crate::popup::paint_card_surface(
                    ui,
                    pal,
                    icon_rect.expand(tokens::S1),
                    egui::Rounding::same(tokens::RADIUS_CARD),
                    if resp.hovered() {
                        crate::popup::CardState::Hover
                    } else {
                        crate::popup::CardState::Rest
                    },
                );
            }
            if resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            self.paint_icon_value(
                ui,
                icon_rect.shrink(tokens::S1),
                icon.as_deref(),
                Some(rel),
                Icon::Page,
                pal.secondary,
            );
            resp.clone().on_hover_text("Change icon");
            if resp.clicked() {
                self.open_icon_picker(IconTarget::Note(rel.to_string()));
            }
            let rel_owned = rel.to_string();
            resp.context_menu(|ui| {
                if components::menu_item(ui, &pal, Icon::Sparkles, "Change icon").clicked() {
                    self.open_icon_picker(IconTarget::Note(rel_owned.clone()));
                    ui.close_menu();
                }
                components::menu_divider(ui, &pal);
                if components::menu_item_danger(ui, &pal, Icon::Trash, "Remove icon")
                    .clicked()
                {
                    self.apply_icon(&IconTarget::Note(rel_owned.clone()), None);
                    ui.close_menu();
                }
            });
        }

        // ---- hover add-actions: reserved row, painted only
        // while the header is hovered (no layout shift) ----
        let (add_rect, _) =
            ui.allocate_exact_size(egui::vec2(width, add_row_h), Sense::hover());
        if hovered && show_add_row {
            let mut add_icon = false;
            let mut add_cover = false;
            let mut add_desc = false;
            let mut child = ui.new_child(
                egui::UiBuilder::new().max_rect(add_rect),
            );
            {
                let ui = &mut child;
                ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = tokens::S2;
                        if !has_icon
                            && components::ghost_button(ui, pal, "+ Add icon")
                                .clicked()
                        {
                            add_icon = true;
                        }
                        if !has_cover
                            && components::ghost_button(ui, pal, "+ Add cover")
                                .clicked()
                        {
                            add_cover = true;
                        }
                        if !has_desc
                            && components::ghost_button(
                                ui,
                                pal,
                                "+ Add description",
                            )
                            .clicked()
                        {
                            add_desc = true;
                        }
                    });
            }
            if add_icon {
                self.open_icon_picker(IconTarget::Note(rel.to_string()));
            }
            if add_cover {
                self.open_cover_picker(rel);
            }
            if add_desc {
                self.note_desc_editing = true;
                self.note_desc_focus = true;
            }
        }

        // Header ⋮ (Pass 2): reserved at the right end of
        // the add-actions row, glyph on hover, same actions.
        {
            let menu_rect = egui::Rect::from_min_size(
                egui::pos2(
                    add_rect.right() - tokens::COMPACT_ICON_BTN,
                    add_rect.top(),
                ),
                egui::vec2(tokens::COMPACT_ICON_BTN, tokens::COMPACT_ICON_BTN),
            );
            let mut act: Option<&str> = None;
            components::more_menu_button_at(
                ui,
                pal,
                menu_rect,
                ("note_header", rel),
                "Note actions",
                hovered,
                |ui, pal| {
                    if components::menu_item_c(
                        ui,
                        pal,
                        Icon::Sparkles,
                        if has_icon { "Change icon" } else { "Add icon" },
                    )
                    .clicked()
                    {
                        act = Some("icon");
                    }
                    if components::menu_item_c(
                        ui,
                        pal,
                        Icon::Image,
                        if has_cover { "Change cover" } else { "Add cover" },
                    )
                    .clicked()
                    {
                        act = Some("cover");
                    }
                    if components::menu_item_c(
                        ui,
                        pal,
                        Icon::Pencil,
                        if has_desc {
                            "Edit description"
                        } else {
                            "Add description"
                        },
                    )
                    .clicked()
                    {
                        act = Some("desc");
                    }
                },
            );
            match act {
                Some("icon") => {
                    self.open_icon_picker(IconTarget::Note(rel.to_string()))
                }
                Some("cover") => self.open_cover_picker(rel),
                Some("desc") => {
                    self.note_desc_editing = true;
                    self.note_desc_focus = true;
                }
                _ => {}
            }
        }

        // ---- title (renames the file on commit) ----
        // Long titles wrap to the next line instead of being
        // cut mid-word (v0.1.7 Part B item 1): a multiline
        // field that grows with the wrapped title. Enter
        // commits (it never inserts a newline into the name).
        let title_resp = ui.add(
            egui::TextEdit::multiline(&mut self.note_title_buf)
                .font(egui::FontId::new(
                    tokens::TYPE_TITLE.size,
                    egui::FontFamily::Name("Title-Bold".into()),
                ))
                .text_color(pal.text)
                .margin(egui::Margin::ZERO)
                .frame(false)
                .hint_text("Untitled")
                .desired_rows(1)
                .desired_width(width),
        );
        if self.note_title_buf.contains(['\n', '\r']) {
            self.note_title_buf.retain(|c| c != '\n' && c != '\r');
            title_resp.surrender_focus();
            self.flush_note_title();
        } else if title_resp.lost_focus() {
            self.flush_note_title();
        }

        // ---- description (one line, frontmatter) ----
        if has_desc {
            ui.add_space(tokens::S1);
            // Per-object cover/background on the description
            // area (2026-12-31 fix round): the note's own
            // cover shows through a contrast scrim behind
            // the description text; no cover = the frosted
            // block alone. Text switches to primary on the
            // scrim so it stays ≥4.5:1 over any cover pixel.
            let desc_top = ui.cursor().top();
            if cover.is_some() {
                let strip = Rect::from_min_size(
                    egui::pos2(left - tokens::S2, desc_top - tokens::S1),
                    egui::vec2(
                        width + 2.0 * tokens::S2,
                        tokens::TYPE_UI.line_height + 2.0 * tokens::S1,
                    ),
                );
                if self.paint_note_cover_thumb(ui, strip, rel, pal) {
                    ui.painter().rect_filled(
                        strip,
                        tokens::RADIUS_CONTROL,
                        if pal.dark {
                            egui::Color32::from_black_alpha(145)
                        } else {
                            egui::Color32::from_white_alpha(170)
                        },
                    );
                }
            }
            let desc_resp = ui
                .allocate_ui_with_layout(
                    egui::vec2(width, tokens::TYPE_UI.line_height),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.note_desc_buf)
                                .font(egui::FontId::new(
                                    tokens::TYPE_UI.size,
                                    egui::FontFamily::Name("Paragraph".into()),
                                ))
                                .text_color(if cover.is_some() { pal.text } else { pal.secondary })
                                .margin(egui::Margin::ZERO)
                                .frame(false)
                                .hint_text("Add a description…")
                                .desired_width(width),
                        )
                    },
                )
                .inner;
            if self.note_desc_focus {
                desc_resp.request_focus();
                self.note_desc_focus = false;
            }
            if desc_resp.changed() {
                // Autosave commits it into frontmatter.
                self.dirty = true;
                self.last_edit = Some(Instant::now());
            }
            if desc_resp.lost_focus() {
                self.commit_description_buffer();
                if self.note_desc_saved.is_empty() {
                    self.note_desc_editing = false;
                }
                if self.dirty {
                    self.save_current();
                }
            }
        }
        ui.add_space(tokens::S3);
        self.note_header_h = ui.cursor().top() - header_top;
    }
}

/// Modal shell for the pickers: scrim, centred elevated
/// card. Returns true when Esc or an outside press asks to
/// close (the caller owns the state).
fn picker_modal(
    ctx: &egui::Context,
    pal: &Palette,
    id: &str,
    body: impl FnOnce(&mut egui::Ui, &Palette),
) -> bool {
    let screen = ctx.screen_rect();
    ctx.layer_painter(egui::LayerId::new(
        egui::Order::Middle,
        egui::Id::new((id, "scrim")),
    ))
    .rect_filled(screen, 0.0, egui::Color32::from_black_alpha(115));
    let width = tokens::ICON_PICKER_W.min(screen.width() - tokens::S8);
    let height = tokens::ICON_PICKER_H.min(screen.height() - tokens::S8);
    let pos = egui::pos2(
        screen.center().x - width / 2.0,
        screen.center().y - height / 2.0,
    );
    let area = egui::Area::new(egui::Id::new(id))
        .order(egui::Order::Foreground)
        .fixed_pos(pos)
        .show(ctx, |ui| {
            crate::popup::popup_frame(ui, &pal, egui::Margin::same(tokens::S4), |ui, pal| {
                    ui.set_width(width - tokens::S4 * 2.0);
                    ui.set_height(height - tokens::S4 * 2.0);
                    ui.spacing_mut().item_spacing.y = tokens::S2;
                    body(ui, pal);
                });
        });
    let pressed_outside = ctx.input(|i| {
        i.pointer.any_pressed()
            && i.pointer
                .interact_pos()
                .is_some_and(|p| !area.response.rect.contains(p))
    });
    pressed_outside || ctx.input(|i| i.key_pressed(egui::Key::Escape))
}

fn picker_title(ui: &mut egui::Ui, pal: &Palette, title: &str) -> bool {
    let mut close = false;
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(title)
                .size(tokens::TYPE_H3.size)
                .strong()
                .color(pal.text),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if components::icon_button(ui, pal, Icon::X, "Close").clicked() {
                close = true;
            }
        });
    });
    close
}

impl SutraApp {
    /// Icon picker: Emoji / Icons (Lucide, warm colours) /
    /// Upload, with search, recent and remove.
    pub fn icon_picker_window(&mut self, ctx: &egui::Context) {
        let Some(mut picker) = self.icon_picker.take() else {
            return;
        };
        let pal = self.pal();
        let current = self.icon_value_of(&picker.target);
        let recents = self.widgets.recent_icons.clone();
        let mut apply: Option<Option<String>> = None;
        let mut upload = false;
        let mut close = false;
        let dismiss = picker_modal(ctx, &pal, "icon_picker", |ui, pal| {
            if picker_title(ui, &pal, "Icon") {
                close = true;
            }
            if let Some(tab) =
                components::segmented(ui, &pal, &["Emoji", "Icons", "Upload"], picker.tab)
            {
                picker.tab = tab;
                picker.focus_search = true;
            }
            if picker.tab != 2 {
                let resp = components::text_input(
                    ui,
                    &pal,
                    &mut picker.query,
                    if picker.tab == 0 {
                        "Search emoji"
                    } else {
                        "Search icons"
                    },
                    f32::INFINITY,
                );
                if picker.focus_search {
                    resp.request_focus();
                    picker.focus_search = false;
                }
            }
            if let Some(error) = &picker.error {
                ui.label(
                    RichText::new(error)
                        .size(tokens::TYPE_CAPTION.size)
                        .color(pal.error),
                );
            }
            // Recent row (only values that still parse).
            let recent: Vec<String> = recents
                .iter()
                .filter(|v| note_meta::parse_icon(v).is_some())
                .take(8)
                .cloned()
                .collect();
            if !recent.is_empty() && picker.tab != 2 {
                ui.label(
                    RichText::new("Recent")
                        .size(tokens::TYPE_CAPTION.size)
                        .strong()
                        .color(pal.secondary),
                );
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = tokens::S1;
                    for value in &recent {
                        let (rect, resp) = ui.allocate_exact_size(
                            egui::vec2(tokens::ICON_PICKER_CELL, tokens::ICON_PICKER_CELL),
                            Sense::click(),
                        );
                        if resp.hovered() {
                            ui.painter().rect_filled(
                                rect,
                                tokens::RADIUS_CONTROL,
                                pal.hover,
                            );
                        }
                        let owner = match &picker.target {
                            IconTarget::Note(rel) => Some(rel.as_str()),
                            IconTarget::Folder(_) => None,
                        };
                        self.paint_icon_value(
                            ui,
                            rect.shrink(tokens::S2),
                            Some(value),
                            owner,
                            Icon::Page,
                            pal.secondary,
                        );
                        if resp.clicked() {
                            apply = Some(Some(value.clone()));
                        }
                    }
                });
            }
            match picker.tab {
                0 => {
                    let items: Vec<&note_meta::EmojiDef> = note_meta::EMOJI
                        .iter()
                        .filter(|d| note_meta::emoji_matches(d, &picker.query))
                        .collect();
                    if items.is_empty() {
                        ui.label(
                            RichText::new("No emoji matches. Upload any image instead.")
                                .size(tokens::TYPE_UI.size)
                                .color(pal.secondary),
                        );
                    } else {
                        let cols = 8usize;
                        let rows = items.len().div_ceil(cols);
                        egui::ScrollArea::vertical()
                            .id_salt("emoji_grid")
                            .max_height(264.0)
                            .auto_shrink([false, false])
                            .show_rows(
                                ui,
                                tokens::ICON_PICKER_CELL + tokens::S1,
                                rows,
                                |ui, range| {
                                    for row in range {
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x =
                                                tokens::S1;
                                            for def in items
                                                .iter()
                                                .skip(row * cols)
                                                .take(cols)
                                            {
                                                let (rect, resp) = ui
                                                    .allocate_exact_size(
                                                        egui::vec2(
                                                            tokens::ICON_PICKER_CELL,
                                                            tokens::ICON_PICKER_CELL,
                                                        ),
                                                        Sense::click(),
                                                    );
                                                if resp.hovered() {
                                                    ui.painter().rect_filled(
                                                        rect,
                                                        tokens::RADIUS_CONTROL,
                                                        pal.hover,
                                                    );
                                                }
                                                if current.as_deref()
                                                    == Some(
                                                        &format!(
                                                            "emoji:{}",
                                                            def.emoji
                                                        ),
                                                    )
                                                {
                                                    crate::components::paint_focus_glow(
                                                        ui.painter(),
                                                        rect.shrink(1.0),
                                                        tokens::RADIUS_CONTROL,
                                                        pal.accent,
                                                    );
                                                    ui.painter().rect_filled(
                                                        rect.shrink(1.0),
                                                        tokens::RADIUS_CONTROL,
                                                        pal.accent_bg,
                                                    );
                                                }
                                                if let Some(tex) = self
                                                    .emoji_texture(ctx, def.emoji)
                                                {
                                                    paint_texture_contain(
                                                        ui.painter(),
                                                        rect.shrink(tokens::S1),
                                                        &tex,
                                                        [80, 80],
                                                    );
                                                }
                                                resp.clone()
                                                    .on_hover_text(def.name);
                                                if resp.clicked() {
                                                    apply = Some(Some(format!(
                                                        "emoji:{}",
                                                        def.emoji
                                                    )));
                                                }
                                            }
                                        });
                                        ui.add_space(tokens::S1);
                                    }
                                },
                            );
                    }
                    ui.label(
                        RichText::new(
                            "96 curated emoji. Anything else: upload an image.",
                        )
                        .size(tokens::TYPE_CAPTION.size)
                        .color(pal.muted),
                    );
                }
                1 => {
                    // Category chips (icon refresh): All +
                    // categories; a typed search looks in
                    // every category.
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing =
                            egui::vec2(tokens::S2, tokens::S2);
                        let all = components::filter_chip(
                            ui,
                            &pal,
                            "All",
                            None,
                            picker.category.is_none(),
                            false,
                            120.0,
                        );
                        if all.clicked() {
                            picker.category = None;
                        }
                        for cat in note_meta::LUCIDE_CATEGORIES {
                            let resp = components::filter_chip(
                                ui,
                                &pal,
                                cat,
                                None,
                                picker.category == Some(cat),
                                false,
                                160.0,
                            );
                            if resp.clicked() {
                                picker.category = Some(cat);
                            }
                        }
                    });
                    // Warm colour row for the Lucide glyphs.
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = tokens::S2;
                        for named in note_meta::WARM_COLORS {
                            let (rect, resp) = ui.allocate_exact_size(
                                egui::vec2(tokens::S6, tokens::S6),
                                Sense::click(),
                            );
                            if picker.lucide_color == named.color {
                                // Selected halo disc behind the
                                // swatch (fill, no ring).
                                ui.painter().circle_filled(
                                    rect.center(),
                                    tokens::S3 + 4.0,
                                    egui::Color32::from_rgba_unmultiplied(
                                        pal.accent.r(),
                                        pal.accent.g(),
                                        pal.accent.b(),
                                        90,
                                    ),
                                );
                            }
                            ui.painter().circle_filled(
                                rect.center(),
                                tokens::S3,
                                named.color,
                            );
                            resp.clone().on_hover_text(named.name);
                            if resp.clicked() {
                                picker.lucide_color = named.color;
                            }
                        }
                    });
                    let searching = !picker.query.trim().is_empty();
                    let items: Vec<&note_meta::LucideDef> =
                        note_meta::LUCIDE_PICKER
                            .iter()
                            .filter(|d| {
                                note_meta::lucide_matches(d, &picker.query)
                                    && (searching
                                        || picker.category.is_none()
                                        || picker.category == Some(d.category))
                            })
                            .collect();
                    ui.label(
                        RichText::new(if searching {
                            format!("{} icons in all categories", items.len())
                        } else {
                            format!("{} icons", items.len())
                        })
                        .size(tokens::TYPE_CAPTION.size)
                        .color(pal.muted),
                    );
                    if items.is_empty() {
                        ui.label(
                            RichText::new("No icon matches.")
                                .size(tokens::TYPE_UI.size)
                                .color(pal.secondary),
                        );
                    } else {
                        let cols = 8usize;
                        let rows = items.len().div_ceil(cols);
                        egui::ScrollArea::vertical()
                            .id_salt("lucide_grid")
                            .max_height(168.0)
                            .auto_shrink([false, false])
                            .show_rows(
                                ui,
                                tokens::ICON_PICKER_CELL + tokens::S1,
                                rows,
                                |ui, range| {
                                    for row in range {
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x =
                                                tokens::S1;
                                            for def in items
                                                .iter()
                                                .skip(row * cols)
                                                .take(cols)
                                            {
                                                let (rect, resp) = ui
                                                    .allocate_exact_size(
                                                        egui::vec2(
                                                            tokens::ICON_PICKER_CELL,
                                                            tokens::ICON_PICKER_CELL,
                                                        ),
                                                        Sense::click(),
                                                    );
                                                if resp.hovered() {
                                                    ui.painter().rect_filled(
                                                        rect,
                                                        tokens::RADIUS_CONTROL,
                                                        pal.hover,
                                                    );
                                                }
                                                if current
                                                    .as_deref()
                                                    .is_some_and(|c| {
                                                        c.starts_with(&format!(
                                                            "lucide:{}:",
                                                            def.name
                                                        ))
                                                    })
                                                {
                                                    crate::components::paint_focus_glow(
                                                        ui.painter(),
                                                        rect.shrink(1.0),
                                                        tokens::RADIUS_CONTROL,
                                                        pal.accent,
                                                    );
                                                    ui.painter().rect_filled(
                                                        rect.shrink(1.0),
                                                        tokens::RADIUS_CONTROL,
                                                        pal.accent_bg,
                                                    );
                                                }
                                                if let Some(icon) =
                                                    Icon::from_name(def.name)
                                                {
                                                    icons::paint_sized(
                                                        ui.painter(),
                                                        icon,
                                                        rect.shrink(tokens::S2),
                                                        picker.lucide_color,
                                                        Some(1.8),
                                                    );
                                                }
                                                resp.clone()
                                                    .on_hover_text(def.label);
                                                if resp.clicked() {
                                                    apply = Some(Some(format!(
                                                        "lucide:{}:{}",
                                                        def.name,
                                                        note_meta::hex_of(
                                                            picker.lucide_color
                                                        )
                                                    )));
                                                }
                                            }
                                        });
                                        ui.add_space(tokens::S1);
                                    }
                                },
                            );
                    }
                }
                _ => {
                    ui.label(
                        RichText::new(
                            "Use your own image as the icon. It is copied into the vault's assets folder and linked relatively, so the note stays portable.",
                        )
                        .size(tokens::TYPE_UI.size)
                        .color(pal.secondary),
                    );
                    if components::primary_button(ui, &pal, "Upload image")
                        .clicked()
                    {
                        upload = true;
                    }
                    ui.label(
                        RichText::new("PNG or JPEG.")
                            .size(tokens::TYPE_CAPTION.size)
                            .color(pal.muted),
                    );
                }
            }
            if current.is_some()
                && components::ghost_button(ui, &pal, "Remove icon").clicked()
            {
                apply = Some(None);
            }
        });
        if upload {
            match self.upload_icon_image(&picker.target) {
                Ok(value) => apply = Some(Some(value)),
                Err(message) => picker.error = Some(message),
            }
        }
        if let Some(value) = apply {
            let target = picker.target.clone();
            self.apply_icon(&target, value);
            return; // picker consumed: closed
        }
        if close || dismiss {
            return;
        }
        self.icon_picker = Some(picker);
    }

    /// Cover picker: Colour / Gradient / Image, remove.
    pub fn cover_picker_window(&mut self, ctx: &egui::Context) {
        let Some(mut picker) = self.cover_picker.take() else {
            return;
        };
        let pal = self.pal();
        let meta = note_meta::parse_meta(&self.body_buf);
        let current = meta.cover.clone();
        let mut apply: Option<Option<String>> = None;
        let mut upload = false;
        let mut close = false;
        let dismiss = picker_modal(ctx, &pal, "cover_picker", |ui, pal| {
            if picker_title(ui, &pal, "Cover") {
                close = true;
            }
            // Current cover preview strip.
            let (preview, _) = ui.allocate_exact_size(
                egui::vec2(ui.available_width(), 72.0),
                Sense::hover(),
            );
            match current.as_deref().and_then(note_meta::parse_cover) {
                Some(CoverValue::Color(color)) => {
                    ui.painter()
                        .rect_filled(preview, tokens::RADIUS_CARD, color);
                }
                Some(CoverValue::Gradient { name, .. }) => {
                    self.paint_gradient_rounded(ui, preview, &name);
                }
                Some(CoverValue::Image(path)) => {
                    let tex = note_meta::resolve_vault_link(
                        Some(&picker.rel),
                        &path,
                    )
                    .and_then(|asset| self.image_texture(&asset, COVER_TEX));
                    match tex {
                        Some((tex, size)) => paint_texture_cover(
                            ui.painter(),
                            preview,
                            &tex,
                            size,
                            meta.cover_y.unwrap_or(0.5),
                            tokens::RADIUS_CARD,
                        ),
                        None => {
                            ui.painter().rect_filled(
                                preview,
                                tokens::RADIUS_CARD,
                                pal.faint,
                            );
                        }
                    }
                }
                None => {
                    ui.painter()
                        .rect_filled(preview, tokens::RADIUS_CARD, pal.faint);
                    ui.painter().text(
                        preview.center(),
                        Align2::CENTER_CENTER,
                        "No cover",
                        tokens::TYPE_UI.font_id(),
                        pal.muted,
                    );
                }
            }
            if let Some(tab) = components::segmented(
                ui,
                &pal,
                &["Colour", "Gradient", "Image"],
                picker.tab,
            ) {
                picker.tab = tab;
            }
            if let Some(error) = &picker.error {
                ui.label(
                    RichText::new(error)
                        .size(tokens::TYPE_CAPTION.size)
                        .color(pal.error),
                );
            }
            match picker.tab {
                0 => {
                    let cols = 5usize;
                    for chunk in note_meta::WARM_COLORS.chunks(cols) {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = tokens::S2;
                            for named in chunk {
                                let (rect, resp) = ui.allocate_exact_size(
                                    egui::vec2(
                                        tokens::COVER_SWATCH_W,
                                        tokens::COVER_SWATCH_H,
                                    ),
                                    Sense::click(),
                                );
                                ui.painter().rect_filled(
                                    rect,
                                    tokens::RADIUS_CONTROL,
                                    named.color,
                                );
                                if resp.hovered() {
                                    crate::components::paint_focus_glow(
                                        ui.painter(),
                                        rect.shrink(1.0),
                                        tokens::RADIUS_CONTROL,
                                        pal.accent,
                                    );
                                }
                                resp.clone().on_hover_text(named.name);
                                if resp.clicked() {
                                    apply = Some(Some(format!(
                                        "color:{}",
                                        note_meta::hex_of(named.color)
                                    )));
                                }
                            }
                        });
                    }
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = tokens::S2;
                        components::text_input(
                            ui,
                            &pal,
                            &mut picker.custom_hex,
                            "Custom colour #a84e30",
                            200.0,
                        );
                        if components::secondary_button(ui, &pal, "Apply")
                            .clicked()
                        {
                            match note_meta::parse_hex_color(&picker.custom_hex) {
                                Some(color) => {
                                    apply = Some(Some(format!(
                                        "color:{}",
                                        note_meta::hex_of(color)
                                    )));
                                }
                                None => {
                                    picker.error = Some(
                                        "That is not a colour like #a84e30."
                                            .to_string(),
                                    );
                                }
                            }
                        }
                    });
                }
                1 => {
                    let cols = 2usize;
                    for chunk in note_meta::GRADIENTS.chunks(cols) {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = tokens::S2;
                            for grad in chunk {
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = tokens::S1;
                                    let (rect, resp) = ui
                                        .allocate_exact_size(
                                            egui::vec2(172.0, 56.0),
                                            Sense::click(),
                                        );
                                    self.paint_gradient_rounded(
                                        ui, rect, grad.name,
                                    );
                                    if resp.hovered() {
                                        crate::components::paint_focus_glow(
                                            ui.painter(),
                                            rect.shrink(1.0),
                                            tokens::RADIUS_CONTROL,
                                            pal.accent,
                                        );
                                    }
                                    ui.label(
                                        RichText::new(grad.label)
                                            .size(tokens::TYPE_CAPTION.size)
                                            .color(pal.secondary),
                                    );
                                    if resp.clicked() {
                                        apply = Some(Some(format!(
                                            "gradient:{}",
                                            grad.name
                                        )));
                                    }
                                });
                            }
                        });
                    }
                }
                _ => {
                    ui.label(
                        RichText::new(
                            "Use your own image as the cover. It is copied into the vault's assets folder and linked relatively. Drag the cover on the note to reposition it.",
                        )
                        .size(tokens::TYPE_UI.size)
                        .color(pal.secondary),
                    );
                    if components::primary_button(ui, &pal, "Upload image")
                        .clicked()
                    {
                        upload = true;
                    }
                    ui.label(
                        RichText::new("PNG or JPEG.")
                            .size(tokens::TYPE_CAPTION.size)
                            .color(pal.muted),
                    );
                }
            }
            if current.is_some()
                && components::ghost_button(ui, &pal, "Remove cover").clicked()
            {
                apply = Some(None);
            }
        });
        if upload {
            match self.upload_cover_image(&picker.rel) {
                Ok(value) => apply = Some(Some(value)),
                Err(message) => picker.error = Some(message),
            }
        }
        if let Some(value) = apply {
            let rel = picker.rel.clone();
            self.apply_cover(&rel, value);
            return;
        }
        if close || dismiss {
            return;
        }
        self.cover_picker = Some(picker);
    }

    /// Native image picker + copy into `assets/`; returns
    /// the icon value to store for this target.
    fn upload_icon_image(&mut self, target: &IconTarget) -> Result<String, String> {
        let asset = self.pick_and_copy_image()?;
        let link = match target {
            IconTarget::Note(rel) => note_meta::relative_link(
                note_meta::note_dir(rel),
                &asset,
            ),
            IconTarget::Folder(_) => asset,
        };
        Ok(format!("image:{link}"))
    }

    fn upload_cover_image(&mut self, rel: &str) -> Result<String, String> {
        let asset = self.pick_and_copy_image()?;
        let link =
            note_meta::relative_link(note_meta::note_dir(rel), &asset);
        Ok(format!("image:{link}"))
    }

    pub(crate) fn pick_and_copy_image(&mut self) -> Result<String, String> {
        let Some(vault) = self.vault.clone() else {
            return Err("Open a vault first.".to_string());
        };
        // QA hook: SUTRA_QA_PICK_IMAGE=<path>|cancel feeds
        // the same copy path without a native dialog.
        if let Ok(v) = std::env::var("SUTRA_QA_PICK_IMAGE") {
            if v == "cancel" {
                return Err("No image chosen.".to_string());
            }
            let asset = vault.copy_asset(std::path::Path::new(&v))?;
            self.image_tex_cache
                .retain(|key, _| key.split_once('|').is_none_or(|(r, _)| r != asset));
            return Ok(asset);
        }
        let start = vault.root.clone();
        let picked = rfd::FileDialog::new()
            .set_title("Choose an image")
            .set_directory(start)
            .add_filter("Images", &["png", "jpg", "jpeg"])
            .pick_file();
        let Some(path) = picked else {
            return Err("No image chosen.".to_string());
        };
        let asset = vault.copy_asset(&path)?;
        // Fresh file: drop any stale texture for this path.
        self.image_tex_cache
            .retain(|key, _| key.split_once('|').is_none_or(|(r, _)| r != asset));
        Ok(asset)
    }
}
