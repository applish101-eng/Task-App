//! Editor PROTOTYPE (2027-01-01) — a from-scratch text widget
//! proving a shaped-text editor can replace the egui `TextEdit`
//! surface. Behind Settings > Editor > "Prototype editor" or the
//! QA hook `SUTRA_PROTO_EDITOR=1`; the old editor stays default.
//! It edits a built-in SAMPLE document only — never a user note,
//! nothing is saved. Stop-for-approval prototype: no undo, no
//! IME composition handling, no tables/links (see report).
//!
//! Library choice: cosmic-text 0.19 over parley.
//! - Shaping: harfrust (the HarfBuzz project's Rust port;
//!   rustybuzz in older cosmic-text) — production Devanagari
//!   conjunct shaping. Parley also moved to harfrust (0.6), so
//!   shaping quality is a tie; parley's older swash shaping was
//!   the weaker one.
//! - Fonts/fallback: cosmic-text uses fontdb, already in this
//!   tree for the Settings font pickers. Parley would add
//!   fontique + ICU4X (icu_segmenter/properties) as a second
//!   font stack beside fontdb.
//! - Editing APIs: cosmic-text ships Buffer + Cursor + Motion +
//!   hit-testing + selection highlight spans; parley ships
//!   layout + PlainEditor but no rasterizer, so swash (or
//!   similar) would be another direct dependency either way.
//!   cosmic-text's optional swash feature covers rasterization.
//! - Maintenance: both actively developed, both pre-1.0.
//! Cost is measured in the report (binary/RSS/CPU/typing).
//!
//! Rendering: each block is shaped by a cosmic-text `Buffer`;
//! glyphs are rasterized by swash into egui textures held in a
//! per-glyph cache keyed by cosmic-text's `CacheKey`, then
//! painted with the egui painter. No `TextEdit`, no WebView.

use std::collections::HashMap;
use std::time::Instant;

use cosmic_text::{
    Attrs, Buffer, CacheKey, Cursor, Family, FontSystem, Metrics, Shaping, SwashCache,
    SwashContent, Weight,
};
use eframe::egui::{self, Color32, Pos2, Rect, Sense};

use crate::theme::Palette;
use crate::tokens;

/// Column cap for the prototype (task spec: max 720, centred).
const COL_MAX: f32 = 720.0;
/// Body size; line height is 1.6x (task spec).
const BODY_SIZE: f32 = tokens::TYPE_BODY.size; // 15
const LINE_HEIGHT_SCALE: f32 = 1.6;
const HEADING_SIZE: f32 = tokens::TYPE_H1.size; // 24
/// List indent step (skill: 24px per level, marker in fixed slot).
const LIST_INDENT: f32 = tokens::S6;
/// Image block height in the flow.
const IMAGE_H: f32 = 180.0;
/// Caret width (task spec ~1.5px) and height (~1.2x font).
const CARET_W: f32 = 1.5;
const CARET_SCALE: f32 = 1.2;

// ---------------------------------------------------------------------------
// Document model (pure logic, unit-tested below)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockKind {
    Heading,
    Para,
    /// Bullet list item, indent level 0-based.
    Bullet(u8),
    /// Image block; `text` is its caption.
    Image,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub kind: BlockKind,
    pub text: String,
}

impl Block {
    fn new(kind: BlockKind, text: &str) -> Self {
        Self {
            kind,
            text: text.to_string(),
        }
    }
    fn font_size(&self) -> f32 {
        match self.kind {
            BlockKind::Heading => HEADING_SIZE,
            _ => BODY_SIZE,
        }
    }
    fn indent(&self) -> f32 {
        match self.kind {
            BlockKind::Bullet(level) => LIST_INDENT * (level as f32 + 1.0),
            _ => 0.0,
        }
    }
}

/// Caret/selection position: block index + byte offset in its text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Pos {
    pub block: usize,
    pub byte: usize,
}

#[derive(Clone, Debug)]
pub struct ProtoDoc {
    pub blocks: Vec<Block>,
    pub caret: Pos,
    /// Selection anchor; `None` (or == caret) means no selection.
    pub anchor: Option<Pos>,
}

impl ProtoDoc {
    /// Built-in sample document. Sample data only — never a note.
    pub fn sample() -> Self {
        let blocks = vec![
            Block::new(BlockKind::Heading, "Prototype editor — shaped text"),
            Block::new(
                BlockKind::Para,
                "This sample is edited by a from-scratch widget: cosmic-text shapes every \
                 line and swash rasterizes the glyphs. No Markdown symbols are shown, \
                 and nothing here is saved.",
            ),
            Block::new(
                BlockKind::Para,
                "Devanagari conjuncts must stay joined: तत्त्व, हिन्दी, क्षत्रिय, \
                 ज्ञानी, श्रेष्ठ, and a sentence — मेरो नाम बिशान्त हो।",
            ),
            Block::new(BlockKind::Bullet(0), "First list item, marker in a fixed slot"),
            Block::new(BlockKind::Bullet(0), "Second item — press Enter to continue the list"),
            Block::new(BlockKind::Bullet(1), "Nested item, indented one more step"),
            Block::new(BlockKind::Image, "Sample image block — caret moves past it"),
            Block::new(
                BlockKind::Para,
                "Type here, drag to select, Shift+arrows extend the selection. \
                 Backspace at a block start merges blocks; the caret never splits \
                 a Devanagari conjunct.",
            ),
        ];
        Self {
            blocks,
            caret: Pos { block: 2, byte: 0 },
            anchor: None,
        }
    }

