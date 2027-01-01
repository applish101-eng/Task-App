//! Continuous live-preview editor (replaces block controls).
//!
//! One egui TextEdit over a *display* buffer: Markdown symbols
//! are hidden on every line except the cursor line (verbatim
//! there), content is formatted via a custom layouter. A char
//! map translates display <-> source indices; edits made by
//! the TextEdit are diff-synced back into the source, so
//! untouched lines are never reformatted (plain `.md` stays
//! the record, `[[Title]]` wikilinks included).
//!
//! - Images that own their line render at column width
//!   (max 680px, aspect kept, height capped) with 8px
//!   radius and the caption below the image; an image
//!   inside a paragraph renders inline in a small 40px
//!   segment so it does not stretch the line badly
//!   (texture painted over a placeholder run), missing/
//!   external ones as a chip. The cursor line shows the
//!   raw Markdown at the same reserved height, so
//!   entering/leaving never shifts following text.
//! - Tables render as a real grid in the normal text font:
//!   clear cell borders, 8x12px cell padding, lightly
//!   filled header row, columns aligned exactly (painted
//!   overlay over a placeholder row, like images); the
//!   cursor row shows raw Markdown for cell editing, other
//!   rows stay grid. Untouched tables are byte-identical
//!   on disk: only the edited row's source changes.
//! - Document rhythm (Part 4): 24px indent per list level
//!   (marker slot 24px; checkbox 16px + 8px gap, clickable),
//!   12px between paragraphs/blocks, 32px above headings,
//!   48px after the last line (editor scroll padding).
//! - A wrapping line reserves the taller of its shown/hidden
//!   forms (measured at layout time), so revealing Markdown
//!   symbols never gains a row / shifts following lines.
//! - Heading/toggle folding hides lines from the display
//!   buffer entirely (view-only, keyed by heading text); the
//!   file is never rewritten by folding.

use std::collections::HashSet;
use std::ops::Range;
use std::sync::Arc;
use std::time::Instant;

use eframe::egui::{self, Rect, Sense, Stroke};

use crate::app::{SutraApp, TabView};
use crate::icons::Icon;
use crate::theme::Palette;
use crate::tokens;

// ---------------------------------------------------------------------------
// Pure core: source -> display + maps + styles (unit-tested)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Sty {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub link: bool,
    /// Link pill icon slot (transparent em-space; the
    /// overlay paints the icon + pill over it).
    pub link_icon: bool,
    pub wiki: bool,
    pub missing: bool,
    pub symbol: bool,
    pub heading: u8, // 0 = body, 1..=3
    pub quote: bool,
    pub quote_marker: bool, // '|' slot (overlay paints a filled bar)
    pub placeholder: bool,
    pub table: bool,
    pub table_head: bool,
    pub table_grid: bool, // rendered table placeholder row (overlay paints cells)
    pub table_sep: bool,  // separator row: 8px border band
    pub gap: u8,          // blank-line row height px (12 / 32), 0 = normal
    pub checkbox: bool,   // checkbox marker glyph (overlay paints the 16px box)
    pub divider: bool,
    pub done: bool,       // checked task text (struck + dim)
    pub image_line: bool, // whole-line image: fixed-height row
    pub inline_image: bool, // inline image placeholder segment
    pub fence: bool,      // code-block line (background band)
}

#[derive(Clone, Debug)]
pub struct HeadingInfo {
    pub src_line: usize,
    pub level: u8,
    pub key: String,
    pub folded: bool,
    pub disp_char: usize,
}

#[derive(Clone, Debug)]
pub struct CheckboxInfo {
    pub disp_char: usize,
    /// Source char index of the space/x inside `[ ]`.
    pub src_char: usize,
    pub done: bool,
    pub src_line: usize,
    /// List level (24px indent per level).
    pub level: usize,
}

/// One rendered list line, for exact 24px/level layout:
/// the marker segment gets `level * 24` leading space and
/// the content is pushed to `(level + 1) * 24`.
#[derive(Clone, Debug)]
pub struct ListInfo {
    pub marker: Range<usize>,
    pub content_start: usize,
    pub level: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LinkKind {
    Wiki,
    Md,  // [text](dest)
    Url, // bare https://… or <https://…>
}

#[derive(Clone, Debug)]
pub struct LinkInfo {
    pub disp: Range<usize>,
    pub src: Range<usize>,
    pub target: String,
    /// Visible pill name (label / alias / host for bare URLs).
    pub label: String,
    pub kind: LinkKind,
    pub missing: bool,
}

/// Whole-line image alignment (Obsidian-style parameter
/// in the alt text: `![caption|center|400](path)`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ImgAlign {
    #[default]
    Left,
    Centre,
    Right,
    Full,
}

impl ImgAlign {
    pub fn token(self) -> Option<&'static str> {
        match self {
            ImgAlign::Left => None,
            ImgAlign::Centre => Some("center"),
            ImgAlign::Right => Some("right"),
            ImgAlign::Full => Some("full"),
        }
    }
}

/// Split image alt text into (caption, alignment, width):
/// `caption|center|400`, `caption|400`, `400`, plain
/// caption. Align/width tokens may appear in any order
/// after the caption; anything else stays caption text.
pub fn parse_image_alt(alt: &str) -> (String, ImgAlign, Option<f32>) {
    let mut caption_parts: Vec<&str> = Vec::new();
    let mut align = ImgAlign::Left;
    let mut width = None;
    for part in alt.split('|') {
        let t = part.trim();
        match t.to_ascii_lowercase().as_str() {
            "left" => align = ImgAlign::Left,
            "center" | "centre" => align = ImgAlign::Centre,
            "right" => align = ImgAlign::Right,
            "full" => align = ImgAlign::Full,
            _ => {
                // Width: digits, optionally "400x300" (the
                // height is derived from the aspect ratio).
                let w = t
                    .split(['x', 'X'])
                    .next()
                    .and_then(|n| n.parse::<f32>().ok())
                    .filter(|n| *n >= 16.0 && t.chars().all(|c| c.is_ascii_digit() || c == 'x' || c == 'X'));
                match w {
                    Some(n) => width = Some(n),
                    None => caption_parts.push(part),
                }
            }
        }
    }
    (caption_parts.join("|").trim().to_string(), align, width)
}

/// Serialise image parameters back to alt text. Left is
/// the default and stays unwritten; Full clears width.
pub fn format_image_alt(caption: &str, align: ImgAlign, width: Option<f32>) -> String {
    let mut parts: Vec<String> = Vec::new();
    if !caption.trim().is_empty() {
        parts.push(caption.trim().to_string());
    }
    if let Some(tok) = align.token() {
        parts.push(tok.to_string());
    }
    if align != ImgAlign::Full {
        if let Some(w) = width {
            parts.push(format!("{}", w.round() as i64));
        }
    }
    parts.join("|")
}

/// Rewrite one image's Markdown in the source, touching
/// only its own char range — every other line stays
/// byte-identical. Embeds (`![[path|…]]`) keep embed form;
/// the parameter order is caption|align|width.
pub fn rewrite_image(
    source: &str,
    img: &ImageInfo,
    caption: &str,
    align: ImgAlign,
    width: Option<f32>,
    dest: &str,
) -> String {
    let alt = format_image_alt(caption, align, width);
    let replacement = if img.embed {
        if alt.is_empty() {
            format!("![[{dest}]]")
        } else {
            format!("![[{dest}|{alt}]]")
        }
    } else {
        format!("![{alt}]({dest})")
    };
    let chars: Vec<char> = source.chars().collect();
    let mut out: String = chars[..img.src.start.min(chars.len())].iter().collect();
    out.push_str(&replacement);
    out.extend(chars[img.src.end.min(chars.len())..].iter());
    out
}

/// A line that is only an image (Markdown or embed form).
pub fn is_whole_image_line(trimmed: &str) -> bool {
    let t = trimmed.trim_end();
    (t.starts_with("![") && t.ends_with(')') && t.contains("]("))
        || (t.starts_with("![[") && t.ends_with("]]"))
}

#[derive(Clone, Debug)]
pub struct ImageInfo {
    pub src_line: usize,
    pub disp_char: usize,
    /// Display char range of the placeholder segment.
    pub disp: Range<usize>,
    /// Source char range of the whole Markdown image.
    pub src: Range<usize>,
    pub whole: bool,
    /// Raw alt text as written (caption + parameters).
    pub alt: String,
    /// Caption with align/width parameters removed.
    pub caption: String,
    pub align: ImgAlign,
    pub width: Option<f32>,
    /// `![[path]]` embed form (kept on rewrite).
    pub embed: bool,
    pub dest: String,
}

/// Height reserve for one display line: the other form
/// (symbols shown vs hidden) of the same source line, so
/// layout can reserve the taller height in both states.
#[derive(Clone, Debug)]
pub struct Reserve {
    pub disp: Range<usize>,
    pub alt_text: String,
    pub alt_styles: Vec<Sty>,
}

/// One table cell's visible content as styled segments
/// (Markdown symbols hidden, bold/italic/code/link kept).
#[derive(Clone, Debug)]
pub struct TableCellInfo {
    pub segments: Vec<(String, Sty)>,
    pub align: Align,
}

/// One table row in display chars, for the grid overlay:
/// exact column geometry comes from `col_weights` scaled
/// to the column width, shared by every row of the block.
#[derive(Clone, Debug)]
pub struct TableRowInfo {
    pub disp: Range<usize>,
    pub head: bool,
    pub sep: bool,
    pub src_line: usize,
    pub cells: Vec<TableCellInfo>,
    pub col_weights: Vec<f32>,
}

#[derive(Clone, Debug)]
pub struct Display {
    pub text: String,
    /// display char idx -> source char idx; len = display chars + 1
    /// (last entry = source char count). Non-decreasing.
    pub map: Vec<usize>,
    /// source char idx -> display char idx; len = source chars + 1.
    /// Hidden source chars map to the next visible display index.
    pub rev: Vec<usize>,
    pub styles: Vec<Sty>,
    pub cursor_line: usize,
    pub headings: Vec<HeadingInfo>,
    pub checkboxes: Vec<CheckboxInfo>,
    pub links: Vec<LinkInfo>,
    pub images: Vec<ImageInfo>,
    pub reserve: Vec<Reserve>,
    pub table_rows: Vec<TableRowInfo>,
    pub lists: Vec<ListInfo>,
    /// Extra height under a display line (block spacing
    /// when blocks touch with no blank line between).
    pub block_boosts: Vec<(Range<usize>, f32)>,
    /// Source lines hidden by folding (for cursor rescue).
    pub hidden_lines: HashSet<usize>,
    /// Collapsed-cursor snap ranges: a cursor landing in
    /// `range` (a hidden block marker) moves to the target
    /// (the content start), so typing never lands inside
    /// Markdown symbols.
    pub snaps: Vec<(Range<usize>, usize)>,
}

pub struct BuildOpts<'a> {
    pub folded: &'a HashSet<String>,
    /// Lowercase note stems and `folder/stem` path forms that
    /// exist in the vault (wikilink existence).
    pub existing: &'a HashSet<String>,
}

struct Builder {
    text: String,
    map: Vec<usize>,
    styles: Vec<Sty>,
    rev: Vec<usize>,
    src_chars: usize,
    checkboxes: Vec<CheckboxInfo>,
    links: Vec<LinkInfo>,
    images: Vec<ImageInfo>,
    reserve: Vec<Reserve>,
    table_rows: Vec<TableRowInfo>,
    lists: Vec<ListInfo>,
    block_boosts: Vec<(Range<usize>, f32)>,
    snaps: Vec<(Range<usize>, usize)>,
}

impl Builder {
    fn new(src_chars: usize) -> Self {
        Self {
            text: String::new(),
            map: Vec::new(),
            styles: Vec::new(),
            rev: vec![usize::MAX; src_chars + 1],
            src_chars,
            checkboxes: Vec::new(),
            links: Vec::new(),
            images: Vec::new(),
            reserve: Vec::new(),
            table_rows: Vec::new(),
            lists: Vec::new(),
            block_boosts: Vec::new(),
            snaps: Vec::new(),
        }
    }
    fn disp_len(&self) -> usize {
        self.map.len()
    }
    fn emit(&mut self, ch: char, src: usize, sty: Sty) {
        if self.rev[src] == usize::MAX {
            self.rev[src] = self.disp_len();
        }
        self.text.push(ch);
        self.map.push(src);
        self.styles.push(sty);
    }
    fn hide(&mut self, from: usize, to: usize) {
        for s in from..to {
            if self.rev[s] == usize::MAX {
                self.rev[s] = self.disp_len();
            }
        }
    }
    fn finish(mut self, cursor_line: usize, headings: Vec<HeadingInfo>, hidden: HashSet<usize>) -> Display {
        self.map.push(self.src_chars);
        let end = self.disp_len() - 1;
        for r in self.rev.iter_mut() {
            if *r == usize::MAX {
                *r = end;
            }
        }
        self.rev[self.src_chars] = end;
        Display {
            text: self.text,
            map: self.map,
            rev: self.rev,
            styles: self.styles,
            cursor_line,
            headings,
            checkboxes: self.checkboxes,
            links: self.links,
            images: self.images,
            reserve: self.reserve,
            table_rows: self.table_rows,
            lists: self.lists,
            block_boosts: self.block_boosts,
            hidden_lines: hidden,
            snaps: self.snaps,
        }
    }
}

fn heading_level(trimmed: &str) -> Option<u8> {
    let hashes = trimmed.chars().take_while(|&c| c == '#').count();
    if (1..=6).contains(&hashes)
        && (trimmed.len() == hashes || trimmed[hashes..].starts_with(' '))
    {
        Some(hashes.min(3) as u8)
    } else {
        None
    }
}

fn is_divider(trimmed: &str) -> bool {
    let t = trimmed.trim_end();
    t.len() >= 3
        && (t.chars().all(|c| c == '-')
            || t.chars().all(|c| c == '*')
            || t.chars().all(|c| c == '_'))
}

/// `<details><summary>Title</summary>` (toggle open line).
fn toggle_summary(trimmed: &str) -> Option<String> {
    let rest = trimmed.strip_prefix("<details>")?.trim_start();
    let rest = rest.strip_prefix("<summary>")?;
    let end = rest.find("</summary>")?;
    Some(rest[..end].to_string())
}

pub fn line_of(source: &str, char_idx: usize) -> usize {
    source.chars().take(char_idx).filter(|&c| c == '\n').count()
}

fn split_lines(src: &[char]) -> Vec<(usize, usize)> {
    let mut lines = Vec::new();
    let mut start = 0usize;
    for (i, &c) in src.iter().enumerate() {
        if c == '\n' {
            lines.push((start, i));
            start = i + 1;
        }
    }
    lines.push((start, src.len()));
    lines
}

/// Fold regions: for each heading/toggle line, the set of
/// following lines it hides when folded. Returns
/// (foldable line -> (level, key), hidden lines given opts).
fn fold_map(
    lines_text: &[String],
    folded: &HashSet<String>,
) -> (Vec<Option<(u8, String)>>, HashSet<usize>) {
    let mut foldable: Vec<Option<(u8, String)>> = vec![None; lines_text.len()];
    let mut seen: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let mut in_fence = false;
    for (li, text) in lines_text.iter().enumerate() {
        let trimmed = text.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        let (level, raw) = if let Some(level) = heading_level(trimmed) {
            (level, text.trim().to_string())
        } else if let Some(summary) = toggle_summary(trimmed) {
            (7, format!("toggle:{summary}"))
        } else {
            continue;
        };
        let base = format!("{level}:{raw}");
        let n = seen.entry(base.clone()).or_insert(0);
        let key = format!("{base}#{n}");
        *n += 1;
        foldable[li] = Some((level, key));
    }
    let mut hidden = HashSet::new();
    for (li, f) in foldable.iter().enumerate() {
        let Some((level, key)) = f else { continue };
        if !folded.contains(key) {
            continue;
        }
        if *level == 7 {
            // Toggle: hide until (and including) </details>.
            let mut depth = 1usize;
            for (j, text) in lines_text.iter().enumerate().skip(li + 1) {
                hidden.insert(j);
                let t = text.trim_start();
                if toggle_summary(t).is_some() {
                    depth += 1;
                } else if t.starts_with("</details>") {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
            }
        } else {
            for j in li + 1..lines_text.len() {
                if let Some((l2, _)) = &foldable[j] {
                    if *l2 <= *level {
                        break;
                    }
                }
                hidden.insert(j);
            }
        }
    }
    (foldable, hidden)
}

/// Inline scan of one line segment. `chars` are (char, source_idx).
/// Toggles **bold**, *italic*, ~~strike~~, `code`;
/// [text](url) / [[wiki|alias]] show text only off the cursor
/// line; ![alt](url) shows a placeholder + alt.
#[allow(clippy::too_many_arguments)]
fn scan_inline(
    b: &mut Builder,
    chars: &[(char, usize)],
    base: Sty,
    show: bool,
    existing: &HashSet<String>,
    src_line: usize,
    whole_line_image: bool,
) {
    let mut sty = base;
    let mut i = 0usize;
    let sym = Sty { symbol: true, ..base };
    while i < chars.len() {
        let (c, src) = chars[i];
        if c == '`' && !sty.code {
            if chars[i + 1..].iter().any(|&(ch, _)| ch == '`') {
                if show {
                    b.emit(c, src, sym);
                } else {
                    b.hide(src, src + 1);
                }
                sty.code = true;
                i += 1;
                continue;
            }
        }
        if c == '`' && sty.code {
            if show {
                b.emit(c, src, sym);
            } else {
                b.hide(src, src + 1);
            }
            sty.code = false;
            i += 1;
            continue;
        }
        if !sty.code && c == '~' && chars.get(i + 1).map(|x| x.0) == Some('~') {
            let closing = sty.strike;
            let has_close = chars[i + 2..]
                .windows(2)
                .any(|w| w[0].0 == '~' && w[1].0 == '~');
            if closing || has_close {
                for k in 0..2 {
                    if show {
                        b.emit(chars[i + k].0, chars[i + k].1, sym);
                    } else {
                        b.hide(chars[i + k].1, chars[i + k].1 + 1);
                    }
                }
                sty.strike = !sty.strike;
                i += 2;
                continue;
            }
        }
        if !sty.code && (c == '*' || c == '_') {
            let run = chars[i..].iter().take_while(|&&(ch, _)| ch == c).count();
            let delim = run.min(2);
            let closing = (delim == 2 && sty.bold) || (delim == 1 && sty.italic);
            let has_close = chars[i + delim..]
                .windows(delim)
                .any(|w| w.iter().all(|&(ch, _)| ch == c));
            if closing || has_close {
                for k in 0..delim {
                    if show {
                        b.emit(chars[i + k].0, chars[i + k].1, sym);
                    } else {
                        b.hide(chars[i + k].1, chars[i + k].1 + 1);
                    }
                }
                if delim == 2 {
                    sty.bold = !sty.bold;
                } else {
                    sty.italic = !sty.italic;
                }
                i += delim;
                continue;
            }
        }
        // Image embed ![[path]] / ![[path|caption|center|400]]
        if !sty.code
            && c == '!'
            && chars.get(i + 1).map(|x| x.0) == Some('[')
            && chars.get(i + 2).map(|x| x.0) == Some('[')
        {
            let close = chars[i + 3..]
                .windows(2)
                .position(|w| w[0].0 == ']' && w[1].0 == ']')
                .map(|p| i + 3 + p);
            if let Some(close) = close {
                let inner: String = chars[i + 3..close].iter().map(|x| x.0).collect();
                let mut parts = inner.splitn(2, '|');
                let dest = parts.next().unwrap_or("").trim().to_string();
                let alt = parts.next().unwrap_or("").to_string();
                if !dest.is_empty() {
                    let (caption, align, width) = parse_image_alt(&alt);
                    let disp_start = b.disp_len();
                    if !show && !whole_line_image {
                        b.hide(chars[i].1, chars[close + 1].1 + 1);
                        let seg_sty =
                            Sty { placeholder: true, inline_image: true, ..base };
                        for n in 0..INLINE_IMAGE_CHARS {
                            let k = (i + n).min(close + 1);
                            b.rev[chars[k].1] = b.disp_len();
                            b.emit(
                                if n == 0 { '■' } else { '\u{a0}' },
                                chars[k].1,
                                seg_sty,
                            );
                        }
                    } else if show {
                        for k in i..close + 2 {
                            b.emit(chars[k].0, chars[k].1, sym);
                        }
                    } else {
                        // Whole-line: placeholder + caption
                        // chars under the painted image row.
                        b.emit('■', chars[i].1, Sty { placeholder: true, ..base });
                        b.emit(' ', chars[i + 1].1, Sty { placeholder: true, ..base });
                        for ch in caption.chars() {
                            b.emit(ch, chars[i + 2].1, Sty { placeholder: true, ..base });
                        }
                        b.hide(chars[i + 2].1, chars[close + 1].1 + 1);
                    }
                    b.images.push(ImageInfo {
                        src_line,
                        disp_char: disp_start,
                        disp: disp_start..b.disp_len(),
                        src: chars[i].1..chars[close + 1].1 + 1,
                        whole: whole_line_image,
                        alt,
                        caption,
                        align,
                        width,
                        embed: true,
                        dest,
                    });
                    i = close + 2;
                    continue;
                }
            }
        }
        // Wikilink [[target]] / [[target|alias]]
        if !sty.code
            && c == '['
            && chars.get(i + 1).map(|x| x.0) == Some('[')
        {
            let close = chars[i + 2..]
                .windows(2)
                .position(|w| w[0].0 == ']' && w[1].0 == ']')
                .map(|p| i + 2 + p);
            if let Some(close) = close {
                let inner: String = chars[i + 2..close].iter().map(|x| x.0).collect();
                let (target, alias) = match inner.split_once('|') {
                    Some((t, a)) => (t.trim().to_string(), Some(a.to_string())),
                    None => (inner.trim().to_string(), None),
                };
                if !target.is_empty() {
                    let missing = !existing.contains(target.as_str())
                        && !existing.contains(&target.to_lowercase());
                    let disp_start = b.disp_len();
                    // Pill: icon slot + visible name (alias if
                    // present, else target). Symbols never show,
                    // even on the cursor line (Polish Part 1).
                    b.hide(chars[i].1, chars[i + 1].1 + 1);
                    b.rev[chars[i].1] = b.disp_len();
                    b.emit(
                        '\u{2003}',
                        chars[i].1,
                        Sty { link_icon: true, wiki: true, missing, ..sty },
                    );
                    let (vis_from, vis_to) = match &alias {
                        Some(_) => {
                            let pipe = i + 2 + inner.find('|').unwrap_or(0);
                            (pipe + 1, close)
                        }
                        None => (i + 2, close),
                    };
                    if alias.is_some() {
                        b.hide(chars[i + 2].1, chars[vis_from - 1].1 + 1);
                    }
                    for k in vis_from..vis_to {
                        b.emit(
                            chars[k].0,
                            chars[k].1,
                            Sty { link: true, wiki: true, missing, ..sty },
                        );
                    }
                    b.hide(chars[close].1, chars[close + 1].1 + 1);
                    let label: String =
                        chars[vis_from..vis_to].iter().map(|x| x.0).collect();
                    b.links.push(LinkInfo {
                        disp: disp_start..b.disp_len(),
                        src: chars[i].1..chars[close + 1].1 + 1,
                        target,
                        label,
                        kind: LinkKind::Wiki,
                        missing,
                    });
                    i = close + 2;
                    continue;
                }
            }
        }
        // Link / image: [text](url), ![alt](url)
        if !sty.code && (c == '[' || (c == '!' && chars.get(i + 1).map(|x| x.0) == Some('['))) {
            let bracket = if c == '!' { i + 1 } else { i };
            let close = chars[bracket..]
                .windows(2)
                .position(|w| w[0].0 == ']' && w[1].0 == '(')
                .map(|p| bracket + p);
            if let Some(close) = close {
                if let Some(paren_rel) = chars[close + 2..].iter().position(|&(ch, _)| ch == ')') {
                    let paren = close + 2 + paren_rel;
                    let is_image = c == '!';
                    let dest: String = chars[close + 2..paren]
                        .iter()
                        .map(|x| x.0)
                        .collect::<String>()
                        .trim()
                        .trim_start_matches('<')
                        .trim_end_matches('>')
                        .to_string();
                    let alt: String = chars[bracket + 1..close].iter().map(|x| x.0).collect();
                    let disp_start = b.disp_len();
                    if is_image && !show && !whole_line_image {
                        // Inline image: a placeholder segment
                        // (■ + non-breaking spaces, so it never
                        // splits across wrapped rows) at image
                        // height; the texture/chip is painted
                        // over it. Chars map monotonically
                        // across the Markdown source, so
                        // selection/copy/cursor stay correct.
                        b.hide(chars[i].1, chars[paren].1 + 1);
                        let seg_sty = Sty { placeholder: true, inline_image: true, ..base };
                        for n in 0..INLINE_IMAGE_CHARS {
                            let k = (i + n).min(paren);
                            b.rev[chars[k].1] = b.disp_len();
                            b.emit(if n == 0 { '■' } else { '\u{a0}' }, chars[k].1, seg_sty);
                        }
                        let (caption, align, width) = parse_image_alt(&alt);
                        b.images.push(ImageInfo {
                            src_line,
                            disp_char: disp_start,
                            disp: disp_start..b.disp_len(),
                            src: chars[i].1..chars[paren].1 + 1,
                            whole: false,
                            alt,
                            caption,
                            align,
                            width,
                            embed: false,
                            dest,
                        });
                        i = paren + 1;
                        continue;
                    }
                    // Symbols never show (Polish Part 1):
                    // links are an icon pill + name, whole-line
                    // images a placeholder + caption only.
                    if is_image {
                        b.emit('■', chars[i].1, Sty { placeholder: true, ..base });
                        b.emit(' ', chars[bracket].1, Sty { placeholder: true, ..base });
                    } else {
                        b.hide(chars[i].1, chars[bracket].1 + 1);
                        b.rev[chars[i].1] = b.disp_len();
                        b.emit(
                            '\u{2003}',
                            chars[i].1,
                            Sty { link_icon: true, ..sty },
                        );
                    }
                    if is_image {
                        // Caption only (align/width parameters
                        // stay hidden under the painted image).
                        let (caption, _, _) = parse_image_alt(&alt);
                        for ch in caption.chars() {
                            b.emit(ch, chars[bracket + 1].1, Sty { placeholder: true, ..base });
                        }
                        b.hide(chars[bracket + 1].1, chars[close].1);
                    } else {
                        for k in bracket + 1..close {
                            b.emit(chars[k].0, chars[k].1, Sty { link: true, ..sty });
                        }
                    }
                    b.hide(chars[close].1, chars[paren].1 + 1);
                    if is_image {
                        let (caption, align, width) = parse_image_alt(&alt);
                        b.images.push(ImageInfo {
                            src_line,
                            disp_char: disp_start,
                            disp: disp_start..b.disp_len(),
                            src: chars[i].1..chars[paren].1 + 1,
                            whole: whole_line_image,
                            alt,
                            caption,
                            align,
                            width,
                            embed: false,
                            dest,
                        });
                    } else {
                        b.links.push(LinkInfo {
                            disp: disp_start..b.disp_len(),
                            src: chars[i].1..chars[paren].1 + 1,
                            target: dest,
                            label: alt.clone(),
                            kind: LinkKind::Md,
                            missing: false,
                        });
                    }
                    i = paren + 1;
                    continue;
                }
            }
        }
        // Bare URL https://… (styled, clickable)
        let url_prefix = |pat: &str| {
            chars.len() - i >= pat.len()
                && chars[i..i + pat.len()]
                    .iter()
                    .zip(pat.chars())
                    .all(|(x, p)| x.0 == p)
        };
        if !sty.code
            && c == 'h'
            && (url_prefix("https://") || url_prefix("http://"))
            && (i == 0 || chars[i - 1].0.is_whitespace() || chars[i - 1].0 == '(')
        {
            let mut j = i;
            while j < chars.len() && !chars[j].0.is_whitespace() && chars[j].0 != ')' {
                j += 1;
            }
            let disp_start = b.disp_len();
            let url: String = chars[i..j].iter().map(|x| x.0).collect();
            // Pill name is the host only; the address itself
            // never shows (Polish Part 1). Host chars map to
            // their own source positions.
            let scheme = if url.starts_with("https://") { 8 } else { 7 };
            let host_end = chars[i + scheme..j]
                .iter()
                .position(|&(ch, _)| matches!(ch, '/' | '?' | '#'))
                .map(|p| i + scheme + p)
                .unwrap_or(j);
            b.hide(chars[i].1, chars[j - 1].1 + 1);
            b.rev[chars[i].1] = b.disp_len();
            b.emit('\u{2003}', chars[i].1, Sty { link_icon: true, ..sty });
            for k in i + scheme..host_end {
                b.rev[chars[k].1] = b.disp_len();
                b.emit(chars[k].0, chars[k].1, Sty { link: true, ..sty });
            }
            let label: String =
                chars[i + scheme..host_end].iter().map(|x| x.0).collect();
            b.links.push(LinkInfo {
                disp: disp_start..b.disp_len(),
                src: chars[i].1..chars[j - 1].1 + 1,
                target: url,
                label,
                kind: LinkKind::Url,
                missing: false,
            });
            i = j;
            continue;
        }
        b.emit(c, src, sty);
        i += 1;
    }
}


// ---------------------------------------------------------------------------
// Tables: parse + grid emission
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// Split a table row line into cells: (trimmed text, char
/// range within the line). `\|` does not split.
fn table_cells(line: &str) -> Vec<(String, Range<usize>)> {
    let chars: Vec<char> = line.chars().collect();
    let mut bounds: Vec<usize> = Vec::new();
    for (i, &c) in chars.iter().enumerate() {
        if c == '|' && (i == 0 || chars[i - 1] != '\\') {
            bounds.push(i);
        }
    }
    let mut cells = Vec::new();
    for w in bounds.windows(2) {
        let (a, b) = (w[0] + 1, w[1]);
        let mut lo = a;
        let mut hi = b;
        while lo < hi && chars[lo] == ' ' {
            lo += 1;
        }
        while hi > lo && chars[hi - 1] == ' ' {
            hi -= 1;
        }
        cells.push((chars[lo..hi].iter().collect(), lo..hi));
    }
    cells
}

fn table_separator_aligns(line: &str) -> Option<Vec<Align>> {
    let cells = table_cells(line);
    if cells.is_empty() {
        return None;
    }
    let mut aligns = Vec::new();
    for (text, _) in &cells {
        let t = text.trim();
        if t.is_empty() || !t.chars().all(|c| matches!(c, '-' | ':')) || !t.contains('-') {
            return None;
        }
        aligns.push(match (t.starts_with(':'), t.ends_with(':')) {
            (true, true) => Align::Center,
            (false, true) => Align::Right,
            _ => Align::Left,
        });
    }
    Some(aligns)
}

/// Approximate display length of a cell (Markdown symbols
/// hidden), for column widths. Padding uses the actual
/// emitted count, so a small miss only shifts that row.
fn cell_disp_len(text: &str) -> usize {
    let mut out = String::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if text[i..].starts_with("**") || text[i..].starts_with("~~") {
            i += 2;
        } else if chars[i] == '*' || chars[i] == '`' {
            i += 1;
        } else if chars[i] == '[' {
            // [text](url) / [[target|alias]] -> visible text
            let rest: String = chars[i..].iter().collect();
            if let Some(close) = rest.find("](") {
                out.push_str(&rest[1..close]);
                i += rest[close..].find(')').map(|e| close + e + 1).unwrap_or(rest.len());
            } else if rest.starts_with("[[") {
                if let Some(close) = rest.find("]]") {
                    let inner = &rest[2..close];
                    out.push_str(inner.rsplit('|').next().unwrap_or(inner));
                    i += close + 2;
                } else {
                    out.push(chars[i]);
                    i += 1;
                }
            } else {
                out.push(chars[i]);
                i += 1;
            }
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out.chars().count()
}

struct TableBlock {
    /// line idx -> (row idx within block)
    rows: std::collections::HashMap<usize, usize>,
    aligns: Vec<Align>,
    /// Relative column weights from the widest cell in
    /// each column; scaled to the exact column width at
    /// layout/paint time so columns align exactly.
    weights: Vec<f32>,
}

/// Find table blocks: consecutive `|…|` lines whose second
/// line is a separator row. Column weights come from the
/// widest visible cell per column (clamped, so one long
/// cell cannot starve the rest; it wraps instead).
fn table_blocks(lines_text: &[String]) -> std::collections::HashMap<usize, (usize, std::rc::Rc<TableBlock>)> {
    let is_row = |t: &str| {
        let tr = t.trim();
        tr.starts_with('|') && tr.ends_with('|') && tr.len() > 1
    };
    let mut out = std::collections::HashMap::new();
    let mut in_fence = false;
    let mut li = 0;
    while li < lines_text.len() {
        let trimmed = lines_text[li].trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            li += 1;
            continue;
        }
        if in_fence || !is_row(&lines_text[li]) {
            li += 1;
            continue;
        }
        let start = li;
        while li < lines_text.len() && is_row(&lines_text[li]) {
            li += 1;
        }
        // Block is lines start..li; needs header + separator.
        if li - start >= 2 {
            if let Some(aligns) = table_separator_aligns(&lines_text[start + 1]) {
                let ncols = aligns.len();
                let mut weights = vec![4.0f32; ncols];
                for row in start..li {
                    if row == start + 1 {
                        continue;
                    }
                    for (ci, (text, _)) in table_cells(&lines_text[row]).iter().enumerate() {
                        if ci < ncols {
                            weights[ci] = weights[ci]
                                .max((cell_disp_len(text) as f32).clamp(4.0, 36.0));
                        }
                    }
                }
                let block = std::rc::Rc::new(TableBlock {
                    rows: (start..li).enumerate().map(|(r, l)| (l, r)).collect(),
                    aligns,
                    weights,
                });
                for l in start..li {
                    out.insert(l, (l - start, block.clone()));
                }
            }
        }
    }
    out
}


/// Exact column widths for a table block at `total`
/// column width: weights scaled proportionally, a 64px
/// floor per column when the total allows it, and the
/// last column takes the remainder so the widths sum to
/// `total` exactly (columns align across every row).
pub fn table_col_widths(weights: &[f32], total: f32) -> Vec<f32> {
    if weights.is_empty() || total <= 0.0 {
        return Vec::new();
    }
    let n = weights.len();
    let floor = if total >= 64.0 * n as f32 { 64.0 } else { 0.0 };
    let rest = (total - floor * n as f32).max(0.0);
    let sum: f32 = weights.iter().sum::<f32>().max(1.0);
    let mut widths: Vec<f32> = weights
        .iter()
        .map(|w| floor + rest * w / sum)
        .collect();
    let used: f32 = widths[..n - 1].iter().sum();
    widths[n - 1] = (total - used).max(0.0);
    widths
}

/// Visible styled segments of one table cell (Markdown
/// symbols hidden; bold/italic/code/link styling kept for
/// the overlay paint).
fn table_cell_segments(
    line: &[(char, usize)],
    range: Range<usize>,
    head: bool,
    existing: &HashSet<String>,
    src_line: usize,
) -> Vec<(String, Sty)> {
    let mut scratch = Builder::new(line.last().map(|x| x.1 + 1).unwrap_or(0));
    let base = Sty {
        table_head: head,
        bold: head,
        ..Default::default()
    };
    scan_inline(
        &mut scratch,
        &line[range],
        base,
        false,
        existing,
        src_line,
        false,
    );
    let chars: Vec<char> = scratch.text.chars().collect();
    let mut segments: Vec<(String, Sty)> = Vec::new();
    for (i, &ch) in chars.iter().enumerate() {
        let sty = scratch.styles.get(i).copied().unwrap_or_default();
        match segments.last_mut() {
            Some((text, s)) if *s == sty => text.push(ch),
            _ => segments.push((ch.to_string(), sty)),
        }
    }
    segments
}

/// Emit one table row as a placeholder (one non-breaking
/// space per cell, transparent): the overlay paints the
/// real grid — normal text font, clear borders, 8x12px
/// cell padding, lightly filled header — at exact column
/// positions. Placeholders map to each cell's first
/// source char, so cursor/selection mapping stays sane
/// and clicking a cell lands in that cell's raw Markdown.
/// The separator row is an 8px border band. Returns the
/// cells for the overlay. Untouched rows stay
/// byte-identical: nothing here writes to the source.
fn emit_table_grid_row(
    b: &mut Builder,
    line: &[(char, usize)],
    text: &str,
    block: &TableBlock,
    row_idx: usize,
    existing: &HashSet<String>,
    src_line: usize,
) -> Vec<TableCellInfo> {
    let head = row_idx == 0;
    let sep = row_idx == 1;
    let base = Sty {
        table_grid: true,
        table_head: head,
        table_sep: sep,
        bold: head,
        ..Default::default()
    };
    if line.is_empty() {
        return Vec::new();
    }
    // Whole source line hidden; placeholders re-point rev
    // at their cell starts (inline-image pattern).
    b.hide(line[0].1, line[line.len() - 1].1 + 1);
    let cells = table_cells(text);
    let mut infos = Vec::new();
    for ci in 0..block.weights.len() {
        let (segments, src) = match cells.get(ci) {
            Some((_, range)) => (
                table_cell_segments(line, range.clone(), head, existing, src_line),
                line[range.start.min(line.len() - 1)].1,
            ),
            None => (Vec::new(), line[line.len() - 1].1),
        };
        b.rev[src] = b.disp_len();
        b.emit('\u{a0}', src, base);
        infos.push(TableCellInfo {
            segments,
            align: block.aligns.get(ci).copied().unwrap_or(Align::Left),
        });
    }
    infos
}

/// Build the display buffer for `source` with symbols shown
/// only on `cursor_line` (0-based, source lines). Visible
/// line count is preserved exactly (fence lines become empty
/// rows) so following lines never move vertically when the
/// cursor enters/leaves a line; folded lines are omitted.
pub fn build_display(source: &str, cursor_line: usize, opts: &BuildOpts) -> Display {
    build_display_inner(source, cursor_line, opts, true)
}

fn build_display_inner(
    source: &str,
    cursor_line: usize,
    opts: &BuildOpts,
    with_reserve: bool,
) -> Display {
    let src: Vec<char> = source.chars().collect();
    let mut b = Builder::new(src.len());
    let lines = split_lines(&src);
    let lines_text: Vec<String> = lines
        .iter()
        .map(|&(s, e)| src[s..e].iter().collect())
        .collect();
    let (foldable, hidden) = fold_map(&lines_text, opts.folded);
    let tables = table_blocks(&lines_text);
    let mut headings: Vec<HeadingInfo> = Vec::new();

    let mut in_fence = false;
    let mut prev_table = false;
    let mut line_disp: Vec<Option<Range<usize>>> = vec![None; lines.len()];
    let mut emitted_any = false;
    let mut pending_newline: Option<usize> = None; // src idx of '\n'
    for (li, &(ls, le)) in lines.iter().enumerate() {
        let text = &lines_text[li];
        let trimmed = text.trim_start();
        let is_fence_line = trimmed.starts_with("```") || trimmed.starts_with("~~~");
        if hidden.contains(&li) {
            // Hide the whole line and its newline.
            b.hide(ls, le);
            if li + 1 < lines.len() {
                b.hide(le, le + 1);
            }
            if is_fence_line {
                in_fence = !in_fence;
            }
            prev_table = false;
            continue;
        }
        // Newline separating this line from the previous
        // visible one (deferred so folded tails leave no
        // trailing blank row).
        if emitted_any {
            if let Some(nl) = pending_newline.take() {
                b.emit('\n', nl, Sty::default());
            }
        }
        emitted_any = true;
        pending_newline = if li + 1 < lines.len() { Some(le) } else { None };

        // Polish Part 1: Markdown symbols are NEVER shown in
        // the normal view, even on the cursor line. The one
        // exception is a table row being edited (raw cells);
        // every named construct (heading/list/checkbox/quote/
        // bold/italic/code/strike/link/image) stays formatted.
        let show = false;
        let table_show = li == cursor_line;
        let line_disp_start = b.disp_len();
        let line: Vec<(char, usize)> = (ls..le).map(|i| (src[i], i)).collect();
        let indent = text.len() - trimmed.len();

        let emit_range = |b: &mut Builder, from: usize, to: usize, sty: Sty| {
            for k in from..to {
                b.emit(line[k].0, line[k].1, sty);
            }
        };
        let hide_range = |b: &mut Builder, from: usize, to: usize| {
            if from < to {
                b.hide(line[from].1, line[to - 1].1 + 1);
            }
        };

        if let Some((level, key)) = &foldable[li] {
            headings.push(HeadingInfo {
                src_line: li,
                level: *level,
                key: key.clone(),
                folded: opts.folded.contains(key),
                disp_char: b.disp_len(),
            });
        }

        if is_fence_line {
            hide_range(&mut b, 0, line.len());
            // Cursor on the empty fence row lands at the
            // first code char (or line end at EOF).
            let target = if li + 1 < lines.len() { le + 1 } else { le };
            b.snaps.push((ls..le, target));
            in_fence = !in_fence;
            prev_table = false;
        } else if in_fence {
            emit_range(&mut b, 0, line.len(), Sty { code: true, fence: true, ..Default::default() });
            prev_table = false;
        } else if let Some(level) = heading_level(trimmed) {
            let hashes = trimmed.chars().take_while(|&c| c == '#').count();
            let sym_len = indent + hashes + usize::from(trimmed[hashes..].starts_with(' '));
            let hsty = Sty { heading: level, bold: true, ..Default::default() };
            hide_range(&mut b, 0, sym_len);
            b.snaps.push((ls..ls + sym_len, ls + sym_len));
            scan_inline(&mut b, &line[sym_len..], hsty, show, opts.existing, li, false);
            prev_table = false;
        } else if let Some(summary) = toggle_summary(trimmed) {
            {
                let sum_start0 = text.find(&summary).unwrap_or(indent);
                b.snaps.push((ls..ls + sum_start0, ls + sum_start0));
                // "> Summary" — glyph stands for '<', space for
                // the char before the summary text.
                let sum_start = text.find(&summary).unwrap_or(indent);
                hide_range(&mut b, 0, line.len());
                if line.is_empty() {
                    // unreachable: summary line is non-empty
                } else {
                    b.rev[line[0].1] = b.disp_len();
                    b.emit('>', line[0].1, Sty::default()); // ▸ missing from Paragraph font
                    if sum_start > 0 {
                        b.rev[line[sum_start - 1].1] = b.disp_len();
                        b.emit(' ', line[sum_start - 1].1, Sty::default());
                    }
                    for k in sum_start..sum_start + summary.chars().count() {
                        if k < line.len() {
                            b.rev[line[k].1] = b.disp_len();
                            b.emit(line[k].0, line[k].1, Sty { bold: true, ..Default::default() });
                        }
                    }
                }
            }
            prev_table = false;
        } else if trimmed.starts_with("</details>") {
            hide_range(&mut b, 0, line.len());
            b.snaps.push((ls..le, le));
            prev_table = false;
        } else if is_divider(trimmed) {
            {
                hide_range(&mut b, 0, line.len());
                // 16 rule chars mapping monotonically onto the
                // source dashes.
                for n in 0..16 {
                    let k = indent + (n * trimmed.trim_end().len() / 16).min(line.len() - indent - 1);
                    b.rev[line[k].1] = b.disp_len().min(b.rev[line[k].1]);
                    b.emit('—', line[k].1, Sty { divider: true, ..Default::default() }); // ─ missing from Paragraph font
                }
            }
            prev_table = false;
        } else if let Some((row_idx, block)) = tables.get(&li).cloned() {
            let head = row_idx == 0;
            let sep = row_idx == 1;
            let sty = Sty {
                table: true,
                table_head: head,
                table_sep: sep,
                bold: head,
                symbol: sep,
                ..Default::default()
            };
            let cells = if table_show {
                // Cursor row: raw Markdown for cell editing;
                // reserve the grid form's height. Cells are
                // still recorded so the row keeps its grid
                // height while editing.
                let mut scratch = Builder::new(src.len());
                let cells = emit_table_grid_row(
                    &mut scratch, &line, text, &block, row_idx, opts.existing, li,
                );
                if with_reserve {
                    b.reserve.push(Reserve {
                        disp: line_disp_start..line_disp_start + line.len(),
                        alt_text: scratch.text,
                        alt_styles: scratch.styles,
                    });
                }
                emit_range(&mut b, 0, line.len(), sty);
                cells
            } else {
                let cells =
                    emit_table_grid_row(&mut b, &line, text, &block, row_idx, opts.existing, li);
                if with_reserve {
                    b.reserve.push(Reserve {
                        disp: line_disp_start..b.disp_len(),
                        alt_text: text.to_string(),
                        alt_styles: vec![sty; text.chars().count()],
                    });
                }
                cells
            };
            b.table_rows.push(TableRowInfo {
                disp: line_disp_start..b.disp_len(),
                head,
                sep,
                src_line: li,
                cells,
                col_weights: block.weights.clone(),
            });
            prev_table = true;
        } else if trimmed.starts_with('|') && trimmed.ends_with('|') && trimmed.len() > 1 {
            // Pipe row without a separator row: plain mono.
            let sty = Sty { table: true, ..Default::default() };
            emit_range(&mut b, 0, line.len(), sty);
            prev_table = true;
        } else {
            prev_table = false;
            // Whole-line image gets the fixed-height row.
            let whole_image = is_whole_image_line(trimmed);
            // Block markers: quote / bullet / checkbox / ordered.
            let rest = &line[indent..];
            let ttext: String = rest.iter().map(|x| x.0).collect();
            let mut marker = 0usize;
            let mut replacement: Option<Vec<char>> = None;
            let mut base = Sty::default();
            let mut checkbox: Option<bool> = None;
            if ttext.starts_with("> ") || ttext == ">" {
                marker = if ttext.len() > 1 { 2 } else { 1 };
                replacement = Some(vec!['|', ' '][..marker].to_vec());
                base.quote = true;
            } else if ttext.starts_with("- [ ] ")
                || ttext.starts_with("- [x] ")
                || ttext.starts_with("- [X] ")
                || ttext == "- [ ]"
                || ttext == "- [x]"
                || ttext == "- [X]"
            {
                marker = if ttext.len() > 5 { 6 } else { 5 };
                let done = !ttext.starts_with("- [ ]");
                checkbox = Some(done);
                replacement = Some(vec![if done { '✓' } else { '□' }, ' ']);
                if done {
                    base.done = true;
                    base.strike = true;
                }
            } else if ttext.starts_with("- ") || ttext.starts_with("* ") || ttext.starts_with("+ ") {
                marker = 2;
                replacement = Some(vec!['•', ' ']);
            } else {
                let digits = ttext.chars().take_while(|c| c.is_ascii_digit()).count();
                if digits > 0
                    && matches!(ttext[digits..].chars().next(), Some('.' | ')'))
                    && ttext[digits + 1..].starts_with(' ')
                {
                    marker = digits + 2;
                }
            }
            if whole_image {
                base.image_line = true;
            }
            // List lines (bullet / number / checkbox, not
            // quote): 24px indent per level, marker slot
            // 24px (checkbox 16px + 8px gap). Rendered form
            // hides the source indent and records the line
            // for exact leading-space layout; the cursor
            // line shows raw Markdown as before. Level is
            // source indent / 2 (Tab indents by two).
            let is_list = marker > 0 && !base.quote;
            let level = indent / 2;
            if is_list {
                hide_range(&mut b, 0, indent);
                let marker_start = b.disp_len();
                if let Some(rep) = replacement {
                    let first = line[indent].1;
                    let last = line[indent + marker - 1].1;
                    b.hide(first, last + 1);
                    b.rev[first] = b.disp_len();
                    if let Some(done) = checkbox {
                        b.checkboxes.push(CheckboxInfo {
                            disp_char: b.disp_len(),
                            src_char: line[indent + 3].1,
                            done,
                            src_line: li,
                            level,
                        });
                    }
                    let marker_sty = Sty {
                        done: base.done,
                        checkbox: checkbox.is_some(),
                        ..Default::default()
                    };
                    b.emit(rep[0], first, marker_sty);
                    if rep.len() > 1 {
                        b.rev[last] = b.disp_len();
                        b.emit(rep[1], last, marker_sty);
                    }
                } else {
                    // Numbered marker "1. " stays visible.
                    emit_range(&mut b, indent, indent + marker, base);
                }
                b.lists.push(ListInfo {
                    marker: marker_start..b.disp_len(),
                    content_start: b.disp_len(),
                    level,
                });
                b.snaps.push((ls..ls + indent + marker, ls + indent + marker));
            } else {
                if indent > 0 {
                    emit_range(&mut b, 0, indent, base);
                }
                if marker > 0 {
                    b.snaps.push((ls..ls + indent + marker, ls + indent + marker));
                    if let Some(rep) = replacement {
                        // Quote marker.
                        let first = line[indent].1;
                        let last = line[indent + marker - 1].1;
                        b.hide(first, last + 1);
                        b.rev[first] = b.disp_len();
                        b.emit(rep[0], first, Sty { quote: base.quote, quote_marker: true, done: base.done, ..Default::default() });
                        if rep.len() > 1 {
                            b.rev[last] = b.disp_len();
                            b.emit(rep[1], last, Sty::default());
                        }
                    } else {
                        emit_range(&mut b, indent, indent + marker, base);
                    }
                }
            }
            scan_inline(&mut b, &line[indent + marker..], base, show, opts.existing, li, whole_image);
        }

        line_disp[li] = Some(line_disp_start..b.disp_len());

    }
    // Trailing newline of the last visible line: keep it only
    // when it is the document's own final newline structure —
    // i.e. source ends with '\n' and that line was visible.
    if let Some(nl) = pending_newline {
        if nl + 1 == src.len() {
            b.emit('\n', nl, Sty::default());
        } else {
            b.hide(nl, nl + 1);
        }
    }

    // Document rhythm (Part 4): 12px between paragraphs
    // and blocks, 32px above headings. A blank line
    // between blocks becomes exactly that gap (its row
    // height is set on the newline that terminates it);
    // blocks that touch with no blank line get the space
    // as extra height under the upper block. Consecutive
    // list items / paragraph lines / table rows / code
    // lines stay tight inside their block.
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Kind {
        Blank,
        Heading,
        Para,
        List,
        Quote,
        Code,
        Fence,
        Table,
        Image,
        Divider,
        Toggle,
    }
    let mut kinds: Vec<Kind> = Vec::with_capacity(lines.len());
    let mut fence = false;
    for (li, text) in lines_text.iter().enumerate() {
        let trimmed = text.trim_start();
        let is_fence = trimmed.starts_with("```") || trimmed.starts_with("~~~");
        let kind = if text.trim().is_empty() {
            Kind::Blank
        } else if is_fence {
            Kind::Fence
        } else if fence {
            Kind::Code
        } else if heading_level(trimmed).is_some() {
            Kind::Heading
        } else if toggle_summary(trimmed).is_some() || trimmed.starts_with("</details>") {
            Kind::Toggle
        } else if is_divider(trimmed) {
            Kind::Divider
        } else if tables.contains_key(&li)
            || (trimmed.starts_with('|') && trimmed.trim_end().ends_with('|'))
        {
            Kind::Table
        } else {
            let t = trimmed.trim_end();
            let digits = t.chars().take_while(|c| c.is_ascii_digit()).count();
            if t.starts_with("![") && t.ends_with(')') && t.contains("](") {
                Kind::Image
            } else if t.starts_with("- ")
                || t.starts_with("* ")
                || t.starts_with("+ ")
                || t == "- [ ]"
                || t == "- [x]"
                || (digits > 0
                    && matches!(t[digits..].chars().next(), Some('.' | ')'))
                    && t[digits + 1..].starts_with(' '))
            {
                Kind::List
            } else if t.starts_with('>') {
                Kind::Quote
            } else {
                Kind::Para
            }
        };
        if is_fence {
            fence = !fence;
        }
        kinds.push(kind);
    }
    let visible: Vec<usize> = (0..lines.len())
        .filter(|li| line_disp[*li].is_some())
        .collect();
    for (pos, &li) in visible.iter().enumerate() {
        if kinds[li] == Kind::Blank {
            // Gap row: 32px when it sits above a heading
            // (and is the last blank before it), else 12px.
            // Leading/trailing blanks stay 12px.
            let prev_nonblank = visible[..pos]
                .iter()
                .rev()
                .any(|&p| kinds[p] != Kind::Blank);
            let next = visible.get(pos + 1).copied();
            let gap = if prev_nonblank
                && next.is_some_and(|n| kinds[n] == Kind::Heading)
            {
                tokens::DOC_HEADING_GAP as u8
            } else {
                tokens::DOC_BLOCK_GAP as u8
            };
            // The newline terminating this blank line: the
            // char just before the next visible line, or
            // the trailing newline at the end.
            let nl_idx = match next.and_then(|n| line_disp[n].clone()) {
                Some(range) if range.start > 0 => Some(range.start - 1),
                _ if b.text.ends_with('\n') => Some(b.disp_len() - 1),
                _ => None,
            };
            if let Some(idx) = nl_idx {
                if b.text.chars().nth(idx) == Some('\n') {
                    if let Some(sty) = b.styles.get_mut(idx) {
                        sty.gap = gap;
                    }
                }
            }
            continue;
        }
        // Touching blocks: space under this line.
        let Some(&next) = visible.get(pos + 1) else {
            continue;
        };
        if kinds[next] == Kind::Blank || next != li + 1 {
            continue;
        }
        let (a, c) = (kinds[li], kinds[next]);
        let tight = a == c
            && matches!(a, Kind::Para | Kind::List | Kind::Table | Kind::Code | Kind::Quote)
            || a == Kind::Fence
            || c == Kind::Fence;
        if tight {
            continue;
        }
        let extra = if c == Kind::Heading {
            tokens::DOC_HEADING_GAP
        } else {
            tokens::DOC_BLOCK_GAP
        };
        if let Some(range) = line_disp[li].clone() {
            if !range.is_empty() {
                b.block_boosts.push((range, extra));
            }
        }
    }
    b.finish(cursor_line, headings, hidden)
}

/// Char-wise diff old -> new, anchored at the cursor when the
/// change is a pure insertion/deletion (typing/backspace).
pub fn diff(old: &str, new: &str, cursor_new: usize) -> (usize, usize, usize) {
    let o: Vec<char> = old.chars().collect();
    let n: Vec<char> = new.chars().collect();
    let mut prefix = 0usize;
    while prefix < o.len().min(n.len()) && o[prefix] == n[prefix] {
        prefix += 1;
    }
    let mut suffix = 0usize;
    while suffix < (o.len() - prefix).min(n.len() - prefix)
        && o[o.len() - 1 - suffix] == n[n.len() - 1 - suffix]
    {
        suffix += 1;
    }
    let (mut a, mut b, mut c) = (prefix, o.len() - suffix, n.len() - suffix);
    if b == a && c > a {
        let ins = c - a;
        if cursor_new >= ins {
            let a2 = cursor_new - ins;
            if a2 <= o.len() && n[..a2] == o[..a2.min(o.len())] && n[cursor_new..] == o[a2..] {
                a = a2;
                b = a2;
                c = cursor_new;
            }
        }
    } else if c == a && b > a {
        let del = b - a;
        let a2 = cursor_new;
        if a2 + del <= o.len() && n[..a2] == o[..a2] && n[a2..] == o[a2 + del..] {
            a = a2;
            b = a2 + del;
            c = a2;
        }
    }
    (a, b, c)
}

/// Apply a display edit to the source. Returns new source and
/// the source cursor corresponding to `cursor_new`.
pub fn apply_display_edit(
    source: &str,
    disp: &Display,
    new_display: &str,
    cursor_new: usize,
) -> (String, usize) {
    let (a, b, c) = diff(&disp.text, new_display, cursor_new);
    let mut src_a = disp.map[a.min(disp.map.len() - 1)];
    let mut src_b = disp.map[b.min(disp.map.len() - 1)];
    if b > a {
        let old: Vec<char> = disp.text.chars().collect();
        let src: Vec<char> = source.chars().collect();
        if a == 0 || old[a - 1] == '\n' {
            while src_a > 0 && src[src_a - 1] != '\n' {
                src_a -= 1;
            }
        }
        if b == old.len() || old[b] == '\n' {
            while src_b < src.len() && src[src_b] != '\n' {
                src_b += 1;
            }
        }
    }
    let inserted: String = new_display.chars().skip(a).take(c - a).collect();
    let mut out: String = source.chars().take(src_a).collect();
    out.push_str(&inserted);
    out.extend(source.chars().skip(src_b));
    let ins_chars = c - a;
    let src_cursor = if ins_chars > 0 && a < cursor_new && cursor_new <= c {
        src_a + (cursor_new - a)
    } else if cursor_new == a && b > a {
        src_a
    } else if cursor_new <= a {
        disp.map[cursor_new.min(disp.map.len() - 1)]
    } else if cursor_new >= c {
        let old_idx = cursor_new - ins_chars + (b - a);
        disp.map[old_idx.min(disp.map.len() - 1)]
    } else {
        src_a + (cursor_new - a)
    };
    (out, src_cursor)
}

/// Backspace at the content start of a marked line strips the
/// marker (heading #'s, bullet, checkbox, quote) instead of
/// eating one symbol char. Returns (new_source, cursor).
/// Marker length (indent + symbols) of one source line:
/// heading, bullet, checkbox, quote, ordered. None for a
/// plain paragraph line.
pub fn line_marker_len(line: &str) -> Option<usize> {
    let trimmed = line.trim_start();
    let indent = line.len() - trimmed.len();
    if heading_level(trimmed).is_some() {
        let hashes = trimmed.chars().take_while(|&c| c == '#').count();
        Some(indent + hashes + usize::from(trimmed[hashes..].starts_with(' ')))
    } else if trimmed.starts_with("- [ ] ")
        || trimmed.starts_with("- [x] ")
        || trimmed.starts_with("- [X] ")
    {
        Some(indent + 6)
    } else if trimmed == "- [ ]" || trimmed == "- [x]" || trimmed == "- [X]" {
        Some(indent + 5)
    } else if trimmed.starts_with("- ")
        || trimmed.starts_with("* ")
        || trimmed.starts_with("+ ")
        || trimmed.starts_with("> ")
    {
        Some(indent + 2)
    } else if trimmed == ">" {
        Some(indent + 1)
    } else {
        let digits = trimmed.chars().take_while(|c| c.is_ascii_digit()).count();
        if digits > 0
            && matches!(trimmed[digits..].chars().next(), Some('.' | ')'))
            && trimmed[digits + 1..].starts_with(' ')
        {
            Some(indent + digits + 2)
        } else {
            None
        }
    }
}

/// Delete range for a whole-line block (image/divider):
/// the line plus its trailing newline (or the preceding
/// one at EOF), and where the cursor lands.
pub fn whole_line_delete_range(source: &str, inner: Range<usize>) -> (Range<usize>, usize) {
    let chars: Vec<char> = source.chars().collect();
    let start = chars[..inner.start.min(chars.len())]
        .iter()
        .rposition(|&c| c == '\n')
        .map(|i| i + 1)
        .unwrap_or(0);
    let mut end = chars[inner.end.min(chars.len())..]
        .iter()
        .position(|&c| c == '\n')
        .map(|i| inner.end + i)
        .unwrap_or(chars.len());
    if end < chars.len() {
        end += 1; // trailing newline
        (start..end, start)
    } else if start > 0 {
        (start - 1..end, start - 1)
    } else {
        (start..end, start)
    }
}

pub fn strip_marker_at(source: &str, cursor_char: usize) -> Option<(String, usize)> {
    let src: Vec<char> = source.chars().collect();
    if cursor_char > src.len() {
        return None;
    }
    let line_start = src[..cursor_char]
        .iter()
        .rposition(|&c| c == '\n')
        .map(|i| i + 1)
        .unwrap_or(0);
    let line_end = src[cursor_char..]
        .iter()
        .position(|&c| c == '\n')
        .map(|i| cursor_char + i)
        .unwrap_or(src.len());
    let line: String = src[line_start..line_end].iter().collect();
    let indent = line.len() - line.trim_start().len();
    let marker_len = line_marker_len(&line)?;
    if cursor_char != line_start + marker_len {
        return None;
    }
    let mut out: String = src[..line_start].iter().collect();
    out.push_str(&" ".repeat(indent));
    out.extend(src[line_start + marker_len..].iter());
    Some((out, line_start + indent))
}


/// Snap a collapsed cursor out of a hidden block marker to
/// the content start (Polish Part 1).
pub fn snap_cursor(disp: &Display, src: usize) -> usize {
    for (range, target) in &disp.snaps {
        if src >= range.start && src < range.end {
            return *target;
        }
    }
    // Inside an image's Markdown: land after it, so typing
    // and Backspace treat the picture as one unit.
    for img in &disp.images {
        if src > img.src.start && src < img.src.end {
            return img.src.end;
        }
    }
    src
}

/// Combining marks / vowel signs / virama that must never
/// be separated from their base by Backspace/Delete
/// (Devanagari conjuncts like तत्त्व stay whole).
fn is_combining(c: char) -> bool {
    matches!(c,
        '\u{0300}'..='\u{036f}'
        | '\u{0900}'..='\u{0903}'
        | '\u{093a}' | '\u{093c}'
        | '\u{093e}'..='\u{094f}'
        | '\u{0951}'..='\u{0957}'
        | '\u{0962}'..='\u{0963}'
        | '\u{0981}'..='\u{0983}'
        | '\u{09bc}' | '\u{09be}'..='\u{09c4}'
        | '\u{09c7}'..='\u{09c8}' | '\u{09cb}'..='\u{09cd}'
        | '\u{09d7}' | '\u{09e2}'..='\u{09e3}'
        | '\u{0a01}'..='\u{0a03}' | '\u{0a3c}'
        | '\u{0a3e}'..='\u{0a42}' | '\u{0a47}'..='\u{0a48}'
        | '\u{0a4b}'..='\u{0a4d}' | '\u{0a51}'
        | '\u{0a70}'..='\u{0a71}' | '\u{0a75}'
        | '\u{0a81}'..='\u{0a83}' | '\u{0abc}'
        | '\u{0abe}'..='\u{0ac5}' | '\u{0ac7}'..='\u{0ac9}'
        | '\u{0acb}'..='\u{0acd}' | '\u{0ae2}'..='\u{0ae3}'
        | '\u{0b01}'..='\u{0b03}' | '\u{0b3c}'
        | '\u{0b3e}'..='\u{0b44}' | '\u{0b47}'..='\u{0b48}'
        | '\u{0b4b}'..='\u{0b4d}' | '\u{0b56}'..='\u{0b57}'
        | '\u{0b62}'..='\u{0b63}'
        | '\u{0b82}' | '\u{0bbe}'..='\u{0bc2}'
        | '\u{0bc6}'..='\u{0bc8}' | '\u{0bca}'..='\u{0bcd}'
        | '\u{0bd7}'
        | '\u{0c00}'..='\u{0c04}' | '\u{0c3e}'..='\u{0c44}'
        | '\u{0c46}'..='\u{0c48}' | '\u{0c4a}'..='\u{0c4d}'
        | '\u{0c55}'..='\u{0c56}' | '\u{0c62}'..='\u{0c63}'
        | '\u{0c81}'..='\u{0c83}' | '\u{0cbc}'
        | '\u{0cbe}'..='\u{0cc4}' | '\u{0cc6}'..='\u{0cc8}'
        | '\u{0cca}'..='\u{0ccd}' | '\u{0cd5}'..='\u{0cd6}'
        | '\u{0ce2}'..='\u{0ce3}'
        | '\u{0d01}'..='\u{0d03}' | '\u{0d3e}'..='\u{0d44}'
        | '\u{0d46}'..='\u{0d48}' | '\u{0d4a}'..='\u{0d4d}'
        | '\u{0d57}' | '\u{0d62}'..='\u{0d63}'
        | '\u{200c}' | '\u{200d}')
}

fn is_virama(c: char) -> bool {
    matches!(c, '\u{094d}' | '\u{09cd}' | '\u{0a4d}' | '\u{0acd}'
        | '\u{0b4d}' | '\u{0bcd}' | '\u{0c4d}' | '\u{0ccd}' | '\u{0d4d}')
}

/// Start of the grapheme cluster ending at `end` (char idx).
pub fn prev_cluster_start(chars: &[char], end: usize) -> usize {
    if end == 0 {
        return 0;
    }
    let mut i = end - 1;
    // Trailing combining marks belong to the base before them.
    while i > 0 && is_combining(chars[i]) {
        i -= 1;
    }
    // Conjunct: base + virama + base (+ marks) is one cluster.
    while i >= 2 && is_virama(chars[i - 1]) {
        i -= 2;
        while i > 0 && is_combining(chars[i]) && !is_virama(chars[i]) {
            i -= 1;
        }
    }
    i
}

/// End of the grapheme cluster starting at `start`.
pub fn next_cluster_end(chars: &[char], start: usize) -> usize {
    if start >= chars.len() {
        return chars.len();
    }
    let mut i = start + 1;
    loop {
        while i < chars.len() && is_combining(chars[i]) && !is_virama(chars[i]) {
            i += 1;
        }
        if i + 1 < chars.len() && is_virama(chars[i]) {
            i += 2; // virama + next base, then its marks
            continue;
        }
        break;
    }
    i.min(chars.len())
}

/// Word range to the left of a display cursor (Ctrl+Backspace):
/// whitespace, then one word/punctuation run.
pub fn word_range_left(text: &str, cursor: usize) -> Range<usize> {
    let chars: Vec<char> = text.chars().collect();
    let mut i = cursor.min(chars.len());
    while i > 0 && chars[i - 1] == ' ' {
        i -= 1;
    }
    if i > 0 && chars[i - 1] != '\n' {
        let word = chars[i - 1].is_alphanumeric() || chars[i - 1] == '_';
        while i > 0
            && chars[i - 1] != '\n'
            && chars[i - 1] != ' '
            && (chars[i - 1].is_alphanumeric() || chars[i - 1] == '_') == word
        {
            i -= 1;
        }
    }
    i..cursor.min(chars.len())
}

/// Word range to the right of a display cursor (Ctrl+Delete).
pub fn word_range_right(text: &str, cursor: usize) -> Range<usize> {
    let chars: Vec<char> = text.chars().collect();
    let mut i = cursor.min(chars.len());
    while i < chars.len() && chars[i] == ' ' {
        i += 1;
    }
    if i < chars.len() && chars[i] != '\n' {
        let word = chars[i].is_alphanumeric() || chars[i] == '_';
        while i < chars.len()
            && chars[i] != '\n'
            && chars[i] != ' '
            && (chars[i].is_alphanumeric() || chars[i] == '_') == word
        {
            i += 1;
        }
    }
    cursor.min(chars.len())..i
}

/// Rewrite one link's Markdown, touching only its own range.
pub fn rewrite_link(source: &str, link: &LinkInfo, label: &str, target: &str) -> String {
    let replacement = match link.kind {
        LinkKind::Wiki => {
            if label.trim().is_empty() || label.trim() == target.trim() {
                format!("[[{}]]", target.trim())
            } else {
                format!("[[{}|{}]]", target.trim(), label.trim())
            }
        }
        LinkKind::Md => {
            let dest = target.trim();
            if dest.contains(' ') {
                format!("[{}](<{dest}>)", label.trim())
            } else {
                format!("[{}]({dest})", label.trim())
            }
        }
        LinkKind::Url => target.trim().to_string(),
    };
    let chars: Vec<char> = source.chars().collect();
    let mut out: String = chars[..link.src.start.min(chars.len())].iter().collect();
    out.push_str(&replacement);
    out.extend(chars[link.src.end.min(chars.len())..].iter());
    out
}

/// Remove a link, keeping its visible name as plain text.
pub fn remove_link(source: &str, link: &LinkInfo) -> (String, usize) {
    let chars: Vec<char> = source.chars().collect();
    let mut out: String = chars[..link.src.start.min(chars.len())].iter().collect();
    out.push_str(&link.label);
    out.extend(chars[link.src.end.min(chars.len())..].iter());
    (out, link.src.start + link.label.chars().count())
}

/// Is `cursor` (char idx) inside a fenced code block or an
/// inline code span on its line? Slash/wikilink menus stay
/// closed there.
pub fn in_code(source: &str, cursor_char: usize) -> bool {
    let mut in_fence = false;
    let mut pos = 0usize;
    for line in source.split('\n') {
        let line_chars = line.chars().count();
        let trimmed = line.trim_start();
        let is_fence = trimmed.starts_with("```") || trimmed.starts_with("~~~");
        if cursor_char <= pos + line_chars {
            if in_fence || is_fence {
                return true;
            }
            // Inline code: odd number of backticks before cursor.
            let before: String = line.chars().take(cursor_char - pos).collect();
            return before.matches('`').count() % 2 == 1;
        }
        if is_fence {
            in_fence = !in_fence;
        }
        pos += line_chars + 1;
    }
    in_fence
}

/// Slash trigger at the cursor: a `/` at line start (after
/// indent) or after a space, followed by filter text
/// (letters/spaces) up to the cursor. Never inside code,
/// never for URLs (`://`, `a/b` paths: `/` must follow
/// whitespace or line start).
#[derive(Clone, Debug, PartialEq)]
pub struct Trigger {
    /// Char range of `/query` (or `[[query`) in the source.
    pub range: Range<usize>,
    pub query: String,
}

pub fn slash_trigger(source: &str, cursor_char: usize) -> Option<Trigger> {
    if in_code(source, cursor_char) {
        return None;
    }
    let src: Vec<char> = source.chars().collect();
    if cursor_char > src.len() {
        return None;
    }
    let line_start = src[..cursor_char]
        .iter()
        .rposition(|&c| c == '\n')
        .map(|i| i + 1)
        .unwrap_or(0);
    // Walk back over filter chars.
    let mut i = cursor_char;
    while i > line_start && (src[i - 1].is_alphanumeric() || src[i - 1] == ' ') {
        i -= 1;
    }
    if i == line_start || src[i - 1] != '/' {
        return None;
    }
    let slash = i - 1;
    // '/' must start the line (after indent) or follow a space.
    let before_ok = slash == line_start
        || src[line_start..slash].iter().all(|&c| c == ' ')
        || src[slash - 1] == ' ';
    if !before_ok {
        return None;
    }
    let query: String = src[slash + 1..cursor_char].iter().collect();
    if query.starts_with(' ') {
        return None;
    }
    Some(Trigger { range: slash..cursor_char, query })
}

/// Wikilink trigger: `[[query` up to the cursor, no closing
/// brackets yet, not in code. Query may contain spaces.
pub fn wiki_trigger(source: &str, cursor_char: usize) -> Option<Trigger> {
    if in_code(source, cursor_char) {
        return None;
    }
    let src: Vec<char> = source.chars().collect();
    if cursor_char > src.len() || cursor_char < 2 {
        return None;
    }
    let line_start = src[..cursor_char]
        .iter()
        .rposition(|&c| c == '\n')
        .map(|i| i + 1)
        .unwrap_or(0);
    let mut i = cursor_char;
    while i > line_start {
        let c = src[i - 1];
        if c == ']' || c == '[' || c == '|' {
            break;
        }
        i -= 1;
    }
    if i < line_start + 2 || src[i - 2] != '[' || src[i - 1] != '[' {
        return None;
    }
    let start = i - 2;
    // Not an image embed ![[…]].
    if start > line_start && src[start - 1] == '!' {
        return None;
    }
    // Cursor inside an already-closed [[link]] is editing
    // that link, not starting a new one: no menu (this also
    // lets a click on a missing link reach the create
    // offer instead of opening the search menu).
    let line_end = src[cursor_char..]
        .iter()
        .position(|&c| c == '\n')
        .map(|i| cursor_char + i)
        .unwrap_or(src.len());
    let mut j = cursor_char;
    while j + 1 < line_end {
        if src[j] == '[' && src[j + 1] == '[' {
            break;
        }
        if src[j] == ']' && src[j + 1] == ']' {
            return None;
        }
        j += 1;
    }
    let query: String = src[start + 2..cursor_char].iter().collect();
    Some(Trigger { range: start..cursor_char, query })
}

/// Rewrite wikilinks to a renamed/moved note inside `text`.
/// `old_stem`/`new_stem` match bare `[[Old]]`; `old_path`/
/// `new_path` (vault rel without `.md`) match path forms.
/// Folder prefix moves pass old/new path prefixes with
/// `prefix=true`. Alias part is preserved. Fenced code and
/// inline code spans are left alone. Returns (text, count).
pub fn rewrite_wikilinks(
    text: &str,
    old_stem: &str,
    new_stem: &str,
    old_path: &str,
    new_path: &str,
    prefix: bool,
) -> (String, usize) {
    let mut count = 0usize;
    let mut out = String::with_capacity(text.len());
    let mut in_fence = false;
    for (idx, line) in text.split('\n').enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            out.push_str(line);
            continue;
        }
        if in_fence {
            out.push_str(line);
            continue;
        }
        // Split inline-code spans out.
        let mut rest = line;
        loop {
            match rest.find('`') {
                None => {
                    out.push_str(&rewrite_wiki_segment(
                        rest, old_stem, new_stem, old_path, new_path, prefix, &mut count,
                    ));
                    break;
                }
                Some(open) => {
                    out.push_str(&rewrite_wiki_segment(
                        &rest[..open], old_stem, new_stem, old_path, new_path, prefix, &mut count,
                    ));
                    match rest[open + 1..].find('`') {
                        Some(close_rel) => {
                            let close = open + 1 + close_rel;
                            out.push_str(&rest[open..=close]);
                            rest = &rest[close + 1..];
                        }
                        None => {
                            out.push_str(&rest[open..]);
                            break;
                        }
                    }
                }
            }
        }
    }
    (out, count)
}