    pub fn selection(&self) -> Option<(Pos, Pos)> {
        let anchor = self.anchor?;
        if anchor == self.caret {
            None
        } else if anchor < self.caret {
            Some((anchor, self.caret))
        } else {
            Some((self.caret, anchor))
        }
    }

    fn clamp(&self, pos: Pos) -> Pos {
        let block = pos.block.min(self.blocks.len().saturating_sub(1));
        let text = &self.blocks[block].text;
        let mut byte = pos.byte.min(text.len());
        while byte > 0 && !text.is_char_boundary(byte) {
            byte -= 1;
        }
        Pos { block, byte }
    }

    pub fn set_caret(&mut self, pos: Pos, extend: bool) {
        let pos = self.clamp(pos);
        if extend {
            if self.anchor.is_none() {
                self.anchor = Some(self.caret);
            }
        } else {
            self.anchor = None;
        }
        self.caret = pos;
    }

    /// Delete the selection if any. Returns true if it deleted.
    fn delete_selection(&mut self) -> bool {
        let Some((start, end)) = self.selection() else {
            return false;
        };
        let suffix = self.blocks[end.block].text[end.byte..].to_string();
        self.blocks[start.block].text.truncate(start.byte);
        // An image block keeps only its caption; merging following
        // text into a caption would corrupt the block, so when the
        // selection starts on an image, the suffix starts a new
        // paragraph after it instead.
        if self.blocks[start.block].kind == BlockKind::Image && end.block != start.block {
            self.blocks.drain(start.block + 1..=end.block);
            if !suffix.is_empty() {
                self.blocks.insert(
                    start.block + 1,
                    Block {
                        kind: BlockKind::Para,
                        text: suffix,
                    },
                );
            }
        } else {
            self.blocks[start.block].text.push_str(&suffix);
            self.blocks.drain(start.block + 1..=end.block);
        }
        self.caret = start;
        self.anchor = None;
        true
    }

    pub fn insert_text(&mut self, text: &str) {
        self.delete_selection();
        for (i, part) in text.split('\n').enumerate() {
            if i > 0 {
                self.split_block();
            }
            if !part.is_empty() {
                let Pos { block, byte } = self.caret;
                self.blocks[block].text.insert_str(byte, part);
                self.caret.byte += part.len();
            }
        }
        self.anchor = None;
    }

    /// Enter: split the block at the caret. Lists continue,
    /// a heading hands over to a paragraph, Enter on an empty
    /// bullet ends the list, Enter on an image adds a paragraph
    /// after it.
    pub fn split_block(&mut self) {
        self.delete_selection();
        let Pos { block, byte } = self.caret;
        let kind = self.blocks[block].kind;
        if kind == BlockKind::Image {
            self.blocks.insert(block + 1, Block::new(BlockKind::Para, ""));
            self.caret = Pos {
                block: block + 1,
                byte: 0,
            };
            self.anchor = None;
            return;
        }
        if matches!(kind, BlockKind::Bullet(_)) && self.blocks[block].text.is_empty() {
            self.blocks[block].kind = BlockKind::Para;
            self.anchor = None;
            return;
        }
        let tail = self.blocks[block].text.split_off(byte);
        let next_kind = match kind {
            BlockKind::Heading => BlockKind::Para,
            other => other,
        };
        self.blocks.insert(
            block + 1,
            Block {
                kind: next_kind,
                text: tail,
            },
        );
        self.caret = Pos {
            block: block + 1,
            byte: 0,
        };
        self.anchor = None;
    }

    pub fn backspace(&mut self) {
        if self.delete_selection() {
            return;
        }
        let Pos { block, byte } = self.caret;
        if byte > 0 {
            let prev = prev_cluster(&self.blocks[block].text, byte);
            self.blocks[block].text.drain(prev..byte);
            self.caret.byte = prev;
        } else if block > 0 {
            if self.blocks[block - 1].kind == BlockKind::Image {
                // Backspace right after an image deletes the image.
                self.blocks.remove(block - 1);
                self.caret = Pos {
                    block: block - 1,
                    byte: 0,
                };
            } else if self.blocks[block].kind == BlockKind::Image {
                // Backspace at a caption start deletes the image.
                self.blocks.remove(block);
                let prev = block - 1;
                self.caret = Pos {
                    block: prev,
                    byte: self.blocks[prev].text.len(),
                };
            } else {
                let cur = self.blocks.remove(block);
                let prev = block - 1;
                let join = self.blocks[prev].text.len();
                self.blocks[prev].text.push_str(&cur.text);
                self.caret = Pos {
                    block: prev,
                    byte: join,
                };
            }
        }
        self.anchor = None;
    }

    pub fn delete_forward(&mut self) {
        if self.delete_selection() {
            return;
        }
        let Pos { block, byte } = self.caret;
        let len = self.blocks[block].text.len();
        if byte < len {
            let next = next_cluster(&self.blocks[block].text, byte);
            self.blocks[block].text.drain(byte..next);
        } else if block + 1 < self.blocks.len() {
            if self.blocks[block + 1].kind == BlockKind::Image
                || self.blocks[block].kind == BlockKind::Image
            {
                self.blocks.remove(block + 1);
            } else {
                let next = self.blocks.remove(block + 1);
                self.blocks[block].text.push_str(&next.text);
            }
        }
        self.anchor = None;
    }