fn rewrite_wiki_segment(
    seg: &str,
    old_stem: &str,
    new_stem: &str,
    old_path: &str,
    new_path: &str,
    prefix: bool,
    count: &mut usize,
) -> String {
    let mut out = String::with_capacity(seg.len());
    let mut rest = seg;
    while let Some(open) = rest.find("[[") {
        let after = &rest[open + 2..];
        let Some(close_rel) = after.find("]]") else {
            break;
        };
        let inner = &after[..close_rel];
        if inner.contains('[') || inner.contains(']') {
            out.push_str(&rest[..open + 2]);
            rest = after;
            continue;
        }
        let (target, alias) = match inner.split_once('|') {
            Some((t, a)) => (t, Some(a)),
            None => (inner, None),
        };
        let t = target.trim();
        let replacement: Option<String> = if prefix {
            // Folder move: [[OldFolder/Note]] -> [[NewFolder/Note]]
            t.strip_prefix(&format!("{old_path}/"))
                .map(|tail| format!("{new_path}/{tail}"))
        } else if t.eq_ignore_ascii_case(old_path) {
            Some(new_path.to_string())
        } else if !old_stem.is_empty() && t.eq_ignore_ascii_case(old_stem) {
            Some(new_stem.to_string())
        } else {
            None
        };
        out.push_str(&rest[..open]);
        match replacement {
            Some(new_target) => {
                *count += 1;
                out.push_str("[[");
                out.push_str(&new_target);
                if let Some(a) = alias {
                    out.push('|');
                    out.push_str(a);
                }
                out.push_str("]]");
            }
            None => {
                out.push_str("[[");
                out.push_str(inner);
                out.push_str("]]");
            }
        }
        rest = &after[close_rel + 2..];
    }
    out.push_str(rest);
    out
}

// ---------------------------------------------------------------------------
// Editor state + egui shell
// ---------------------------------------------------------------------------

const EDITOR_ID: &str = "lifeos_cont_editor";
/// Base height of a whole-line image row before the
/// aspect boost (known texture size) adjusts it to the
/// image's display height + caption below.
const IMAGE_ROW_H: f32 = 168.0;
/// Tallest a whole-line image renders; wider/taller
/// images scale down to fit column width and this cap.
const IMAGE_MAX_H: f32 = 480.0;
/// Inline image segment height / placeholder run length
/// (Part 4): small, so a paragraph line stretches to
/// 40px at most instead of the old 96px.
const INLINE_IMAGE_H: f32 = 40.0;
const INLINE_IMAGE_CHARS: usize = 8;
/// Table row height: body line (26) + 8px cell padding
/// above and below. Separator row is an 8px border band.
const TABLE_ROW_H: f32 = 42.0;
const TABLE_SEP_H: f32 = 8.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum BasicKind {
    Text,
    H1,
    H2,
    H3,
    Bullet,
    Numbered,
    Checkbox,
    Quote,
    Code,
    Divider,
    Table,
    Toggle,
}

impl BasicKind {
    fn label(self) -> &'static str {
        match self {
            BasicKind::Text => "Text",
            BasicKind::H1 => "Heading 1",
            BasicKind::H2 => "Heading 2",
            BasicKind::H3 => "Heading 3",
            BasicKind::Bullet => "Bullet list",
            BasicKind::Numbered => "Numbered list",
            BasicKind::Checkbox => "Checkbox",
            BasicKind::Quote => "Quote",
            BasicKind::Code => "Code block",
            BasicKind::Divider => "Divider",
            BasicKind::Table => "Table",
            BasicKind::Toggle => "Toggle",
        }
    }
    fn hint(self) -> &'static str {
        match self {
            BasicKind::Text => "plain",
            BasicKind::H1 => "#",
            BasicKind::H2 => "##",
            BasicKind::H3 => "###",
            BasicKind::Bullet => "-",
            BasicKind::Numbered => "1.",
            BasicKind::Checkbox => "- [ ]",
            BasicKind::Quote => ">",
            BasicKind::Code => "```",
            BasicKind::Divider => "---",
            BasicKind::Table => "| |",
            BasicKind::Toggle => "details",
        }
    }
    fn keywords(self) -> &'static str {
        match self {
            BasicKind::Text => "paragraph plain",
            BasicKind::H1 => "heading title h1",
            BasicKind::H2 => "heading h2",
            BasicKind::H3 => "heading h3",
            BasicKind::Bullet => "bullet list unordered",
            BasicKind::Numbered => "numbered list ordered",
            BasicKind::Checkbox => "checkbox task todo check",
            BasicKind::Quote => "quote blockquote",
            BasicKind::Code => "code block fence",
            BasicKind::Divider => "divider rule line hr",
            BasicKind::Table => "table grid columns",
            BasicKind::Toggle => "toggle details fold collapsible",
        }
    }
    fn icon(self) -> Option<Icon> {
        Some(match self {
            BasicKind::Text => Icon::Type,
            BasicKind::H1 | BasicKind::H2 | BasicKind::H3 => return None,
            BasicKind::Bullet => Icon::List,
            BasicKind::Numbered => Icon::ListOrdered,
            BasicKind::Checkbox => Icon::ListChecks,
            BasicKind::Quote => Icon::Quote,
            BasicKind::Code => Icon::Code,
            BasicKind::Divider => Icon::Minus,
            BasicKind::Table => Icon::Table,
            BasicKind::Toggle => Icon::ChevronRight,
        })
    }
    fn glyph(self) -> Option<&'static str> {
        match self {
            BasicKind::H1 => Some("H1"),
            BasicKind::H2 => Some("H2"),
            BasicKind::H3 => Some("H3"),
            _ => None,
        }
    }
    /// (template, cursor offset in chars, selection len)
    fn template(self) -> (&'static str, usize, usize) {
        match self {
            BasicKind::Text => ("", 0, 0),
            BasicKind::H1 => ("# ", 2, 0),
            BasicKind::H2 => ("## ", 3, 0),
            BasicKind::H3 => ("### ", 4, 0),
            BasicKind::Bullet => ("- ", 2, 0),
            BasicKind::Numbered => ("1. ", 3, 0),
            BasicKind::Checkbox => ("- [ ] ", 6, 0),
            BasicKind::Quote => ("> ", 2, 0),
            BasicKind::Code => ("```\n\n```", 4, 0),
            BasicKind::Divider => ("---\n", 4, 0),
            BasicKind::Table => (
                "| Column 1 | Column 2 |\n| --- | --- |\n|  |  |",
                2,
                8,
            ),
            BasicKind::Toggle => (
                "<details><summary>Toggle</summary>\n\n</details>",
                18,
                6,
            ),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum SlashItem {
    NewNote,
    LinkNote,
    WebLink,
    Image,
    Basic(BasicKind),
}

impl SlashItem {
    fn label(self) -> &'static str {
        match self {
            SlashItem::NewNote => "New note",
            SlashItem::LinkNote => "Link to note",
            SlashItem::WebLink => "Web link",
            SlashItem::Image => "Image",
            SlashItem::Basic(k) => k.label(),
        }
    }
    fn hint(self) -> &'static str {
        match self {
            SlashItem::NewNote => "same folder + [[link]]",
            SlashItem::LinkNote => "[[ ]]",
            SlashItem::WebLink => "[ ](https://)",
            SlashItem::Image => "assets/",
            SlashItem::Basic(k) => k.hint(),
        }
    }
    fn keywords(self) -> &'static str {
        match self {
            SlashItem::NewNote => "new note create page",
            SlashItem::LinkNote => "link note wikilink",
            SlashItem::WebLink => "web link url hyperlink",
            SlashItem::Image => "image picture photo upload",
            SlashItem::Basic(k) => k.keywords(),
        }
    }
    fn icon(self) -> Option<Icon> {
        match self {
            SlashItem::NewNote => Some(Icon::Page),
            SlashItem::LinkNote => Some(Icon::Link),
            SlashItem::WebLink => Some(Icon::Globe),
            SlashItem::Image => Some(Icon::Image),
            SlashItem::Basic(k) => k.icon(),
        }
    }
    fn glyph(self) -> Option<&'static str> {
        match self {
            SlashItem::Basic(k) => k.glyph(),
            _ => None,
        }
    }
}

fn all_slash_items() -> Vec<SlashItem> {
    let mut v = vec![
        SlashItem::NewNote,
        SlashItem::LinkNote,
        SlashItem::WebLink,
        SlashItem::Image,
    ];
    for k in [
        BasicKind::Text,
        BasicKind::H1,
        BasicKind::H2,
        BasicKind::H3,
        BasicKind::Bullet,
        BasicKind::Numbered,
        BasicKind::Checkbox,
        BasicKind::Quote,
        BasicKind::Code,
        BasicKind::Divider,
        BasicKind::Table,
        BasicKind::Toggle,
    ] {
        v.push(SlashItem::Basic(k));
    }
    v
}

fn filter_match(query: &str, hay: &str) -> bool {
    let hay = hay.to_lowercase();
    query
        .to_lowercase()
        .split_whitespace()
        .all(|w| hay.contains(w))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum MenuKind {
    Slash,
    Wiki,
}

#[derive(Clone, Debug)]
struct MenuState {
    kind: MenuKind,
    /// Slash stage 2 (link-to-note picker) with its own
    /// filter, captured from typed chars so the document
    /// text after `/` stays untouched while picking.
    notes_stage: bool,
    notes_filter: String,
    sel: usize,
    anchor: usize, // source char idx of '/' or '[['
    query_seen: String,
}

#[derive(Clone, Debug, Default)]
struct LinkPrompt {
    lo: usize,
    hi: usize,
    url: String,
    focus: bool,
}

/// Link pill popup (Polish Part 1): click a pill for
/// Open / Edit / Copy link / Remove link. Edit swaps the
/// popup body for label + target fields.
#[derive(Clone)]
struct LinkPopup {
    link: LinkInfo,
    pos: egui::Pos2,
    rect: Option<Rect>,
    editing: bool,
    label_buf: String,
    target_buf: String,
    focus: bool,
}

/// Text cursor height for a font size: 1.2x the font,
/// never the full line/image row height.
fn cursor_height(font_size: f32) -> f32 {
    font_size * 1.2
}

/// In-flight corner drag on a selected whole-line image.
#[derive(Clone, Copy, Debug)]
pub struct ImgDrag {
    pub src_line: usize,
    /// Width when the drag started (display px).
    pub start_w: f32,
    /// Accumulated pointer travel (sign applied by corner).
    pub acc_x: f32,
    /// True for right-hand corners (drag right = wider).
    pub right_side: bool,
}

pub struct ContState {
    key: String,
    /// Frontmatter + leading-H1 prefix of body_buf (bytes),
    /// never shown in the continuous surface.
    prefix: String,
    /// Editable source (body_buf after the prefix).
    source: String,
    body_snapshot: String,
    disp: Arc<Display>,
    disp_text: String,
    gen: u64,
    job_cache: Option<(u64, u32, bool, Arc<egui::text::LayoutJob>)>,
    undo: Vec<(String, usize)>,
    redo: Vec<(String, usize)>,
    last_typing_push: Option<Instant>,
    composing: bool,
    /// An IME Preedit/Commit arrived this frame: menus and
    /// shortcuts stay suppressed for the whole frame, even
    /// though Commit clears `composing` (the Enter that
    /// committed must not also choose a menu item/newline).
    ime_suppress_frame: bool,
    drop_qa_done: bool,
    folded_by_key: std::collections::HashMap<String, HashSet<String>>,
    menu: Option<MenuState>,
    dismissed: Option<(MenuKind, usize)>,
    link_prompt: Option<LinkPrompt>,
    link_popup: Option<LinkPopup>,
    /// Selection latched for the toolbar: clicking a toolbar
    /// button collapses the TextEdit selection on pointer
    /// down, so the toolbar must remember what was selected.
    toolbar_latch: Option<(usize, usize)>,
    toolbar_rect: Option<Rect>,
    create_offer: Option<(String, egui::Pos2, Option<Rect>)>,
    /// Selected whole-line image (source line): corner
    /// handles + alignment toolbar show for it.
    img_sel: Option<usize>,
    img_drag: Option<ImgDrag>,
    /// Last corner-handle press (line, corner, time) for
    /// double-click reset; egui's own double-click window
    /// is tight and the press also moves the text cursor.
    img_handle_press: Option<(usize, usize, f64)>,
    img_toolbar_rect: Option<Rect>,
    qa_done: bool,
    ever_focused: bool,
    frame: u64,
    existing_cache: (u64, Arc<HashSet<String>>),
}

impl ContState {
    /// Width to render an image at this frame: the drag
    /// preview while its corner is being dragged, else the
    /// width written in the Markdown.
    fn img_preview_w(&self, img: &ImageInfo) -> Option<f32> {
        if let Some(drag) = &self.img_drag {
            if drag.src_line == img.src_line {
                let delta = if drag.right_side { drag.acc_x } else { -drag.acc_x };
                return Some((drag.start_w + delta).max(40.0));
            }
        }
        img.width
    }
}

impl Default for ContState {
    fn default() -> Self {
        Self {
            key: String::new(),
            prefix: String::new(),
            source: String::new(),
            body_snapshot: String::new(),
            disp: Arc::new(build_display(
                "",
                0,
                &BuildOpts { folded: &HashSet::new(), existing: &HashSet::new() },
            )),
            disp_text: String::new(),
            gen: 0,
            job_cache: None,
            undo: Vec::new(),
            redo: Vec::new(),
            last_typing_push: None,
            composing: false,
            ime_suppress_frame: false,
            drop_qa_done: false,
            folded_by_key: std::collections::HashMap::new(),
            menu: None,
            dismissed: None,
            link_prompt: None,
            link_popup: None,
            toolbar_latch: None,
            toolbar_rect: None,
            create_offer: None,
            img_sel: None,
            img_drag: None,
            img_handle_press: None,
            img_toolbar_rect: None,
            qa_done: false,
            ever_focused: false,
            frame: 0,
            existing_cache: (0, Arc::new(HashSet::new())),
        }
    }
}


/// IME frame guard (pure, unit-tested). Given the composing
/// state and this frame's events, returns
/// (composing_after, suppress_menus_and_shortcuts, events
/// with IME-consumed keys removed).
///
/// - Preedit: composing (empty preedit = composition
///   cleared); suppress.
/// - Commit: composition ends, but the keystroke that
///   committed (often Enter/Tab/Escape, delivered as a Key
///   event in the same frame) belongs to the IME: suppress
///   this frame and strip those keys so the TextEdit does
///   not also insert a newline / outdent / lose focus.
/// - A Text event duplicating the commit string in the
///   same frame is dropped (some IMEs send both).
/// - Enabled/Disabled alone change nothing (Windows sends
///   them around every commit; macOS on toggle).
pub fn ime_guard(
    composing: bool,
    events: &[egui::Event],
) -> (bool, bool, Vec<egui::Event>) {
    let mut composing = composing;
    let mut suppress = false;
    let mut commit_text: Option<String> = None;
    for event in events {
        if let egui::Event::Ime(ime) = event {
            match ime {
                egui::ImeEvent::Preedit(text) => {
                    composing = !text.is_empty();
                    suppress = true;
                }
                egui::ImeEvent::Commit(text) => {
                    composing = false;
                    suppress = true;
                    if !text.is_empty() {
                        commit_text = Some(text.clone());
                    }
                }
                egui::ImeEvent::Disabled => {
                    composing = false;
                }
                egui::ImeEvent::Enabled => {}
            }
        }
    }
    if !suppress {
        return (composing, false, events.to_vec());
    }
    let mut dropped_dup = false;
    let cleaned: Vec<egui::Event> = events
        .iter()
        .filter(|e| match e {
            egui::Event::Key { key, pressed: true, .. } => !matches!(
                key,
                egui::Key::Enter | egui::Key::Tab | egui::Key::Escape
            ),
            egui::Event::Text(t) => {
                if !dropped_dup && commit_text.as_deref() == Some(t.as_str()) {
                    dropped_dup = true;
                    false
                } else {
                    true
                }
            }
            _ => true,
        })
        .cloned()
        .collect();
    (composing, true, cleaned)
}

fn cont_log(msg: &str) {
    if let Ok(path) = std::env::var("SUTRA_CONT_LOG") {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(f, "{msg}");
        }
    }
}

/// Split body_buf into hidden prefix (frontmatter + leading
/// H1 line, which the header title already shows) and the
/// editable source. Untouched prefix bytes stay exact.
fn split_prefix(body: &str) -> (String, String) {
    let start = crate::note_meta::body_start(body);
    let rest = &body[start..];
    let first_line_end = rest.find('\n').unwrap_or(rest.len());
    let first = &rest[..first_line_end];
    if first.starts_with("# ") || first == "#" {
        // Include the H1 line and one following blank line.
        let mut cut = start + first_line_end;
        if cut < body.len() {
            cut += 1; // the newline
            if body[cut..].starts_with('\n') {
                cut += 1;
            }
        }
        (body[..cut].to_string(), body[cut..].to_string())
    } else {
        (body[..start].to_string(), rest.to_string())
    }
}

fn compose_body(prefix: &str, source: &str) -> String {
    if source.is_empty() || prefix.is_empty() || prefix.ends_with('\n') {
        format!("{prefix}{source}")
    } else {
        format!("{prefix}\n{source}")
    }
}

/// Whole-line image display geometry: explicit width
/// (clamped to the column) or natural size never upscaled
/// past the column; Full spans the column width; height
/// capped, proportions always kept; caption below the
/// image (4px gap + one caption line).
/// Returns (width, height, total row height, x offset).
fn whole_image_geometry(
    size: [usize; 2],
    column_w: f32,
    has_caption: bool,
    width: Option<f32>,
    align: ImgAlign,
) -> (f32, f32, f32, f32) {
    let (nw, nh) = (size[0].max(1) as f32, size[1].max(1) as f32);
    let col = column_w.max(1.0);
    let mut w = match (align, width) {
        (ImgAlign::Full, _) => col,
        (_, Some(want)) => want.clamp(40.0, col),
        (_, None) => nw.min(col),
    };
    let mut h = nh * w / nw;
    if h > IMAGE_MAX_H {
        h = IMAGE_MAX_H;
        w = nw * h / nh;
    }
    let caption = if has_caption {
        tokens::S1 + tokens::TYPE_CAPTION.line_height
    } else {
        0.0
    };
    let x = match align {
        ImgAlign::Centre => ((col - w) / 2.0).max(0.0),
        ImgAlign::Right => (col - w).max(0.0),
        ImgAlign::Left | ImgAlign::Full => 0.0,
    };
    (w, h, h + caption, x)
}

fn layout_job(
    text: &str,
    styles: &[Sty],
    pal: &Palette,
    wrap: f32,
) -> egui::text::LayoutJob {
    layout_job_boosted(text, styles, pal, wrap, &[], &[])
}

/// Font for one styled segment: normal text font
/// (Paragraph) for body, lists and table cells; mono
/// only for code and the raw table row being edited.
fn style_font(sty: Sty) -> egui::FontId {
    let (size, family) = if sty.code || sty.table {
        (tokens::TYPE_SOURCE.size, egui::FontFamily::Monospace)
    } else if sty.heading > 0 || sty.bold {
        (
            match sty.heading {
                1 => tokens::TYPE_H1.size,
                2 => tokens::TYPE_H2.size,
                3 => tokens::TYPE_H3.size,
                _ => tokens::TYPE_BODY.size,
            },
            egui::FontFamily::Name("Paragraph-Bold".into()),
        )
    } else if sty.italic {
        (
            tokens::TYPE_BODY.size,
            egui::FontFamily::Name("Paragraph-Italic".into()),
        )
    } else {
        (
            tokens::TYPE_BODY.size,
            egui::FontFamily::Name("Paragraph".into()),
        )
    };
    egui::FontId::new(size, family)
}

fn style_line_height(sty: Sty) -> f32 {
    if sty.gap > 0 {
        sty.gap as f32
    } else if sty.image_line {
        IMAGE_ROW_H
    } else if sty.inline_image {
        INLINE_IMAGE_H
    } else if sty.table_grid || sty.table {
        if sty.table_sep {
            TABLE_SEP_H
        } else {
            TABLE_ROW_H
        }
    } else {
        match sty.heading {
            1 => tokens::TYPE_H1.line_height,
            2 => tokens::TYPE_H2.line_height,
            3 => tokens::TYPE_H3.line_height,
            _ if sty.code => tokens::TYPE_SOURCE.line_height,
            _ => tokens::TYPE_BODY.line_height,
        }
    }
}

fn style_color(sty: Sty, pal: &Palette) -> egui::Color32 {
    if sty.table_grid || sty.checkbox || sty.link_icon || sty.quote_marker || sty.divider {
        // Overlay paints the table fills / 16px box /
        // quote bar / divider band.
        egui::Color32::TRANSPARENT
    } else if sty.symbol {
        pal.meta
    } else if sty.missing {
        pal.error
    } else if sty.link {
        pal.accent
    } else if sty.placeholder {
        pal.meta
    } else if sty.done || sty.quote {
        pal.secondary
    } else {
        pal.text
    }
}

/// `boosts`: (display char range, extra line height) —
/// height reserve and block spacing. `adjustments`:
/// (display char index, leading space px) — exact list
/// indent / marker-slot positioning.
fn layout_job_boosted(
    text: &str,
    styles: &[Sty],
    pal: &Palette,
    wrap: f32,
    boosts: &[(Range<usize>, f32)],
    adjustments: &[(usize, f32)],
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = wrap;
    let chars: Vec<char> = text.chars().collect();
    let boost_at = |idx: usize| -> f32 {
        boosts
            .iter()
            .filter(|(r, _)| r.contains(&idx))
            .map(|(_, e)| *e)
            .sum()
    };
    let leading_at = |idx: usize| -> f32 {
        adjustments
            .iter()
            .filter(|(i, _)| *i == idx)
            .map(|(_, px)| *px)
            .sum()
    };
    let mut i = 0usize;
    while i < chars.len() {
        let sty = styles.get(i).copied().unwrap_or_default();
        let boost = boost_at(i);
        let mut j = i + 1;
        while j < chars.len()
            && styles.get(j).copied().unwrap_or_default() == sty
            && boost_at(j) == boost
            && leading_at(j) == 0.0
        {
            j += 1;
        }
        let seg: String = chars[i..j].iter().collect();
        let color = style_color(sty, pal);
        job.append(
            &seg,
            leading_at(i),
            egui::TextFormat {
                font_id: style_font(sty),
                line_height: Some((style_line_height(sty) + boost).max(1.0)),
                color,
                // Link pills (overlay) replace the underline.
                underline: egui::Stroke::NONE,
                strikethrough: if sty.strike {
                    egui::Stroke::new(1.0, color)
                } else {
                    egui::Stroke::NONE
                },
                background: if sty.code || sty.fence {
                    pal.well
                } else {
                    egui::Color32::TRANSPARENT
                },
                ..Default::default()
            },
        );
        i = j;
    }
    if job.sections.is_empty() {
        job.append(
            "",
            0.0,
            egui::TextFormat {
                font_id: egui::FontId::new(
                    tokens::TYPE_BODY.size,
                    egui::FontFamily::Name("Paragraph".into()),
                ),
                line_height: Some(tokens::TYPE_BODY.line_height),
                color: pal.text,
                ..Default::default()
            },
        );
    }
    job
}

/// Layout job for one table cell's segments at its exact
/// column content width (column minus 12px padding each
/// side), normal text font, header bold.
fn table_cell_job(
    cell: &TableCellInfo,
    pal: &Palette,
    content_w: f32,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = content_w.max(8.0);
    for (text, sty) in &cell.segments {
        let color = if sty.link {
            pal.accent
        } else if sty.done {
            pal.secondary
        } else {
            pal.text
        };
        job.append(
            text,
            0.0,
            egui::TextFormat {
                font_id: style_font(*sty),
                line_height: Some(tokens::TYPE_BODY.line_height),
                color,
                strikethrough: if sty.strike {
                    egui::Stroke::new(1.0, color)
                } else {
                    egui::Stroke::NONE
                },
                background: if sty.code {
                    pal.well
                } else if sty.link {
                    egui::Color32::from_rgba_unmultiplied(
                        pal.accent.r(),
                        pal.accent.g(),
                        pal.accent.b(),
                        36,
                    )
                } else {
                    egui::Color32::TRANSPARENT
                },
                ..Default::default()
            },
        );
    }
    if job.sections.is_empty() {
        job.append(
            "",
            0.0,
            egui::TextFormat {
                font_id: style_font(Sty::default()),
                line_height: Some(tokens::TYPE_BODY.line_height),
                color: pal.text,
                ..Default::default()
            },
        );
    }
    job
}