    pub fn move_left(&mut self, extend: bool) {
        if !extend {
            if let Some((start, _)) = self.selection() {
                self.caret = start;
                self.anchor = None;
                return;
            }
        }
        let Pos { block, byte } = self.caret;
        let pos = if byte > 0 {
            Pos {
                block,
                byte: prev_cluster(&self.blocks[block].text, byte),
            }
        } else if block > 0 {
            Pos {
                block: block - 1,
                byte: self.blocks[block - 1].text.len(),
            }
        } else {
            self.caret
        };
        self.set_caret(pos, extend);
    }

    pub fn move_right(&mut self, extend: bool) {
        if !extend {
            if let Some((_, end)) = self.selection() {
                self.caret = end;
                self.anchor = None;
                return;
            }
        }
        let Pos { block, byte } = self.caret;
        let len = self.blocks[block].text.len();
        let pos = if byte < len {
            Pos {
                block,
                byte: next_cluster(&self.blocks[block].text, byte),
            }
        } else if block + 1 < self.blocks.len() {
            Pos {
                block: block + 1,
                byte: 0,
            }
        } else {
            self.caret
        };
        self.set_caret(pos, extend);
    }

    pub fn move_home(&mut self, extend: bool) {
        let pos = Pos {
            block: self.caret.block,
            byte: 0,
        };
        self.set_caret(pos, extend);
    }

    pub fn move_end(&mut self, extend: bool) {
        let block = self.caret.block;
        let pos = Pos {
            block,
            byte: self.blocks[block].text.len(),
        };
        self.set_caret(pos, extend);
    }

    /// Plain-text of the selection (for copy/cut).
    pub fn selected_text(&self) -> Option<String> {
        let (start, end) = self.selection()?;
        let mut out = String::new();
        for b in start.block..=end.block {
            if b > start.block {
                out.push('\n');
            }
            let text = &self.blocks[b].text;
            let from = if b == start.block { start.byte } else { 0 };
            let to = if b == end.block { end.byte } else { text.len() };
            out.push_str(&text[from..to]);
        }
        Some(out)
    }
}

/// Is `c` a character that must stay attached to the preceding
/// base character for caret movement (combining marks, Devanagari
/// vowel signs, ZWJ/ZWNJ, variation selectors, emoji modifiers)?
fn is_extend(c: char) -> bool {
    matches!(c,
        '\u{0300}'..='\u{036F}'   // combining diacriticals
        | '\u{0900}'..='\u{0903}' // Devanagari signs
        | '\u{093A}' | '\u{093C}'
        | '\u{093E}'..='\u{0940}' // vowel signs ा ि ी
        | '\u{0941}'..='\u{0948}' // ु ू ृ ॄ ॅ ॆ े ै
        | '\u{0949}'..='\u{094D}' // ॉ ॊ ो ौ ् (virama handled below too)
        | '\u{094E}'..='\u{094F}'
        | '\u{0951}'..='\u{0957}'
        | '\u{0962}'..='\u{0963}'
        | '\u{200C}' | '\u{200D}' // ZWNJ / ZWJ
        | '\u{FE00}'..='\u{FE0F}' // variation selectors
        | '\u{1F3FB}'..='\u{1F3FF}' // emoji skin tones
    )
}

const VIRAMA: char = '\u{094D}';

/// Byte offset of the next caret stop after `byte`: one grapheme
/// cluster, where a virama pulls the following consonant (and its
/// signs, and further virama chains) into the same cluster, so
/// the conjunct in तत्त्व is a single caret step, never split.
pub fn next_cluster(text: &str, byte: usize) -> usize {
    let mut chars = text[byte..].char_indices();
    let Some((_, first)) = chars.next() else {
        return byte;
    };
    let mut end = byte + first.len_utf8();
    let mut pending_virama = first == VIRAMA;
    for (off, c) in chars {
        let at = byte + off;
        if pending_virama {
            // Consonant joined by the virama belongs to the cluster.
            end = at + c.len_utf8();
            pending_virama = c == VIRAMA;
            continue;
        }
        if c == VIRAMA {
            end = at + c.len_utf8();
            pending_virama = true;
            continue;
        }
        if is_extend(c) {
            end = at + c.len_utf8();
            continue;
        }
        break;
    }
    end
}

/// Byte offset of the previous caret stop before `byte`.
pub fn prev_cluster(text: &str, byte: usize) -> usize {
    let mut at = 0;
    let mut prev = 0;
    while at < byte {
        prev = at;
        at = next_cluster(text, at);
        if at == prev {
            break;
        }
    }
    prev
}

// ---------------------------------------------------------------------------
// Widget: shaping, glyph cache, painting, input
// ---------------------------------------------------------------------------

struct GlyphTex {
    tex: egui::TextureHandle,
    /// Placement in physical pixels (left, top, width, height).
    placement: (i32, i32, u32, u32),
    /// True for colour glyphs (emoji); mask glyphs are tinted.
    color: bool,
}

struct BlockLayout {
    buffer: Buffer,
    /// Top of this block relative to the column origin.
    top: f32,
    height: f32,
    /// Y of the caption text inside an image block (0 otherwise).
    caption_top: f32,
}