/// Lay out the display text, reserving for each line the
/// taller of its shown/hidden forms so following lines
/// never move when the cursor enters/leaves a wrapping
/// line. Measured with the real fonts at the real wrap
/// width; alt galleys are cached by egui's font cache.
/// Also applies exact list indent (24px/level), table
/// row heights from wrapped cell content, block spacing
/// and whole-image aspect boosts (`extra_boosts`, from
/// known texture sizes in the editor).
fn layout_galley(
    ui: &egui::Ui,
    text: &str,
    disp: &Display,
    pal: &Palette,
    wrap: f32,
    cached_job: Option<&egui::text::LayoutJob>,
    extra_boosts: &[(Range<usize>, f32)],
) -> Arc<egui::Galley> {
    let rich = !disp.lists.is_empty()
        || !disp.table_rows.is_empty()
        || !disp.images.is_empty()
        || !disp.block_boosts.is_empty()
        || !extra_boosts.is_empty();
    if text != disp.text {
        // Only IME composition reaches here now (typing is
        // intercepted before the TextEdit, Polish Part 1):
        // the buffer holds preedit text the display does not
        // know yet. Lay out with the display's styles, list
        // adjustments and boosts shifted past the insertion,
        // so composition never shakes the page the way the
        // old plain-layout edit frame did.
        let (a, b, c) = diff(&disp.text, text, text.chars().count());
        let delta = c as isize - b as isize;
        let shift = |idx: usize| -> usize {
            if idx >= b {
                (idx as isize + delta).max(0) as usize
            } else {
                idx
            }
        };
        let mut styles: Vec<Sty> = Vec::with_capacity(text.chars().count());
        let ins_sty = disp
            .styles
            .get(a.saturating_sub(1))
            .copied()
            .unwrap_or_default();
        styles.extend(disp.styles.iter().take(a).copied());
        styles.extend(std::iter::repeat_n(ins_sty, c - a));
        styles.extend(disp.styles.iter().skip(b).copied());
        let mut adjustments: Vec<(usize, f32)> = Vec::new();
        let disp_chars: Vec<char> = disp.text.chars().collect();
        for list in &disp.lists {
            let marker_text: String = disp_chars
                .get(list.marker.clone())
                .map(|ch| ch.iter().collect())
                .unwrap_or_default();
            let marker_w = ui.fonts(|f| {
                f.layout_no_wrap(marker_text, style_font(Sty::default()), pal.text)
                    .size()
                    .x
            });
            adjustments.push((
                shift(list.marker.start),
                list.level as f32 * tokens::DOC_LIST_INDENT,
            ));
            adjustments.push((
                shift(list.content_start),
                (tokens::DOC_LIST_INDENT - marker_w).max(0.0),
            ));
        }
        let mut boosts: Vec<(Range<usize>, f32)> = disp
            .block_boosts
            .iter()
            .map(|(r, e)| (shift(r.start)..shift(r.end), *e))
            .collect();
        boosts.extend(
            extra_boosts
                .iter()
                .map(|(r, e)| (shift(r.start)..shift(r.end), *e)),
        );
        let job = layout_job_boosted(text, &styles, pal, wrap, &boosts, &adjustments);
        return ui.fonts(|f| f.layout_job(job));
    }
    // Exact list positioning: marker at level*24, content
    // at (level+1)*24 (marker slot 24 = checkbox 16 + 8).
    let disp_chars: Vec<char> = disp.text.chars().collect();
    let mut adjustments: Vec<(usize, f32)> = Vec::new();
    for list in &disp.lists {
        let marker_text: String = disp_chars
            .get(list.marker.clone())
            .map(|c| c.iter().collect())
            .unwrap_or_default();
        let marker_w = ui.fonts(|f| {
            f.layout_no_wrap(
                marker_text,
                style_font(Sty::default()),
                pal.text,
            )
            .size()
            .x
        });
        adjustments.push((
            list.marker.start,
            list.level as f32 * tokens::DOC_LIST_INDENT,
        ));
        adjustments.push((
            list.content_start,
            (tokens::DOC_LIST_INDENT - marker_w).max(0.0),
        ));
    }
    // Table row heights: tallest wrapped cell + 8px
    // padding above/below, at exact column widths.
    let mut boosts: Vec<(Range<usize>, f32)> = Vec::new();
    boosts.extend(disp.block_boosts.iter().cloned());
    boosts.extend(extra_boosts.iter().cloned());
    for trow in &disp.table_rows {
        if trow.sep {
            continue;
        }
        let widths = table_col_widths(&trow.col_weights, wrap);
        let mut cell_h = tokens::TYPE_BODY.line_height;
        for (cell, col_w) in trow.cells.iter().zip(widths.iter()) {
            let job = table_cell_job(
                cell,
                pal,
                col_w - 2.0 * tokens::TABLE_CELL_PAD_X,
            );
            cell_h = cell_h.max(ui.fonts(|f| f.layout_job(job)).size().y);
        }
        let target = cell_h + 2.0 * tokens::TABLE_CELL_PAD_Y;
        if (target - TABLE_ROW_H).abs() > 0.5 {
            boosts.push((trow.disp.clone(), target - TABLE_ROW_H));
        }
    }
    let job = match cached_job {
        Some(job) if !rich => job.clone(),
        _ => layout_job_boosted(text, &disp.styles, pal, wrap, &boosts, &adjustments),
    };
    let galley = ui.fonts(|f| f.layout_job(job));
    if disp.reserve.is_empty() {
        return galley;
    }
    // Row char ranges + heights of the current form.
    let mut rows: Vec<(Range<usize>, f32)> = Vec::new();
    let mut idx = 0usize;
    for row in &galley.rows {
        let n = row.glyphs.len();
        rows.push((idx..idx + n, row.rect.height()));
        idx += n + usize::from(row.ends_with_newline);
    }
    let mut reserve_boosts: Vec<(Range<usize>, f32)> = Vec::new();
    for reserve in &disp.reserve {
        let alt_job = layout_job(&reserve.alt_text, &reserve.alt_styles, pal, wrap);
        let alt_h = ui.fonts(|f| f.layout_job(alt_job)).size().y;
        let mut cur_h = 0.0f32;
        let mut last_row: Option<Range<usize>> = None;
        for (range, h) in &rows {
            let intersects = range.start < reserve.disp.end && reserve.disp.start < range.end
                || (reserve.disp.is_empty() && range.contains(&reserve.disp.start));
            if intersects {
                cur_h += h;
                last_row = Some(range.clone());
            }
        }
        if alt_h > cur_h + 0.5 {
            if let Some(range) = last_row {
                if !range.is_empty() {
                    reserve_boosts.push((range, alt_h - cur_h));
                }
            }
        }
    }
    if reserve_boosts.is_empty() {
        return galley;
    }
    boosts.extend(reserve_boosts);
    let job = layout_job_boosted(text, &disp.styles, pal, wrap, &boosts, &adjustments);
    ui.fonts(|f| f.layout_job(job))
}

/// Screen rect of a display char (or the caret slot at
/// `disp_char == len`), from the laid-out galley.
fn char_rect(galley: &egui::Galley, galley_pos: egui::Pos2, disp_char: usize) -> Option<Rect> {
    let mut idx = 0usize;
    for row in &galley.rows {
        let n = row.glyphs.len();
        if disp_char < idx + n {
            let g = &row.glyphs[disp_char - idx];
            return Some(Rect::from_min_size(
                galley_pos + egui::vec2(g.pos.x, row.rect.top()),
                egui::vec2(g.advance_width.max(2.0), row.rect.height()),
            ));
        }
        if disp_char == idx + n {
            // End of row (before the newline / at EOF).
            let x = row.glyphs.last().map(|g| g.pos.x + g.advance_width).unwrap_or(0.0);
            return Some(Rect::from_min_size(
                galley_pos + egui::vec2(x, row.rect.top()),
                egui::vec2(2.0, row.rect.height()),
            ));
        }
        idx += n + usize::from(row.ends_with_newline);
    }
    None
}

fn row_rect(galley: &egui::Galley, galley_pos: egui::Pos2, disp_char: usize, width: f32) -> Option<Rect> {
    let mut idx = 0usize;
    for row in &galley.rows {
        let n = row.glyphs.len() + usize::from(row.ends_with_newline);
        if disp_char < idx + n {
            return Some(Rect::from_min_size(
                egui::pos2(galley_pos.x, galley_pos.y + row.rect.top()),
                egui::vec2(width, row.rect.height()),
            ));
        }
        idx += n;
    }
    // Last row fallback.
    galley.rows.last().map(|row| {
        Rect::from_min_size(
            egui::pos2(galley_pos.x, galley_pos.y + row.rect.top()),
            egui::vec2(width, row.rect.height()),
        )
    })
}

impl SutraApp {
    fn cont_key(&self) -> String {
        if let Some(rel) = &self.open_note {
            format!("note:{rel}")
        } else if let Some(id) = &self.open_page_id {
            format!("page:{id}")
        } else {
            String::new()
        }
    }

    /// Every vault note as (rel, stem), title-sorted.
    pub fn all_vault_notes(&self) -> Vec<(String, String)> {
        fn walk(entries: &[crate::vault::VaultEntry], out: &mut Vec<(String, String)>) {
            for entry in entries {
                match entry {
                    crate::vault::VaultEntry::Note { name, rel_path } => {
                        out.push((rel_path.clone(), name.clone()));
                    }
                    crate::vault::VaultEntry::Folder { children, .. } => walk(children, out),
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.vault_tree, &mut out);
        out.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()).then(a.0.cmp(&b.0)));
        out
    }

    fn existing_titles(&mut self) -> Arc<HashSet<String>> {
        use std::hash::{Hash, Hasher};
        let notes = self.all_vault_notes();
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for (rel, _) in &notes {
            rel.hash(&mut h);
        }
        let hash = h.finish();
        if self.cont.existing_cache.0 != hash {
            let mut set = HashSet::new();
            for (rel, stem) in &notes {
                set.insert(stem.clone());
                set.insert(rel.trim_end_matches(".md").to_string());
                set.insert(stem.to_lowercase());
                set.insert(rel.trim_end_matches(".md").to_lowercase());
            }
            self.cont.existing_cache = (hash, Arc::new(set));
        }
        self.cont.existing_cache.1.clone()
    }

    fn cont_rebuild(&mut self, ctx: &egui::Context, src_primary: usize, src_secondary: usize) {
        let existing = self.existing_titles();
        let folded = self
            .cont
            .folded_by_key
            .get(&self.cont.key)
            .cloned()
            .unwrap_or_default();
        let mut cursor_line = line_of(&self.cont.source, src_primary);
        // Cursor rescued out of a folded region: land on the
        // fold heading line. (Probe build only when something
        // is folded — the common path builds once.)
        let probe = if folded.is_empty() {
            None
        } else {
            Some(build_display(
                &self.cont.source,
                cursor_line,
                &BuildOpts { folded: &folded, existing: &existing },
            ))
        };
        let (mut primary, mut secondary) = (src_primary, src_secondary);
        if let Some(probe) = &probe {
            if probe.hidden_lines.contains(&cursor_line) {
            if let Some(h) = probe
                .headings
                .iter()
                .filter(|h| h.folded && h.src_line < cursor_line)
                .last()
            {
                cursor_line = h.src_line;
                // End of the heading line in source chars.
                let line_end = self
                    .cont
                    .source
                    .chars()
                    .enumerate()
                    .skip_while(|(i, _)| line_of(&self.cont.source, *i) < cursor_line)
                    .take_while(|(i, c)| *c != '\n' && line_of(&self.cont.source, *i) == cursor_line)
                    .last()
                    .map(|(i, _)| i + 1)
                    .unwrap_or(primary);
                primary = line_end;
                secondary = line_end;
            }
            }
        }
        let t0 = Instant::now();
        // Before the editor is first focused, no line is
        // expanded: the note opens fully formatted.
        let build_line = if self.cont.ever_focused {
            cursor_line
        } else {
            usize::MAX
        };
        self.cont.disp = Arc::new(build_display(
            &self.cont.source,
            build_line,
            &BuildOpts { folded: &folded, existing: &existing },
        ));
        if std::env::var("SUTRA_CONT_PERF").is_ok() {
            cont_log(&format!(
                "rebuild_ms={:.2} chars={} lines={}",
                t0.elapsed().as_secs_f64() * 1000.0,
                self.cont.source.chars().count(),
                self.cont.source.matches('\n').count() + 1
            ));
        }
        self.cont.disp_text = self.cont.disp.text.clone();
        self.cont.gen += 1;
        let id = egui::Id::new(EDITOR_ID);
        let p = self.cont.disp.rev[primary.min(self.cont.disp.rev.len() - 1)];
        let s = self.cont.disp.rev[secondary.min(self.cont.disp.rev.len() - 1)];
        let mut state =
            egui::text_edit::TextEditState::load(ctx, id).unwrap_or_default();
        state.cursor.set_char_range(Some(egui::text::CCursorRange {
            primary: egui::text::CCursor::new(p),
            secondary: egui::text::CCursor::new(s),
        }));
        state.store(ctx, id);
    }

    fn cont_push_undo(&mut self, before: String, cursor: usize, typing: bool) {
        if typing {
            // Coalesce a typing burst: one undo entry per
            // burst, where a burst ends after 900ms idle.
            // (Keying off the last *push* would split a long
            // fast burst in the middle.)
            let idle = self
                .cont
                .last_typing_push
                .map(|t| t.elapsed() >= std::time::Duration::from_millis(900))
                .unwrap_or(true);
            self.cont.last_typing_push = Some(Instant::now());
            if !idle {
                self.cont.redo.clear();
                return;
            }
        } else {
            self.cont.last_typing_push = None;
        }
        self.cont.undo.push((before, cursor));
        if self.cont.undo.len() > 200 {
            self.cont.undo.remove(0);
        }
        self.cont.redo.clear();
    }

    /// Replace the editable source (one undo entry unless
    /// `typing`), sync body_buf, mark dirty for autosave,
    /// rebuild the display with the given source selection.
    fn cont_apply(
        &mut self,
        ctx: &egui::Context,
        new_source: String,
        sel: (usize, usize),
        typing: bool,
    ) {
        self.cont.toolbar_latch = None;
        self.cont.link_popup = None;
        self.cont.img_sel = None;
        self.cont.img_drag = None;
        if new_source != self.cont.source {
            let before = std::mem::replace(&mut self.cont.source, new_source);
            self.cont_push_undo(before, sel.0, typing);
            self.body_buf = compose_body(&self.cont.prefix, &self.cont.source);
            self.cont.body_snapshot = self.body_buf.clone();
            self.dirty = true;
            self.last_edit = Some(Instant::now());
        }
        self.cont_rebuild(ctx, sel.0, sel.1);
    }

    fn cont_undo_redo(&mut self, ctx: &egui::Context, redo: bool, src_cursor: usize) {
        let entry = if redo { self.cont.redo.pop() } else { self.cont.undo.pop() };
        let Some((text, cursor)) = entry else { return };
        let current = std::mem::replace(&mut self.cont.source, text);
        if redo {
            self.cont.undo.push((current, src_cursor));
        } else {
            self.cont.redo.push((current, src_cursor));
        }
        self.cont.last_typing_push = None;
        self.body_buf = compose_body(&self.cont.prefix, &self.cont.source);
        self.cont.body_snapshot = self.body_buf.clone();
        self.dirty = true;
        self.last_edit = Some(Instant::now());
        self.cont.menu = None;
        cont_log(if redo { "redo" } else { "undo" });
        self.cont_rebuild(ctx, cursor, cursor);
    }

    /// Resolve a wikilink target to a vault rel path: path
    /// form first, then stem (same folder preferred, then
    /// shortest path).
    fn resolve_wiki(&self, target: &str) -> Option<String> {
        let notes = self.all_vault_notes();
        let t = target.trim().trim_end_matches(".md");
        if let Some((rel, _)) = notes
            .iter()
            .find(|(rel, _)| rel.trim_end_matches(".md").eq_ignore_ascii_case(t))
        {
            return Some(rel.clone());
        }
        let stem = t.rsplit('/').next().unwrap_or(t);
        let mut matches: Vec<&(String, String)> = notes
            .iter()
            .filter(|(_, name)| name.eq_ignore_ascii_case(stem))
            .collect();
        if matches.is_empty() {
            return None;
        }
        let my_dir = self
            .open_note
            .as_deref()
            .map(crate::note_meta::note_dir)
            .unwrap_or("")
            .to_string();
        matches.sort_by_key(|(rel, _)| {
            (
                crate::note_meta::note_dir(rel) != my_dir,
                rel.matches('/').count(),
                rel.clone(),
            )
        });
        Some(matches[0].0.clone())
    }

    /// Create the note a missing wikilink points at, in the
    /// open note's folder. Never overwrites: an existing
    /// same-stem note anywhere is opened instead, and the
    /// vault create suffixes on a file clash.
    pub(crate) fn create_wiki_note(&mut self, title: &str) -> Option<String> {
        if let Some(rel) = self.resolve_wiki(title) {
            return Some(rel);
        }
        let vault = self.vault.clone()?;
        let folder = self
            .open_note
            .as_deref()
            .map(crate::note_meta::note_dir)
            .unwrap_or("")
            .to_string();
        // Path-form target [[Folder/Title]] creates in Folder
        // when it exists; otherwise the title is the stem.
        let (folder, stem) = match title.rsplit_once('/') {
            Some((dir, stem)) if vault.abs_path(dir).is_dir() => {
                (dir.to_string(), stem.to_string())
            }
            _ => (folder, title.to_string()),
        };
        match vault.create_note(&folder, &stem) {
            Ok(rel) => {
                self.rescan_vault();
                self.status = format!("Created {rel}");
                cont_log(&format!("wiki-create {rel}"));
                Some(rel)
            }
            Err(e) => {
                self.status = format!("Could not create note: {e}");
                None
            }
        }
    }

    /// After a rename/move, rewrite `[[wikilinks]]` across
    /// the vault. The open note's buffer is updated in place
    /// (and saved by the caller flow); other notes are
    /// rewritten atomically with an mtime guard — a note
    /// that changed under us is skipped, never overwritten.
    pub fn rewrite_wikilinks_in_vault(
        &mut self,
        old_stem: &str,
        new_stem: &str,
        old_path: &str,
        new_path: &str,
        prefix: bool,
    ) {
        let Some(vault) = self.vault.clone() else { return };
        let mut changed_files = 0usize;
        let mut skipped = 0usize;
        for (rel, _) in self.all_vault_notes() {
            if self.open_note.as_deref() == Some(rel.as_str()) {
                let (text, n) = rewrite_wikilinks(
                    &self.body_buf, old_stem, new_stem, old_path, new_path, prefix,
                );
                if n > 0 {
                    self.body_buf = text;
                    self.dirty = true;
                    self.last_edit = Some(Instant::now());
                    changed_files += 1;
                }
                continue;
            }
            let Ok((text, mtime)) = vault.read_note(&rel) else { continue };
            let (new_text, n) =
                rewrite_wikilinks(&text, old_stem, new_stem, old_path, new_path, prefix);
            if n == 0 {
                continue;
            }
            if vault.note_mtime(&rel) != mtime {
                skipped += 1;
                continue;
            }
            match vault.write_note_atomic(&rel, &new_text) {
                Ok(()) => changed_files += 1,
                Err(_) => skipped += 1,
            }
        }
        if changed_files > 0 {
            cont_log(&format!(
                "wiki-rewrite files={changed_files} skipped={skipped} {old_path}->{new_path}"
            ));
            self.status = format!(
                "Updated [[links]] in {changed_files} note(s){}",
                if skipped > 0 {
                    format!("; {skipped} changed on disk, left alone")
                } else {
                    String::new()
                }
            );
        }
    }

    /// Save pasted clipboard image bytes into `assets/`,
    /// returning the link as written from the open note.
    fn cont_save_pasted_image(&mut self, png: &[u8]) -> Option<String> {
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

    fn cont_copy_dropped_image(&mut self, path: &std::path::Path) -> Option<String> {
        let vault = self.vault.clone()?;
        match vault.copy_asset(path) {
            Ok(asset) => {
                self.image_tex_cache
                    .retain(|key, _| key.split_once('|').is_none_or(|(r, _)| r != asset));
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

    fn cont_pick_image_link(&mut self) -> Option<String> {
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
}

/// Clipboard image -> PNG in vault `assets/` (link from the
/// open note). None when the clipboard holds text (normal
/// paste wins) or no image.
fn paste_clipboard_image(app: &mut SutraApp) -> Option<String> {
    let mut clipboard = match arboard::Clipboard::new() {
        Ok(c) => c,
        Err(e) => {
            cont_log(&format!("paste-image clipboard error: {e}"));
            return None;
        }
    };
    if clipboard.get_text().is_ok_and(|t| !t.trim().is_empty()) {
        cont_log("paste-image skipped: clipboard has text");
        return None;
    }
    let img = match clipboard.get_image() {
        Ok(i) => i,
        Err(e) => {
            cont_log(&format!("paste-image no image: {e}"));
            return None;
        }
    };
    cont_log(&format!("paste-image {}x{}", img.width, img.height));
    let rgba = image::RgbaImage::from_raw(
        img.width as u32,
        img.height as u32,
        img.bytes.into_owned(),
    )?;
    let mut png: Vec<u8> = Vec::new();
    rgba.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .ok()?;
    app.cont_save_pasted_image(&png)
}

#[derive(Clone, Debug)]
enum WikiAction {
    Open(String),   // rel
    Create(String), // title
}

#[derive(Clone, Debug)]
struct MenuRow {
    icon: Option<Icon>,
    glyph: Option<&'static str>,
    label: String,
    hint: String,
}

fn menu_row_ui(ui: &mut egui::Ui, pal: &Palette, row: &MenuRow, selected: bool) -> egui::Response {
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, tokens::ROW_H), Sense::click());
    if selected || resp.hovered() {
        ui.painter().rect_filled(rect, tokens::RADIUS_CONTROL, pal.accent_bg);
    }
    let icon_rect = Rect::from_center_size(
        egui::pos2(rect.left() + tokens::S3 + tokens::ICON_SM / 2.0, rect.center().y),
        egui::vec2(tokens::ICON_SM, tokens::ICON_SM),
    );
    if let Some(icon) = row.icon {
        crate::icons::paint(ui.painter(), icon, icon_rect, pal.secondary);
    } else if let Some(glyph) = row.glyph {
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
    let label_x = rect.left() + tokens::S3 + tokens::ICON_SM + tokens::S2;
    ui.painter().text(
        egui::pos2(label_x, rect.center().y),
        egui::Align2::LEFT_CENTER,
        &row.label,
        tokens::TYPE_UI.font_id(),
        pal.text,
    );
    if !row.hint.is_empty() {
        ui.painter().text(
            egui::pos2(rect.right() - tokens::S3, rect.center().y),
            egui::Align2::RIGHT_CENTER,
            &row.hint,
            tokens::TYPE_CAPTION.font_id(),
            pal.meta,
        );
    }
    resp
}

fn popover(
    ctx: &egui::Context,
    pal: &Palette,
    id: &str,
    pos: egui::Pos2,
    width: f32,
    body: impl FnOnce(&mut egui::Ui, &Palette),
) -> Rect {
    let area = egui::Area::new(egui::Id::new(id))
        .order(egui::Order::Foreground)
        .fixed_pos(pos)
        .constrain_to(ctx.screen_rect())
        .show(ctx, |ui| {
            crate::popup::popup_frame(ui, &pal, egui::Margin::same(tokens::S1), |ui, pal| {
                    ui.set_width(width);
                    body(ui, pal);
                });
        });
    area.response.rect
}

impl SutraApp {
    fn cont_replace_range(
        &mut self,
        ctx: &egui::Context,
        range: Range<usize>,
        text: &str,
        cursor_off: usize,
        sel_len: usize,
    ) {
        let src: Vec<char> = self.cont.source.chars().collect();
        let lo = range.start.min(src.len());
        let hi = range.end.min(src.len()).max(lo);
        let mut new_source: String = src[..lo].iter().collect();
        new_source.push_str(text);
        new_source.extend(src[hi..].iter());
        let sel_start = lo + cursor_off;
        self.cont_apply(ctx, new_source, (sel_start + sel_len, sel_start), false);
        // Primary cursor at selection end, secondary at start
        // (forward selection) — cont_apply put primary first.
    }

    fn cont_insert_at_cursor(&mut self, ctx: &egui::Context, text: &str, src_cursor: usize) {
        self.cont_replace_range(ctx, src_cursor..src_cursor, text, text.chars().count(), 0);
    }

    fn cont_apply_slash(&mut self, ctx: &egui::Context, item: SlashItem, trigger: &Trigger) {
        let range = trigger.range.clone();
        // Block templates mid-line start on a fresh line.
        let src: Vec<char> = self.cont.source.chars().collect();
        let line_start = src[..range.start.min(src.len())]
            .iter()
            .rposition(|&c| c == '\n')
            .map(|i| i + 1)
            .unwrap_or(0);
        let mid_line = src[line_start..range.start.min(src.len())]
            .iter()
            .any(|c| !c.is_whitespace());
        let block_prefix = if mid_line { "\n" } else { "" };
        match item {
            SlashItem::Basic(kind) => {
                let (template, off, sel) = kind.template();
                let text = format!("{block_prefix}{template}");
                self.cont_replace_range(
                    ctx,
                    range,
                    &text,
                    block_prefix.len() + off,
                    sel,
                );
            }
            SlashItem::WebLink => {
                self.cont_replace_range(ctx, range, "[link text](https://)", 1, 9);
            }
            SlashItem::NewNote => {
                if self.vault.is_none() {
                    self.status = "Open a vault to create notes.".to_string();
                    self.cont_replace_range(ctx, range, "", 0, 0);
                    return;
                }
                let folder = self
                    .open_note
                    .as_deref()
                    .map(crate::note_meta::note_dir)
                    .unwrap_or("")
                    .to_string();
                let vault = self.vault.clone().unwrap();
                match vault.create_note(&folder, "Untitled") {
                    Ok(rel) => {
                        self.rescan_vault();
                        let stem = rel
                            .rsplit('/')
                            .next()
                            .unwrap_or(&rel)
                            .trim_end_matches(".md")
                            .to_string();
                        let text = format!("[[{stem}]]");
                        let n = text.chars().count();
                        self.cont_replace_range(ctx, range, &text, n, 0);
                        self.status = format!("Created {rel} — click the link to open it");
                        cont_log(&format!("slash-new-note {rel}"));
                    }
                    Err(e) => {
                        self.status = format!("Could not create note: {e}");
                        self.cont_replace_range(ctx, range, "", 0, 0);
                    }
                }
            }
            SlashItem::Image => match self.cont_pick_image_link() {
                Some(link) => {
                    let alt = link
                        .rsplit('/')
                        .next()
                        .unwrap_or("image")
                        .rsplit_once('.')
                        .map(|(stem, _)| stem)
                        .unwrap_or("image")
                        .to_string();
                    let text = format!("{block_prefix}![{alt}](<{link}>)");
                    let n = text.chars().count();
                    self.cont_replace_range(ctx, range, &text, n, 0);
                    self.status = "Image added to assets/".to_string();
                }
                None => {
                    // Picker cancelled: keep the typed
                    // `/image` text, dismiss the menu so it
                    // does not instantly reopen.
                    self.cont.dismissed = Some((MenuKind::Slash, range.start));
                }
            },
            SlashItem::LinkNote => {
                // Handled by stage switch in the caller.
            }
        }
        self.cont.menu = None;
        if !matches!(item, SlashItem::Image) || self.cont.dismissed.is_none() {
            self.cont.dismissed = None;
        }
    }

    fn cont_apply_wiki_link(&mut self, ctx: &egui::Context, title: &str, trigger: &Trigger) {
        // Duplicate stems get the path form so the link is
        // unambiguous; the display still shows the stem via
        // alias only when needed… plain [[path]] shows the
        // path, so use [[path|stem]].
        let notes = self.all_vault_notes();
        let stem_count = notes
            .iter()
            .filter(|(_, name)| name.eq_ignore_ascii_case(title))
            .count();
        let text = if stem_count > 1 {
            match self.resolve_wiki(title) {
                Some(rel) => {
                    let path = rel.trim_end_matches(".md");
                    format!("[[{path}|{title}]]")
                }
                None => format!("[[{title}]]"),
            }
        } else {
            format!("[[{title}]]")
        };
        let n = text.chars().count();
        self.cont_replace_range(ctx, trigger.range.clone(), &text, n, 0);
        self.cont.menu = None;
        self.cont.dismissed = None;
    }
}

impl SutraApp {
    /// The continuous editor surface. Returns heading
    /// (level, y) positions relative to the editor top for
    /// the outline, like the old block renderer did.
    pub fn continuous_editor(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        avail_h: f32,
    ) -> Vec<(u8, f32)> {
        let frame_t0 = Instant::now();
        self.cont.frame += 1;
        let ctx = ui.ctx().clone();
        let editor_id = egui::Id::new(EDITOR_ID);
        let origin_y = ui.cursor().top();

        // ---- sync state with the open document ----
        let key = self.cont_key();
        if self.cont.key != key {
            self.cont.key = key.clone();
            self.cont.undo.clear();
            self.cont.redo.clear();
            self.cont.menu = None;
            self.cont.dismissed = None;
            self.cont.link_prompt = None;
            self.cont.link_popup = None;
            self.cont.create_offer = None;
            self.cont.ever_focused = false;
            self.cont.body_snapshot = String::new(); // force resync below
        }
        if self.cont.body_snapshot != self.body_buf && !self.cont.composing {
            // External change (Source pane, reload, rename H1,
            // description frontmatter…): adopt it, keeping
            // the cursor where it was when only the prefix
            // moved.
            let (prefix, source) = split_prefix(&self.body_buf);
            let same_source = source == self.cont.source;
            self.cont.prefix = prefix;
            self.cont.source = source;
            self.cont.body_snapshot = self.body_buf.clone();
            self.cont.menu = None;
            let cursor = if same_source {
                self.cont_cursor_src(&ctx)
            } else {
                0
            };
            self.cont_rebuild(&ctx, cursor, cursor);
            cont_log("resync-external");
        }

        // ---- IME composing state (suppress sync/menus) ----
        {
            let events = ctx.input(|i| i.events.clone());
            let (composing, suppress, cleaned) =
                ime_guard(self.cont.composing, &events);
            self.cont.composing = composing;
            self.cont.ime_suppress_frame = suppress;
            if suppress {
                ctx.input_mut(|i| i.events = cleaned);
            }
        }
        let ime_busy = self.cont.composing || self.cont.ime_suppress_frame;

        let focused = ctx.memory(|m| m.focused()) == Some(editor_id);
        if focused {
            self.cont.ever_focused = true;
        }
        let (disp_primary, disp_secondary) = egui::text_edit::TextEditState::load(&ctx, editor_id)
            .and_then(|s| s.cursor.char_range())
            .map(|r| (r.primary.index, r.secondary.index))
            .unwrap_or((0, 0));
        let map = &self.cont.disp.map;
        let src_primary = map[disp_primary.min(map.len() - 1)];
        let src_secondary = map[disp_secondary.min(map.len() - 1)];
        let (src_lo, src_hi) = (
            src_primary.min(src_secondary),
            src_primary.max(src_secondary),
        );
        let prev_cursor_line = self.cont.disp.cursor_line;

        // ---- QA hooks (once) ----
        if !self.cont.qa_done {
            self.cont.qa_done = true;
            if let Ok(n) = std::env::var("SUTRA_FOLD_HEADING") {
                if let Ok(n) = n.parse::<usize>() {
                    if let Some(h) = self.cont.disp.headings.get(n) {
                        let k = h.key.clone();
                        self.cont
                            .folded_by_key
                            .entry(self.cont.key.clone())
                            .or_default()
                            .insert(k);
                        self.cont_rebuild(&ctx, src_primary, src_secondary);
                    }
                }
            }
            if let Ok(v) = std::env::var("SUTRA_CONT_CURSOR") {
                if let Ok(n) = v.parse::<usize>() {
                    self.cont_rebuild(&ctx, n, n);
                    ctx.memory_mut(|m| m.request_focus(editor_id));
                }
            }
            if let Ok(v) = std::env::var("SUTRA_CONT_SELECT") {
                let mut it = v.split(',');
                if let (Some(lo), Some(hi)) = (
                    it.next().and_then(|a| a.trim().parse::<usize>().ok()),
                    it.next().and_then(|a| a.trim().parse::<usize>().ok()),
                ) {
                    self.cont_rebuild(&ctx, hi, lo);
                    ctx.memory_mut(|m| m.request_focus(editor_id));
                }
            }
        }

        // ---- menu detection ----
        let slash_trig = if src_lo == src_hi && !ime_busy {
            slash_trigger(&self.cont.source, src_primary)
        } else {
            None
        };
        let wiki_trig = if src_lo == src_hi && slash_trig.is_none() && !ime_busy {
            wiki_trigger(&self.cont.source, src_primary)
        } else {
            None
        };
        let active_trig: Option<(MenuKind, Trigger)> = match (&slash_trig, &wiki_trig) {
            (Some(t), _) => Some((MenuKind::Slash, t.clone())),
            (None, Some(t)) => Some((MenuKind::Wiki, t.clone())),
            _ => None,
        };
        match &active_trig {
            Some((kind, trig)) => {
                let dismissed = self.cont.dismissed == Some((*kind, trig.range.start));
                if dismissed {
                    self.cont.menu = None;
                } else {
                    let need_new = match &self.cont.menu {
                        Some(m) => m.kind != *kind || m.anchor != trig.range.start,
                        None => true,
                    };
                    if need_new {
                        self.cont.menu = Some(MenuState {
                            kind: *kind,
                            notes_stage: false,
                            notes_filter: String::new(),
                            sel: 0,
                            anchor: trig.range.start,
                            query_seen: trig.query.clone(),
                        });
                    } else if let Some(m) = &mut self.cont.menu {
                        if m.query_seen != trig.query {
                            m.query_seen = trig.query.clone();
                            m.sel = 0;
                        }
                    }
                }
            }
            None => {
                self.cont.menu = None;
                self.cont.dismissed = None;
            }
        }

        // Menu rows for this frame.
        let menu_rows: Vec<MenuRow> = match (&self.cont.menu, &active_trig) {
            (Some(m), Some((_, trig))) if m.kind == MenuKind::Slash && !m.notes_stage => {
                all_slash_items()
                    .into_iter()
                    .filter(|item| {
                        filter_match(
                            &trig.query,
                            &format!("{} {}", item.label(), item.keywords()),
                        )
                    })
                    .map(|item| MenuRow {
                        icon: item.icon(),
                        glyph: item.glyph(),
                        label: item.label().to_string(),
                        hint: item.hint().to_string(),
                    })
                    .collect()
            }
            (Some(m), Some(_)) if m.kind == MenuKind::Slash && m.notes_stage => self
                .all_vault_notes()
                .into_iter()
                .filter(|(rel, _)| self.open_note.as_deref() != Some(rel.as_str()))
                .filter(|(rel, title)| {
                    filter_match(&m.notes_filter, &format!("{title} {rel}"))
                })
                .take(50)
                .map(|(rel, title)| MenuRow {
                    icon: Some(Icon::Page),
                    glyph: None,
                    label: title,
                    hint: rel
                        .rsplit_once('/')
                        .map(|(d, _)| d.to_string())
                        .unwrap_or_default(),
                })
                .collect(),
            (Some(m), Some((_, trig))) if m.kind == MenuKind::Wiki => {
                let mut rows: Vec<MenuRow> = self
                    .all_vault_notes()
                    .into_iter()
                    .filter(|(rel, title)| {
                        filter_match(&trig.query, &format!("{title} {rel}"))
                    })
                    .take(50)
                    .map(|(rel, title)| MenuRow {
                        icon: Some(Icon::Page),
                        glyph: None,
                        label: title,
                        hint: rel
                            .rsplit_once('/')
                            .map(|(d, _)| d.to_string())
                            .unwrap_or_default(),
                    })
                    .collect();
                let q = trig.query.trim();
                if !q.is_empty()
                    && self.resolve_wiki(q).is_none()
                {
                    rows.push(MenuRow {
                        icon: Some(Icon::Plus),
                        glyph: None,
                        label: format!("Create [[{q}]]"),
                        hint: "new note".to_string(),
                    });
                }
                rows
            }
            _ => Vec::new(),
        };
        if let Some(m) = &mut self.cont.menu {
            if !menu_rows.is_empty() {
                m.sel = m.sel.min(menu_rows.len() - 1);
            }
        }

        // ---- keyboard intercepts (before the TextEdit) ----
        let mut edited = false;
        if (focused || self.cont.menu.is_some())
            && !ime_busy
            && self.cont.link_prompt.is_none()
            && !self.cont.link_popup.as_ref().is_some_and(|p| p.editing)
        {
            edited = self.cont_handle_keys(
                &ctx,
                src_primary,
                src_lo,
                src_hi,
                &active_trig,
                &menu_rows,
            );
        }

        // Symbols never show (Polish Part 1), so the display
        // no longer depends on the cursor line — except a
        // table row being edited raw. Rebuild only when the
        // cursor enters/leaves a table row, and snap a
        // collapsed cursor out of hidden markers. Same
        // frame, before rendering: no flicker frame.
        if !edited && !ime_busy && focused {
            let cursor_line = line_of(&self.cont.source, src_primary);
            let table_lines: Vec<usize> =
                self.cont.disp.table_rows.iter().map(|t| t.src_line).collect();
            let table_flip = cursor_line != self.cont.disp.cursor_line
                && (table_lines.contains(&cursor_line)
                    || table_lines.contains(&self.cont.disp.cursor_line));
            let snapped = if src_lo == src_hi {
                snap_cursor(&self.cont.disp, src_primary)
            } else {
                src_primary
            };
            if table_flip || snapped != src_primary {
                self.cont_rebuild(&ctx, snapped, snapped);
            } else if cursor_line != self.cont.disp.cursor_line {
                // Keep cursor_line current without a rebuild:
                // checkbox/image overlays no longer key off it,
                // only the table raw row does (handled above).
                let mut disp = (*self.cont.disp).clone();
                disp.cursor_line = cursor_line;
                self.cont.disp = Arc::new(disp);
            }
        }

        // ---- the one text surface ----
        let text_w = (ui.available_width() - tokens::BLOCK_FOLD_SLOT).max(80.0);
        let disp = self.cont.disp.clone();
        let pal_copy = *pal;
        let dark = self.dark;
        let cache_key = (self.cont.gen, text_w.to_bits(), dark);
        let cached_job = match &self.cont.job_cache {
            Some((g, w, d, job)) if (*g, *w, *d) == cache_key => Some(job.clone()),
            _ => None,
        };
        // Whole-line image rows size to the image aspect
        // (max column width) + caption below, once the
        // texture size is known; before that the base
        // 168px row holds the place.
        let mut image_boosts: Vec<(Range<usize>, f32)> = Vec::new();
        for img in &disp.images {
            if !img.whole {
                continue;
            }
            let resolved = crate::note_meta::resolve_vault_link(
                self.open_note.as_deref(),
                &img.dest,
            );
            if let Some((_, size)) =
                resolved.and_then(|rel| self.image_texture(&rel, (1360, 720)))
            {
                let (_, _, total, _) = whole_image_geometry(
                    size,
                    text_w,
                    !img.caption.trim().is_empty(),
                    self.cont.img_preview_w(img),
                    img.align,
                );
                image_boosts.push((img.disp.clone(), total - IMAGE_ROW_H));
            }
        }
        let mut layouter = |ui: &egui::Ui, text: &str, wrap: f32| {
            layout_galley(
                ui,
                text,
                &disp,
                &pal_copy,
                wrap,
                cached_job.as_deref(),
                &image_boosts,
            )
        };
        let rows = ((avail_h / tokens::TYPE_BODY.line_height).ceil() as usize).max(4);
        let mut output = None;
        egui::Frame::none()
            .inner_margin(egui::Margin {
                left: tokens::BLOCK_FOLD_SLOT,
                right: 0.0,
                top: 0.0,
                bottom: 0.0,
            })
            .show(ui, |ui| {
                // egui paints its cursor at full row height
                // (image-row tall beside images); hide it and
                // paint our own 1.5px / 1.2x-font cursor
                // below. Scoped to this editor ui only.
                ui.visuals_mut().text_cursor.stroke =
                    Stroke::new(1.5, egui::Color32::TRANSPARENT);
                let out = egui::TextEdit::multiline(&mut self.cont.disp_text)
                    .id(editor_id)
                    // Tab/Shift+Tab indent here; without the
                    // focus lock egui's begin_pass marks the
                    // key as focus traversal and end_pass
                    // steals focus after our handler runs
                    // (the v0.1.4 Shift+Tab failure).
                    .lock_focus(true)
                    .layouter(&mut layouter)
                    .frame(false)
                    .margin(egui::Margin::ZERO)
                    .hint_text("Start writing…  / for menu, [[ to link a note")
                    .desired_width(text_w)
                    .desired_rows(rows)
                    .show(ui);
                output = Some(out);
            });
        let out = output.expect("editor output");
        // Keep Tab/Escape/arrows in the editor: egui's
        // begin_pass otherwise turns Escape into focus loss
        // (menu Esc never reached our handler) and Tab into
        // focus traversal. TextEdit resets the filter during
        // show(), so set ours after it, for the next frame.
        if ctx.memory(|m| m.focused()) == Some(editor_id) {
            ctx.memory_mut(|m| {
                m.set_focus_lock_filter(
                    editor_id,
                    egui::EventFilter {
                        tab: true,
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        escape: true,
                    },
                )
            });
        }
        // Populate the layout-job cache for idle frames.
        if self.cont.job_cache.as_ref().map(|(g, w, d, _)| (*g, *w, *d)) != Some(cache_key) {
            let job = layout_job(&self.cont.disp.text, &self.cont.disp.styles, pal, text_w);
            self.cont.job_cache = Some((cache_key.0, cache_key.1, cache_key.2, Arc::new(job)));
        }
        let galley = out.galley.clone();
        let galley_pos = out.galley_pos;
        let editor_rect = out.response.rect;

        // ---- sync display edits back to source ----
        if !self.cont.composing && self.cont.disp_text != self.cont.disp.text {
            let cleaned = self.cont.disp_text.replace('\r', "");
            let (p, s) = egui::text_edit::TextEditState::load(&ctx, editor_id)
                .and_then(|st| st.cursor.char_range())
                .map(|r| (r.primary.index, r.secondary.index))
                .unwrap_or((0, 0));
            let (new_source, src_cur) =
                apply_display_edit(&self.cont.source, &self.cont.disp, &cleaned, p);
            let (_, src_sec) =
                apply_display_edit(&self.cont.source, &self.cont.disp, &cleaned, s);
            if new_source != self.cont.source {
                cont_log(&format!(
                    "edit src_cursor={src_cur} line={}",
                    line_of(&new_source, src_cur)
                ));
                self.cont_apply(&ctx, new_source, (src_cur, src_sec), true);
            } else {
                self.cont_rebuild(&ctx, src_cur, src_sec);
            }
            ctx.request_repaint();
        }

        if !self.cont.composing && self.cont.ever_focused {
            // A click may have landed in a table row (raw
            // cells) or a hidden marker (snap): one more
            // frame applies it before the user types.
            let now_src = self.cont_cursor_src(&ctx);
            let now_line = line_of(&self.cont.source, now_src);
            let table_flip = now_line != self.cont.disp.cursor_line
                && self
                    .cont
                    .disp
                    .table_rows
                    .iter()
                    .any(|t| t.src_line == now_line || t.src_line == self.cont.disp.cursor_line);
            if table_flip || snap_cursor(&self.cont.disp, now_src) != now_src {
                ctx.request_repaint();
            }
        }

        // ---- dropped image files ----
        let mut dropped: Vec<std::path::PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        // QA hook: SUTRA_QA_DROP_IMAGE=<path>[,<path>…]
        // feeds the same drop path once (synthetic OS drops
        // are not available under Xvfb).
        if !self.cont.drop_qa_done {
            self.cont.drop_qa_done = true;
            if let Ok(v) = std::env::var("SUTRA_QA_DROP_IMAGE") {
                dropped.extend(v.split(',').filter(|p| !p.is_empty()).map(std::path::PathBuf::from));
            }
        }
        if !dropped.is_empty() && self.vault.is_some() {
            let mut inserts = Vec::new();
            for path in &dropped {
                if let Some(link) = self.cont_copy_dropped_image(path) {
                    let alt = path
                        .file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "image".to_string());
                    inserts.push(format!("![{alt}](<{link}>)"));
                }
            }
            if !inserts.is_empty() {
                let cursor = self.cont_cursor_src(&ctx);
                let text = inserts.join("\n");
                self.cont_insert_at_cursor(&ctx, &text, cursor);
                self.status = "Image added to assets/".to_string();
                cont_log("drop-image");
            }
        }
        if !ctx.input(|i| i.raw.hovered_files.is_empty()) {
            crate::components::paint_focus_glow(
                ui.painter(),
                editor_rect.expand(tokens::S1),
                tokens::RADIUS_CONTROL,
                pal.accent,
            );
            crate::components::paint_focus_wash(
                ui.painter(),
                editor_rect.expand(tokens::S1),
                tokens::RADIUS_CONTROL,
                pal.accent,
            );
            ui.painter().text(
                editor_rect.left_top() + egui::vec2(tokens::S2, tokens::S2),
                egui::Align2::LEFT_TOP,
                "Drop image to add it to assets/",
                tokens::TYPE_UI.font_id(),
                pal.accent,
            );
        }

        // ---- own text cursor ----
        // 1.5px wide, 1.2x the font size at the cursor,
        // centred vertically in the row — correct in
        // headings, lists, tables, code and beside inline
        // images (never image-sized). Gentle fade blink;
        // solid while typing.
        if ctx.memory(|m| m.focused()) == Some(editor_id) && !self.cont.composing {
            if let Some(range) = egui::text_edit::TextEditState::load(&ctx, editor_id)
                .and_then(|st| st.cursor.char_range())
            {
                if range.primary.index == range.secondary.index {
                    let idx = range.primary.index;
                    if let Some(rect) = char_rect(&galley, galley_pos, idx) {
                        let styles = &self.cont.disp.styles;
                        let disp_chars: Vec<char> =
                            self.cont.disp.text.chars().collect();
                        // At a line end the next char is the
                        // newline (body style); the cursor
                        // belongs to the line it ends, so take
                        // the previous char's font there.
                        let sty_idx = if idx >= disp_chars.len()
                            || disp_chars.get(idx) == Some(&'\n')
                        {
                            idx.saturating_sub(1)
                        } else {
                            idx
                        };
                        let sty = styles.get(sty_idx).copied().unwrap_or_default();
                        let font_size = style_font(sty).size;
                        let h = cursor_height(font_size);
                        // Beside a whole-line image the cursor
                        // sits at the top of the row, 1.2x the
                        // body font — never image-stretched.
                        let cy = if sty.image_line {
                            rect.top() + tokens::TYPE_BODY.line_height / 2.0
                        } else {
                            rect.center().y
                        };
                        let typing = self
                            .cont
                            .last_typing_push
                            .is_some_and(|t| t.elapsed().as_secs_f32() < 0.7);
                        let alpha = if typing {
                            1.0
                        } else {
                            let t = ctx.input(|i| i.time) as f32;
                            0.55 + 0.45 * (t * std::f32::consts::TAU / 1.4).cos()
                        };
                        let color = pal.text.gamma_multiply(alpha.clamp(0.1, 1.0));
                        crate::components::paint_bar(
                            ui.painter(),
                            Rect::from_min_size(
                                egui::pos2(rect.left() - 0.75, cy - h / 2.0),
                                egui::vec2(1.5, h),
                            ),
                            color,
                        );
                        ctx.request_repaint_after(std::time::Duration::from_millis(50));
                    }
                }
            }
        }

        // ---- overlays ----
        self.cont_overlays(
            ui,
            pal,
            &galley,
            galley_pos,
            text_w,
            prev_cursor_line,
            src_primary,
            src_lo,
            src_hi,
            &active_trig,
            &menu_rows,
        );

        // Heading positions for the outline.
        let mut positions = Vec::new();
        for h in &self.cont.disp.headings {
            if h.level <= 3 {
                if let Some(rect) = char_rect(&galley, galley_pos, h.disp_char) {
                    positions.push((h.level, rect.top() - origin_y));
                }
            }
        }

        if std::env::var("SUTRA_CONT_PERF").is_ok() && self.cont.frame % 30 == 0 {
            cont_log(&format!(
                "frame_ms={:.2}",
                frame_t0.elapsed().as_secs_f64() * 1000.0
            ));
        }
        positions
    }

    fn cont_cursor_src(&self, ctx: &egui::Context) -> usize {
        let disp = egui::text_edit::TextEditState::load(ctx, egui::Id::new(EDITOR_ID))
            .and_then(|s| s.cursor.char_range())
            .map(|r| r.primary.index)
            .unwrap_or(0);
        self.cont.disp.map[disp.min(self.cont.disp.map.len() - 1)]
    }
}

impl SutraApp {
    /// Keyboard handling that must win over the TextEdit:
    /// menus, undo/redo, source-level copy/cut, list Enter,
    /// Tab indent, marker-strip Backspace, Ctrl+B/I, image
    /// paste. Returns true when the source was edited.
    fn cont_handle_keys(
        &mut self,
        ctx: &egui::Context,
        src_primary: usize,
        src_lo: usize,
        src_hi: usize,
        active_trig: &Option<(MenuKind, Trigger)>,
        menu_rows: &[MenuRow],
    ) -> bool {
        let mut edited = self.cont_handle_keys_inner(
            ctx,
            src_primary,
            src_lo,
            src_hi,
            active_trig,
            menu_rows,
        );
        // Polish Part 1: every remaining text-mutating event
        // is applied to the source here, before the TextEdit
        // sees it. The TextEdit buffer therefore always
        // equals the display buffer, so its layouter never
        // falls back to the plain layout that shook the page
        // for one frame on every keystroke (the bullet-add
        // shake: list indent/block gaps/image heights all
        // vanished for that frame).
        if self.cont.link_prompt.is_none()
            && !self.cont.link_popup.as_ref().is_some_and(|p| p.editing)
            && !self
                .cont
                .menu
                .as_ref()
                .is_some_and(|m| m.notes_stage)
        {
            edited |= self.cont_intercept_text(ctx);
        }
        edited
    }

    fn cont_selection_src(&self, ctx: &egui::Context) -> (usize, usize, usize) {
        let (p, s) = egui::text_edit::TextEditState::load(ctx, egui::Id::new(EDITOR_ID))
            .and_then(|st| st.cursor.char_range())
            .map(|r| (r.primary.index, r.secondary.index))
            .unwrap_or((0, 0));
        let map = &self.cont.disp.map;
        let primary = map[p.min(map.len() - 1)];
        let secondary = map[s.min(map.len() - 1)];
        (primary, primary.min(secondary), primary.max(secondary))
    }

    fn cont_replace_selection(
        &mut self,
        ctx: &egui::Context,
        text: &str,
        typing: bool,
    ) {
        let (_, lo, hi) = self.cont_selection_src(ctx);
        let chars: Vec<char> = self.cont.source.chars().collect();
        let mut out: String = chars[..lo.min(chars.len())].iter().collect();
        out.push_str(text);
        out.extend(chars[hi.min(chars.len())..].iter());
        let cursor = lo + text.chars().count();
        self.cont_apply(ctx, out, (cursor, cursor), typing);
    }

    fn cont_enter(&mut self, ctx: &egui::Context) {
        let (primary, lo, hi) = self.cont_selection_src(ctx);
        // Enter at a heading's content start puts an empty
        // paragraph above; the heading itself stays intact.
        if lo == hi && strip_marker_at(&self.cont.source, primary).is_some() {
            let chars: Vec<char> = self.cont.source.chars().collect();
            let line_start = chars[..primary.min(chars.len())]
                .iter()
                .rposition(|&c| c == '\n')
                .map(|i| i + 1)
                .unwrap_or(0);
            let line: String = chars[line_start..].iter().take_while(|&&c| c != '\n').collect();
            if heading_level(line.trim_start()).is_some() {
                let mut out: String = chars[..line_start].iter().collect();
                out.push('\n');
                out.extend(chars[line_start..].iter());
                self.cont_apply(ctx, out, (primary + 1, primary + 1), false);
                return;
            }
        }
        self.cont_replace_selection(ctx, "\n", false);
    }

    fn cont_delete_range(&mut self, ctx: &egui::Context, range: Range<usize>, cursor: usize) {
        let chars: Vec<char> = self.cont.source.chars().collect();
        let mut out: String = chars[..range.start.min(chars.len())].iter().collect();
        out.extend(chars[range.end.min(chars.len())..].iter());
        self.cont_apply(ctx, out, (cursor, cursor), true);
    }

    fn cont_backspace(&mut self, ctx: &egui::Context) {
        let (primary, lo, hi) = self.cont_selection_src(ctx);
        if lo != hi {
            self.cont_delete_range(ctx, lo..hi, lo);
            return;
        }
        if let Some((new_source, cursor)) = strip_marker_at(&self.cont.source, primary) {
            self.cont_apply(ctx, new_source, (cursor, cursor), true);
            return;
        }
        let source = self.cont.source.clone();
        let chars: Vec<char> = source.chars().collect();
        let line = line_of(&source, primary);
        if self.cont.disp.table_rows.iter().any(|t| t.src_line == line) {
            if primary > 0 {
                let start = prev_cluster_start(&chars, primary);
                self.cont_delete_range(ctx, start..primary, start);
            }
            return;
        }
        let disp = self.cont.disp.clone();
        let mut disp_cursor = disp.rev[primary.min(disp.rev.len() - 1)];
        let disp_chars: Vec<char> = disp.text.chars().collect();
        if disp_cursor == 0 {
            return;
        }
        // Backspace at a link pill's name start deletes the
        // character before the pill, not its markup.
        if disp.styles.get(disp_cursor - 1).is_some_and(|s| s.link_icon) {
            if disp_cursor < 2 {
                return;
            }
            disp_cursor -= 1;
        }
        let prev_sty = disp.styles.get(disp_cursor - 1).copied().unwrap_or_default();
        if prev_sty.inline_image || prev_sty.image_line {
            if let Some(img) = disp
                .images
                .iter()
                .find(|i| disp_cursor - 1 >= i.disp.start && disp_cursor - 1 < i.disp.end)
                .cloned()
            {
                if img.whole {
                    let (range, cursor) = whole_line_delete_range(&source, img.src.clone());
                    self.cont_delete_range(ctx, range, cursor);
                } else {
                    let cursor = img.src.start;
                    self.cont_delete_range(ctx, img.src.clone(), cursor);
                }
                return;
            }
        }
        if prev_sty.divider {
            let src_idx = disp.map[disp_cursor - 1];
            let (range, cursor) = whole_line_delete_range(&source, src_idx..src_idx + 1);
            self.cont_delete_range(ctx, range, cursor);
            return;
        }
        if disp_chars[disp_cursor - 1] == '\n' {
            let src_nl = disp.map[disp_cursor - 1];
            // Never merge code into its fence line.
            let prev_line_start = chars[..src_nl]
                .iter()
                .rposition(|&c| c == '\n')
                .map(|i| i + 1)
                .unwrap_or(0);
            let prev_line: String =
                chars[prev_line_start..src_nl].iter().collect();
            if prev_line.trim_start().starts_with("```")
                || prev_line.trim_start().starts_with("~~~")
            {
                return;
            }
            self.cont_delete_range(ctx, src_nl..src_nl + 1, src_nl);
            return;
        }
        let src_idx = disp.map[disp_cursor - 1];
        let end = (src_idx + 1).min(chars.len());
        let start = prev_cluster_start(&chars, end);
        self.cont_delete_range(ctx, start..end, start);
    }

    fn cont_delete_forward(&mut self, ctx: &egui::Context) {
        let (primary, lo, hi) = self.cont_selection_src(ctx);
        if lo != hi {
            self.cont_delete_range(ctx, lo..hi, lo);
            return;
        }
        let source = self.cont.source.clone();
        let chars: Vec<char> = source.chars().collect();
        let line = line_of(&source, primary);
        if self.cont.disp.table_rows.iter().any(|t| t.src_line == line) {
            if primary < chars.len() {
                let end = next_cluster_end(&chars, primary);
                self.cont_delete_range(ctx, primary..end, primary);
            }
            return;
        }
        let disp = self.cont.disp.clone();
        let disp_cursor = disp.rev[primary.min(disp.rev.len() - 1)];
        let disp_chars: Vec<char> = disp.text.chars().collect();
        if disp_cursor >= disp_chars.len() {
            return;
        }
        let next_sty = disp.styles.get(disp_cursor).copied().unwrap_or_default();
        if next_sty.link_icon {
            if let Some(link) = disp
                .links
                .iter()
                .find(|l| l.disp.start == disp_cursor)
                .cloned()
            {
                let cursor = link.src.start;
                self.cont_delete_range(ctx, link.src.clone(), cursor);
                return;
            }
        }
        if next_sty.inline_image || next_sty.image_line {
            if let Some(img) = disp
                .images
                .iter()
                .find(|i| disp_cursor >= i.disp.start && disp_cursor < i.disp.end)
                .cloned()
            {
                if img.whole {
                    let (range, cursor) = whole_line_delete_range(&source, img.src.clone());
                    self.cont_delete_range(ctx, range, cursor);
                } else {
                    let cursor = img.src.start;
                    self.cont_delete_range(ctx, img.src.clone(), cursor);
                }
                return;
            }
        }
        if next_sty.divider {
            let src_idx = disp.map[disp_cursor];
            let (range, cursor) = whole_line_delete_range(&source, src_idx..src_idx + 1);
            self.cont_delete_range(ctx, range, cursor);
            return;
        }
        if disp_chars[disp_cursor] == '\n' {
            // Join the next line, stripping its marker so its
            // text merges as text (Notion behaviour).
            let src_nl = disp.map[disp_cursor];
            let next_start = src_nl + 1;
            let next_line: String =
                chars[next_start.min(chars.len())..].iter().take_while(|&&c| c != '\n').collect();
            let marker = line_marker_len(&next_line).unwrap_or(0);
            self.cont_delete_range(ctx, src_nl..next_start + marker, primary);
            return;
        }
        let src_idx = disp.map[disp_cursor];
        let end = next_cluster_end(&chars, src_idx);
        self.cont_delete_range(ctx, src_idx..end, primary);
    }

    fn cont_word_delete(&mut self, ctx: &egui::Context, left: bool) {
        let (primary, lo, hi) = self.cont_selection_src(ctx);
        if lo != hi {
            self.cont_delete_range(ctx, lo..hi, lo);
            return;
        }
        let disp = self.cont.disp.clone();
        let disp_cursor = disp.rev[primary.min(disp.rev.len() - 1)];
        let range = if left {
            word_range_left(&disp.text, disp_cursor)
        } else {
            word_range_right(&disp.text, disp_cursor)
        };
        if range.is_empty() {
            // At a line edge, word-delete joins lines.
            if left {
                self.cont_backspace(ctx);
            } else {
                self.cont_delete_forward(ctx);
            }
            return;
        }
        let mut src_a = disp.map[range.start.min(disp.map.len() - 1)];
        let mut src_b = disp.map[range.end.min(disp.map.len() - 1)];
        // Never leave half a link/image markup behind.
        for link in &disp.links {
            if src_a < link.src.end && src_b > link.src.start {
                src_a = src_a.min(link.src.start);
                src_b = src_b.max(link.src.end);
            }
        }
        for img in &disp.images {
            if src_a < img.src.end && src_b > img.src.start {
                src_a = src_a.min(img.src.start);
                src_b = src_b.max(img.src.end);
            }
        }
        let cursor = if left { src_a } else { primary.min(src_a) };
        self.cont_delete_range(ctx, src_a..src_b, cursor);
    }

    /// Apply Text/Paste/Enter/Backspace/Delete events to the
    /// source and consume them, so the TextEdit never mutates
    /// its buffer (see the shake note in cont_handle_keys).
    fn cont_intercept_text(&mut self, ctx: &egui::Context) -> bool {
        let events = ctx.input(|i| i.events.clone());
        let mut consumed: Vec<usize> = Vec::new();
        let mut edited = false;
        let mut entered = false;
        for (idx, event) in events.iter().enumerate() {
            match event {
                egui::Event::Text(t) => {
                    if t == "\n" || t == "\r" {
                        if !entered {
                            self.cont_enter(ctx);
                            edited = true;
                        }
                        entered = false;
                        consumed.push(idx);
                    } else if t == "\t" {
                        consumed.push(idx);
                    } else {
                        let clean: String =
                            t.chars().filter(|c| !c.is_control()).collect();
                        if !clean.is_empty() {
                            self.cont_replace_selection(ctx, &clean, true);
                            edited = true;
                        }
                        consumed.push(idx);
                    }
                }
                egui::Event::Paste(t) => {
                    let clean = t.replace("\r\n", "\n").replace('\r', "\n");
                    if !clean.is_empty() {
                        self.cont_replace_selection(ctx, &clean, false);
                        edited = true;
                    }
                    consumed.push(idx);
                }
                egui::Event::Key { key, pressed: true, modifiers, .. } => {
                    match key {
                        egui::Key::Enter => {
                            self.cont_enter(ctx);
                            edited = true;
                            entered = true;
                            consumed.push(idx);
                        }
                        egui::Key::Backspace => {
                            if modifiers.ctrl || modifiers.command || modifiers.alt {
                                self.cont_word_delete(ctx, true);
                            } else {
                                self.cont_backspace(ctx);
                            }
                            edited = true;
                            consumed.push(idx);
                        }
                        egui::Key::Delete => {
                            if modifiers.ctrl || modifiers.command || modifiers.alt {
                                self.cont_word_delete(ctx, false);
                            } else {
                                self.cont_delete_forward(ctx);
                            }
                            edited = true;
                            consumed.push(idx);
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        if !consumed.is_empty() {
            let mut n = 0usize;
            ctx.input_mut(|i| {
                i.events.retain(|_| {
                    let keep = !consumed.contains(&n);
                    n += 1;
                    keep
                });
            });
        }
        edited
    }

    fn cont_handle_keys_inner(
        &mut self,
        ctx: &egui::Context,
        src_primary: usize,
        src_lo: usize,
        src_hi: usize,
        active_trig: &Option<(MenuKind, Trigger)>,
        menu_rows: &[MenuRow],
    ) -> bool {
        // --- menu keys ---
        if self.cont.menu.is_some() {
            // Notes-stage filter chars are captured from Text
            // events before they are consumed below.
            if self.cont.menu.as_ref().is_some_and(|m| m.notes_stage) {
                let texts: Vec<String> = ctx.input(|i| {
                    i.events
                        .iter()
                        .filter_map(|e| match e {
                            egui::Event::Text(t) => Some(t.clone()),
                            _ => None,
                        })
                        .collect()
                });
                if !texts.is_empty() {
                    if let Some(m) = &mut self.cont.menu {
                        for t in texts {
                            m.notes_filter.push_str(&t);
                        }
                        m.sel = 0;
                    }
                }
            }
            let mut action: Option<&str> = None;
            ctx.input_mut(|i| {
                i.events.retain(|e| match e {
                    egui::Event::Key { key, pressed: true, modifiers, .. }
                        if modifiers.is_none() || modifiers.shift =>
                    {
                        match key {
                            egui::Key::ArrowDown => {
                                action = Some("down");
                                false
                            }
                            egui::Key::ArrowUp => {
                                action = Some("up");
                                false
                            }
                            egui::Key::Enter => {
                                action = Some("enter");
                                false
                            }
                            egui::Key::Tab if modifiers.shift => {
                                action = Some("up");
                                false
                            }
                            egui::Key::Tab => {
                                action = Some("enter");
                                false
                            }
                            egui::Key::Escape => {
                                action = Some("esc");
                                false
                            }
                            egui::Key::Backspace
                                if self
                                    .cont
                                    .menu
                                    .as_ref()
                                    .is_some_and(|m| m.notes_stage) =>
                            {
                                action = Some("notes-backspace");
                                false
                            }
                            _ => true,
                        }
                    }
                    egui::Event::Text(t)
                        if self.cont.menu.as_ref().is_some_and(|m| m.notes_stage)
                            || t == "\n" || t == "\r" =>
                    {
                        if t != "\n" && t != "\r" {
                            action = Some("notes-text");
                        }
                        false
                    }
                    _ => true,
                });
            });
            match action {
                Some("down") => {
                    if let Some(m) = &mut self.cont.menu {
                        if !menu_rows.is_empty() {
                            m.sel = (m.sel + 1).min(menu_rows.len() - 1);
                        }
                    }
                    return false;
                }
                Some("up") => {
                    if let Some(m) = &mut self.cont.menu {
                        m.sel = m.sel.saturating_sub(1);
                    }
                    return false;
                }
                Some("esc") => {
                    if let Some(m) = &self.cont.menu {
                        if m.notes_stage {
                            if let Some(m2) = &mut self.cont.menu {
                                m2.notes_stage = false;
                                m2.notes_filter.clear();
                                m2.sel = 0;
                            }
                            // egui clears focus on Escape at
                            // frame start; take it back.
                            ctx.memory_mut(|m| m.request_focus(egui::Id::new(EDITOR_ID)));
                            return false;
                        }
                        self.cont.dismissed = Some((m.kind, m.anchor));
                    }
                    self.cont.menu = None;
                    ctx.memory_mut(|m| m.request_focus(egui::Id::new(EDITOR_ID)));
                    return false;
                }
                Some("enter") => {
                    if let Some((_, trig)) = active_trig {
                        let sel = self.cont.menu.as_ref().map(|m| m.sel).unwrap_or(0);
                        return self.cont_menu_choose(ctx, sel, trig, menu_rows);
                    }
                    return false;
                }
                Some("notes-backspace") => {
                    if let Some(m) = &mut self.cont.menu {
                        m.notes_filter.pop();
                        m.sel = 0;
                    }
                    return false;
                }
                _ => {}
            }
        }

        // --- copy / cut at source level ---
        let mut clip_action: Option<&str> = None;
        let mut undo_action: Option<bool> = None; // Some(redo)
        let mut format_action: Option<&str> = None;
        ctx.input_mut(|i| {
            i.events.retain(|e| match e {
                egui::Event::Copy => {
                    clip_action = Some("copy");
                    false
                }
                egui::Event::Cut => {
                    clip_action = Some("cut");
                    false
                }
                egui::Event::Key { key, pressed: true, modifiers, .. }
                    if modifiers.ctrl || modifiers.command =>
                {
                    match key {
                        egui::Key::Z if modifiers.shift => {
                            undo_action = Some(true);
                            false
                        }
                        egui::Key::Z => {
                            undo_action = Some(false);
                            false
                        }
                        egui::Key::Y => {
                            undo_action = Some(true);
                            false
                        }
                        egui::Key::B if !modifiers.shift => {
                            format_action = Some("**");
                            false
                        }
                        egui::Key::I if !modifiers.shift => {
                            format_action = Some("*");
                            false
                        }
                        _ => true,
                    }
                }
                _ => true,
            });
        });
        if let Some(redo) = undo_action {
            self.cont_undo_redo(ctx, redo, src_primary);
            return true;
        }
        if let Some(marker) = format_action {
            let (new_source, lo, hi) =
                crate::liveedit::wrap_toggle(&self.cont.source, src_lo, src_hi, marker);
            self.cont_apply(ctx, new_source, (hi, lo), false);
            return true;
        }
        match clip_action {
            Some("copy") | Some("cut") => {
                let text: String = self
                    .cont
                    .source
                    .chars()
                    .skip(src_lo)
                    .take(src_hi - src_lo)
                    .collect();
                ctx.copy_text(text);
                cont_log(&format!("{} src {src_lo}..{src_hi}", clip_action.unwrap()));
                if clip_action == Some("cut") && src_lo != src_hi {
                    self.cont_replace_range(ctx, src_lo..src_hi, "", 0, 0);
                    return true;
                }
                return false;
            }
            _ => {}
        }

        // --- image paste (Ctrl+V with an image clipboard) ---
        // egui-winit swallows the Ctrl+V *press* when the
        // clipboard holds no text (it becomes a Paste event
        // only when text exists), so an image-only clipboard
        // is detected on the V *release* with Ctrl held. If
        // text was pasted on press, paste_clipboard_image
        // sees clipboard text and declines.
        let paste_key = ctx.input(|i| {
            i.events.iter().any(|e| {
                matches!(e, egui::Event::Key { key: egui::Key::V, pressed: false, modifiers, .. }
                    if modifiers.ctrl || modifiers.command)
                    || matches!(e, egui::Event::Paste(_))
            })
        });
        if paste_key && self.vault.is_some() {
            if let Some(link) = paste_clipboard_image(self) {
                ctx.input_mut(|i| {
                    i.events.retain(|e| {
                        !matches!(e, egui::Event::Paste(_))
                            && !matches!(e, egui::Event::Key { key: egui::Key::V, .. })
                    });
                });
                let text = format!("![pasted image](<{link}>)");
                self.cont_insert_at_cursor(ctx, &text, src_primary);
                self.status = "Image added to assets/".to_string();
                cont_log("paste-image");
                return true;
            }
        }

        // --- Enter: list / quote continuation ---
        let enter = ctx.input(|i| {
            i.events.iter().any(|e| {
                matches!(e, egui::Event::Key { key: egui::Key::Enter, pressed: true, modifiers, .. }
                    if modifiers.is_none())
            })
        });
        if enter && src_lo == src_hi {
            if let Some((new_source, cursor)) =
                crate::liveedit::enter_in_list(&self.cont.source, src_primary)
            {
                ctx.input_mut(|i| {
                    i.events.retain(|e| {
                        !matches!(e, egui::Event::Key { key: egui::Key::Enter, .. })
                            && !matches!(e, egui::Event::Text(t) if t == "\n" || t == "\r")
                    });
                });
                self.cont_apply(ctx, new_source, (cursor, cursor), false);
                return true;
            }
            if let Some((new_source, cursor)) = enter_in_quote(&self.cont.source, src_primary) {
                ctx.input_mut(|i| {
                    i.events.retain(|e| {
                        !matches!(e, egui::Event::Key { key: egui::Key::Enter, .. })
                            && !matches!(e, egui::Event::Text(t) if t == "\n" || t == "\r")
                    });
                });
                self.cont_apply(ctx, new_source, (cursor, cursor), false);
                return true;
            }
        }

        if std::env::var_os("SUTRA_CONT_LOG").is_some() {
            ctx.input(|i| {
                for e in &i.events {
                    if let egui::Event::Key { key, pressed, modifiers, .. } = e {
                        if matches!(key, egui::Key::Tab | egui::Key::V) {
                            cont_log(&format!(
                                "key {key:?} pressed={pressed} shift={} ctrl={} state_shift={} state_ctrl={}",
                                modifiers.shift, modifiers.ctrl,
                                i.modifiers.shift, i.modifiers.ctrl
                            ));
                        }
                    }
                }
            });
        }

        // --- Tab / Shift+Tab indent ---
        let tab = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Key { key: egui::Key::Tab, pressed: true, modifiers, .. } => {
                    // Some layouts/IMEs report Shift only in
                    // the frame's modifier state, not on the
                    // Tab event itself; trust either.
                    Some(modifiers.shift || i.modifiers.shift)
                }
                _ => None,
            })
        });
        if let Some(shift) = tab {
            ctx.input_mut(|i| {
                i.events.retain(|e| {
                    !matches!(e, egui::Event::Key { key: egui::Key::Tab, .. })
                        && !matches!(e, egui::Event::Text(t) if t == "\t")
                });
            });
            ctx.memory_mut(|m| m.request_focus(egui::Id::new(EDITOR_ID)));
            cont_log(&format!("tab shift={shift} sel={src_lo}..{src_hi}"));
            match crate::liveedit::indent_lines(&self.cont.source, src_lo, src_hi, shift) {
                Some((new_source, lo, hi)) => {
                    let (p, s) = if src_primary >= src_secondary_of(src_lo, src_hi, src_primary) {
                        (hi, lo)
                    } else {
                        (lo, hi)
                    };
                    self.cont_apply(ctx, new_source, (p, s), false);
                }
                None => {
                    if !shift {
                        let (new_source, lo, hi) =
                            crate::liveedit::insert_spaces(&self.cont.source, src_lo, src_hi);
                        let _ = (lo, hi);
                        self.cont_apply(ctx, new_source, (hi, hi), false);
                    }
                }
            }
            return true;
        }

        // --- Backspace strips a line marker ---
        let backspace = ctx.input(|i| {
            i.events.iter().any(|e| {
                matches!(e, egui::Event::Key { key: egui::Key::Backspace, pressed: true, modifiers, .. }
                    if modifiers.is_none())
            })
        });
        if backspace && src_lo == src_hi {
            if let Some((new_source, cursor)) = strip_marker_at(&self.cont.source, src_primary) {
                ctx.input_mut(|i| {
                    i.events.retain(|e| {
                        !matches!(e, egui::Event::Key { key: egui::Key::Backspace, .. })
                    });
                });
                self.cont_apply(ctx, new_source, (cursor, cursor), false);
                return true;
            }
        }
        false
    }

    fn cont_menu_choose(
        &mut self,
        ctx: &egui::Context,
        sel: usize,
        trig: &Trigger,
        menu_rows: &[MenuRow],
    ) -> bool {
        ctx.memory_mut(|m| m.request_focus(egui::Id::new(EDITOR_ID)));
        let Some(menu) = self.cont.menu.clone() else {
            return false;
        };
        if menu_rows.is_empty() || sel >= menu_rows.len() {
            return false;
        }
        match menu.kind {
            MenuKind::Slash if !menu.notes_stage => {
                let items: Vec<SlashItem> = all_slash_items()
                    .into_iter()
                    .filter(|item| {
                        filter_match(&trig.query, &format!("{} {}", item.label(), item.keywords()))
                    })
                    .collect();
                let Some(item) = items.get(sel).copied() else {
                    return false;
                };
                if item == SlashItem::LinkNote {
                    if let Some(m) = &mut self.cont.menu {
                        m.notes_stage = true;
                        m.notes_filter.clear();
                        m.sel = 0;
                    }
                    cont_log("slash-link-stage");
                    return false;
                }
                cont_log(&format!("slash-choose {}", item.label()));
                self.cont_apply_slash(ctx, item, trig);
                true
            }
            MenuKind::Slash => {
                let notes: Vec<(String, String)> = self
                    .all_vault_notes()
                    .into_iter()
                    .filter(|(rel, _)| self.open_note.as_deref() != Some(rel.as_str()))
                    .filter(|(rel, title)| {
                        filter_match(&menu.notes_filter, &format!("{title} {rel}"))
                    })
                    .take(50)
                    .collect();
                let Some((_, title)) = notes.get(sel) else {
                    return false;
                };
                let title = title.clone();
                cont_log(&format!("slash-link-note {title}"));
                self.cont_apply_wiki_link(ctx, &title, trig);
                true
            }
            MenuKind::Wiki => {
                let mut actions: Vec<WikiAction> = self
                    .all_vault_notes()
                    .into_iter()
                    .filter(|(rel, title)| {
                        filter_match(&trig.query, &format!("{title} {rel}"))
                    })
                    .take(50)
                    .map(|(rel, _)| WikiAction::Open(rel))
                    .collect();
                let q = trig.query.trim();
                if !q.is_empty() && self.resolve_wiki(q).is_none() {
                    actions.push(WikiAction::Create(q.to_string()));
                }
                let Some(action) = actions.get(sel).cloned() else {
                    return false;
                };
                match action {
                    WikiAction::Open(rel) => {
                        let title = rel
                            .rsplit('/')
                            .next()
                            .unwrap_or(&rel)
                            .trim_end_matches(".md")
                            .to_string();
                        cont_log(&format!("wiki-choose {title}"));
                        self.cont_apply_wiki_link(ctx, &title, trig);
                    }
                    WikiAction::Create(title) => {
                        // Create first (never overwrites), then
                        // insert the link with the real stem.
                        match self.create_wiki_note(&title) {
                            Some(rel) => {
                                let stem = rel
                                    .rsplit('/')
                                    .next()
                                    .unwrap_or(&rel)
                                    .trim_end_matches(".md")
                                    .to_string();
                                cont_log(&format!("wiki-create-choose {stem}"));
                                self.cont_apply_wiki_link(ctx, &stem, trig);
                            }
                            None => {
                                self.cont.menu = None;
                            }
                        }
                    }
                }
                true
            }
        }
    }
}

fn src_secondary_of(lo: usize, hi: usize, primary: usize) -> usize {
    if primary == lo {
        hi
    } else {
        lo
    }
}

/// Enter inside a plain quote line continues `> `; Enter on
/// an empty quote line ends it.
fn enter_in_quote(source: &str, cursor_char: usize) -> Option<(String, usize)> {
    let src: Vec<char> = source.chars().collect();
    if cursor_char > src.len() {
        return None;
    }
    let line_start = src[..cursor_char]
        .iter()
        .rposition(|&c| c == '\n')
        .map(|i| i + 1)
        .unwrap_or(0);
    let line_end = src[cursor_char..]
        .iter()
        .position(|&c| c == '\n')
        .map(|i| cursor_char + i)
        .unwrap_or(src.len());
    let line: String = src[line_start..line_end].iter().collect();
    let trimmed = line.trim_start();
    if !trimmed.starts_with("> ") && trimmed != ">" {
        return None;
    }
    // List inside quote is enter_in_list's job.
    if crate::liveedit::list_line_at(source, {
        // byte offset of cursor
        source.char_indices().nth(cursor_char).map(|(b, _)| b).unwrap_or(source.len())
    })
    .is_some()
    {
        return None;
    }
    let indent = line.len() - trimmed.len();
    let content_start = line_start + indent + if trimmed.len() > 1 { 2 } else { 1 };
    if cursor_char < content_start {
        return None;
    }
    let content: String = src[content_start..line_end].iter().collect();
    if content.trim().is_empty() {
        let mut out: String = src[..line_start].iter().collect();
        out.extend(src[line_end..].iter());
        return Some((out, line_start));
    }
    let insert = format!("\n{}> ", " ".repeat(indent));
    let mut out: String = src[..cursor_char].iter().collect();
    out.push_str(&insert);
    out.extend(src[cursor_char..].iter());
    Some((out, cursor_char + insert.chars().count()))
}

impl SutraApp {
    #[allow(clippy::too_many_arguments)]
    fn cont_overlays(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        galley: &egui::Galley,
        galley_pos: egui::Pos2,
        text_w: f32,
        prev_cursor_line: usize,
        src_primary: usize,
        src_lo: usize,
        src_hi: usize,
        active_trig: &Option<(MenuKind, Trigger)>,
        menu_rows: &[MenuRow],
    ) {
        let ctx = ui.ctx().clone();
        let clip = ui.clip_rect();
        let pointer = ctx.pointer_latest_pos();

        // ---- trim reserve-boost paint artifacts ----
        // A line whose raw form wraps taller reserves the
        // extra height; egui then stretches inline-code
        // backgrounds and drops link underlines to the
        // bottom of the tall row. Cover the excess below
        // the text and repaint the underline under it.
        {
            let styles = self.cont.disp.styles.clone();
            let mut i = 0;
            while i < styles.len() {
                let sty = styles[i];
                if !sty.code || sty.fence {
                    i += 1;
                    continue;
                }
                let mut j = i + 1;
                while j < styles.len() && styles[j] == sty {
                    j += 1;
                }
                if let (Some(a), Some(b)) = (
                    char_rect(galley, galley_pos, i),
                    char_rect(galley, galley_pos, j - 1),
                ) {
                    if (a.top() - b.top()).abs() < 0.5
                        && a.height() > tokens::TYPE_BODY.line_height + 4.0
                        && a.bottom() >= clip.top()
                        && a.top() <= clip.bottom()
                    {
                        let text_bottom = a.top() + 21.0;
                        ui.painter().rect_filled(
                            Rect::from_min_max(
                                egui::pos2(a.left() - 2.0, text_bottom),
                                egui::pos2(b.right() + 2.0, a.bottom() + 6.0),
                            ),
                            0.0,
                            pal.workspace,
                        );
                    }
                }
                i = j;
            }
        }

        // ---- quote bars + divider bands (filled marks) ----
        {
            let styles = self.cont.disp.styles.clone();
            let mut i = 0;
            while i < styles.len() {
                let sty = styles[i];
                if sty.quote_marker {
                    if let Some(rect) = char_rect(galley, galley_pos, i) {
                        if rect.bottom() >= clip.top() && rect.top() <= clip.bottom() {
                            crate::components::paint_bar(
                                ui.painter(),
                                Rect::from_min_size(
                                    egui::pos2(
                                        rect.left(),
                                        rect.top() + tokens::S1 / 2.0,
                                    ),
                                    egui::vec2(
                                        3.0,
                                        (tokens::TYPE_BODY.line_height - tokens::S1)
                                            .max(8.0),
                                    ),
                                ),
                                egui::Color32::from_rgba_unmultiplied(
                                    pal.accent.r(),
                                    pal.accent.g(),
                                    pal.accent.b(),
                                    150,
                                ),
                            );
                        }
                    }
                    i += 1;
                    continue;
                }
                if sty.divider {
                    // Whole divider row: cover the glyphs and
                    // paint one soft tonal band.
                    let mut j = i + 1;
                    while j < styles.len() && styles[j].divider {
                        j += 1;
                    }
                    if let Some(rect) = char_rect(galley, galley_pos, i) {
                        if rect.bottom() >= clip.top() && rect.top() <= clip.bottom() {
                            let band = Rect::from_min_size(
                                egui::pos2(galley_pos.x, rect.center().y - 1.5),
                                egui::vec2(text_w, 3.0),
                            );
                            ui.painter().rect_filled(
                                Rect::from_min_size(
                                    egui::pos2(galley_pos.x, rect.top()),
                                    egui::vec2(text_w, rect.height()),
                                ),
                                0.0,
                                pal.workspace,
                            );
                            crate::components::paint_bar(
                                ui.painter(),
                                band,
                                pal.accent_bg,
                            );
                        }
                    }
                    i = j;
                    continue;
                }
                i += 1;
            }
        }

        // ---- heading/toggle fold chevrons (reserved slot) ----
        let mut fold_toggle: Option<String> = None;
        for h in &self.cont.disp.headings {
            let Some(rect) = char_rect(galley, galley_pos, h.disp_char) else {
                continue;
            };
            if rect.bottom() < clip.top() || rect.top() > clip.bottom() {
                continue;
            }
            let chev = Rect::from_center_size(
                egui::pos2(
                    galley_pos.x - tokens::BLOCK_FOLD_SLOT / 2.0,
                    rect.center().y,
                ),
                egui::vec2(tokens::HIT_MIN, tokens::HIT_MIN),
            );
            let resp = ui.interact(
                chev,
                egui::Id::new(("cont_fold", &h.key)),
                Sense::click(),
            );
            let color = if h.folded {
                pal.accent
            } else if resp.hovered() {
                pal.secondary
            } else {
                pal.meta
            };
            // Fixed box, chevron only rotates (layout-shift
            // rule); hover changes colour only.
            let icon_rect = Rect::from_center_size(
                chev.center(),
                egui::vec2(tokens::ICON_SM, tokens::ICON_SM),
            );
            let fold_t = crate::motion::collapse_t(
                &ctx,
                egui::Id::new(("cont_fold_rot", &h.key)),
                !h.folded,
            );
            crate::icons::chevron_rot(ui.painter(), icon_rect, color, fold_t);
            if resp.hovered() {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if resp.clicked() {
                fold_toggle = Some(h.key.clone());
            }
            if h.folded {
                // Quiet "…" after the heading text: content is
                // hidden below.
                let line_end_disp = self
                    .cont
                    .disp
                    .text
                    .chars()
                    .skip(h.disp_char)
                    .position(|c| c == '\n')
                    .map(|p| h.disp_char + p)
                    .unwrap_or_else(|| self.cont.disp.text.chars().count());
                if let Some(end_rect) = char_rect(galley, galley_pos, line_end_disp) {
                    ui.painter().text(
                        egui::pos2(end_rect.right() + tokens::S2, rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        "…",
                        tokens::TYPE_UI.font_id(),
                        pal.meta,
                    );
                }
            }
        }
        if let Some(key) = fold_toggle {
            let set = self
                .cont
                .folded_by_key
                .entry(self.cont.key.clone())
                .or_default();
            if !set.remove(&key) {
                set.insert(key.clone());
            }
            cont_log(&format!("fold-toggle {key}"));
            self.cont_rebuild(&ctx, src_primary, src_primary);
            return;
        }

        // ---- clickable checkboxes: the shared 16px box
        // (Part 4), 8px gap to the text, 28px hit area.
        // The marker glyph is transparent; the box is
        // painted here, on the cursor line too (symbols
        // never show, Polish Part 1).
        let mut checkbox_toggle: Option<usize> = None;
        for cb in &self.cont.disp.checkboxes {
            let Some(rect) = char_rect(galley, galley_pos, cb.disp_char) else {
                continue;
            };
            if rect.bottom() < clip.top() || rect.top() > clip.bottom() {
                continue;
            }
            let box_rect = Rect::from_center_size(
                egui::pos2(
                    galley_pos.x
                        + cb.level as f32 * tokens::DOC_LIST_INDENT
                        + tokens::ICON_MD / 2.0,
                    rect.top() + tokens::TYPE_BODY.line_height / 2.0,
                ),
                egui::vec2(tokens::ICON_MD, tokens::ICON_MD),
            );
            {
                let p = ui.painter();
                if cb.done {
                    p.rect_filled(box_rect, tokens::RADIUS_CHIP, pal.accent);
                    let tick = vec![
                        box_rect.min + egui::vec2(3.5, 8.5),
                        box_rect.min + egui::vec2(6.5, 11.5),
                        box_rect.min + egui::vec2(12.5, 4.5),
                    ];
                    let (_, tick_text) =
                        crate::tokens::color::today_disc(pal.dark);
                    p.add(egui::Shape::line(
                        tick,
                        Stroke::new(1.8_f32, tick_text),
                    ));
                } else {
                    // Unchecked: filled tonal box (same
                    // recipe as components::paint_checkbox_t).
                    let rest = crate::popup::blend(
                        pal.well,
                        pal.text,
                        if pal.dark { 0.10 } else { 0.04 },
                    );
                    p.rect_filled(box_rect, tokens::RADIUS_CHIP, rest);
                }
            }
            let hit = Rect::from_center_size(
                box_rect.center(),
                egui::vec2(tokens::HIT_MIN, tokens::HIT_MIN),
            );
            let resp = ui.interact(
                hit,
                egui::Id::new(("cont_checkbox", cb.src_char)),
                Sense::click(),
            );
            if resp.hovered() {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if resp.clicked() {
                checkbox_toggle = Some(cb.src_char);
            }
        }
        if let Some(src_char) = checkbox_toggle {
            let mut chars: Vec<char> = self.cont.source.chars().collect();
            if src_char < chars.len() {
                chars[src_char] = if chars[src_char] == ' ' { 'x' } else { ' ' };
                let new_source: String = chars.into_iter().collect();
                cont_log(&format!("checkbox-toggle src={src_char}"));
                // Keep the cursor where it was: clicking a
                // checkbox must not expand its line.
                self.cont_apply(&ctx, new_source, (src_primary, src_primary), false);
                return;
            }
        }

        // ---- table (Part 4, tonal since v0.1.12): normal
        // text font, NO cell borders — header row filled
        // accent_bg, body rows alternate faint/canvas and
        // alternate columns carry a faint tint, 8x12px
        // cell padding, columns aligned exactly at shared
        // column widths. Painted over the placeholder row;
        // the cursor row shows raw Markdown instead.
        let mut table_body_idx = 0usize;
        for trow in &self.cont.disp.table_rows.clone() {
            if trow.src_line == self.cont.disp.cursor_line {
                continue;
            }
            let Some(row) = row_rect(galley, galley_pos, trow.disp.start, text_w) else {
                continue;
            };
            if row.bottom() < clip.top() || row.top() > clip.bottom() {
                continue;
            }
            let widths = table_col_widths(&trow.col_weights, text_w);
            let p = ui.painter();
            // Cover the placeholder glyphs, then the tonal
            // row fill (1px canvas gap between rows/columns
            // is the separation — no border lines).
            p.rect_filled(row, 0.0, pal.workspace);
            if trow.head {
                table_body_idx = 0;
                p.rect_filled(
                    row.shrink2(egui::vec2(0.0, 1.0)),
                    tokens::RADIUS_CHIP,
                    pal.accent_bg,
                );
            } else if trow.sep {
                p.rect_filled(
                    row.shrink2(egui::vec2(0.0, 1.0)),
                    tokens::RADIUS_CHIP,
                    pal.faint,
                );
            } else {
                if table_body_idx % 2 == 1 {
                    p.rect_filled(
                        row.shrink2(egui::vec2(0.0, 1.0)),
                        tokens::RADIUS_CHIP,
                        pal.faint,
                    );
                }
                // Alternate-column tint over the row fill.
                let mut cx = row.left();
                for (ci, col_w) in widths.iter().enumerate() {
                    if ci % 2 == 1 {
                        p.rect_filled(
                            Rect::from_min_size(
                                egui::pos2(cx + 1.0, row.top() + 1.0),
                                egui::vec2((col_w - 2.0).max(0.0), (row.height() - 2.0).max(0.0)),
                            ),
                            tokens::RADIUS_CHIP,
                            egui::Color32::from_rgba_unmultiplied(
                                pal.text.r(),
                                pal.text.g(),
                                pal.text.b(),
                                if pal.dark { 14 } else { 12 },
                            ),
                        );
                    }
                    cx += col_w;
                }
                table_body_idx += 1;
            }
            // Cell text, alignment honoured.
            if !trow.sep {
                let mut x = row.left();
                for (cell, col_w) in trow.cells.iter().zip(widths.iter()) {
                    let content_w =
                        (col_w - 2.0 * tokens::TABLE_CELL_PAD_X).max(8.0);
                    let job = table_cell_job(cell, pal, content_w);
                    let galley_cell = ui.fonts(|f| f.layout_job(job));
                    let cell_w = galley_cell.size().x.min(content_w);
                    let text_x = match cell.align {
                        Align::Left => x + tokens::TABLE_CELL_PAD_X,
                        Align::Right => {
                            x + col_w - tokens::TABLE_CELL_PAD_X - cell_w
                        }
                        Align::Center => x + (col_w - cell_w) / 2.0,
                    };
                    p.galley(
                        egui::pos2(text_x, row.top() + tokens::TABLE_CELL_PAD_Y),
                        galley_cell,
                        pal.text,
                    );
                    x += col_w;
                }
            }
            // No cell borders: tonal row/column fills above
            // are the whole grid.
        }

        // ---- images (whole-line row + inline segment) ----
        // Whole-line images are selectable: corner handles
        // resize (proportions kept, max column width, width
        // shown while dragging, double-click a handle for
        // original/column width) and an alignment toolbar
        // on its own line above the image offers
        // Left/Centre/Right/Full/Replace/Delete.
        #[derive(Clone, Copy)]
        enum ImgAction {
            Select(usize),
            Resize(usize, f32),
            ResetWidth(usize),
            Align(usize, ImgAlign),
            Replace(usize),
            Delete(usize),
        }
        let mut img_action: Option<ImgAction> = None;
        let mut selected_draw: Option<Rect> = None;
        // QA hook: SUTRA_QA_SELECT_IMAGE=1 selects the first
        // whole-line image once (handles/toolbar proof).
        if self.cont.img_sel.is_none()
            && std::env::var("SUTRA_QA_SELECT_IMAGE").as_deref() == Ok("1")
        {
            let done_id = egui::Id::new("qa_select_image");
            if !ctx.data(|d| d.get_temp::<bool>(done_id).unwrap_or(false)) {
                ctx.data_mut(|d| d.insert_temp(done_id, true));
                self.cont.img_sel = self
                    .cont
                    .disp
                    .images
                    .iter()
                    .find(|i| i.whole)
                    .map(|i| i.src_line);
            }
        }
        for img in &self.cont.disp.images.clone() {
            // Picture only, even on the cursor line
            // (Polish Part 1); its path never shows.
            let row = if img.whole {
                row_rect(galley, galley_pos, img.disp_char, text_w)
            } else {
                // Union of the placeholder segment glyphs.
                match (
                    char_rect(galley, galley_pos, img.disp.start),
                    char_rect(galley, galley_pos, img.disp.end.saturating_sub(1)),
                ) {
                    (Some(a), Some(b)) => Some(a.union(b)),
                    _ => None,
                }
            };
            let Some(row) = row else {
                continue;
            };
            if row.bottom() < clip.top() || row.top() > clip.bottom() {
                continue;
            }
            // Cover the placeholder text.
            ui.painter().rect_filled(row, 0.0, pal.workspace);
            let resolved = crate::note_meta::resolve_vault_link(
                self.open_note.as_deref(),
                &img.dest,
            );
            let texture = resolved
                .as_ref()
                .and_then(|rel| self.image_texture(rel, (1360, 720)));
            // Loading ended with no image (or the link does
            // not resolve inside the vault at all): the chip
            // says "Image missing", not "loading or missing"
            // forever (v0.1.7 Part B item 7).
            let img_missing = texture.is_none()
                && !img.dest.contains("://")
                && match &resolved {
                    Some(rel) => self.image_missing(rel, (1360, 720)),
                    None => true,
                };
            let mut draw_rect: Option<Rect> = None;
            match texture {
                Some((tex, size)) => {
                    // 8px radius via a textured rounded rect.
                    let paint_rounded = |ui: &egui::Ui, draw: Rect| {
                        let mut shape = egui::epaint::RectShape::filled(
                            draw,
                            tokens::IMAGE_RADIUS,
                            egui::Color32::WHITE,
                        );
                        shape.fill_texture_id = tex.id();
                        shape.uv = Rect::from_min_max(
                            egui::pos2(0.0, 0.0),
                            egui::pos2(1.0, 1.0),
                        );
                        ui.painter().add(egui::Shape::Rect(shape));
                    };
                    if img.whole {
                        // Own line, max column width, caption
                        // BELOW the image (Part 4).
                        let (w, h, _, x_off) = whole_image_geometry(
                            size,
                            text_w,
                            !img.caption.trim().is_empty(),
                            self.cont.img_preview_w(img),
                            img.align,
                        );
                        let draw = Rect::from_min_size(
                            egui::pos2(row.left() + x_off, row.top()),
                            egui::vec2(w, h),
                        );
                        paint_rounded(ui, draw);
                        draw_rect = Some(draw);
                        if !img.caption.trim().is_empty() {
                            // Caption follows the alignment.
                            let (cx, anchor) = match img.align {
                                ImgAlign::Centre => {
                                    (draw.center().x, egui::Align2::CENTER_TOP)
                                }
                                ImgAlign::Right => {
                                    (draw.right(), egui::Align2::RIGHT_TOP)
                                }
                                _ => (draw.left(), egui::Align2::LEFT_TOP),
                            };
                            ui.painter().with_clip_rect(row).text(
                                egui::pos2(cx, draw.bottom() + tokens::S1),
                                anchor,
                                &img.caption,
                                tokens::TYPE_CAPTION.font_id(),
                                pal.meta,
                            );
                        }
                    } else {
                        // Small inline image, centred on the
                        // line so it stretches it as little
                        // as possible.
                        let avail = row.shrink2(egui::vec2(0.0, tokens::S1));
                        let scale = (avail.width() / size[0].max(1) as f32)
                            .min(avail.height() / size[1].max(1) as f32)
                            .min(1.0);
                        let draw_size = egui::vec2(
                            size[0] as f32 * scale,
                            size[1] as f32 * scale,
                        );
                        let draw = Rect::from_center_size(
                            egui::pos2(
                                row.left() + draw_size.x / 2.0,
                                row.center().y,
                            ),
                            draw_size,
                        );
                        paint_rounded(ui, draw);
                    }
                }
                None => {
                    let label = if img.dest.contains("://") {
                        format!("External image: {}", img.caption)
                    } else if img_missing {
                        if img.caption.trim().is_empty() {
                            "Image missing".to_string()
                        } else {
                            format!("Image missing: {}", img.caption)
                        }
                    } else {
                        format!("Loading image: {}", img.caption)
                    };
                    let chip = Rect::from_min_size(
                        row.min + egui::vec2(0.0, tokens::S2),
                        egui::vec2(row.width().min(420.0), tokens::CONTROL_H),
                    );
                    if img.whole {
                        draw_rect = Some(chip);
                    }
                    ui.painter().rect_filled(chip, tokens::RADIUS_CONTROL, pal.surface);
                    let icon_rect = Rect::from_center_size(
                        egui::pos2(chip.left() + tokens::S4, chip.center().y),
                        egui::vec2(tokens::ICON_MD, tokens::ICON_MD),
                    );
                    crate::icons::paint(ui.painter(), Icon::Image, icon_rect, pal.secondary);
                    ui.painter().with_clip_rect(chip).text(
                        egui::pos2(chip.left() + tokens::S8, chip.center().y),
                        egui::Align2::LEFT_CENTER,
                        label,
                        tokens::TYPE_UI.font_id(),
                        pal.secondary,
                    );
                }
            }
            // ---- whole-line image selection / handles ----
            if img.whole {
                if let Some(draw) = draw_rect {
                    let selected = self.cont.img_sel == Some(img.src_line);
                    if selected {
                        selected_draw = Some(draw);
                    }
                    let body = ui.interact(
                        draw,
                        egui::Id::new(("cont_img", img.src_line)),
                        Sense::click(),
                    );
                    if body.hovered() {
                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    // Select on press, not release: the
                    // press already moves the TextEdit cursor
                    // onto the image line, which would swap
                    // the image for raw Markdown before a
                    // release-click could fire.
                    let pressed_here = ctx.input(|i| {
                        i.pointer.button_pressed(egui::PointerButton::Primary)
                    }) && pointer.is_some_and(|pos| draw.contains(pos));
                    // Also when already selected: a press on
                    // a corner handle must not move the cursor
                    // onto the image line (raw Markdown would
                    // replace the image mid-double-click).
                    if pressed_here || (body.clicked() && !selected) {
                        img_action = Some(ImgAction::Select(img.src_line));
                    }
                    if selected {
                        // Selection = accent glow halo around
                        // the image, never an outline stroke.
                        crate::components::paint_focus_glow(
                            ui.painter(),
                            draw.expand(1.0),
                            tokens::IMAGE_RADIUS,
                            pal.accent,
                        );
                        // Corner handles.
                        let corners = [
                            (draw.left_top(), false, egui::CursorIcon::ResizeNwSe),
                            (draw.right_top(), true, egui::CursorIcon::ResizeNeSw),
                            (draw.left_bottom(), false, egui::CursorIcon::ResizeNeSw),
                            (draw.right_bottom(), true, egui::CursorIcon::ResizeNwSe),
                        ];
                        for (ci, (corner, right_side, cursor)) in
                            corners.into_iter().enumerate()
                        {
                            let handle = Rect::from_center_size(
                                corner,
                                egui::vec2(14.0, 14.0),
                            );
                            let resp = ui.interact(
                                handle,
                                egui::Id::new(("cont_img_handle", img.src_line, ci)),
                                Sense::click_and_drag(),
                            );
                            if resp.hovered() || resp.dragged() {
                                ctx.set_cursor_icon(cursor);
                            }
                            // Handle: filled accent square with
                            // a light centre dot (no outline).
                            ui.painter().rect_filled(
                                Rect::from_center_size(corner, egui::vec2(10.0, 10.0)),
                                2.0,
                                pal.accent,
                            );
                            ui.painter().circle_filled(
                                corner,
                                2.0,
                                tokens::color::today_disc(pal.dark).1,
                            );
                            let pressed_handle = ctx.input(|i| {
                                i.pointer
                                    .button_pressed(egui::PointerButton::Primary)
                            }) && pointer.is_some_and(|pos| handle.contains(pos));
                            if pressed_handle {
                                let now = ctx.input(|i| i.time);
                                let double = matches!(
                                    self.cont.img_handle_press,
                                    Some((l, c, t))
                                        if l == img.src_line && c == ci && now - t < 0.45
                                );
                                if double {
                                    self.cont.img_handle_press = None;
                                    img_action =
                                        Some(ImgAction::ResetWidth(img.src_line));
                                } else {
                                    self.cont.img_handle_press =
                                        Some((img.src_line, ci, now));
                                }
                            }
                            if resp.drag_started() {
                                self.cont.img_drag = Some(ImgDrag {
                                    src_line: img.src_line,
                                    start_w: draw.width(),
                                    acc_x: 0.0,
                                    right_side,
                                });
                            }
                            if resp.dragged() {
                                if let Some(drag) = &mut self.cont.img_drag {
                                    if drag.src_line == img.src_line {
                                        drag.acc_x += resp.drag_delta().x;
                                        ctx.request_repaint();
                                    }
                                }
                            }
                            if resp.drag_stopped() {
                                if let Some(drag) = self.cont.img_drag.take() {
                                    let delta = if drag.right_side {
                                        drag.acc_x
                                    } else {
                                        -drag.acc_x
                                    };
                                    let new_w =
                                        (drag.start_w + delta).clamp(40.0, text_w);
                                    img_action =
                                        Some(ImgAction::Resize(img.src_line, new_w));
                                }
                            }
                        }
                        // Width label while dragging.
                        if let Some(drag) = &self.cont.img_drag {
                            if drag.src_line == img.src_line {
                                let delta = if drag.right_side {
                                    drag.acc_x
                                } else {
                                    -drag.acc_x
                                };
                                let w = (drag.start_w + delta).clamp(40.0, text_w);
                                let label = format!("{} px", w.round() as i64);
                                let pill = Rect::from_center_size(
                                    egui::pos2(draw.center().x, draw.bottom() - 16.0),
                                    egui::vec2(72.0, 24.0),
                                );
                                ui.painter().rect_filled(
                                    pill,
                                    tokens::RADIUS_CONTROL,
                                    pal.elevated,
                                );
                                ui.painter().text(
                                    pill.center(),
                                    egui::Align2::CENTER_CENTER,
                                    label,
                                    tokens::TYPE_CAPTION.font_id(),
                                    pal.text,
                                );
                            }
                        }
                        // Alignment toolbar on its own line
                        // above the image (below when there is
                        // no room above).
                        let bar_w = 430.0_f32.min(text_w);
                        let bar_x = draw
                            .left()
                            .min(galley_pos.x + text_w - bar_w)
                            .max(galley_pos.x);
                        let bar_y = if draw.top() - 44.0 >= clip.top() {
                            draw.top() - 44.0
                        } else {
                            draw.bottom() + tokens::S2
                        };
                        let mut toolbar_action: Option<ImgAction> = None;
                        let rect = popover(
                            &ctx,
                            pal,
                            "lifeos_cont_img_toolbar",
                            egui::pos2(bar_x, bar_y),
                            bar_w,
                            |ui, pal| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = tokens::S1;
                                    for (label, align) in [
                                        ("Left", ImgAlign::Left),
                                        ("Centre", ImgAlign::Centre),
                                        ("Right", ImgAlign::Right),
                                        ("Full", ImgAlign::Full),
                                    ] {
                                        if crate::components::chip_button(
                                            ui,
                                            pal,
                                            label,
                                            img.align == align,
                                            None,
                                        )
                                        .clicked()
                                        {
                                            toolbar_action =
                                                Some(ImgAction::Align(img.src_line, align));
                                        }
                                    }
                                    if crate::components::ghost_button(ui, pal, "Replace")
                                        .clicked()
                                    {
                                        toolbar_action =
                                            Some(ImgAction::Replace(img.src_line));
                                    }
                                    if crate::components::ghost_button(ui, pal, "Delete")
                                        .clicked()
                                    {
                                        toolbar_action =
                                            Some(ImgAction::Delete(img.src_line));
                                    }
                                });
                            },
                        );
                        self.cont.img_toolbar_rect = Some(rect);
                        if toolbar_action.is_some() {
                            img_action = toolbar_action;
                        }
                    }
                }
            }
        }

        // Image actions (applied after the paint loop).
        if let Some(action) = img_action {
            let line = match action {
                ImgAction::Select(l)
                | ImgAction::Resize(l, _)
                | ImgAction::ResetWidth(l)
                | ImgAction::Align(l, _)
                | ImgAction::Replace(l)
                | ImgAction::Delete(l) => l,
            };
            if let Some(img) = self
                .cont
                .disp
                .images
                .iter()
                .find(|i| i.src_line == line && i.whole)
                .cloned()
            {
                match action {
                    ImgAction::Select(_) => {
                        self.cont.img_sel = Some(line);
                        // Keep the cursor where it was: the
                        // click selects the image, it does not
                        // move into its raw Markdown line.
                        self.cont_rebuild(&ctx, src_primary, src_primary);
                        ctx.memory_mut(|m| {
                            m.request_focus(egui::Id::new(EDITOR_ID))
                        });
                        return;
                    }
                    ImgAction::Resize(_, new_w) => {
                        let align = if img.align == ImgAlign::Full {
                            ImgAlign::Left
                        } else {
                            img.align
                        };
                        let new_source = rewrite_image(
                            &self.cont.source,
                            &img,
                            &img.caption,
                            align,
                            Some(new_w),
                            &img.dest,
                        );
                        self.cont_apply(&ctx, new_source, (src_primary, src_primary), false);
                        self.cont.img_sel = Some(line);
                        return;
                    }
                    ImgAction::ResetWidth(_) => {
                        let new_source = rewrite_image(
                            &self.cont.source,
                            &img,
                            &img.caption,
                            img.align,
                            None,
                            &img.dest,
                        );
                        self.cont_apply(&ctx, new_source, (src_primary, src_primary), false);
                        self.cont.img_sel = Some(line);
                        return;
                    }
                    ImgAction::Align(_, align) => {
                        let new_source = rewrite_image(
                            &self.cont.source,
                            &img,
                            &img.caption,
                            align,
                            img.width,
                            &img.dest,
                        );
                        self.cont_apply(&ctx, new_source, (src_primary, src_primary), false);
                        self.cont.img_sel = Some(line);
                        return;
                    }
                    ImgAction::Replace(_) => {
                        if let Some(dest) = self.cont_pick_image_link() {
                            let new_source = rewrite_image(
                                &self.cont.source,
                                &img,
                                &img.caption,
                                img.align,
                                img.width,
                                &dest,
                            );
                            self.cont_apply(
                                &ctx,
                                new_source,
                                (src_primary, src_primary),
                                false,
                            );
                            self.cont.img_sel = Some(line);
                        }
                        return;
                    }
                    ImgAction::Delete(_) => {
                        let chars: Vec<char> = self.cont.source.chars().collect();
                        let mut end = img.src.end.min(chars.len());
                        if end < chars.len() && chars[end] == '\n' {
                            end += 1;
                        }
                        let mut new_source: String =
                            chars[..img.src.start.min(chars.len())].iter().collect();
                        new_source.extend(chars[end..].iter());
                        self.cont.img_sel = None;
                        self.cont_apply(
                            &ctx,
                            new_source,
                            (img.src.start, img.src.start),
                            false,
                        );
                        return;
                    }
                }
            }
        }
        // Esc or a click outside the selected image and its
        // toolbar deselects.
        if self.cont.img_sel.is_some() {
            let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
            let clicked_outside = ctx.input(|i| {
                i.pointer.button_clicked(egui::PointerButton::Primary)
            }) && pointer.is_some_and(|pos| {
                !selected_draw.is_some_and(|r| r.expand(8.0).contains(pos))
                    && !self
                        .cont
                        .img_toolbar_rect
                        .is_some_and(|r| r.contains(pos))
            });
            if esc || clicked_outside {
                self.cont.img_sel = None;
                self.cont.img_drag = None;
            }
        }

        // ---- link pills + popup (Polish Part 1) ----
        // Pill: rounded tinted background, icon in the
        // reserved em-space slot, visible name only. Click
        // opens Open / Edit / Copy link / Remove link;
        // Ctrl+click follows directly.
        let clicked = ctx.input(|i| {
            i.pointer.button_clicked(egui::PointerButton::Primary)
        });
        let ctrl = ctx.input(|i| i.modifiers.ctrl || i.modifiers.command);
        let sel_disp = (
            self.cont.disp.rev[src_lo.min(self.cont.disp.rev.len() - 1)],
            self.cont.disp.rev[src_hi.min(self.cont.disp.rev.len() - 1)],
        );
        // QA hook: SUTRA_QA_LINK_POPUP=1 opens the first
        // link's popup once (screenshot proof).
        if self.cont.link_popup.is_none()
            && std::env::var("SUTRA_QA_LINK_POPUP").as_deref() == Ok("1")
        {
            let done_id = egui::Id::new("qa_link_popup");
            if !ctx.data(|d| d.get_temp::<bool>(done_id).unwrap_or(false)) {
                ctx.data_mut(|d| d.insert_temp(done_id, true));
                if let Some(link) = self.cont.disp.links.first().cloned() {
                    if let Some(rect) = char_rect(galley, galley_pos, link.disp.start) {
                        self.cont.link_popup = Some(LinkPopup {
                            label_buf: link.label.clone(),
                            target_buf: link.target.clone(),
                            link,
                            pos: egui::pos2(rect.left(), rect.bottom() + tokens::S1),
                            rect: None,
                            editing: false,
                            focus: false,
                        });
                    }
                }
            }
        }
        let mut link_clicked: Option<(LinkInfo, egui::Pos2)> = None;
        for link in &self.cont.disp.links.clone() {
            // Row segments of this pill (a wrapped label
            // paints one pill segment per row).
            let mut segments: Vec<(Rect, String, usize)> = Vec::new();
            {
                let disp_chars: Vec<char> = self.cont.disp.text.chars().collect();
                let mut idx = 0usize;
                for row in &galley.rows {
                    let n = row.glyphs.len();
                    let row_range = idx..idx + n;
                    let lo = link.disp.start.max(row_range.start);
                    let hi = link.disp.end.min(row_range.end);
                    if lo < hi {
                        let first = &row.glyphs[lo - idx];
                        let last = &row.glyphs[hi - 1 - idx];
                        let rect = Rect::from_min_max(
                            galley_pos + egui::vec2(first.pos.x, row.rect.top()),
                            galley_pos
                                + egui::vec2(
                                    last.pos.x + last.advance_width,
                                    row.rect.bottom(),
                                ),
                        );
                        let text: String =
                            disp_chars[lo..hi].iter().collect();
                        segments.push((rect, text, lo));
                    }
                    idx += n + usize::from(row.ends_with_newline);
                }
            }
            let hovered = pointer.is_some_and(|pos| {
                clip.contains(pos)
                    && segments.iter().any(|(r, _, _)| r.expand2(egui::vec2(2.0, 0.0)).contains(pos))
            });
            if hovered {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            let selected = sel_disp.0 < link.disp.end && link.disp.start < sel_disp.1
                && sel_disp.0 != sel_disp.1;
            for (seg_i, (rect, text, lo)) in segments.iter().enumerate() {
                if rect.bottom() < clip.top() || rect.top() > clip.bottom() {
                    continue;
                }
                let pill_h = (rect.height() - 4.0).clamp(18.0, 30.0);
                let pill = Rect::from_center_size(
                    rect.center(),
                    egui::vec2(rect.width() + tokens::S2, pill_h),
                );
                if !selected {
                    let fill = if link.missing {
                        pal.error.gamma_multiply(if hovered { 0.28 } else { 0.16 })
                    } else if hovered {
                        pal.accent.gamma_multiply(0.30)
                    } else {
                        pal.accent.gamma_multiply(0.16)
                    };
                    ui.painter().rect_filled(pill, pill_h / 2.0, fill);
                }
                // Icon in the reserved slot (first segment).
                let mut label_x = rect.left();
                let mut label_text = text.as_str();
                if seg_i == 0 && *lo == link.disp.start {
                    let icon_rect = Rect::from_center_size(
                        egui::pos2(rect.left() + tokens::S2, rect.center().y),
                        egui::vec2(tokens::ICON_SM, tokens::ICON_SM),
                    );
                    let icon = match link.kind {
                        LinkKind::Wiki => Icon::Page,
                        LinkKind::Md => Icon::Link,
                        LinkKind::Url => Icon::Globe,
                    };
                    crate::icons::paint(
                        ui.painter(),
                        icon,
                        icon_rect,
                        if link.missing { pal.error } else { pal.accent },
                    );
                    // Label glyphs start after the em-space.
                    if let Some(first) = galley.rows.iter().find_map(|row| {
                        let mut i2 = 0usize;
                        for r in &galley.rows {
                            let n = r.glyphs.len();
                            if link.disp.start + 1 >= i2 && link.disp.start + 1 < i2 + n {
                                return Some(r.glyphs[link.disp.start + 1 - i2].pos.x);
                            }
                            i2 += n + usize::from(r.ends_with_newline);
                        }
                        let _ = row;
                        None
                    }) {
                        label_x = galley_pos.x + first;
                    }
                    label_text = text.strip_prefix('\u{2003}').unwrap_or(text);
                }
                // Repaint the name over the pill tint.
                let sty = self
                    .cont
                    .disp
                    .styles
                    .get((lo + usize::from(seg_i == 0)).min(self.cont.disp.styles.len().saturating_sub(1)))
                    .copied()
                    .unwrap_or_default();
                let mut job = egui::text::LayoutJob::default();
                job.append(
                    label_text,
                    0.0,
                    egui::TextFormat {
                        font_id: style_font(Sty { link: true, ..sty }),
                        line_height: Some(rect.height()),
                        color: if link.missing { pal.error } else { pal.accent },
                        strikethrough: if sty.strike {
                            Stroke::new(1.0, pal.accent)
                        } else {
                            Stroke::NONE
                        },
                        ..Default::default()
                    },
                );
                let seg_galley = ui.fonts(|f| f.layout_job(job));
                ui.painter().galley(
                    egui::pos2(label_x, rect.top()),
                    seg_galley,
                    pal.accent,
                );
            }
            if clicked && hovered {
                if let Some(pos) = pointer {
                    link_clicked = Some((link.clone(), pos));
                }
            }
        }
        let had_link_click = link_clicked.is_some();
        if let Some((link, pos)) = link_clicked {
            if ctrl {
                self.cont_follow_link(&ctx, &link, pos, src_primary);
                return;
            }
            self.cont.link_popup = Some(LinkPopup {
                label_buf: link.label.clone(),
                target_buf: link.target.clone(),
                pos: egui::pos2(pos.x, pos.y + tokens::S3),
                rect: None,
                editing: false,
                focus: false,
                link,
            });
        }
        // Link popup body.
        if let Some(mut popup) = self.cont.link_popup.take() {
            let mut action: Option<&str> = None;
            let width = if popup.editing { 320.0 } else { 220.0 };
            let pos = egui::pos2(
                popup.pos.x.min((ctx.screen_rect().right() - width - tokens::S2).max(0.0)),
                popup.pos.y.min((ctx.screen_rect().bottom() - 220.0).max(0.0)),
            );
            let rect = popover(&ctx, pal, "lifeos_cont_link_popup", pos, width, |ui, pal| {
                if popup.editing {
                    if popup.link.kind != LinkKind::Url {
                        ui.label(
                            egui::RichText::new(
                                if popup.link.kind == LinkKind::Wiki {
                                    "Label"
                                } else {
                                    "Name"
                                },
                            )
                            .size(tokens::TYPE_CAPTION.size)
                            .color(pal.muted),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut popup.label_buf)
                                .desired_width(f32::INFINITY),
                        );
                        ui.add_space(tokens::S2);
                    }
                    ui.label(
                        egui::RichText::new(
                            if popup.link.kind == LinkKind::Wiki {
                                "Note"
                            } else {
                                "Address"
                            },
                        )
                        .size(tokens::TYPE_CAPTION.size)
                        .color(pal.muted),
                    );
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut popup.target_buf)
                            .id(egui::Id::new("lifeos_cont_link_target"))
                            .desired_width(f32::INFINITY),
                    );
                    if popup.focus {
                        resp.request_focus();
                        popup.focus = false;
                    }
                    ui.add_space(tokens::S2);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = tokens::S2;
                        if crate::components::primary_button(ui, pal, "Save link").clicked() {
                            action = Some("save");
                        }
                        if crate::components::secondary_button(ui, pal, "Cancel").clicked() {
                            action = Some("cancel-edit");
                        }
                    });
                } else {
                    ui.label(
                        egui::RichText::new(&popup.link.target)
                            .size(tokens::TYPE_CAPTION.size)
                            .color(pal.muted),
                    );
                    ui.add_space(tokens::S1);
                    // Grouped: open; edit/copy; remove last
                    // in the warning colour.
                    let open_label =
                        if popup.link.missing { "Create note…" } else { "Open" };
                    let open_icon = if popup.link.missing {
                        crate::icons::Icon::Plus
                    } else {
                        crate::icons::Icon::ExternalLink
                    };
                    if crate::components::menu_item(ui, pal, open_icon, open_label)
                        .clicked()
                    {
                        action = Some("open");
                    }
                    crate::components::menu_divider(ui, pal);
                    if crate::components::menu_item(
                        ui,
                        pal,
                        crate::icons::Icon::Pencil,
                        "Edit link…",
                    )
                    .clicked()
                    {
                        action = Some("edit");
                    }
                    if crate::components::menu_item(
                        ui,
                        pal,
                        crate::icons::Icon::Copy,
                        "Copy link",
                    )
                    .clicked()
                    {
                        action = Some("copy");
                    }
                    crate::components::menu_divider(ui, pal);
                    if crate::components::menu_item_danger(
                        ui,
                        pal,
                        crate::icons::Icon::Trash,
                        "Remove link",
                    )
                    .clicked()
                    {
                        action = Some("remove");
                    }
                }
            });
            popup.rect = Some(rect);
            let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
            let outside = clicked
                && pointer.is_some_and(|p| !rect.contains(p))
                && !had_link_click;
            match action {
                Some("open") => {
                    let link = popup.link.clone();
                    self.cont_follow_link(&ctx, &link, popup.pos, src_primary);
                }
                Some("edit") => {
                    popup.editing = true;
                    popup.focus = true;
                    self.cont.link_popup = Some(popup);
                }
                Some("copy") => {
                    ctx.copy_text(popup.link.target.clone());
                    self.status = "Link copied".to_string();
                }
                Some("remove") => {
                    let (new_source, cursor) =
                        remove_link(&self.cont.source, &popup.link);
                    self.cont_apply(&ctx, new_source, (cursor, cursor), false);
                    ctx.memory_mut(|m| m.request_focus(egui::Id::new(EDITOR_ID)));
                }
                Some("save") => {
                    let valid = !popup.target_buf.trim().is_empty()
                        && (popup.link.kind == LinkKind::Url
                            || popup.link.kind == LinkKind::Wiki
                            || !popup.label_buf.trim().is_empty());
                    if valid {
                        let new_source = rewrite_link(
                            &self.cont.source,
                            &popup.link,
                            &popup.label_buf,
                            &popup.target_buf,
                        );
                        let cursor = popup.link.src.start;
                        self.cont_apply(&ctx, new_source, (cursor, cursor), false);
                        ctx.memory_mut(|m| m.request_focus(egui::Id::new(EDITOR_ID)));
                    } else {
                        self.cont.link_popup = Some(popup);
                    }
                }
                Some("cancel-edit") => {
                    popup.editing = false;
                    self.cont.link_popup = Some(popup);
                    ctx.memory_mut(|m| m.request_focus(egui::Id::new(EDITOR_ID)));
                }
                _ => {
                    if esc || outside {
                        ctx.memory_mut(|m| m.request_focus(egui::Id::new(EDITOR_ID)));
                    } else {
                        self.cont.link_popup = Some(popup);
                    }
                }
            }
        }

        // ---- selection toolbar ----
        if src_lo != src_hi {
            self.cont.toolbar_latch = Some((src_lo, src_hi));
        } else if ctx.input(|i| i.pointer.button_released(egui::PointerButton::Primary)) {
            // A click that collapsed the selection clears the
            // latch, unless it landed on the toolbar itself.
            let pos = ctx.input(|i| i.pointer.latest_pos());
            let on_bar = match (pos, self.cont.toolbar_rect) {
                (Some(p), Some(r)) => r.contains(p),
                _ => false,
            };
            if !on_bar && self.cont.link_prompt.is_none() {
                self.cont.toolbar_latch = None;
            }
        }
        if self.cont.toolbar_latch.is_some() || self.cont.link_prompt.is_some() {
            let (lo, hi) = self.cont.toolbar_latch.unwrap_or((src_lo, src_hi));
            if self.cont_toolbar(ui, pal, galley, galley_pos, lo, hi) {
                return;
            }
        }

        // ---- slash / wikilink menu ----
        if self.cont.menu.is_some() {
            if let Some((_, trig)) = active_trig {
                let anchor_disp = self.cont.disp.rev[trig.range.start.min(self.cont.disp.rev.len() - 1)];
                if let Some(rect) = char_rect(galley, galley_pos, anchor_disp) {
                    let menu_h = (menu_rows.len().max(1) as f32 * tokens::ROW_H
                        + tokens::S2)
                        .min(tokens::BLOCK_MENU_MAX_H + tokens::S2);
                    let below = rect.bottom() + tokens::S1;
                    let y = if below + menu_h > ctx.screen_rect().bottom() {
                        (rect.top() - tokens::S1 - menu_h).max(ctx.screen_rect().top())
                    } else {
                        below
                    };
                    let pos = egui::pos2(rect.left(), y);
                    let sel = self.cont.menu.as_ref().map(|m| m.sel).unwrap_or(0);
                    let notes_stage = self
                        .cont
                        .menu
                        .as_ref()
                        .is_some_and(|m| m.notes_stage);
                    let mut clicked_row: Option<usize> = None;
                    let mut hover_row: Option<usize> = None;
                    popover(&ctx, pal, "lifeos_cont_menu", pos, tokens::BLOCK_MENU_W, |ui, pal| {
                        if notes_stage {
                            ui.label(
                                egui::RichText::new("Link to note — type to filter")
                                    .size(tokens::TYPE_CAPTION.size)
                                    .color(pal.muted),
                            );
                            ui.add_space(tokens::S1);
                        }
                        egui::ScrollArea::vertical()
                            .id_salt("lifeos_cont_menu_scroll")
                            .max_height(tokens::BLOCK_MENU_MAX_H)
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
                                if menu_rows.is_empty() {
                                    ui.label(
                                        egui::RichText::new("No matches")
                                            .size(tokens::TYPE_UI.size)
                                            .color(pal.muted),
                                    );
                                }
                                for (i, row) in menu_rows.iter().enumerate() {
                                    let resp = menu_row_ui(ui, pal, row, i == sel);
                                    if resp.hovered() {
                                        hover_row = Some(i);
                                    }
                                    if resp.clicked() {
                                        clicked_row = Some(i);
                                    }
                                }
                            });
                    });
                    if let Some(i) = hover_row {
                        if let Some(m) = &mut self.cont.menu {
                            m.sel = i;
                        }
                    }
                    if let Some(i) = clicked_row {
                        self.cont_menu_choose(&ctx, i, trig, menu_rows);
                        ctx.memory_mut(|m| m.request_focus(egui::Id::new(EDITOR_ID)));
                        return;
                    }
                }
            }
        }