pub struct ProtoEditor {
    doc: ProtoDoc,
    font_system: Option<FontSystem>,
    swash: SwashCache,
    glyphs: HashMap<CacheKey, Option<GlyphTex>>,
    image_tex: Option<egui::TextureHandle>,
    layouts: Vec<BlockLayout>,
    layout_width: f32,
    layout_dirty: bool,
    focused_once: bool,
    blink_epoch: Instant,
    /// Keystroke-to-paint instrumentation (ms), for the report.
    pub last_key_ms: f32,
    pub key_samples: Vec<f32>,
    qa_select_done: bool,
}

impl Default for ProtoEditor {
    fn default() -> Self {
        Self {
            doc: ProtoDoc::sample(),
            font_system: None,
            swash: SwashCache::new(),
            glyphs: HashMap::new(),
            image_tex: None,
            layouts: Vec::new(),
            layout_width: 0.0,
            layout_dirty: true,
            focused_once: false,
            blink_epoch: Instant::now(),
            last_key_ms: 0.0,
            key_samples: Vec::new(),
            qa_select_done: false,
        }
    }
}

impl ProtoEditor {
    fn font_system(&mut self) -> &mut FontSystem {
        if self.font_system.is_none() {
            // System fonts (fallback: emoji, other scripts) plus
            // the bundled faces, so Inter + Devanagari are exact
            // even where the OS lacks them.
            let mut fs = FontSystem::new();
            let db = fs.db_mut();
            db.load_font_data(include_bytes!("../assets/Inter.ttf").to_vec());
            db.load_font_data(include_bytes!("../assets/Inter-Bold.ttf").to_vec());
            db.load_font_data(
                include_bytes!("../assets/NotoSansDevanagari-Regular.ttf").to_vec(),
            );
            db.set_sans_serif_family("Inter");
            self.font_system = Some(fs);
        }
        self.font_system.as_mut().expect("just set")
    }

    fn rebuild_layouts(&mut self, width: f32) {
        let mut layouts: Vec<BlockLayout> = Vec::new();
        let mut top = 0.0f32;
        // Split borrows: doc is read while font_system is mut.
        let blocks: Vec<Block> = self.doc.blocks.clone();
        self.font_system();
        let fs = self.font_system.as_mut().expect("just set");
        for block in &blocks {
            let size = block.font_size();
            let line_h = size * LINE_HEIGHT_SCALE;
            let mut buffer = Buffer::new(fs, Metrics::new(size, line_h));
            let text_w = (width - block.indent()).max(40.0);
            buffer.set_size(Some(text_w), None);
            let attrs = Attrs::new()
                .family(Family::Name("Inter"))
                .weight(if block.kind == BlockKind::Heading {
                    Weight::BOLD
                } else {
                    Weight::NORMAL
                });
            buffer.set_text(&block.text, &attrs, Shaping::Advanced, None);
            buffer.shape_until_scroll(fs, false);
            let text_h = buffer
                .layout_runs()
                .map(|run| run.line_top + run.line_height)
                .fold(line_h, f32::max);
            let (height, caption_top) = if block.kind == BlockKind::Image {
                (IMAGE_H + tokens::S2 + text_h, IMAGE_H + tokens::S2)
            } else {
                (text_h, 0.0)
            };
            // Paragraph rhythm: 12 between blocks, more above a
            // heading (skill document rhythm, scaled to prototype).
            let gap = if block.kind == BlockKind::Heading && top > 0.0 {
                tokens::S8
            } else if top > 0.0 {
                tokens::S3
            } else {
                0.0
            };
            top += gap;
            layouts.push(BlockLayout {
                buffer,
                top,
                height,
                caption_top,
            });
            top += height;
        }
        self.layouts = layouts;
        self.layout_width = width;
        self.layout_dirty = false;
    }

    fn total_height(&self) -> f32 {
        self.layouts
            .last()
            .map(|l| l.top + l.height)
            .unwrap_or(0.0)
    }

    /// Hit-test a point (relative to column origin) to a Pos.
    fn pos_at(&self, rel: Pos2) -> Pos {
        for (i, layout) in self.layouts.iter().enumerate() {
            let block = &self.doc.blocks[i];
            let in_block = rel.y >= layout.top - tokens::S2
                && (i + 1 == self.layouts.len()
                    || rel.y < self.layouts[i + 1].top - tokens::S2);
            if !in_block {
                continue;
            }
            if block.kind == BlockKind::Image && rel.y < layout.top + IMAGE_H {
                // Click on the image: caret to caption start/end
                // by which half was clicked.
                return Pos {
                    block: i,
                    byte: if rel.x > self.layout_width / 2.0 {
                        block.text.len()
                    } else {
                        0
                    },
                };
            }
            // Clamp into the text area: a click a pixel above
            // the first line must still land on that line at the
            // clicked x, not at byte 0 (cosmic-text hit() maps
            // y < line_top to the line start).
            let x = (rel.x - block.indent()).max(0.0);
            let text_h = layout.height - layout.caption_top;
            let y = (rel.y - layout.top - layout.caption_top)
                .clamp(0.0, (text_h - 1.0).max(0.0));
            if let Some(cursor) = layout.buffer.hit(x, y) {
                return Pos {
                    block: i,
                    byte: cursor.index.min(block.text.len()),
                };
            }
            return Pos {
                block: i,
                byte: block.text.len(),
            };
        }
        let last = self.doc.blocks.len() - 1;
        Pos {
            block: last,
            byte: self.doc.blocks[last].text.len(),
        }
    }