        // ---- missing-wikilink create offer ----
        if let Some((title, pos, _)) = self.cont.create_offer.clone() {
            let mut create = false;
            let mut cancel = false;
            let rect = popover(&ctx, pal, "lifeos_cont_create_offer", pos, 280.0, |ui, pal| {
                ui.label(
                    egui::RichText::new(format!("\"{title}\" does not exist yet"))
                        .size(tokens::TYPE_UI.size)
                        .color(pal.text),
                );
                ui.add_space(tokens::S2);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = tokens::S2;
                    if crate::components::primary_button(ui, pal, "Create note").clicked() {
                        create = true;
                    }
                    if crate::components::secondary_button(ui, pal, "Cancel").clicked() {
                        cancel = true;
                    }
                });
            });
            if let Some(offer) = &mut self.cont.create_offer {
                offer.2 = Some(rect);
            }
            let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
            let outside = clicked
                && pointer.is_some_and(|p| !rect.contains(p))
                && self.cont.create_offer.as_ref().is_some_and(|o| o.2.is_some());
            if create {
                self.cont.create_offer = None;
                if let Some(rel) = self.create_wiki_note(&title) {
                    self.open_view(TabView::Note(rel));
                }
            } else if cancel || esc || outside {
                self.cont.create_offer = None;
            }
        }
    }

    fn cont_follow_link(
        &mut self,
        ctx: &egui::Context,
        link: &LinkInfo,
        pos: egui::Pos2,
        src_primary: usize,
    ) {
        match link.kind {
            LinkKind::Wiki => {
                if link.missing {
                    cont_log(&format!("wiki-missing-click {}", link.target));
                    self.cont.create_offer = Some((link.target.clone(), pos, None));
                    // Restore cursor: the click was an offer,
                    // not an edit position.
                    self.cont_rebuild(ctx, src_primary, src_primary);
                } else if let Some(rel) = self.resolve_wiki(&link.target) {
                    cont_log(&format!("wiki-open {rel}"));
                    if self.dirty {
                        self.save_current();
                    }
                    self.open_view(TabView::Note(rel));
                }
            }
            LinkKind::Md | LinkKind::Url => {
                let dest = link.target.trim();
                if dest.starts_with("http://") || dest.starts_with("https://") {
                    ctx.open_url(egui::OpenUrl::new_tab(dest));
                } else if dest.ends_with(".md") {
                    if let Some(rel) =
                        crate::note_meta::resolve_vault_link(self.open_note.as_deref(), dest)
                    {
                        if self.vault.as_ref().is_some_and(|v| v.note_exists(&rel)) {
                            if self.dirty {
                                self.save_current();
                            }
                            self.open_view(TabView::Note(rel));
                            return;
                        }
                    }
                    self.status = format!("Linked note not found: {dest}");
                }
            }
        }
    }

    /// Selection toolbar above the selection (flips below
    /// near the clip top). Buttons never take keyboard
    /// focus; the link prompt field is the one exception.
    /// Returns true when an action was applied.
    fn cont_toolbar(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        galley: &egui::Galley,
        galley_pos: egui::Pos2,
        src_lo: usize,
        src_hi: usize,
    ) -> bool {
        let ctx = ui.ctx().clone();
        let disp_lo = self.cont.disp.rev[src_lo.min(self.cont.disp.rev.len() - 1)];
        let Some(sel_rect) = char_rect(galley, galley_pos, disp_lo) else {
            return false;
        };
        let bar_h = tokens::CONTROL_H + tokens::S2;
        let clip = ui.clip_rect();
        let y = if sel_rect.top() - bar_h - tokens::S1 < clip.top() {
            sel_rect.bottom() + tokens::S1
        } else {
            sel_rect.top() - bar_h - tokens::S1
        };
        let pos = egui::pos2(sel_rect.left(), y);
        self.cont.toolbar_rect = Some(Rect::from_min_size(
            pos,
            egui::vec2(280.0, bar_h + tokens::S2),
        ));

        if let Some(mut prompt) = self.cont.link_prompt.take() {
            let mut apply = false;
            let mut cancel = false;
            popover(&ctx, pal, "lifeos_cont_toolbar", pos, 280.0, |ui, pal| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = tokens::S2;
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut prompt.url)
                            .id(egui::Id::new("lifeos_cont_link_url"))
                            .hint_text("https://…")
                            .desired_width(180.0),
                    );
                    if prompt.focus {
                        resp.request_focus();
                        prompt.focus = false;
                    }
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        apply = true;
                    }
                    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        cancel = true;
                    }
                    if crate::components::primary_button(ui, pal, "Link").clicked() {
                        apply = true;
                    }
                });
            });
            if apply && !prompt.url.trim().is_empty() {
                let (new_source, lo, hi) = crate::liveedit::link_wrap(
                    &self.cont.source,
                    prompt.lo,
                    prompt.hi,
                    prompt.url.trim(),
                );
                self.cont_apply(&ctx, new_source, (hi, lo), false);
                ctx.memory_mut(|m| m.request_focus(egui::Id::new(EDITOR_ID)));
                return true;
            }
            if cancel {
                ctx.memory_mut(|m| m.request_focus(egui::Id::new(EDITOR_ID)));
                return true;
            }
            self.cont.link_prompt = Some(prompt);
            return false;
        }

        let mut action: Option<&str> = None;
        popover(&ctx, pal, "lifeos_cont_toolbar", pos, 196.0, |ui, pal| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = tokens::S1;
                for (label, act, tip) in [
                    ("B", "**", "Bold (Ctrl+B)"),
                    ("I", "*", "Italic (Ctrl+I)"),
                    ("S", "~~", "Strikethrough"),
                    ("<>", "`", "Code"),
                    ("Link", "link", "Link…"),
                ] {
                    let (rect, resp) = ui.allocate_exact_size(
                        egui::vec2(if label == "Link" { 44.0 } else { 32.0 }, tokens::CONTROL_H),
                        Sense::click(),
                    );
                    if resp.hovered() {
                        ui.painter()
                            .rect_filled(rect, tokens::RADIUS_CONTROL, pal.hover);
                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        label,
                        egui::FontId::new(
                            tokens::TYPE_UI.size,
                            egui::FontFamily::Name("Paragraph-Bold".into()),
                        ),
                        pal.text,
                    );
                    let resp = resp.on_hover_text(tip);
                    if resp.clicked() {
                        cont_log(&format!("toolbar {act} sel={src_lo}..{src_hi}"));
                        action = Some(act);
                    }
                }
            });
        });
        match action {
            Some("link") => {
                self.cont.link_prompt = Some(LinkPrompt {
                    lo: src_lo,
                    hi: src_hi,
                    url: String::new(),
                    focus: true,
                });
                true
            }
            Some(marker) => {
                let (new_source, lo, hi) =
                    crate::liveedit::wrap_toggle(&self.cont.source, src_lo, src_hi, marker);
                self.cont_apply(&ctx, new_source, (hi, lo), false);
                ctx.memory_mut(|m| m.request_focus(egui::Id::new(EDITOR_ID)));
                true
            }
            None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts<'a>(folded: &'a HashSet<String>, existing: &'a HashSet<String>) -> BuildOpts<'a> {
        BuildOpts { folded, existing }
    }

    const SRC: &str = "# Title\nPlain **bold** and *it* and ~~gone~~ and `c` and [txt](http://x) and [[Other Note]] and [[Missing One|alias]].\n- item\n- [ ] task\n- [x] done task\n> quote\n![alt](img.png)\n| A | B |\n| --- | --- |\nनेपाली तत्त्व";

    #[test]
    fn symbols_never_shown_even_on_cursor_line() {
        let folded = HashSet::new();
        let mut existing = HashSet::new();
        existing.insert("other note".to_string());
        let d = build_display(SRC, 1, &opts(&folded, &existing));
        let lines: Vec<&str> = d.text.lines().collect();
        assert_eq!(lines[0], "Title");
        // Cursor line is line 1: symbols still hidden, links
        // are icon-slot + name pills.
        assert_eq!(
            lines[1],
            "Plain bold and it and gone and c and \u{2003}txt and \u{2003}Other Note and \u{2003}alias."
        );
        assert_eq!(lines[2], "• item");
        assert_eq!(lines[3], "□ task");
        assert_eq!(lines[4], "✓ done task");
        assert_eq!(lines[5], "| quote");
        assert_eq!(lines[6], "■ alt");
        assert_eq!(lines[7], "\u{a0}\u{a0}"); // table placeholder row; overlay paints the grid
        assert_eq!(lines[9], "नेपाली तत्त्व");
        assert!(d.map.windows(2).all(|w| w[0] <= w[1]));
        assert_eq!(*d.map.last().unwrap(), SRC.chars().count());
        assert_eq!(d.styles.len(), d.text.chars().count());
        // Wikilinks recorded; missing flagged.
        let wiki: Vec<&LinkInfo> = d.links.iter().filter(|l| l.kind == LinkKind::Wiki).collect();
        assert_eq!(wiki.len(), 2);
        assert!(!wiki[0].missing);
        assert!(wiki[1].missing);
        assert_eq!(d.checkboxes.len(), 2);
        assert_eq!(d.images.len(), 1);
    }

    #[test]
    fn wikilink_display_shows_alias_and_target() {
        let folded = HashSet::new();
        let existing = HashSet::new();
        let d = build_display(SRC, 9, &opts(&folded, &existing));
        let line = d.text.lines().nth(1).unwrap();
        assert_eq!(
            line,
            "Plain bold and it and gone and c and \u{2003}txt and \u{2003}Other Note and \u{2003}alias."
        );
        // Pill names recorded for the popup.
        let labels: Vec<&str> = d.links.iter().map(|l| l.label.as_str()).collect();
        assert_eq!(labels, ["txt", "Other Note", "alias"]);
    }

    #[test]
    fn cursor_line_stays_formatted() {
        let folded = HashSet::new();
        let existing = HashSet::new();
        for cursor in 0..10 {
            let d = build_display(SRC, cursor, &opts(&folded, &existing));
            assert!(!d.text.contains("**"), "cursor {cursor}: {}", d.text);
            assert!(!d.text.contains("[ ]"), "cursor {cursor}");
            assert!(!d.text.contains("[["));
            assert!(!d.text.contains("](http"));
        }
        let d = build_display(SRC, 0, &opts(&folded, &existing));
        assert_eq!(d.text.lines().next().unwrap(), "Title");
        let d = build_display(SRC, 3, &opts(&folded, &existing));
        assert_eq!(d.text.lines().nth(3).unwrap(), "□ task");
        // Bare URL shows host only.
        let d = build_display("see https://example.com/deep/page?q=1 end", 0, &opts(&folded, &existing));
        assert_eq!(d.text, "see \u{2003}example.com end");
        assert_eq!(d.links[0].label, "example.com");
        assert_eq!(d.links[0].target, "https://example.com/deep/page?q=1");
    }

    #[test]
    fn typing_and_delete_sync_untouched_lines() {
        let folded = HashSet::new();
        let existing = HashSet::new();
        let d = build_display(SRC, 2, &opts(&folded, &existing));
        // Type "X" at end of "- item" display line.
        let pos = d.text.lines().take(3).map(|l| l.chars().count() + 1).sum::<usize>() - 1;
        let mut nd: Vec<char> = d.text.chars().collect();
        nd.insert(pos, 'X');
        let nd: String = nd.into_iter().collect();
        let (src, _) = apply_display_edit(SRC, &d, &nd, pos + 1);
        let before: Vec<&str> = SRC.lines().collect();
        let after: Vec<&str> = src.lines().collect();
        assert_eq!(after[2], "- itemX");
        for i in 0..before.len() {
            if i != 2 {
                assert_eq!(before[i], after[i], "line {i} reformatted");
            }
        }
    }

    #[test]
    fn delete_selection_spanning_hidden_symbols() {
        let folded = HashSet::new();
        let existing = HashSet::new();
        let d = build_display(SRC, 9, &opts(&folded, &existing));
        let sel_end = "Title\nPlain".chars().count();
        let nd: String = d.text.chars().skip(sel_end).collect();
        let (src, cur) = apply_display_edit(SRC, &d, &nd, 0);
        assert!(src.starts_with(" **bold**"), "got {src:?}");
        assert_eq!(cur, 0);
    }

    #[test]
    fn folding_hides_section_and_toggle() {
        let src = "# A\nbody a\n## B\nbody b\n# C\nbody c\n<details><summary>More</summary>\nhidden toggle\n</details>\nafter";
        let existing = HashSet::new();
        let d0 = build_display(src, 0, &opts(&HashSet::new(), &existing));
        let key_a = d0.headings.iter().find(|h| h.src_line == 0).unwrap().key.clone();
        let key_t = d0.headings.iter().find(|h| h.level == 7).unwrap().key.clone();
        let mut folded = HashSet::new();
        folded.insert(key_a);
        folded.insert(key_t);
        let d = build_display(src, 4, &opts(&folded, &existing));
        assert_eq!(d.text, "A\nC\nbody c\n> More\nafter");
        assert!(d.hidden_lines.contains(&1));
        assert!(d.hidden_lines.contains(&7));
        // Map still covers the whole source.
        assert_eq!(*d.map.last().unwrap(), src.chars().count());
    }

    #[test]
    fn slash_trigger_rules() {
        assert_eq!(slash_trigger("/", 1).unwrap().query, "");
        assert_eq!(slash_trigger("text /hea", 9).unwrap().query, "hea");
        assert_eq!(slash_trigger("  /tab", 6).unwrap().query, "tab");
        // URLs and paths never trigger.
        assert!(slash_trigger("https://example.com", 8).is_none());
        assert!(slash_trigger("a/b", 3).is_none());
        assert!(slash_trigger("see http://x /", 14).is_some());
        // Code fence and inline code never trigger.
        assert!(slash_trigger("```\n/code", 8).is_none());
        assert!(slash_trigger("`/code`", 6).is_none());
        assert!(slash_trigger("`code` /hea", 11).is_some());
    }

    #[test]
    fn wiki_trigger_rules() {
        assert_eq!(wiki_trigger("[[", 2).unwrap().query, "");
        assert_eq!(wiki_trigger("see [[My Note", 13).unwrap().query, "My Note");
        assert!(wiki_trigger("[[Done]]", 8).is_none());
        // Inside a closed link: editing, no menu.
        assert!(wiki_trigger("[[Ghost Note]] here", 5).is_none());
        assert!(wiki_trigger("[[Ghost Note]] [[New", 20).is_some());
        assert!(wiki_trigger("```\n[[x", 7).is_none());
        assert!(wiki_trigger("![[img", 6).is_none());
        assert!(wiki_trigger("[single", 7).is_none());
    }

    #[test]
    fn rewrite_wikilinks_rename_move_prefix() {
        let text = "Link [[Old Note]] and [[Old Note|see this]] and [[Folder/Old Note]] and [[Other]].\n`[[Old Note]]` in code\n```\n[[Old Note]] fenced\n```";
        let (out, n) = rewrite_wikilinks(text, "Old Note", "New Note", "Folder/Old Note", "Folder/New Note", false);
        assert_eq!(n, 3);
        assert!(out.contains("[[New Note]] and [[New Note|see this]] and [[Folder/New Note]] and [[Other]]"));
        assert!(out.contains("`[[Old Note]]` in code"));
        assert!(out.contains("[[Old Note]] fenced"));
        // Folder prefix move only rewrites path forms.
        let (out2, n2) = rewrite_wikilinks("[[Old/Note]] [[Note]]", "", "", "Old", "New", true);
        assert_eq!(n2, 1);
        assert_eq!(out2, "[[New/Note]] [[Note]]");
    }

    #[test]
    fn strip_marker_backspace() {
        assert_eq!(
            strip_marker_at("- [ ] task", 6).unwrap(),
            ("task".to_string(), 0)
        );
        assert_eq!(strip_marker_at("## Head", 3).unwrap(), ("Head".to_string(), 0));
        assert_eq!(
            strip_marker_at("  - item", 4).unwrap(),
            ("  item".to_string(), 2)
        );
        assert!(strip_marker_at("- item", 3).is_none());
        assert!(strip_marker_at("plain", 0).is_none());
    }

    #[test]
    fn devanagari_mapping_and_typing() {
        let src = "- तत्त्व क्षत्रिय\n**ज्ञानी** काठमाडौं";
        let folded = HashSet::new();
        let existing = HashSet::new();
        let d = build_display(src, 0, &opts(&folded, &existing));
        assert_eq!(d.text.lines().nth(1).unwrap(), "ज्ञानी काठमाडौं");
        let disp_idx = d.text.chars().position(|c| c == 'क').unwrap();
        let src_idx = d.map[disp_idx];
        assert_eq!(src.chars().nth(src_idx), Some('क'));
        assert_eq!(d.rev[src_idx], disp_idx);
    }

    #[test]
    fn fence_and_divider_rows() {
        let src = "a\n```rust\ncode\n```\n---\nb";
        let folded = HashSet::new();
        let existing = HashSet::new();
        let d = build_display(src, 0, &opts(&folded, &existing));
        let lines: Vec<&str> = d.text.lines().collect();
        assert_eq!(lines.len(), 6);
        assert_eq!(lines[1], "");
        assert_eq!(lines[2], "code");
        assert_eq!(lines[3], "");
        assert!(lines[4].chars().all(|c| c == '—'));
        // Divider/fence symbols hidden on the cursor line too.
        let d2 = build_display(src, 4, &opts(&folded, &existing));
        assert!(d2.text.lines().nth(4).unwrap().chars().all(|c| c == '—'));
        let d3 = build_display(src, 1, &opts(&folded, &existing));
        assert_eq!(d3.text.lines().nth(1).unwrap(), "");
    }

    #[test]
    fn split_prefix_frontmatter_and_h1() {
        let (p, s) = split_prefix("---\nicon: x\n---\n# Title\n\nBody");
        assert_eq!(p, "---\nicon: x\n---\n# Title\n\n");
        assert_eq!(s, "Body");
        let (p, s) = split_prefix("Body only");
        assert_eq!(p, "");
        assert_eq!(s, "Body only");
        let (p, s) = split_prefix("# Only title");
        assert_eq!(p, "# Only title");
        assert_eq!(s, "");
        assert_eq!(compose_body(&p, "typed"), "# Only title\ntyped");
    }


    #[test]
    fn table_grid_aligns_and_cursor_row_is_raw() {
        let src = "Intro\n| Name | Age | City |\n| :--- | ---: | :---: |\n| Al | 9 | KTM |\n| Bishant | 100 | Pokhara |\nAfter";
        let folded = HashSet::new();
        let existing = HashSet::new();
        let d = build_display(src, 0, &opts(&folded, &existing));
        // Rendered rows are placeholders; the overlay
        // paints cells at exact shared column widths.
        assert_eq!(d.table_rows.len(), 4);
        assert!(d.table_rows[0].head && d.table_rows[1].sep);
        let cell_text = |row: usize, col: usize| -> String {
            d.table_rows[row].cells[col]
                .segments
                .iter()
                .map(|(t, _)| t.as_str())
                .collect()
        };
        assert_eq!(cell_text(0, 0), "Name");
        assert_eq!(cell_text(3, 0), "Bishant");
        assert_eq!(d.table_rows[2].cells[1].align, Align::Right);
        assert_eq!(d.table_rows[2].cells[2].align, Align::Center);
        // Column widths sum exactly to the column width
        // and are identical for every row of the block.
        for trow in &d.table_rows {
            let widths = table_col_widths(&trow.col_weights, 680.0);
            assert_eq!(widths.len(), 3);
            assert!((widths.iter().sum::<f32>() - 680.0).abs() < 0.01);
            assert!(widths.iter().all(|w| *w >= 64.0));
        }
        assert!(d.map.windows(2).all(|w| w[0] <= w[1]));
        // Cursor row shows raw Markdown; others stay grid.
        let d2 = build_display(src, 3, &opts(&folded, &existing));
        let lines2: Vec<&str> = d2.text.lines().collect();
        assert_eq!(lines2[3], "| Al | 9 | KTM |");
        assert_eq!(lines2[4], "\u{a0}\u{a0}\u{a0}");
        // Cell edit on the raw row rewrites only that row:
        // type "ex" after "Al" in display, sync to source.
        let pos = d2.text.chars().collect::<Vec<_>>()
            .windows(2).position(|w| w == ['A', 'l']).unwrap() + 2;
        let mut nd: Vec<char> = d2.text.chars().collect();
        nd.splice(pos..pos, ['e', 'x']);
        let nd: String = nd.into_iter().collect();
        let (new_src, _) = apply_display_edit(src, &d2, &nd, pos + 2);
        let before: Vec<&str> = src.lines().collect();
        let after: Vec<&str> = new_src.lines().collect();
        assert_eq!(after[3], "| Alex | 9 | KTM |");
        for i in [0, 1, 2, 4, 5] {
            assert_eq!(before[i], after[i], "line {i} changed");
        }
        // Untouched table round-trips byte-identical: a
        // no-op display edit changes nothing.
        let (same, _) = apply_display_edit(src, &d, &d.text.clone(), 0);
        assert_eq!(same, src);
    }

    #[test]
    fn table_wide_cell_wraps_in_grid_not_source() {
        let long = "word ".repeat(30);
        let src = format!("| A | B |\n| --- | --- |\n| {} | y |", long.trim());
        let folded = HashSet::new();
        let existing = HashSet::new();
        let d = build_display(&src, 0, &opts(&folded, &existing));
        // Full cell text is kept for the overlay (it wraps
        // at the column width); source is untouched.
        let cell: String = d.table_rows[2].cells[0]
            .segments
            .iter()
            .map(|(t, _)| t.as_str())
            .collect();
        assert_eq!(cell, long.trim());
        let (same, _) = apply_display_edit(&src, &d, &d.text.clone(), 0);
        assert_eq!(same, src);
        let d2 = build_display(&src, 2, &opts(&folded, &existing));
        assert!(d2.text.lines().nth(2).unwrap().contains(long.trim()));
    }

    #[test]
    fn document_rhythm_and_list_indent() {
        // Headless layout with the app's named families
        // bound to egui defaults (reserve test pattern).
        let pal = crate::theme::palette(true);
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let prop = fonts.families[&egui::FontFamily::Proportional].clone();
        for name in ["Paragraph", "Paragraph-Bold", "Paragraph-Italic"] {
            fonts.families.insert(egui::FontFamily::Name(name.into()), prop.clone());
        }
        ctx.set_fonts(fonts);
        let folded = HashSet::new();
        let existing = HashSet::new();
        let layout = |src: &str, cursor: usize, wrap: f32| {
            let d = build_display(src, cursor, &opts(&folded, &existing));
            let mut rows: Vec<(f32, f32, String)> = Vec::new();
            let mut total = 0.0;
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let g = layout_galley(ui, &d.text.clone(), &d, &pal, wrap, None, &[]);
                    total = g.size().y;
                    for row in &g.rows {
                        rows.push((
                            row.rect.height(),
                            row.glyphs.first().map(|g| g.pos.x).unwrap_or(-1.0),
                            row.glyphs.iter().map(|g| g.chr).collect(),
                        ));
                    }
                });
            });
            (d, rows, total)
        };
        // 12px between paragraphs (blank line), 32px
        // above a heading, 12px below it.
        let (_, rows, _) = layout("Para one\n\nPara two\n\n## Head\n\nBody", 99, 680.0);
        let heights: Vec<f32> = rows.iter().map(|r| r.0).collect();
        assert_eq!(heights, vec![24.0, 12.0, 24.0, 32.0, 28.0, 12.0, 24.0], "{rows:?}"); // 15/24 note text
        // Touching blocks get the same space with no
        // blank line; list items stay tight.
        let (_, rows, _) = layout("Para\n## Head\nBody\n- one\n- two\nAfter", 99, 680.0);
        let heights: Vec<f32> = rows.iter().map(|r| r.0).collect();
        assert_eq!(heights, vec![56.0, 40.0, 36.0, 24.0, 36.0, 24.0], "{rows:?}");
        // 24px indent per list level; content starts at
        // (level + 1) * 24 for bullet, number, checkbox.
        let (d, rows, _) = layout("- top\n  - nested\n    1. deep\n- [ ] task", 99, 680.0);
        assert_eq!(d.lists.len(), 4);
        assert_eq!(d.lists.iter().map(|l| l.level).collect::<Vec<_>>(), vec![0, 1, 2, 0]);
        assert_eq!(d.checkboxes.len(), 1);
        assert_eq!(d.checkboxes[0].level, 0);
        // Marker x positions: 0, 24, 48, 0.
        let marker_x: Vec<f32> = rows.iter().map(|r| r.1).collect();
        assert_eq!(marker_x, vec![0.0, 24.0, 48.0, 0.0], "{rows:?}");
        // Whole-image geometry: max column width, caption
        // below; small images never upscale; height cap.
        assert_eq!(
            whole_image_geometry([1360, 720], 680.0, true, None, ImgAlign::Left),
            (680.0, 360.0, 378.0, 0.0) // + caption 11/14 + S1
        );
        assert_eq!(
            whole_image_geometry([200, 100], 680.0, false, None, ImgAlign::Left),
            (200.0, 100.0, 100.0, 0.0)
        );
        let (w, h, _, _) =
            whole_image_geometry([600, 1200], 680.0, false, None, ImgAlign::Left);
        assert_eq!((w, h), (240.0, 480.0));
        // Explicit width keeps proportions, clamps to the
        // column; alignment offsets within the column.
        assert_eq!(
            whole_image_geometry([800, 400], 680.0, false, Some(400.0), ImgAlign::Centre),
            (400.0, 200.0, 200.0, 140.0)
        );
        assert_eq!(
            whole_image_geometry([800, 400], 680.0, false, Some(900.0), ImgAlign::Right),
            (680.0, 340.0, 340.0, 0.0)
        );
        // Full spans the column even for a small image.
        assert_eq!(
            whole_image_geometry([200, 100], 680.0, false, None, ImgAlign::Full),
            (680.0, 340.0, 340.0, 0.0)
        );
        // Inline image stretches its line to 40px at most.
        assert_eq!(INLINE_IMAGE_H, 40.0);
        // Cursor is 1.2x the font, never row height.
        assert!((cursor_height(16.0) - 19.2).abs() < 0.01);
        assert!((cursor_height(24.0) - 28.8).abs() < 0.01);
    }

    #[test]
    fn image_params_embed_and_rewrite() {
        // Obsidian-style parameters in the alt text.
        assert_eq!(
            parse_image_alt("My caption|center|400"),
            ("My caption".to_string(), ImgAlign::Centre, Some(400.0))
        );
        assert_eq!(
            parse_image_alt("caption|400"),
            ("caption".to_string(), ImgAlign::Left, Some(400.0))
        );
        assert_eq!(
            parse_image_alt("just a caption"),
            ("just a caption".to_string(), ImgAlign::Left, None)
        );
        assert_eq!(
            parse_image_alt("right|300x200"),
            ("".to_string(), ImgAlign::Right, Some(300.0))
        );
        assert_eq!(format_image_alt("cap", ImgAlign::Centre, Some(400.0)), "cap|center|400");
        assert_eq!(format_image_alt("cap", ImgAlign::Left, None), "cap");
        assert_eq!(format_image_alt("cap", ImgAlign::Full, Some(400.0)), "cap|full");

        let folded = HashSet::new();
        let existing = HashSet::new();
        // Whole-line Markdown image with parameters.
        let src = "Before\n\n![Diagram|center|400](assets/d.png)\n\nAfter";
        let d = build_display(src, 0, &opts(&folded, &existing));
        assert_eq!(d.images.len(), 1);
        let img = &d.images[0];
        assert!(img.whole && !img.embed);
        assert_eq!(img.caption, "Diagram");
        assert_eq!(img.align, ImgAlign::Centre);
        assert_eq!(img.width, Some(400.0));
        // Rewrite touches only the image line.
        let out = rewrite_image(src, img, "Diagram", ImgAlign::Right, Some(300.0), "assets/d.png");
        assert_eq!(out, "Before\n\n![Diagram|right|300](assets/d.png)\n\nAfter");
        // Double-click reset: width cleared, caption kept.
        let out = rewrite_image(src, img, "Diagram", ImgAlign::Left, None, "assets/d.png");
        assert_eq!(out, "Before\n\n![Diagram](assets/d.png)\n\nAfter");

        // Embed form parses and keeps its form on rewrite.
        let src2 = "Text\n![[assets/cat.png|Cat|center|320]]\nEnd";
        let d2 = build_display(src2, 0, &opts(&folded, &existing));
        assert_eq!(d2.images.len(), 1);
        let img2 = &d2.images[0];
        assert!(img2.whole && img2.embed);
        assert_eq!(img2.dest, "assets/cat.png");
        assert_eq!(img2.caption, "Cat");
        assert_eq!(img2.width, Some(320.0));
        let out2 = rewrite_image(src2, img2, "Cat", ImgAlign::Full, None, "assets/cat.png");
        assert_eq!(out2, "Text\n![[assets/cat.png|Cat|full]]\nEnd");
        // Plain embed, no parameters.
        let d3 = build_display("![[assets/cat.png]]", 99, &opts(&folded, &existing));
        assert_eq!(d3.images.len(), 1);
        assert_eq!(d3.images[0].caption, "");
        // Inline embed inside a paragraph.
        let d4 = build_display("a ![[assets/cat.png|200]] b", 99, &opts(&folded, &existing));
        assert_eq!(d4.images.len(), 1);
        assert!(!d4.images[0].whole);
        assert_eq!(d4.images[0].width, Some(200.0));
    }

    #[test]
    fn inline_image_segment_and_mapping() {
        let src = "Before ![cat pic](assets/cat.png) after text\nNext line";
        let folded = HashSet::new();
        let existing = HashSet::new();
        let d = build_display(src, 1, &opts(&folded, &existing));
        assert_eq!(d.images.len(), 1);
        let img = &d.images[0];
        assert!(!img.whole);
        assert_eq!(img.alt, "cat pic");
        assert_eq!(img.disp.end - img.disp.start, INLINE_IMAGE_CHARS);
        assert!(d.styles[img.disp.start].inline_image);
        // Text after the image maps to its true source index.
        let after_disp = d.text.chars().collect::<Vec<_>>()
            .windows(5).position(|w| w == ['a', 'f', 't', 'e', 'r']).unwrap();
        let after_src = src.find("after").unwrap();
        assert_eq!(d.map[after_disp], after_src);
        assert_eq!(d.rev[after_src], after_disp);
        assert!(d.map.windows(2).all(|w| w[0] <= w[1]));
        // Cursor line: picture placeholder only, path hidden.
        let d2 = build_display(src, 0, &opts(&folded, &existing));
        assert!(!d2.text.contains("cat.png"));
        assert_eq!(d2.images.len(), 1);
        // Deleting the whole segment deletes the Markdown.
        let nd: String = d.text.chars().take(img.disp.start)
            .chain(d.text.chars().skip(img.disp.end)).collect();
        let (new_src, _) = apply_display_edit(src, &d, &nd, img.disp.start);
        assert_eq!(new_src, "Before  after text\nNext line");
        // Missing image still records dest for the chip.
        let d3 = build_display("x ![gone](assets/nope.png) y", 5, &opts(&folded, &existing));
        assert_eq!(d3.images[0].dest, "assets/nope.png");
    }

    #[test]
    fn cursor_line_never_changes_layout() {
        // Headless egui layout: a wrapping bold line must
        // occupy the same height with symbols shown (cursor
        // on it) and hidden (cursor elsewhere).
        let pal = crate::theme::palette(true);
        let ctx = egui::Context::default();
        // Bind the app's named families to egui's defaults.
        let mut fonts = egui::FontDefinitions::default();
        let prop = fonts.families[&egui::FontFamily::Proportional].clone();
        for name in ["Paragraph", "Paragraph-Bold", "Paragraph-Italic"] {
            fonts.families.insert(egui::FontFamily::Name(name.into()), prop.clone());
        }
        ctx.set_fonts(fonts);
        let wrap = 320.0;
        let src = "A **very bold statement** that keeps going with **more bold words** and plain words to wrap around the column edge surely\nFollowing line stays put";
        let folded = HashSet::new();
        let existing = HashSet::new();
        let heights: Vec<f32> = [0usize, 1].iter().map(|&cursor| {
            let d = build_display(src, cursor, &opts(&folded, &existing));
            let mut h = 0.0;
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    h = layout_galley(ui, &d.text.clone(), &d, &pal, wrap, None, &[]).size().y;
                });
            });
            h
        }).collect();
        assert!(
            (heights[0] - heights[1]).abs() < 0.6,
            "shown {} vs hidden {}",
            heights[0], heights[1]
        );
        // Inline image line: same height raw vs rendered.
        let src2 = "Text ![cat](assets/cat.png) more text here\nFollowing";
        let heights2: Vec<f32> = [0usize, 1].iter().map(|&cursor| {
            let d = build_display(src2, cursor, &opts(&folded, &existing));
            let mut h = 0.0;
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    h = layout_galley(ui, &d.text.clone(), &d, &pal, wrap, None, &[]).size().y;
                });
            });
            h
        }).collect();
        assert!(
            (heights2[0] - heights2[1]).abs() < 0.6,
            "image raw {} vs rendered {}",
            heights2[0], heights2[1]
        );
    }




    #[test]
    fn snap_cursor_out_of_markers_and_images() {
        let folded = HashSet::new();
        let existing = HashSet::new();
        let src = "## Head\n- item\n> quote\n![cap|center|320](assets/a.png)\nend";
        let d = build_display(src, 0, &opts(&folded, &existing));
        assert_eq!(snap_cursor(&d, 0), 3); // heading content
        assert_eq!(snap_cursor(&d, 2), 3);
        let bullet = src.find("- item").unwrap();
        assert_eq!(snap_cursor(&d, bullet), bullet + 2);
        let quote = src.find("> quote").unwrap();
        assert_eq!(snap_cursor(&d, quote + 1), quote + 2);
        let img = src.find("![").unwrap();
        assert_eq!(snap_cursor(&d, img + 3), img + "![cap|center|320](assets/a.png)".len());
        // Whole-line image display: caption only, no params/path.
        assert!(d.text.contains("■ cap"));
        assert!(!d.text.contains("center"));
        assert!(!d.text.contains("assets/a.png"));
    }

    #[test]
    fn grapheme_clusters_devanagari() {
        // तत्त्व = त + त्त्व: the conjunct cluster stays whole.
        let chars: Vec<char> = "तत्त्व".chars().collect();
        assert_eq!(prev_cluster_start(&chars, chars.len()), 1);
        let chars: Vec<char> = "काठमाडौं".chars().collect();
        // Last cluster is डौं (base + vowel sign + anusvara).
        let start = prev_cluster_start(&chars, chars.len());
        assert_eq!(chars[start..].iter().collect::<String>(), "डौं");
        assert_eq!(next_cluster_end(&chars, start), chars.len());
        let chars: Vec<char> = "aé b".chars().collect();
        assert_eq!(prev_cluster_start(&chars, 2), 1);
    }

    #[test]
    fn word_delete_ranges() {
        assert_eq!(word_range_left("hello world", 11), 6..11);
        assert_eq!(word_range_left("hello world ", 12), 6..12);
        assert_eq!(word_range_left("hello\nworld", 6), 6..6);
        assert_eq!(word_range_right("hello world", 0), 0..5);
        assert_eq!(word_range_right("hello  world", 5), 5..12);
    }

    #[test]
    fn link_rewrite_and_remove() {
        let folded = HashSet::new();
        let existing = HashSet::new();
        let src = "a [Old](https://old.example) b [[Note|alias]] c https://x.example/p";
        let d = build_display(src, 0, &opts(&folded, &existing));
        assert_eq!(d.links.len(), 3);
        let out = rewrite_link(src, &d.links[0], "New", "https://new.example");
        assert!(out.contains("[New](https://new.example)"));
        assert!(out.contains("[[Note|alias]]"));
        let out = rewrite_link(src, &d.links[1], "", "Other");
        assert!(out.contains("[[Other]]"));
        let (out, _) = remove_link(src, &d.links[0]);
        assert_eq!(out, "a Old b [[Note|alias]] c https://x.example/p");
        let (out, _) = remove_link(src, &d.links[2]);
        assert!(out.ends_with("c x.example"));
    }

    #[test]
    fn strip_ordered_and_whole_line_delete() {
        assert_eq!(strip_marker_at("3. item", 3).unwrap(), ("item".into(), 0));
        assert_eq!(line_marker_len("  - [ ] x"), Some(8));
        let src = "a\n![cap](x.png)\nb";
        let img = src.find("![").unwrap();
        let (range, cursor) = whole_line_delete_range(src, img..img + 12);
        assert_eq!(range, 2..16);
        assert_eq!(cursor, 2);
    }

    #[test]
    fn ime_guard_commit_frame_suppresses_and_strips() {
        use egui::{Event, ImeEvent, Key, Modifiers};
        let key = |k: Key| Event::Key {
            key: k,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        // Preedit: composing + suppress, keys stripped.
        let (comp, supp, ev) = ime_guard(false, &[
            Event::Ime(ImeEvent::Preedit("त".into())),
            key(Key::Enter),
        ]);
        assert!(comp && supp);
        assert_eq!(ev.len(), 1);
        // Commit + Enter same frame: not composing, still
        // suppressed, Enter gone, duplicate Text dropped.
        let (comp, supp, ev) = ime_guard(true, &[
            Event::Ime(ImeEvent::Commit("तत्त्व".into())),
            Event::Text("तत्त्व".into()),
            key(Key::Enter),
            key(Key::Tab),
        ]);
        assert!(!comp && supp);
        assert_eq!(ev.len(), 1, "{ev:?}");
        // Empty preedit clears composition but suppresses.
        let (comp, supp, _) = ime_guard(true, &[Event::Ime(ImeEvent::Preedit(String::new()))]);
        assert!(!comp && supp);
        // Plain typing untouched.
        let (comp, supp, ev) = ime_guard(false, &[Event::Text("a".into()), key(Key::Enter)]);
        assert!(!comp && !supp && ev.len() == 2);
        // Enabled/Disabled alone do not suppress.
        let (_, supp, _) = ime_guard(false, &[Event::Ime(ImeEvent::Enabled), key(Key::Tab)]);
        assert!(!supp);
    }

    #[test]
    fn big_note_display_build_is_linear_enough() {
        let src = (0..1000)
            .map(|i| format!("Line {i} with **bold** and [[Note {i}]] and `code` and - not a list"))
            .collect::<Vec<_>>()
            .join("\n");
        let folded = HashSet::new();
        let existing = HashSet::new();
        let t0 = Instant::now();
        let d = build_display(&src, 500, &opts(&folded, &existing));
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(d.text.lines().count(), 1000);
        // Generous bound: catches accidental O(n^2), not a
        // perf claim. Real numbers come from QA logging.
        assert!(ms < 2000.0, "build took {ms}ms");
    }
}