    /// Caret x (relative to column) for the current caret, used
    /// as the goal column for Up/Down.
    fn caret_x(&self) -> f32 {
        let Pos { block, byte } = self.doc.caret;
        let Some(layout) = self.layouts.get(block) else {
            return 0.0;
        };
        let x = layout
            .buffer
            .cursor_position(&Cursor::new(0, byte))
            .map(|(x, _)| x)
            .unwrap_or(0.0);
        x + self.doc.blocks[block].indent()
    }

    fn move_vertical(&mut self, delta: i32, extend: bool) {
        let cur = self.doc.caret.block as i32;
        let target = (cur + delta).clamp(0, self.doc.blocks.len() as i32 - 1) as usize;
        if target == self.doc.caret.block {
            return;
        }
        let goal_x = self.caret_x();
        let layout = &self.layouts[target];
        let block = &self.doc.blocks[target];
        let pos = if block.kind == BlockKind::Image {
            Pos {
                block: target,
                byte: 0,
            }
        } else {
            let y = layout.caption_top + block.font_size() * 0.5;
            match layout.buffer.hit(goal_x - block.indent(), y) {
                Some(cursor) => Pos {
                    block: target,
                    byte: cursor.index.min(block.text.len()),
                },
                None => Pos {
                    block: target,
                    byte: block.text.len(),
                },
            }
        };
        self.doc.set_caret(pos, extend);
    }

    fn glyph_tex(
        &mut self,
        ctx: &egui::Context,
        key: CacheKey,
    ) -> Option<&GlyphTex> {
        if !self.glyphs.contains_key(&key) {
            let image = {
                self.font_system();
                let fs = self.font_system.as_mut().expect("just set");
                self.swash.get_image(fs, key).clone()
            };
            let entry = image.and_then(|img| {
                let (w, h) = (img.placement.width, img.placement.height);
                if w == 0 || h == 0 {
                    return None;
                }
                let (pixels, color) = match img.content {
                    SwashContent::Mask => {
                        let px: Vec<Color32> = img
                            .data
                            .iter()
                            .map(|&a| Color32::from_rgba_unmultiplied(255, 255, 255, a))
                            .collect();
                        (px, false)
                    }
                    SwashContent::Color => {
                        let px: Vec<Color32> = img
                            .data
                            .chunks_exact(4)
                            .map(|c| Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3]))
                            .collect();
                        (px, true)
                    }
                    SwashContent::SubpixelMask => {
                        // Treat as mask using the green channel.
                        let px: Vec<Color32> = img
                            .data
                            .chunks_exact(4)
                            .map(|c| Color32::from_rgba_unmultiplied(255, 255, 255, c[1]))
                            .collect();
                        (px, false)
                    }
                };
                if pixels.len() != (w * h) as usize {
                    return None;
                }
                let color_image = egui::ColorImage {
                    size: [w as usize, h as usize],
                    pixels,
                };
                let tex = ctx.load_texture(
                    format!("proto-glyph-{:?}", key.glyph_id),
                    color_image,
                    egui::TextureOptions::LINEAR,
                );
                Some(GlyphTex {
                    tex,
                    placement: (img.placement.left, img.placement.top, w, h),
                    color,
                })
            });
            self.glyphs.insert(key, entry);
        }
        self.glyphs.get(&key).and_then(|o| o.as_ref())
    }

    fn image_texture(&mut self, ctx: &egui::Context) -> egui::TextureHandle {
        if self.image_tex.is_none() {
            // Sample fixture: the bundled app icon asset.
            let bytes = include_bytes!("../../../app-icon.png");
            let img = image::load_from_memory(bytes)
                .expect("bundled app-icon.png decodes")
                .to_rgba8();
            let (w, h) = img.dimensions();
            let color_image = egui::ColorImage::from_rgba_unmultiplied(
                [w as usize, h as usize],
                img.as_raw(),
            );
            self.image_tex = Some(ctx.load_texture(
                "proto-sample-image",
                color_image,
                egui::TextureOptions::LINEAR,
            ));
        }
        self.image_tex.clone().expect("just set")
    }

    /// Draw the prototype in `ui`. Returns true if the document
    /// changed this frame.
    pub fn show(&mut self, ui: &mut egui::Ui, pal: &Palette) -> bool {
        let ctx = ui.ctx().clone();
        let avail = ui.available_size();
        let col_w = COL_MAX.min(avail.x - tokens::S6 * 2.0).max(200.0);
        if self.layout_dirty || (self.layout_width - col_w).abs() > 0.5 {
            self.rebuild_layouts(col_w);
        }
        let height = (self.total_height() + tokens::S8).max(avail.y);
        let (rect, _) = ui.allocate_exact_size(
            egui::vec2(avail.x, height),
            Sense::hover(),
        );
        let origin = Pos2::new(rect.center().x - col_w / 2.0, rect.top() + tokens::S6);
        let id = ui.id().with("protoedit");
        // Interact under our own id so egui focus can stick to it
        // (an allocate_exact_size response id is not focusable
        // under a name we can request).
        let resp = ui.interact(rect, id, Sense::click_and_drag());
        if !self.focused_once {
            resp.request_focus();
            self.focused_once = true;
            // QA hook: SUTRA_PROTO_QA_SELECT=1 preselects the
            // Devanagari line so a still screenshot shows the
            // selection highlight without synthetic input.
            if std::env::var("SUTRA_PROTO_QA_SELECT").as_deref() == Ok("1")
                && !self.qa_select_done
            {
                self.qa_select_done = true;
                let block = 2.min(self.doc.blocks.len() - 1);
                self.doc.anchor = Some(Pos { block, byte: 0 });
                self.doc.caret = Pos {
                    block,
                    byte: self.doc.blocks[block].text.len(),
                };
            }
        }
        let focused = ctx.memory(|m| m.has_focus(id));
        if resp.clicked() || resp.drag_started() {
            resp.request_focus();
        }
        ctx.memory_mut(|m| {
            m.set_focus_lock_filter(
                id,
                egui::EventFilter {
                    tab: true,
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    escape: true,
                },
            );
        });

        let mut changed = false;
        let frame_start = Instant::now();
        let mut edited = false;

        // ---- pointer: click places caret, drag selects ----
        if let Some(pointer) = resp.interact_pointer_pos() {
            let rel = pointer - origin;
            if resp.drag_started() || resp.clicked() {
                let pos = self.pos_at(Pos2::new(rel.x, rel.y));
                let extend = ctx.input(|i| i.modifiers.shift);
                self.doc.set_caret(pos, extend);
                self.blink_epoch = Instant::now();
            } else if resp.dragged() {
                let pos = self.pos_at(Pos2::new(rel.x, rel.y));
                self.doc.set_caret(pos, true);
                self.blink_epoch = Instant::now();
            }
        }

        // ---- keyboard ----
        if focused {
            let events = ctx.input(|i| i.events.clone());
            for event in events {
                match event {
                    egui::Event::Text(text) => {
                        if !text.chars().any(|c| c.is_control()) {
                            self.doc.insert_text(&text);
                            changed = true;
                            edited = true;
                        }
                    }
                    egui::Event::Paste(text) => {
                        self.doc.insert_text(&text);
                        changed = true;
                        edited = true;
                    }
                    egui::Event::Copy => {
                        if let Some(text) = self.doc.selected_text() {
                            ctx.output_mut(|o| o.copied_text = text);
                        }
                    }
                    egui::Event::Cut => {
                        if let Some(text) = self.doc.selected_text() {
                            ctx.output_mut(|o| o.copied_text = text);
                            self.doc.backspace();
                            changed = true;
                            edited = true;
                        }
                    }
                    egui::Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        ..
                    } => {
                        let shift = modifiers.shift;
                        match key {
                            egui::Key::Backspace => {
                                self.doc.backspace();
                                changed = true;
                                edited = true;
                            }
                            egui::Key::Delete => {
                                self.doc.delete_forward();
                                changed = true;
                                edited = true;
                            }
                            egui::Key::Enter => {
                                self.doc.split_block();
                                changed = true;
                                edited = true;
                            }
                            egui::Key::ArrowLeft => self.doc.move_left(shift),
                            egui::Key::ArrowRight => self.doc.move_right(shift),
                            egui::Key::ArrowUp => self.move_vertical(-1, shift),
                            egui::Key::ArrowDown => self.move_vertical(1, shift),
                            egui::Key::Home => self.doc.move_home(shift),
                            egui::Key::End => self.doc.move_end(shift),
                            egui::Key::A if modifiers.ctrl || modifiers.command => {
                                let last = self.doc.blocks.len() - 1;
                                self.doc.anchor = Some(Pos { block: 0, byte: 0 });
                                self.doc.caret = Pos {
                                    block: last,
                                    byte: self.doc.blocks[last].text.len(),
                                };
                            }
                            _ => {}
                        }
                        self.blink_epoch = Instant::now();
                    }
                    _ => {}
                }
            }
        }
        if changed {
            self.layout_dirty = true;
            self.rebuild_layouts(col_w);
        }

        // ---- paint ----
        let painter = ui.painter_at(rect);
        let ppp = ctx.pixels_per_point();
        let selection = self.doc.selection();

        // Collect glyph draw jobs first (borrow rules: glyph_tex
        // needs &mut self while layouts are borrowed).
        struct Job {
            key: CacheKey,
            phys_x: i32,
            phys_y: i32,
            color: Color32,
        }
        let mut jobs: Vec<Job> = Vec::new();
        let image_tex = self.image_texture(&ctx);
        for (i, layout) in self.layouts.iter().enumerate() {
            let block = &self.doc.blocks[i];
            let block_origin = Pos2::new(
                origin.x + block.indent(),
                origin.y + layout.top + layout.caption_top,
            );
            // Selection highlight (tonal fill, no border).
            if let Some((start, end)) = selection {
                if i >= start.block && i <= end.block {
                    let from = if i == start.block { start.byte } else { 0 };
                    let to = if i == end.block {
                        end.byte
                    } else {
                        block.text.len()
                    };
                    for run in layout.buffer.layout_runs() {
                        for (x, w) in run.highlight(Cursor::new(0, from), Cursor::new(0, to)) {
                            let r = Rect::from_min_size(
                                Pos2::new(
                                    block_origin.x + x,
                                    origin.y + layout.top + layout.caption_top + run.line_top,
                                ),
                                egui::vec2(w, run.line_height),
                            );
                            painter.rect_filled(r, 2.0, pal.accent_bg);
                        }
                    }
                    if i < end.block {
                        // Highlight the block break itself.
                        let r = Rect::from_min_size(
                            Pos2::new(
                                origin.x,
                                origin.y + layout.top + layout.height - 2.0,
                            ),
                            egui::vec2(col_w, 2.0),
                        );
                        painter.rect_filled(r, 1.0, pal.accent_bg);
                    }
                }
            }
            // Bullet marker in its fixed slot.
            if let BlockKind::Bullet(_) = block.kind {
                let cy = origin.y + layout.top + BODY_SIZE * LINE_HEIGHT_SCALE / 2.0;
                painter.circle_filled(
                    Pos2::new(origin.x + block.indent() - tokens::S4, cy),
                    2.5,
                    pal.secondary,
                );
            }
            // Image block.
            if block.kind == BlockKind::Image {
                let tex = &image_tex;
                let img_rect = Rect::from_min_size(
                    Pos2::new(origin.x, origin.y + layout.top),
                    egui::vec2(col_w.min(IMAGE_H * 2.0), IMAGE_H),
                );
                painter.image(
                    tex.id(),
                    img_rect,
                    // Centre-crop the square asset to the 2:1
                    // block instead of squashing it.
                    Rect::from_min_max(Pos2::new(0.0, 0.25), Pos2::new(1.0, 0.75)),
                    Color32::WHITE,
                );
                if selection.is_some_and(|(s, e)| i >= s.block && i <= e.block) {
                    painter.rect_filled(img_rect, tokens::RADIUS_CARD, pal.accent_bg);
                }
            }
            let text_color = if block.kind == BlockKind::Image {
                pal.secondary
            } else {
                pal.text
            };
            for run in layout.buffer.layout_runs() {
                for glyph in run.glyphs {
                    let phys = glyph.physical(
                        (
                            block_origin.x * ppp,
                            (block_origin.y + run.line_y) * ppp,
                        ),
                        ppp,
                    );
                    jobs.push(Job {
                        key: phys.cache_key,
                        phys_x: phys.x,
                        phys_y: phys.y,
                        color: text_color,
                    });
                }
            }
        }
        for job in jobs {
            if let Some(g) = self.glyph_tex(&ctx, job.key) {
                let (left, top, w, h) = g.placement;
                let r = Rect::from_min_size(
                    Pos2::new(
                        (job.phys_x + left) as f32 / ppp,
                        (job.phys_y - top) as f32 / ppp,
                    ),
                    egui::vec2(w as f32 / ppp, h as f32 / ppp),
                );
                let tint = if g.color { Color32::WHITE } else { job.color };
                painter.image(
                    g.tex.id(),
                    r,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    tint,
                );
            }
        }

        // ---- caret (1.5px, 1.2x font, blink) ----
        if focused {
            let blink_on = (self.blink_epoch.elapsed().as_millis() / 530) % 2 == 0;
            // Repaint only to blink: schedule the next toggle,
            // never a free-running repaint loop.
            ctx.request_repaint_after(std::time::Duration::from_millis(530));
            if blink_on {
                let Pos { block, byte } = self.doc.caret;
                if let Some(layout) = self.layouts.get(block) {
                    let b = &self.doc.blocks[block];
                    let (cx, cy) = layout
                        .buffer
                        .cursor_position(&Cursor::new(0, byte))
                        .unwrap_or((0.0, 0.0));
                    let size = b.font_size();
                    let caret_h = size * CARET_SCALE;
                    let line_h = size * LINE_HEIGHT_SCALE;
                    let x = origin.x + b.indent() + cx;
                    let y = origin.y + layout.top + layout.caption_top + cy
                        + (line_h - caret_h) / 2.0;
                    painter.rect_filled(
                        Rect::from_min_size(
                            Pos2::new(x, y),
                            egui::vec2(CARET_W, caret_h),
                        ),
                        0.75,
                        pal.accent,
                    );
                }
            }
        }

        if edited {
            // Keystroke-to-paint: event handling + reshape +
            // paint submission within this frame (honest method:
            // excludes compositor/vsync presentation).
            let ms = frame_start.elapsed().as_secs_f32() * 1000.0;
            self.last_key_ms = ms;
            self.key_samples.push(ms);
            if let Ok(path) = std::env::var("SUTRA_PROTO_LOG") {
                use std::io::Write;
                if let Ok(mut f) = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(path)
                {
                    let _ = writeln!(f, "keystroke_ms {ms:.3}");
                }
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(texts: &[&str]) -> ProtoDoc {
        ProtoDoc {
            blocks: texts.iter().map(|t| Block::new(BlockKind::Para, t)).collect(),
            caret: Pos { block: 0, byte: 0 },
            anchor: None,
        }
    }

    #[test]
    fn insert_and_backspace() {
        let mut d = doc(&["hello"]);
        d.caret.byte = 5;
        d.insert_text(" world");
        assert_eq!(d.blocks[0].text, "hello world");
        assert_eq!(d.caret.byte, 11);
        d.backspace();
        assert_eq!(d.blocks[0].text, "hello worl");
        d.delete_forward(); // at end: nothing
        assert_eq!(d.blocks[0].text, "hello worl");
        d.caret.byte = 0;
        d.delete_forward();
        assert_eq!(d.blocks[0].text, "ello worl");
    }

    #[test]
    fn enter_splits_and_list_continues() {
        let mut d = doc(&["abcd"]);
        d.caret.byte = 2;
        d.split_block();
        assert_eq!(d.blocks.len(), 2);
        assert_eq!(d.blocks[0].text, "ab");
        assert_eq!(d.blocks[1].text, "cd");
        assert_eq!(d.caret, Pos { block: 1, byte: 0 });

        let mut d = ProtoDoc {
            blocks: vec![Block::new(BlockKind::Bullet(0), "item")],
            caret: Pos { block: 0, byte: 4 },
            anchor: None,
        };
        d.split_block();
        assert_eq!(d.blocks[1].kind, BlockKind::Bullet(0));
        // Enter on the empty bullet ends the list.
        d.split_block();
        assert_eq!(d.blocks.len(), 2);
        assert_eq!(d.blocks[1].kind, BlockKind::Para);

        // Heading hands over to a paragraph.
        let mut d = ProtoDoc {
            blocks: vec![Block::new(BlockKind::Heading, "Title")],
            caret: Pos { block: 0, byte: 5 },
            anchor: None,
        };
        d.split_block();
        assert_eq!(d.blocks[1].kind, BlockKind::Para);
    }

    #[test]
    fn backspace_merges_blocks_and_deletes_image() {
        let mut d = doc(&["ab", "cd"]);
        d.caret = Pos { block: 1, byte: 0 };
        d.backspace();
        assert_eq!(d.blocks.len(), 1);
        assert_eq!(d.blocks[0].text, "abcd");
        assert_eq!(d.caret.byte, 2);

        let mut d = ProtoDoc {
            blocks: vec![
                Block::new(BlockKind::Para, "before"),
                Block::new(BlockKind::Image, "caption"),
                Block::new(BlockKind::Para, "after"),
            ],
            caret: Pos { block: 2, byte: 0 },
            anchor: None,
        };
        d.backspace(); // deletes the image, not a merge into caption
        assert_eq!(d.blocks.len(), 2);
        assert_eq!(d.blocks[1].text, "after");
        assert_eq!(d.caret, Pos { block: 1, byte: 0 });
        // Caret can move past where the image was.
        d.move_left(false);
        assert_eq!(d.caret, Pos { block: 0, byte: 6 });
        d.move_right(false);
        assert_eq!(d.caret, Pos { block: 1, byte: 0 });
    }

    #[test]
    fn selection_replace_and_copy_text() {
        let mut d = doc(&["hello", "world"]);
        d.anchor = Some(Pos { block: 0, byte: 3 });
        d.caret = Pos { block: 1, byte: 2 };
        assert_eq!(d.selected_text().as_deref(), Some("lo\nwo"));
        d.insert_text("X");
        assert_eq!(d.blocks.len(), 1);
        assert_eq!(d.blocks[0].text, "helXrld");
        assert_eq!(d.caret.byte, 4);
        assert!(d.selection().is_none());
    }

    #[test]
    fn shift_arrows_extend_and_plain_arrow_collapses() {
        let mut d = doc(&["abcd"]);
        d.caret.byte = 1;
        d.move_right(true);
        d.move_right(true);
        assert_eq!(d.selection(), Some((Pos { block: 0, byte: 1 }, Pos { block: 0, byte: 3 })));
        d.move_left(false); // collapse to selection start
        assert_eq!(d.caret.byte, 1);
        assert!(d.selection().is_none());
        d.move_end(true);
        assert_eq!(d.selected_text().as_deref(), Some("bcd"));
        d.move_home(false);
        assert_eq!(d.caret.byte, 0);
    }

    #[test]
    fn devanagari_clusters_are_single_caret_steps() {
        // तत्त्व = त | त ् त ् व : the conjunct त्त्व is one step
        // and is never split.
        let s = "तत्त्व";
        let mid = next_cluster(s, 0);
        assert_eq!(&s[..mid], "त");
        assert_eq!(next_cluster(s, mid), s.len());
        assert_eq!(prev_cluster(s, s.len()), mid);
        // हिन्दी = ह ि | न ् द ी : two steps.
        let s = "हिन्दी";
        let mid = next_cluster(s, 0);
        assert_eq!(&s[..mid], "हि");
        assert_eq!(next_cluster(s, mid), s.len());
        assert_eq!(prev_cluster(s, s.len()), mid);
        // क्षत्रिय = क ् ष | त ् र ि | य
        let s = "क्षत्रिय";
        let a = next_cluster(s, 0);
        assert_eq!(&s[..a], "क्ष");
        let b = next_cluster(s, a);
        assert_eq!(&s[a..b], "त्रि");
        assert_eq!(next_cluster(s, b), s.len());
        // Backspace deletes a whole conjunct, never half of it.
        let mut d = doc(&["xतत्त्व"]);
        d.caret.byte = d.blocks[0].text.len();
        d.backspace(); // removes त्त्व whole
        assert_eq!(d.blocks[0].text, "xत");
    }

    #[test]
    fn sample_doc_has_heading_list_image_devanagari() {
        let d = ProtoDoc::sample();
        assert!(d.blocks.iter().any(|b| b.kind == BlockKind::Heading));
        assert!(d.blocks.iter().any(|b| matches!(b.kind, BlockKind::Bullet(_))));
        assert!(d.blocks.iter().any(|b| b.kind == BlockKind::Image));
        let all: String = d.blocks.iter().map(|b| b.text.as_str()).collect();
        for word in ["तत्त्व", "हिन्दी", "क्षत्रिय"] {
            assert!(all.contains(word), "sample missing {word}");
        }
        // No markdown symbols in the sample.
        assert!(!all.contains('#') && !all.contains('*'));
    }
}
