//! Note icon / cover / description metadata (Part C Step 3).
//!
//! The Markdown file stays the record: `icon`, `cover`,
//! `cover_y` and `description` live in YAML frontmatter, and
//! only when the user sets them. Editing one key rewrites
//! only that key's line — other frontmatter keys and the
//! body after the closing delimiter stay byte-for-byte.
//! Folder icons and recent icons live in `.lifeos/` (see
//! widgets.rs); losing that file only resets the look.
//!
//! Emoji: egui cannot draw colour emoji, so a curated
//! 96-emoji subset of Noto Color Emoji (SIL OFL 1.1, see
//! assets/licenses/noto-emoji-OFL.txt) ships as 80px PNGs
//! (230,962 bytes total) and is decoded on demand into
//! textures. The full font is ~11 MB and is not bundled;
//! uploaded images cover anything outside the subset.

use std::path::{Path, PathBuf};

use eframe::egui::Color32;

use crate::icons::Icon;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct NoteMeta {
    pub icon: Option<String>,
    pub cover: Option<String>,
    /// Vertical focal point for an image cover, 0.0 (top)
    /// to 1.0 (bottom). Only written when set.
    pub cover_y: Option<f32>,
    pub description: Option<String>,
    /// Frontmatter `tags:` (inline `[a, b]`, comma list, or
    /// a `- item` block). Read-only here: LifeOS never
    /// rewrites the user's tags. Empty when unset.
    pub tags: Vec<String>,
    /// First body lines as plain text (Polish Part 5
    /// Grid/List previews). Read from the file head only;
    /// never written back to frontmatter.
    pub preview: Option<String>,
}

impl NoteMeta {
    pub fn is_empty(&self) -> bool {
        self.icon.is_none()
            && self.cover.is_none()
            && self.cover_y.is_none()
            && self.description.is_none()
            && self.tags.is_empty()
            && self.preview.is_none()
    }
}

// ---------------------------------------------------------------------------
// Frontmatter: locate, parse our keys, set/remove one key.
// ---------------------------------------------------------------------------

struct LineSpan {
    start: usize,
    /// End of the line content, excluding the newline.
    content_end: usize,
    /// Start of the next line (after the newline).
    next: usize,
}

fn line_spans(text: &str) -> Vec<LineSpan> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut start = 0;
    while start < text.len() {
        let mut end = start;
        while end < text.len() && bytes[end] != b'\n' {
            end += 1;
        }
        let next = if end < text.len() { end + 1 } else { end };
        let mut content_end = end;
        if content_end > start && bytes[content_end - 1] == b'\r' {
            content_end -= 1;
        }
        out.push(LineSpan { start, content_end, next });
        start = next;
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frontmatter {
    /// Byte offset of the opening `---` line (after a BOM).
    pub start: usize,
    /// Byte offset where the body begins (after the closing
    /// delimiter line and its newline).
    pub body_start: usize,
    close_start: usize,
}

/// Locate YAML frontmatter: the file (after an optional BOM)
/// opens with a `---` line and a later line closes it with
/// `---` or `...`. An unclosed opener is not frontmatter —
/// it is a thematic break in the body and stays visible.
pub fn frontmatter(text: &str) -> Option<Frontmatter> {
    let bom = if text.starts_with('\u{feff}') { 3 } else { 0 };
    let lines = line_spans(&text[bom..]);
    let first = lines.first()?;
    if text[bom + first.start..bom + first.content_end].trim() != "---" {
        return None;
    }
    for line in lines.iter().skip(1) {
        let content = text[bom + line.start..bom + line.content_end].trim();
        if content == "---" || content == "..." {
            return Some(Frontmatter {
                start: bom,
                body_start: bom + line.next,
                close_start: bom + line.start,
            });
        }
    }
    None
}

/// Byte offset where the note body starts (0 without
/// frontmatter). Rendered/Split hide everything before it;
/// Source shows the whole file.
pub fn body_start(text: &str) -> usize {
    frontmatter(text).map(|f| f.body_start).unwrap_or(0)
}

pub fn body_text(text: &str) -> &str {
    &text[body_start(text)..]
}

/// One top-level `key: value` line inside frontmatter.
/// Indented lines belong to a nested value and never match.
fn key_of(line: &str) -> Option<(&str, &str)> {
    if line.starts_with(|c: char| c.is_whitespace()) {
        return None;
    }
    let (key, value) = line.split_once(':')?;
    let key = key.trim();
    if key.is_empty()
        || !key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return None;
    }
    Some((key, value.trim()))
}

fn parse_scalar(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.is_empty() || raw == "~" || raw.eq_ignore_ascii_case("null") {
        return None;
    }
    if raw.starts_with('"') {
        if let Ok(s) = serde_json::from_str::<String>(raw) {
            return Some(s);
        }
        // Tolerate a trailing comment after the quoted scalar.
        if let Some(end) = raw[1..].find('"') {
            if let Ok(s) = serde_json::from_str::<String>(&raw[..end + 2]) {
                return Some(s);
            }
        }
        return Some(raw.trim_matches('"').to_string());
    }
    if raw.starts_with('\'') && raw.len() >= 2 {
        let inner = raw[1..].strip_suffix('\'').unwrap_or(&raw[1..]);
        return Some(inner.replace("''", "'"));
    }
    // Unquoted: an inline comment starts at " #".
    let value = match raw.find(" #") {
        Some(i) => raw[..i].trim_end(),
        None => raw,
    };
    if value.is_empty() {
        None
    } else {
        Some(value.to_string())
    }
}

/// One tag value, cleaned: quotes and a leading `#` go,
/// empty values drop out.
fn clean_tag(raw: &str) -> Option<String> {
    let tag = parse_scalar(raw)?;
    let tag = tag.trim().trim_start_matches('#').trim().to_string();
    (!tag.is_empty()).then_some(tag)
}

/// Parse the LifeOS keys plus read-only `tags:`. Other keys
/// are ignored here and preserved untouched by
/// `set_frontmatter_value`.
pub fn parse_meta(text: &str) -> NoteMeta {
    let mut meta = NoteMeta::default();
    let Some(fm) = frontmatter(text) else {
        return meta;
    };
    let mut in_tags_block = false;
    for line in text[fm.start..fm.close_start].lines().skip(1) {
        // `tags:` block list:
        //   tags:
        //     - design
        //     - career
        if in_tags_block {
            let item = line.trim();
            if let Some(rest) = item.strip_prefix("- ") {
                if let Some(tag) = clean_tag(rest) {
                    if !meta.tags.contains(&tag) {
                        meta.tags.push(tag);
                    }
                }
                continue;
            }
            if item == "-" {
                continue;
            }
            in_tags_block = false;
        }
        let Some((key, raw)) = key_of(line) else {
            continue;
        };
        match key {
            "icon" => meta.icon = parse_scalar(raw),
            "cover" => meta.cover = parse_scalar(raw),
            "description" => meta.description = parse_scalar(raw),
            "tags" | "tag" => {
                let raw = raw.trim();
                if raw.is_empty() {
                    in_tags_block = true;
                } else {
                    // [a, b] / a, b / single value.
                    let inner = raw
                        .strip_prefix('[')
                        .and_then(|r| r.strip_suffix(']'))
                        .unwrap_or(raw);
                    for part in inner.split(',') {
                        if let Some(tag) = clean_tag(part) {
                            if !meta.tags.contains(&tag) {
                                meta.tags.push(tag);
                            }
                        }
                    }
                }
            }
            "cover_y" => {
                meta.cover_y = parse_scalar(raw)
                    .and_then(|s| s.parse::<f32>().ok())
                    .map(normalize_cover_y);
            }
            _ => {}
        }
    }
    meta
}

pub fn normalize_cover_y(v: f32) -> f32 {
    if !v.is_finite() {
        return 0.5;
    }
    // Accept a hand-written percentage (0-100) as well as
    // the 0.0-1.0 form LifeOS writes.
    let v = if v > 1.0 && v <= 100.0 { v / 100.0 } else { v };
    v.clamp(0.0, 1.0)
}

fn quote_yaml(value: &str) -> String {
    // JSON string syntax is valid YAML double-quoted style
    // for the values LifeOS writes (no raw control chars:
    // descriptions are one line by construction).
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_string())
}

/// Set or remove one frontmatter key. `value` is the raw
/// scalar text to write (already quoted if needed).
/// Everything else — other keys, comments, the body — is
/// preserved byte-for-byte. Removing the last remaining
/// content removes the whole frontmatter block.
pub fn set_frontmatter_value(text: &str, key: &str, value: Option<&str>) -> String {
    let Some(fm) = frontmatter(text) else {
        return match value {
            None => text.to_string(),
            Some(v) => {
                let bom = if text.starts_with('\u{feff}') { "\u{feff}" } else { "" };
                let rest = &text[bom.len()..];
                format!("{bom}---\n{key}: {v}\n---\n{rest}")
            }
        };
    };
    let head = &text[..fm.start];
    let body = &text[fm.body_start..];
    // Lines between the delimiters, with their newlines.
    let inner_start = text[fm.start..]
        .find('\n')
        .map(|i| fm.start + i + 1)
        .unwrap_or(fm.close_start);
    let inner = &text[inner_start..fm.close_start];
    let newline = if inner.contains("\r\n") || text[fm.start..inner_start].contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut kept: Vec<String> = Vec::new();
    let mut replaced = false;
    for span in line_spans(inner) {
        let line = &inner[span.start..span.content_end];
        let is_key = key_of(line).is_some_and(|(k, _)| k == key);
        if is_key {
            if let Some(v) = value {
                if !replaced {
                    kept.push(format!("{key}: {v}"));
                    replaced = true;
                }
                // Duplicate keys for a LifeOS field collapse
                // to the one canonical line.
            }
            continue;
        }
        kept.push(line.to_string());
    }
    if let Some(v) = value {
        if !replaced {
            kept.push(format!("{key}: {v}"));
        }
    }
    if kept.iter().all(|l| l.trim().is_empty()) {
        // Nothing left: the block goes, the body stays exact.
        return format!("{head}{body}");
    }
    let mut out = String::with_capacity(text.len() + 64);
    out.push_str(head);
    out.push_str("---");
    out.push_str(newline);
    for line in &kept {
        out.push_str(line);
        out.push_str(newline);
    }
    out.push_str("---");
    out.push_str(newline);
    out.push_str(body);
    out
}

/// Set/remove a string metadata field (`icon`, `cover`,
/// `description`), quoting it for YAML.
pub fn set_meta_string(text: &str, key: &str, value: Option<&str>) -> String {
    match value {
        Some(v) => set_frontmatter_value(text, key, Some(&quote_yaml(v))),
        None => set_frontmatter_value(text, key, None),
    }
}

pub fn set_cover_y(text: &str, value: Option<f32>) -> String {
    match value {
        Some(v) => {
            let v = normalize_cover_y(v);
            let raw = format!("{v:.3}");
            let raw = raw.trim_end_matches('0').trim_end_matches('.');
            let raw = if raw.is_empty() { "0" } else { raw };
            set_frontmatter_value(text, "cover_y", Some(raw))
        }
        None => set_frontmatter_value(text, "cover_y", None),
    }
}

/// Read at most 64 KiB of a note and parse its metadata —
/// the sidebar/search path never reads whole bodies.
pub fn read_meta_head(path: &Path) -> Option<NoteMeta> {
    use std::io::Read;
    let mut buf = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(64 * 1024)
        .read_to_end(&mut buf)
        .ok()?;
    let text = String::from_utf8_lossy(&buf);
    // A frontmatter block cut off by the 64 KiB cap has no
    // closing delimiter in the slice; parse_meta then
    // returns defaults rather than guessing.
    let mut meta = parse_meta(&text);
    meta.preview = preview_from_body(&text);
    Some(meta)
}


/// First lines of the body as one plain-text preview
/// (Polish Part 5): frontmatter, a leading H1, blank lines,
/// image-only lines and Markdown markers are dropped; up to
/// about 240 characters are kept. Description (when set) is
/// preferred by the caller over this.
pub fn preview_from_body(text: &str) -> Option<String> {
    let body = body_text(text);
    let mut out = String::new();
    let mut seen_content = false;
    let mut in_fence = false;
    for raw in body.lines() {
        let line = raw.trim();
        if line.starts_with("```") || line.starts_with("~~~") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence || line.is_empty() {
            continue;
        }
        // Leading H1 is the title, already shown on the card.
        if !seen_content && line.starts_with("# ") {
            seen_content = true;
            continue;
        }
        seen_content = true;
        if line.starts_with("![")
            || line.starts_with('|')
            || line == "---"
            || line == "***"
        {
            continue;
        }
        let mut clean = line
            .trim_start_matches('#')
            .trim_start()
            .trim_start_matches('>')
            .trim_start()
            .to_string();
        for marker in ["- [ ] ", "- [x] ", "- [X] ", "- ", "* ", "+ "] {
            if let Some(rest) = clean.strip_prefix(marker) {
                clean = rest.to_string();
                break;
            }
        }
        // [text](url) / [[target|alias]] keep the words only.
        let mut words = String::with_capacity(clean.len());
        let chars: Vec<char> = clean.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            if chars[i] == '[' && chars.get(i + 1) == Some(&'[') {
                // [[target|alias]] keeps the alias/target only.
                if let Some(close) = (i + 2..chars.len().saturating_sub(1))
                    .find(|&j| chars[j] == ']' && chars[j + 1] == ']')
                {
                    let inner: String = chars[i + 2..close].iter().collect();
                    let inner = inner.rsplit('|').next().unwrap_or(&inner);
                    words.push_str(inner);
                    i = close + 2;
                    continue;
                }
            }
            if chars[i] == '[' {
                if let Some(close) = (i + 1..chars.len()).find(|&j| chars[j] == ']') {
                    let inner: String = chars[i + 1..close].iter().collect();
                    let inner = inner
                        .trim_start_matches('[')
                        .rsplit('|')
                        .next()
                        .unwrap_or(&inner)
                        .to_string();
                    words.push_str(&inner);
                    i = close + 1;
                    if chars.get(i) == Some(&'(') {
                        if let Some(end) =
                            (i + 1..chars.len()).find(|&j| chars[j] == ')')
                        {
                            i = end + 1;
                        }
                    }
                    continue;
                }
            }
            if !matches!(chars[i], '*' | '_' | '`' | '~') {
                words.push(chars[i]);
            }
            i += 1;
        }
        let words = words.trim();
        if words.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(words);
        if out.chars().count() >= 240 {
            break;
        }
    }
    let out: String = out.chars().take(240).collect();
    (!out.trim().is_empty()).then(|| out.trim().to_string())
}

// ---------------------------------------------------------------------------
// Icon and cover values
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub enum IconValue {
    Emoji(String),
    Lucide { name: String, color: Color32 },
    /// Image path as written (relative to the note, or to
    /// the vault root for folder icons).
    Image(String),
}

pub fn format_icon(value: &IconValue) -> String {
    match value {
        IconValue::Emoji(e) => format!("emoji:{e}"),
        IconValue::Lucide { name, color } => {
            format!("lucide:{name}:#{:02x}{:02x}{:02x}", color.r(), color.g(), color.b())
        }
        IconValue::Image(path) => format!("image:{path}"),
    }
}

fn is_image_path(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    [".png", ".jpg", ".jpeg", ".gif", ".webp"]
        .iter()
        .any(|ext| lower.ends_with(ext))
}

pub fn parse_icon(raw: &str) -> Option<IconValue> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    if let Some(rest) = raw.strip_prefix("emoji:") {
        let e = rest.trim();
        return (!e.is_empty()).then(|| IconValue::Emoji(e.to_string()));
    }
    if let Some(rest) = raw.strip_prefix("lucide:") {
        let (name, color) = match rest.rsplit_once(":#") {
            Some((name, hex)) => (
                name.trim().to_string(),
                parse_hex_color(&format!("#{hex}"))
                    .unwrap_or(crate::tokens::color::CLAY),
            ),
            None => (rest.trim().to_string(), crate::tokens::color::CLAY),
        };
        return Icon::from_name(&name).map(|_| IconValue::Lucide { name, color });
    }
    if let Some(rest) = raw.strip_prefix("image:") {
        let p = rest.trim();
        return (!p.is_empty()).then(|| IconValue::Image(p.to_string()));
    }
    // Hand-written shorthand: a path, a Lucide name, or a
    // bare emoji.
    if !raw.contains("://") && (is_image_path(raw) || raw.contains('/')) {
        return Some(IconValue::Image(raw.to_string()));
    }
    if Icon::from_name(raw).is_some() {
        return Some(IconValue::Lucide {
            name: raw.to_string(),
            color: crate::tokens::color::CLAY,
        });
    }
    Some(IconValue::Emoji(raw.to_string()))
}

#[derive(Debug, Clone, PartialEq)]
pub enum CoverValue {
    Color(Color32),
    Gradient { name: String, from: Color32, to: Color32 },
    Image(String),
}

pub fn format_cover(value: &CoverValue) -> String {
    match value {
        CoverValue::Color(c) => {
            format!("color:#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
        }
        CoverValue::Gradient { name, .. } => format!("gradient:{name}"),
        CoverValue::Image(path) => format!("image:{path}"),
    }
}

pub fn parse_cover(raw: &str) -> Option<CoverValue> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    if let Some(rest) = raw.strip_prefix("color:") {
        return parse_hex_color(rest.trim()).map(CoverValue::Color);
    }
    if let Some(rest) = raw.strip_prefix("gradient:") {
        let rest = rest.trim();
        if let Some(g) = GRADIENTS.iter().find(|g| g.name == rest) {
            return Some(CoverValue::Gradient {
                name: g.name.to_string(),
                from: g.from,
                to: g.to,
            });
        }
        // gradient:#aabbcc:#ddeeff
        let parts: Vec<&str> = rest.split(':').collect();
        if parts.len() == 2 {
            if let (Some(from), Some(to)) =
                (parse_hex_color(parts[0]), parse_hex_color(parts[1]))
            {
                return Some(CoverValue::Gradient {
                    name: "custom".to_string(),
                    from,
                    to,
                });
            }
        }
        return None;
    }
    if let Some(rest) = raw.strip_prefix("image:") {
        let p = rest.trim();
        return (!p.is_empty()).then(|| CoverValue::Image(p.to_string()));
    }
    if let Some(c) = parse_hex_color(raw) {
        return Some(CoverValue::Color(c));
    }
    if !raw.contains("://") && (is_image_path(raw) || raw.contains('/')) {
        return Some(CoverValue::Image(raw.to_string()));
    }
    None
}

pub fn parse_hex_color(s: &str) -> Option<Color32> {
    let s = s.trim().strip_prefix('#')?;
    if s.len() != 6 || !s.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let v = u32::from_str_radix(s, 16).ok()?;
    Some(Color32::from_rgb(
        (v >> 16) as u8,
        (v >> 8) as u8,
        v as u8,
    ))
}

pub fn hex_of(c: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

// ---------------------------------------------------------------------------
// Warm palettes (tokens only — see tokens::color::WARM_*)
// ---------------------------------------------------------------------------

pub struct NamedColor {
    pub name: &'static str,
    pub color: Color32,
}

/// Warm colours for Lucide icons and solid covers.
pub const WARM_COLORS: &[NamedColor] = &[
    NamedColor { name: "Clay", color: crate::tokens::color::WARM_CLAY },
    NamedColor { name: "Terracotta", color: crate::tokens::color::WARM_TERRACOTTA },
    NamedColor { name: "Sand", color: crate::tokens::color::WARM_SAND },
    NamedColor { name: "Gold", color: crate::tokens::color::WARM_GOLD },
    NamedColor { name: "Olive", color: crate::tokens::color::WARM_OLIVE },
    NamedColor { name: "Sage", color: crate::tokens::color::WARM_SAGE },
    NamedColor { name: "Rose", color: crate::tokens::color::WARM_ROSE },
    NamedColor { name: "Plum", color: crate::tokens::color::WARM_PLUM },
    NamedColor { name: "Cocoa", color: crate::tokens::color::WARM_COCOA },
    NamedColor { name: "Slate warm", color: crate::tokens::color::WARM_SLATE },
];

pub struct GradientDef {
    pub name: &'static str,
    pub label: &'static str,
    pub from: Color32,
    pub to: Color32,
}

/// Warm cover gradients. Stored by name so the frontmatter
/// stays readable; the colours themselves are tokens.
pub const GRADIENTS: &[GradientDef] = &[
    GradientDef { name: "ember", label: "Ember", from: crate::tokens::color::GRAD_EMBER_FROM, to: crate::tokens::color::GRAD_EMBER_TO },
    GradientDef { name: "dusk", label: "Dusk", from: crate::tokens::color::GRAD_DUSK_FROM, to: crate::tokens::color::GRAD_DUSK_TO },
    GradientDef { name: "moss", label: "Moss", from: crate::tokens::color::GRAD_MOSS_FROM, to: crate::tokens::color::GRAD_MOSS_TO },
    GradientDef { name: "sandstone", label: "Sandstone", from: crate::tokens::color::GRAD_SAND_FROM, to: crate::tokens::color::GRAD_SAND_TO },
    GradientDef { name: "rosewood", label: "Rosewood", from: crate::tokens::color::GRAD_ROSE_FROM, to: crate::tokens::color::GRAD_ROSE_TO },
    GradientDef { name: "himalaya", label: "Himalaya dawn", from: crate::tokens::color::GRAD_HIMA_FROM, to: crate::tokens::color::GRAD_HIMA_TO },
];

// ---------------------------------------------------------------------------
// Emoji catalog (curated Noto Color Emoji subset, OFL-1.1)
// ---------------------------------------------------------------------------

pub struct EmojiDef {
    pub emoji: &'static str,
    pub name: &'static str,
    pub keywords: &'static str,
    pub png: &'static [u8],
}

pub const EMOJI: &[EmojiDef] = &[
    EmojiDef { emoji: "😀", name: "grinning face", keywords: "smile happy", png: include_bytes!("../assets/emoji/1f600.png") },
    EmojiDef { emoji: "😁", name: "beaming face", keywords: "grin smile", png: include_bytes!("../assets/emoji/1f601.png") },
    EmojiDef { emoji: "😂", name: "face with tears of joy", keywords: "laugh joy", png: include_bytes!("../assets/emoji/1f602.png") },
    EmojiDef { emoji: "😉", name: "winking face", keywords: "wink", png: include_bytes!("../assets/emoji/1f609.png") },
    EmojiDef { emoji: "😍", name: "heart eyes", keywords: "love", png: include_bytes!("../assets/emoji/1f60d.png") },
    EmojiDef { emoji: "🤩", name: "star struck", keywords: "wow excited", png: include_bytes!("../assets/emoji/1f929.png") },
    EmojiDef { emoji: "😎", name: "sunglasses", keywords: "cool", png: include_bytes!("../assets/emoji/1f60e.png") },
    EmojiDef { emoji: "🤔", name: "thinking face", keywords: "idea question", png: include_bytes!("../assets/emoji/1f914.png") },
    EmojiDef { emoji: "😌", name: "relieved face", keywords: "calm", png: include_bytes!("../assets/emoji/1f60c.png") },
    EmojiDef { emoji: "🥳", name: "partying face", keywords: "party celebrate", png: include_bytes!("../assets/emoji/1f973.png") },
    EmojiDef { emoji: "😴", name: "sleepy face", keywords: "sleep rest", png: include_bytes!("../assets/emoji/1f634.png") },
    EmojiDef { emoji: "🤯", name: "exploding head", keywords: "mind blown", png: include_bytes!("../assets/emoji/1f92f.png") },
    EmojiDef { emoji: "🔥", name: "fire", keywords: "hot popular", png: include_bytes!("../assets/emoji/1f525.png") },
    EmojiDef { emoji: "✨", name: "sparkles", keywords: "magic new", png: include_bytes!("../assets/emoji/2728.png") },
    EmojiDef { emoji: "⭐", name: "star", keywords: "favourite favorite", png: include_bytes!("../assets/emoji/2b50.png") },
    EmojiDef { emoji: "❤️", name: "red heart", keywords: "heart love", png: include_bytes!("../assets/emoji/2764.png") },
    EmojiDef { emoji: "🧡", name: "orange heart", keywords: "heart love", png: include_bytes!("../assets/emoji/1f9e1.png") },
    EmojiDef { emoji: "💛", name: "yellow heart", keywords: "heart love", png: include_bytes!("../assets/emoji/1f49b.png") },
    EmojiDef { emoji: "💚", name: "green heart", keywords: "heart love", png: include_bytes!("../assets/emoji/1f49a.png") },
    EmojiDef { emoji: "💙", name: "blue heart", keywords: "heart love", png: include_bytes!("../assets/emoji/1f499.png") },
    EmojiDef { emoji: "💜", name: "purple heart", keywords: "heart love", png: include_bytes!("../assets/emoji/1f49c.png") },
    EmojiDef { emoji: "🖤", name: "black heart", keywords: "heart", png: include_bytes!("../assets/emoji/1f5a4.png") },
    EmojiDef { emoji: "🤍", name: "white heart", keywords: "heart", png: include_bytes!("../assets/emoji/1f90d.png") },
    EmojiDef { emoji: "🚀", name: "rocket", keywords: "launch ship", png: include_bytes!("../assets/emoji/1f680.png") },
    EmojiDef { emoji: "💡", name: "light bulb", keywords: "idea", png: include_bytes!("../assets/emoji/1f4a1.png") },
    EmojiDef { emoji: "🧠", name: "brain", keywords: "mind learn", png: include_bytes!("../assets/emoji/1f9e0.png") },
    EmojiDef { emoji: "🎯", name: "target", keywords: "goal focus", png: include_bytes!("../assets/emoji/1f3af.png") },
    EmojiDef { emoji: "🏆", name: "trophy", keywords: "win award", png: include_bytes!("../assets/emoji/1f3c6.png") },
    EmojiDef { emoji: "🏅", name: "medal", keywords: "achievement award", png: include_bytes!("../assets/emoji/1f3c5.png") },
    EmojiDef { emoji: "🚩", name: "flag", keywords: "milestone", png: include_bytes!("../assets/emoji/1f6a9.png") },
    EmojiDef { emoji: "🔖", name: "bookmark", keywords: "save", png: include_bytes!("../assets/emoji/1f516.png") },
    EmojiDef { emoji: "📌", name: "pin", keywords: "important", png: include_bytes!("../assets/emoji/1f4cc.png") },
    EmojiDef { emoji: "✏️", name: "pencil", keywords: "write edit", png: include_bytes!("../assets/emoji/270f.png") },
    EmojiDef { emoji: "📓", name: "notebook", keywords: "journal notes", png: include_bytes!("../assets/emoji/1f4d3.png") },
    EmojiDef { emoji: "📚", name: "books", keywords: "study library", png: include_bytes!("../assets/emoji/1f4da.png") },
    EmojiDef { emoji: "📖", name: "open book", keywords: "read", png: include_bytes!("../assets/emoji/1f4d6.png") },
    EmojiDef { emoji: "📅", name: "calendar", keywords: "date plan", png: include_bytes!("../assets/emoji/1f4c5.png") },
    EmojiDef { emoji: "⏰", name: "alarm clock", keywords: "time reminder", png: include_bytes!("../assets/emoji/23f0.png") },
    EmojiDef { emoji: "✅", name: "check mark", keywords: "done complete", png: include_bytes!("../assets/emoji/2705.png") },
    EmojiDef { emoji: "❌", name: "cross mark", keywords: "no wrong", png: include_bytes!("../assets/emoji/274c.png") },
    EmojiDef { emoji: "⚠️", name: "warning", keywords: "alert caution", png: include_bytes!("../assets/emoji/26a0.png") },
    EmojiDef { emoji: "❓", name: "question mark", keywords: "help question", png: include_bytes!("../assets/emoji/2753.png") },
    EmojiDef { emoji: "📁", name: "folder", keywords: "files", png: include_bytes!("../assets/emoji/1f4c1.png") },
    EmojiDef { emoji: "💼", name: "briefcase", keywords: "work job", png: include_bytes!("../assets/emoji/1f4bc.png") },
    EmojiDef { emoji: "📊", name: "bar chart", keywords: "data analytics", png: include_bytes!("../assets/emoji/1f4ca.png") },
    EmojiDef { emoji: "📈", name: "chart increasing", keywords: "growth increase", png: include_bytes!("../assets/emoji/1f4c8.png") },
    EmojiDef { emoji: "💰", name: "money bag", keywords: "finance money", png: include_bytes!("../assets/emoji/1f4b0.png") },
    EmojiDef { emoji: "💎", name: "gem", keywords: "value diamond", png: include_bytes!("../assets/emoji/1f48e.png") },
    EmojiDef { emoji: "🔑", name: "key", keywords: "access", png: include_bytes!("../assets/emoji/1f511.png") },
    EmojiDef { emoji: "🔒", name: "locked", keywords: "private security", png: include_bytes!("../assets/emoji/1f512.png") },
    EmojiDef { emoji: "🔍", name: "magnifying glass", keywords: "search find", png: include_bytes!("../assets/emoji/1f50d.png") },
    EmojiDef { emoji: "🔗", name: "link", keywords: "connect url", png: include_bytes!("../assets/emoji/1f517.png") },
    EmojiDef { emoji: "🌿", name: "herb", keywords: "leaf nature", png: include_bytes!("../assets/emoji/1f33f.png") },
    EmojiDef { emoji: "🌱", name: "seedling", keywords: "grow start", png: include_bytes!("../assets/emoji/1f331.png") },
    EmojiDef { emoji: "🌳", name: "tree", keywords: "nature", png: include_bytes!("../assets/emoji/1f333.png") },
    EmojiDef { emoji: "🌸", name: "cherry blossom", keywords: "flower spring", png: include_bytes!("../assets/emoji/1f338.png") },
    EmojiDef { emoji: "☀️", name: "sun", keywords: "day sunny", png: include_bytes!("../assets/emoji/2600.png") },
    EmojiDef { emoji: "🌙", name: "crescent moon", keywords: "night", png: include_bytes!("../assets/emoji/1f319.png") },
    EmojiDef { emoji: "☁️", name: "cloud", keywords: "weather", png: include_bytes!("../assets/emoji/2601.png") },
    EmojiDef { emoji: "❄️", name: "snowflake", keywords: "snow winter", png: include_bytes!("../assets/emoji/2744.png") },
    EmojiDef { emoji: "⛰️", name: "mountain", keywords: "peak travel", png: include_bytes!("../assets/emoji/26f0.png") },
    EmojiDef { emoji: "🌊", name: "water wave", keywords: "ocean sea", png: include_bytes!("../assets/emoji/1f30a.png") },
    EmojiDef { emoji: "🌍", name: "globe", keywords: "earth world", png: include_bytes!("../assets/emoji/1f30d.png") },
    EmojiDef { emoji: "🎨", name: "artist palette", keywords: "art design colour color", png: include_bytes!("../assets/emoji/1f3a8.png") },
    EmojiDef { emoji: "📷", name: "camera", keywords: "photo", png: include_bytes!("../assets/emoji/1f4f7.png") },
    EmojiDef { emoji: "🎵", name: "musical note", keywords: "music song", png: include_bytes!("../assets/emoji/1f3b5.png") },
    EmojiDef { emoji: "🎬", name: "clapper board", keywords: "film video", png: include_bytes!("../assets/emoji/1f3ac.png") },
    EmojiDef { emoji: "🎮", name: "video game", keywords: "game play", png: include_bytes!("../assets/emoji/1f3ae.png") },
    EmojiDef { emoji: "🧩", name: "puzzle piece", keywords: "puzzle", png: include_bytes!("../assets/emoji/1f9e9.png") },
    EmojiDef { emoji: "☕", name: "coffee", keywords: "hot drink", png: include_bytes!("../assets/emoji/2615.png") },
    EmojiDef { emoji: "🍵", name: "tea", keywords: "drink", png: include_bytes!("../assets/emoji/1f375.png") },
    EmojiDef { emoji: "🍎", name: "apple", keywords: "health food", png: include_bytes!("../assets/emoji/1f34e.png") },
    EmojiDef { emoji: "🎂", name: "birthday cake", keywords: "cake celebrate", png: include_bytes!("../assets/emoji/1f382.png") },
    EmojiDef { emoji: "🎁", name: "gift", keywords: "present", png: include_bytes!("../assets/emoji/1f381.png") },
    EmojiDef { emoji: "🏠", name: "house", keywords: "home", png: include_bytes!("../assets/emoji/1f3e0.png") },
    EmojiDef { emoji: "🗺️", name: "world map", keywords: "map travel", png: include_bytes!("../assets/emoji/1f5fa.png") },
    EmojiDef { emoji: "🧭", name: "compass", keywords: "direction travel", png: include_bytes!("../assets/emoji/1f9ed.png") },
    EmojiDef { emoji: "✈️", name: "airplane", keywords: "plane travel flight", png: include_bytes!("../assets/emoji/2708.png") },
    EmojiDef { emoji: "🚗", name: "car", keywords: "drive travel", png: include_bytes!("../assets/emoji/1f697.png") },
    EmojiDef { emoji: "👥", name: "people", keywords: "team group", png: include_bytes!("../assets/emoji/1f465.png") },
    EmojiDef { emoji: "🤝", name: "handshake", keywords: "deal agree", png: include_bytes!("../assets/emoji/1f91d.png") },
    EmojiDef { emoji: "💪", name: "flexed biceps", keywords: "muscle strength", png: include_bytes!("../assets/emoji/1f4aa.png") },
    EmojiDef { emoji: "💬", name: "speech balloon", keywords: "chat comment", png: include_bytes!("../assets/emoji/1f4ac.png") },
    EmojiDef { emoji: "🛠️", name: "tools", keywords: "build repair", png: include_bytes!("../assets/emoji/1f6e0.png") },
    EmojiDef { emoji: "⚙️", name: "gear", keywords: "settings system", png: include_bytes!("../assets/emoji/2699.png") },
    EmojiDef { emoji: "📦", name: "package", keywords: "box delivery", png: include_bytes!("../assets/emoji/1f4e6.png") },
    EmojiDef { emoji: "✉️", name: "envelope", keywords: "mail email", png: include_bytes!("../assets/emoji/2709.png") },
    EmojiDef { emoji: "📱", name: "mobile phone", keywords: "phone", png: include_bytes!("../assets/emoji/1f4f1.png") },
    EmojiDef { emoji: "💻", name: "laptop", keywords: "computer code", png: include_bytes!("../assets/emoji/1f4bb.png") },
    EmojiDef { emoji: "🐱", name: "cat", keywords: "animal pet", png: include_bytes!("../assets/emoji/1f431.png") },
    EmojiDef { emoji: "🐶", name: "dog", keywords: "animal pet", png: include_bytes!("../assets/emoji/1f436.png") },
    EmojiDef { emoji: "🦋", name: "butterfly", keywords: "animal nature", png: include_bytes!("../assets/emoji/1f98b.png") },
    EmojiDef { emoji: "🦉", name: "owl", keywords: "wisdom animal", png: include_bytes!("../assets/emoji/1f989.png") },
    EmojiDef { emoji: "🐢", name: "turtle", keywords: "slow steady animal", png: include_bytes!("../assets/emoji/1f422.png") },
    EmojiDef { emoji: "🌈", name: "rainbow", keywords: "colour color", png: include_bytes!("../assets/emoji/1f308.png") },
    EmojiDef { emoji: "🍀", name: "four leaf clover", keywords: "luck nature", png: include_bytes!("../assets/emoji/1f340.png") },
];

/// Total bundled emoji PNG bytes (reported in the Step 3
/// proof; the exe grows by about this much).
pub fn emoji_bundle_bytes() -> usize {
    EMOJI.iter().map(|e| e.png.len()).sum()
}

fn normalize_emoji(s: &str) -> String {
    s.chars().filter(|c| *c != '\u{fe0f}').collect()
}

pub fn emoji_def(emoji: &str) -> Option<&'static EmojiDef> {
    let want = normalize_emoji(emoji.trim());
    EMOJI
        .iter()
        .find(|e| normalize_emoji(e.emoji) == want)
}

pub fn emoji_matches(def: &EmojiDef, query: &str) -> bool {
    let q = query.trim().to_lowercase();
    q.is_empty()
        || def.name.contains(&q)
        || def.keywords.contains(&q)
        || def.emoji == query.trim()
}

// ---------------------------------------------------------------------------
// Lucide picker catalog (names resolve through icons::Icon)
// ---------------------------------------------------------------------------

pub struct LucideDef {
    pub name: &'static str,
    pub label: &'static str,
    pub keywords: &'static str,
    pub category: &'static str,
}

/// Picker categories, in chip order (icon refresh).
pub const LUCIDE_CATEGORIES: &[&str] =
    &["Essentials", "Work", "Life", "Media", "Symbols"];

pub const LUCIDE_PICKER: &[LucideDef] = &[
    LucideDef { name: "star", label: "Star", keywords: "favourite favorite" , category: "Essentials" },
    LucideDef { name: "heart", label: "Heart", keywords: "love like" , category: "Essentials" },
    LucideDef { name: "rocket", label: "Rocket", keywords: "launch ship" , category: "Work" },
    LucideDef { name: "lightbulb", label: "Lightbulb", keywords: "idea" , category: "Work" },
    LucideDef { name: "target", label: "Target", keywords: "goal focus" , category: "Essentials" },
    LucideDef { name: "trophy", label: "Trophy", keywords: "win award" , category: "Essentials" },
    LucideDef { name: "flag", label: "Flag", keywords: "milestone mark" , category: "Essentials" },
    LucideDef { name: "bookmark", label: "Bookmark", keywords: "save" , category: "Essentials" },
    LucideDef { name: "pin", label: "Pin", keywords: "important" , category: "Essentials" },
    LucideDef { name: "zap", label: "Zap", keywords: "energy fast" , category: "Essentials" },
    LucideDef { name: "sparkles", label: "Sparkles", keywords: "magic new" , category: "Essentials" },
    LucideDef { name: "book", label: "Book", keywords: "read study" , category: "Work" },
    LucideDef { name: "page", label: "Note", keywords: "file document page" , category: "Essentials" },
    LucideDef { name: "folder", label: "Folder", keywords: "files" , category: "Essentials" },
    LucideDef { name: "briefcase", label: "Briefcase", keywords: "work job" , category: "Work" },
    LucideDef { name: "calendar", label: "Calendar", keywords: "date plan" , category: "Work" },
    LucideDef { name: "clock", label: "Clock", keywords: "time" , category: "Work" },
    LucideDef { name: "timer", label: "Timer", keywords: "focus pomodoro" , category: "Work" },
    LucideDef { name: "tasks", label: "To Do", keywords: "check list task" , category: "Work" },
    LucideDef { name: "board", label: "Kanban", keywords: "board columns" , category: "Work" },
    LucideDef { name: "home", label: "Home", keywords: "house" , category: "Essentials" },
    LucideDef { name: "leaf", label: "Leaf", keywords: "nature grow" , category: "Life" },
    LucideDef { name: "sun", label: "Sun", keywords: "day light" , category: "Life" },
    LucideDef { name: "moon", label: "Moon", keywords: "night" , category: "Life" },
    LucideDef { name: "coffee", label: "Coffee", keywords: "drink break" , category: "Life" },
    LucideDef { name: "globe", label: "Globe", keywords: "world travel" , category: "Life" },
    LucideDef { name: "map-pin", label: "Map pin", keywords: "place location" , category: "Life" },
    LucideDef { name: "palette", label: "Palette", keywords: "art design colour color" , category: "Media" },
    LucideDef { name: "camera", label: "Camera", keywords: "photo image" , category: "Media" },
    LucideDef { name: "image", label: "Image", keywords: "picture photo" , category: "Media" },
    LucideDef { name: "music", label: "Music", keywords: "song audio" , category: "Media" },
    LucideDef { name: "code", label: "Code", keywords: "develop program" , category: "Media" },
    LucideDef { name: "layers", label: "Layers", keywords: "stack system" , category: "Work" },
    LucideDef { name: "search", label: "Search", keywords: "find" , category: "Essentials" },
    LucideDef { name: "eye", label: "Eye", keywords: "view watch" , category: "Essentials" },
    LucideDef { name: "gear", label: "Gear", keywords: "settings system" , category: "Essentials" },
    LucideDef { name: "sync", label: "Sync", keywords: "refresh update" , category: "Essentials" },
    LucideDef { name: "trash", label: "Trash", keywords: "delete bin" , category: "Essentials" },
    LucideDef { name: "check", label: "Check", keywords: "done tick yes", category: "Essentials" },
    LucideDef { name: "arrow-up", label: "Arrow up", keywords: "up move", category: "Essentials" },
    LucideDef { name: "arrow-down", label: "Arrow down", keywords: "down move", category: "Essentials" },
    LucideDef { name: "arrow-left", label: "Arrow left", keywords: "back left", category: "Essentials" },
    LucideDef { name: "arrow-right", label: "Arrow right", keywords: "next right", category: "Essentials" },
    LucideDef { name: "pencil", label: "Pencil", keywords: "edit write draw", category: "Essentials" },
    LucideDef { name: "archive", label: "Archive", keywords: "box store", category: "Essentials" },
    LucideDef { name: "download", label: "Download", keywords: "save import", category: "Essentials" },
    LucideDef { name: "upload", label: "Upload", keywords: "send export", category: "Essentials" },
    LucideDef { name: "bell", label: "Bell", keywords: "reminder alert notify", category: "Essentials" },
    LucideDef { name: "lock", label: "Lock", keywords: "private secure", category: "Essentials" },
    LucideDef { name: "shield", label: "Shield", keywords: "safe security", category: "Essentials" },
    LucideDef { name: "info", label: "Info", keywords: "about help", category: "Essentials" },
    LucideDef { name: "user", label: "User", keywords: "person me", category: "Essentials" },
    LucideDef { name: "users", label: "Users", keywords: "people team group", category: "Essentials" },
    LucideDef { name: "mail", label: "Mail", keywords: "email message", category: "Essentials" },
    LucideDef { name: "message", label: "Message", keywords: "chat comment talk", category: "Essentials" },
    LucideDef { name: "share", label: "Share", keywords: "send share", category: "Essentials" },
    LucideDef { name: "external", label: "External link", keywords: "open link out", category: "Essentials" },
    LucideDef { name: "undo", label: "Undo", keywords: "back revert", category: "Essentials" },
    LucideDef { name: "redo", label: "Redo", keywords: "forward again", category: "Essentials" },
    LucideDef { name: "key", label: "Key", keywords: "access unlock", category: "Essentials" },
    LucideDef { name: "compass", label: "Compass", keywords: "direction explore", category: "Essentials" },
    LucideDef { name: "clipboard", label: "Clipboard", keywords: "copy paste list", category: "Work" },
    LucideDef { name: "notebook", label: "Notebook", keywords: "journal notes", category: "Work" },
    LucideDef { name: "file", label: "File", keywords: "document page", category: "Work" },
    LucideDef { name: "folder-open", label: "Folder open", keywords: "files open", category: "Work" },
    LucideDef { name: "chart", label: "Chart", keywords: "data graph analytics", category: "Work" },
    LucideDef { name: "trending", label: "Trending up", keywords: "growth increase", category: "Work" },
    LucideDef { name: "wallet", label: "Wallet", keywords: "money finance", category: "Work" },
    LucideDef { name: "card", label: "Card", keywords: "pay money bank", category: "Work" },
    LucideDef { name: "graduation", label: "Graduation", keywords: "study school degree", category: "Work" },
    LucideDef { name: "award", label: "Award", keywords: "win prize medal", category: "Work" },
    LucideDef { name: "building", label: "Building", keywords: "office company", category: "Work" },
    LucideDef { name: "shopping", label: "Shopping", keywords: "buy bag store", category: "Work" },
    LucideDef { name: "calendar-check", label: "Calendar check", keywords: "date done plan", category: "Work" },
    LucideDef { name: "list-todo", label: "To-do list", keywords: "tasks check list", category: "Work" },
    LucideDef { name: "flame", label: "Flame", keywords: "fire hot streak", category: "Life" },
    LucideDef { name: "utensils", label: "Utensils", keywords: "food eat meal", category: "Life" },
    LucideDef { name: "dumbbell", label: "Dumbbell", keywords: "gym fitness exercise", category: "Life" },
    LucideDef { name: "car", label: "Car", keywords: "drive travel", category: "Life" },
    LucideDef { name: "plane", label: "Plane", keywords: "flight travel fly", category: "Life" },
    LucideDef { name: "mountain", label: "Mountain", keywords: "peak travel nature", category: "Life" },
    LucideDef { name: "tree", label: "Tree", keywords: "nature forest", category: "Life" },
    LucideDef { name: "flower", label: "Flower", keywords: "spring nature", category: "Life" },
    LucideDef { name: "gift", label: "Gift", keywords: "present birthday", category: "Life" },
    LucideDef { name: "cake", label: "Cake", keywords: "birthday celebrate", category: "Life" },
    LucideDef { name: "cat", label: "Cat", keywords: "animal pet", category: "Life" },
    LucideDef { name: "dog", label: "Dog", keywords: "animal pet", category: "Life" },
    LucideDef { name: "heart-pulse", label: "Heart pulse", keywords: "health fitness", category: "Life" },
    LucideDef { name: "bed", label: "Bed", keywords: "sleep rest", category: "Life" },
    LucideDef { name: "shirt", label: "Shirt", keywords: "clothes wear", category: "Life" },
    LucideDef { name: "backpack", label: "Backpack", keywords: "travel bag school", category: "Life" },
    LucideDef { name: "tent", label: "Tent", keywords: "camp outdoors", category: "Life" },
    LucideDef { name: "ship", label: "Ship", keywords: "boat travel sea", category: "Life" },
    LucideDef { name: "train", label: "Train", keywords: "travel rail", category: "Life" },
    LucideDef { name: "umbrella", label: "Umbrella", keywords: "rain weather", category: "Life" },
    LucideDef { name: "wind", label: "Wind", keywords: "weather air", category: "Life" },
    LucideDef { name: "cloud", label: "Cloud", keywords: "weather sky", category: "Life" },
    LucideDef { name: "snowflake", label: "Snowflake", keywords: "winter cold", category: "Life" },
    LucideDef { name: "thermometer", label: "Thermometer", keywords: "temperature weather", category: "Life" },
    LucideDef { name: "video", label: "Video", keywords: "film record camera", category: "Media" },
    LucideDef { name: "mic", label: "Microphone", keywords: "audio record voice", category: "Media" },
    LucideDef { name: "headphones", label: "Headphones", keywords: "audio music listen", category: "Media" },
    LucideDef { name: "phone", label: "Phone", keywords: "mobile device", category: "Media" },
    LucideDef { name: "laptop", label: "Laptop", keywords: "computer device", category: "Media" },
    LucideDef { name: "monitor", label: "Monitor", keywords: "screen computer", category: "Media" },
    LucideDef { name: "wifi", label: "Wi-Fi", keywords: "internet wireless", category: "Media" },
    LucideDef { name: "database", label: "Database", keywords: "data storage", category: "Media" },
    LucideDef { name: "cpu", label: "Chip", keywords: "computer processor", category: "Media" },
    LucideDef { name: "printer", label: "Printer", keywords: "print paper", category: "Media" },
    LucideDef { name: "film", label: "Film", keywords: "movie video", category: "Media" },
    LucideDef { name: "gamepad", label: "Gamepad", keywords: "game play", category: "Media" },
    LucideDef { name: "pen-tool", label: "Pen tool", keywords: "design draw vector", category: "Media" },
    LucideDef { name: "brush", label: "Brush", keywords: "paint art design", category: "Media" },
    LucideDef { name: "scissors", label: "Scissors", keywords: "cut craft", category: "Media" },
    LucideDef { name: "wand", label: "Wand", keywords: "magic ai sparkles", category: "Media" },
    LucideDef { name: "hash", label: "Hash", keywords: "tag number", category: "Symbols" },
    LucideDef { name: "at", label: "At sign", keywords: "mention email", category: "Symbols" },
    LucideDef { name: "percent", label: "Percent", keywords: "discount ratio", category: "Symbols" },
    LucideDef { name: "dollar", label: "Dollar", keywords: "money price", category: "Symbols" },
];

pub fn lucide_matches(def: &LucideDef, query: &str) -> bool {
    let q = query.trim().to_lowercase();
    q.is_empty()
        || def.name.contains(&q)
        || def.label.to_lowercase().contains(&q)
        || def.keywords.contains(&q)
        || def.category.to_lowercase().contains(&q)
}


/// If the body's leading H1 exactly matches `old`, rewrite
/// it to `new` (title rename keeps file name and H1 in
/// step; a differing H1 is the user's own heading and is
/// left alone). Frontmatter and every other byte stay.
pub fn replace_leading_h1(text: &str, old: &str, new: &str) -> Option<String> {
    let start = body_start(text);
    let body = &text[start..];
    let mut offset = 0usize;
    for line in body.split_inclusive('\n') {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            offset += line.len();
            continue;
        }
        let heading = trimmed.strip_prefix("# ")?;
        if heading.trim() != old {
            return None;
        }
        let newline = if line.ends_with("\r\n") {
            "\r\n"
        } else if line.ends_with('\n') {
            "\n"
        } else {
            ""
        };
        let mut out = String::with_capacity(text.len() + new.len());
        out.push_str(&text[..start + offset]);
        out.push_str("# ");
        out.push_str(new);
        out.push_str(newline);
        out.push_str(&body[offset + line.len()..]);
        return Some(out);
    }
    None
}

/// Rewrite inline image destinations (`![alt](path)`) that
/// resolve inside the vault, after the note moved from
/// `old_rel` to `new_rel`, so they keep pointing at the
/// same asset files. External URLs, links with titles and
/// anything unresolvable stay byte-for-byte.
pub fn rewrite_body_image_links(text: &str, old_rel: &str, new_rel: &str) -> String {
    if note_dir(old_rel) == note_dir(new_rel) {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find("![") {
        let Some(close_bracket) = rest[open..].find("](") else {
            break;
        };
        let dest_start = open + close_bracket + 2;
        let Some(close_paren) = rest[dest_start..].find(')') else {
            break;
        };
        let dest = &rest[dest_start..dest_start + close_paren];
        let replacement = if dest.contains(char::is_whitespace) {
            None // titled link: leave exactly as written
        } else {
            resolve_vault_link(Some(old_rel), dest)
                .map(|asset| relative_link(note_dir(new_rel), &asset))
        };
        match replacement {
            Some(new_dest) if new_dest != dest => {
                out.push_str(&rest[..dest_start]);
                out.push_str(&new_dest);
                rest = &rest[dest_start + close_paren..];
            }
            _ => {
                let upto = dest_start + close_paren + 1;
                out.push_str(&rest[..upto]);
                rest = &rest[upto..];
            }
        }
    }
    out.push_str(rest);
    out
}

// ---------------------------------------------------------------------------
// Vault-relative image links
// ---------------------------------------------------------------------------

pub fn note_dir(rel: &str) -> &str {
    match rel.rfind('/') {
        Some(i) => &rel[..i],
        None => "",
    }
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && (bytes[i + 1] as char).is_ascii_hexdigit()
            && (bytes[i + 2] as char).is_ascii_hexdigit()
        {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("20");
            out.push(u8::from_str_radix(hex, 16).unwrap_or(b' '));
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Resolve an image link written in a note (or, with
/// `owner_rel = None`, in `.lifeos/` state) to a
/// vault-relative path. External URLs, absolute paths and
/// links escaping the vault resolve to None — the caller
/// falls back quietly.
pub fn resolve_vault_link(owner_rel: Option<&str>, link: &str) -> Option<String> {
    let link = link.trim().trim_start_matches('<').trim_end_matches('>');
    if link.is_empty()
        || link.contains("://")
        || link.starts_with("data:")
        || link.starts_with('/')
        || link.starts_with('\\')
        || (link.len() > 2 && link.as_bytes()[1] == b':' )
    {
        return None;
    }
    let link = link.split(['#', '?']).next().unwrap_or(link);
    let decoded = percent_decode(link).replace('\\', "/");
    let mut parts: Vec<String> = Vec::new();
    if let Some(owner) = owner_rel {
        let dir = note_dir(owner);
        if !dir.is_empty() {
            parts.extend(dir.split('/').map(|s| s.to_string()));
        }
    }
    for part in decoded.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.pop().is_none() {
                    return None; // escapes the vault
                }
            }
            p => parts.push(p.to_string()),
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("/"))
    }
}

/// The relative link from a note's folder to a vault asset,
/// as written into frontmatter / Markdown (`../assets/x.png`
/// from a subfolder, `assets/x.png` from the root).
pub fn relative_link(from_dir: &str, to_rel: &str) -> String {
    let from: Vec<&str> = if from_dir.is_empty() {
        Vec::new()
    } else {
        from_dir.split('/').collect()
    };
    let to: Vec<&str> = to_rel.split('/').collect();
    let mut common = 0;
    while common < from.len()
        && common < to.len()
        && from[common] == to[common]
    {
        common += 1;
    }
    let mut out: Vec<String> = Vec::new();
    for _ in common..from.len() {
        out.push("..".to_string());
    }
    out.extend(to[common..].iter().map(|s| s.to_string()));
    out.join("/")
}

pub fn vault_abs(root: &Path, rel: &str) -> PathBuf {
    let mut p = root.to_path_buf();
    for part in rel.split('/').filter(|s| !s.is_empty()) {
        p.push(part);
    }
    p
}

// ---------------------------------------------------------------------------
// Image decoding (background threads; quiet failure)
// ---------------------------------------------------------------------------

/// Decode PNG/JPEG bytes and shrink to fit `max_w`x`max_h`
/// (never upscale). None on any failure — missing or
/// corrupt images fall back quietly everywhere.
pub fn decode_image_bytes(
    bytes: &[u8],
    max_w: u32,
    max_h: u32,
) -> Option<(eframe::egui::ColorImage, [usize; 2])> {
    let decoded = image::load_from_memory(bytes).ok()?;
    let small = if decoded.width() > max_w || decoded.height() > max_h {
        decoded.thumbnail(max_w.max(16), max_h.max(16))
    } else {
        decoded
    };
    let rgba = small.to_rgba8();
    let (w, h) = (rgba.width() as usize, rgba.height() as usize);
    Some((
        eframe::egui::ColorImage::from_rgba_unmultiplied([w, h], rgba.as_raw()),
        [w, h],
    ))
}

pub fn decode_image_file(
    path: &Path,
    max_w: u32,
    max_h: u32,
) -> Option<(eframe::egui::ColorImage, [usize; 2])> {
    let bytes = std::fs::read(path).ok()?;
    decode_image_bytes(&bytes, max_w, max_h)
}

/// (mtime secs, mtime nanos, byte length) — the cache stamp
/// shared with the Detailed-layout previews.
pub fn file_stamp(path: &Path) -> Option<(u64, u32, u64)> {
    crate::widgets::detail_stamp(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_parse_inline_comma_and_block_forms() {
        let inline = parse_meta("---\ntags: [design, \"career move\", #lifeos]\n---\nBody\n");
        assert_eq!(inline.tags, vec!["design", "career move", "lifeos"]);
        let comma = parse_meta("---\ntags: design, career\n---\nBody\n");
        assert_eq!(comma.tags, vec!["design", "career"]);
        let block = parse_meta(
            "---\ndescription: \"One line\"\ntags:\n  - design\n  - career\nicon: \"emoji:x\"\n---\nBody\n",
        );
        assert_eq!(block.tags, vec!["design", "career"]);
        assert_eq!(block.description.as_deref(), Some("One line"));
        assert!(parse_meta("# No frontmatter\n").tags.is_empty());
    }

    #[test]
    fn preview_skips_frontmatter_title_and_markers() {
        let text = "---\ndescription: \"One line\"\n---\n# Billing UI\n\nRebuilding the **billing** flow as a [case study](https://example.com).\n\n- tokens first\n- then screens\n";
        assert_eq!(
            preview_from_body(text).as_deref(),
            Some("Rebuilding the billing flow as a case study. tokens first then screens")
        );
        assert_eq!(preview_from_body("# Only a title\n"), None);
        assert_eq!(
            preview_from_body("See [[Career Map]] and [[Billing UI|the case study]].\n")
                .as_deref(),
            Some("See Career Map and the case study.")
        );
        assert_eq!(preview_from_body(""), None);
    }

    #[test]
    fn lucide_picker_catalog_resolves_and_covers_categories() {
        // Icon refresh: 38 before, 119 now, every entry
        // resolves to a glyph and sits in a named category.
        assert_eq!(LUCIDE_PICKER.len(), 119);
        for def in LUCIDE_PICKER {
            assert!(
                crate::icons::Icon::from_name(def.name).is_some(),
                "picker icon {} has no glyph",
                def.name
            );
            assert!(LUCIDE_CATEGORIES.contains(&def.category), "{}", def.name);
        }
        for cat in LUCIDE_CATEGORIES {
            assert!(
                LUCIDE_PICKER.iter().filter(|d| d.category == *cat).count() >= 4,
                "category {cat} too thin"
            );
        }
        assert!(LUCIDE_PICKER
            .iter()
            .any(|d| d.name == "cat" && lucide_matches(d, "animal")));
    }

    #[test]
    fn frontmatter_round_trip_preserves_other_keys_and_body() {
        let text = "---\ntitle: Keep me\ntags: [a, b]\n# a comment\ncustom: value # note\n---\n# Heading\n\nBody **exact** bytes.\n";
        let out = set_meta_string(text, "icon", Some("emoji:🚀"));
        assert!(out.contains("title: Keep me\n"));
        assert!(out.contains("tags: [a, b]\n"));
        assert!(out.contains("# a comment\n"));
        assert!(out.contains("custom: value # note\n"));
        assert_eq!(body_text(&out), "# Heading\n\nBody **exact** bytes.\n");
        assert_eq!(parse_meta(&out).icon.as_deref(), Some("emoji:🚀"));
        // Replace, then remove: back to the original bytes.
        let out2 = set_meta_string(&out, "icon", Some("lucide:star:#d97757"));
        assert_eq!(parse_meta(&out2).icon.as_deref(), Some("lucide:star:#d97757"));
        let out3 = set_meta_string(&out2, "icon", None);
        assert_eq!(out3, text);
    }

    #[test]
    fn adding_frontmatter_keeps_body_byte_for_byte() {
        let body = "# Title\r\n\r\nLine one.\r\nNo trailing newline";
        let out = set_meta_string(body, "description", Some("One line: with colon"));
        assert_eq!(body_text(&out), body);
        assert_eq!(
            parse_meta(&out).description.as_deref(),
            Some("One line: with colon")
        );
        // Removing the only key removes the block, body exact.
        let back = set_meta_string(&out, "description", None);
        assert_eq!(back, body);
    }

    #[test]
    fn unclosed_or_absent_frontmatter_is_body() {
        assert_eq!(body_start("# Title\n\n---\n\nrule\n"), 0);
        assert_eq!(body_start("---\nicon: x\nno close\n"), 0);
        assert!(parse_meta("---\nicon: x\nno close\n").is_empty());
        // A leading thematic break after text is not metadata.
        assert_eq!(body_start("text\n---\nicon: x\n---\n"), 0);
    }

    #[test]
    fn cover_y_round_trip_and_percent_input() {
        let out = set_cover_y("# T\n", Some(0.25));
        assert!(out.contains("cover_y: 0.25"));
        assert_eq!(parse_meta(&out).cover_y, Some(0.25));
        assert_eq!(parse_meta("---\ncover_y: 75\n---\n").cover_y, Some(0.75));
        assert_eq!(parse_meta("---\ncover_y: 2\n---\n").cover_y, Some(0.02));
        let back = set_cover_y(&out, None);
        assert_eq!(back, "# T\n");
    }

    #[test]
    fn quoted_and_plain_scalars_parse() {
        let meta = parse_meta(
            "---\nicon: 'emoji:🔥'\ndescription: \"A \\\"quoted\\\" line\"\ncover: gradient:ember # warm\n---\nbody\n",
        );
        assert_eq!(meta.icon.as_deref(), Some("emoji:🔥"));
        assert_eq!(meta.description.as_deref(), Some("A \"quoted\" line"));
        assert_eq!(meta.cover.as_deref(), Some("gradient:ember"));
    }

    #[test]
    fn icon_and_cover_values_round_trip() {
        let icon = IconValue::Lucide {
            name: "star".into(),
            color: crate::tokens::color::WARM_GOLD,
        };
        assert_eq!(parse_icon(&format_icon(&icon)), Some(icon));
        assert_eq!(
            parse_icon("🚀"),
            Some(IconValue::Emoji("🚀".into()))
        );
        assert_eq!(
            parse_icon("../assets/pic.png"),
            Some(IconValue::Image("../assets/pic.png".into()))
        );
        let cover = parse_cover("gradient:ember").unwrap();
        assert_eq!(format_cover(&cover), "gradient:ember");
        assert!(matches!(
            parse_cover("color:#a84e30"),
            Some(CoverValue::Color(_))
        ));
        assert_eq!(parse_cover("https://example.com/x.png"), None);
    }

    #[test]
    fn vault_links_resolve_and_never_escape() {
        assert_eq!(
            resolve_vault_link(Some("02-Projects/Billing UI.md"), "../assets/a.png")
                .as_deref(),
            Some("assets/a.png")
        );
        assert_eq!(
            resolve_vault_link(Some("Root.md"), "assets/my%20pic.png").as_deref(),
            Some("assets/my pic.png")
        );
        assert_eq!(resolve_vault_link(Some("Root.md"), "../outside.png"), None);
        assert_eq!(
            resolve_vault_link(None, "assets/a.png").as_deref(),
            Some("assets/a.png")
        );
        assert_eq!(resolve_vault_link(None, "https://x/y.png"), None);
        assert_eq!(relative_link("02-Projects", "assets/a.png"), "../assets/a.png");
        assert_eq!(relative_link("", "assets/a.png"), "assets/a.png");
        assert_eq!(relative_link("a/b", "a/c/d.png"), "../c/d.png");
    }

    #[test]
    fn emoji_catalog_is_curated_and_measured() {
        assert_eq!(EMOJI.len(), 96);
        let bytes = emoji_bundle_bytes();
        assert!(bytes > 150_000 && bytes < 300_000, "bundle {bytes} bytes");
        assert!(emoji_def("🚀").is_some());
        assert!(emoji_def("❤️").is_some());
        assert!(emoji_def("❤").is_some());
        assert!(emoji_def("🦄").is_none());
        // Every bundled PNG decodes.
        for def in EMOJI {
            assert!(
                decode_image_bytes(def.png, 80, 80).is_some(),
                "emoji {} did not decode",
                def.name
            );
        }
    }

    #[test]
    fn leading_h1_follows_title_rename_only_when_matching() {
        let text = "---\nicon: \"emoji:🚀\"\n---\n# Billing UI\n\nBody.\n";
        let out = replace_leading_h1(text, "Billing UI", "Billing redesign").unwrap();
        assert_eq!(
            out,
            "---\nicon: \"emoji:🚀\"\n---\n# Billing redesign\n\nBody.\n"
        );
        assert_eq!(replace_leading_h1(text, "Other", "New"), None);
        assert_eq!(replace_leading_h1("# Mine\n", "Other", "New"), None);
        assert_eq!(replace_leading_h1("No heading\n", "No heading", "New"), None);
    }

    #[test]
    fn body_image_links_follow_a_move() {
        let text = "![shot](../assets/a.png) and ![web](https://x/y.png) ![t](../assets/b.png \"T\")\n";
        let out = rewrite_body_image_links(text, "02-Projects/Note.md", "Note.md");
        assert_eq!(
            out,
            "![shot](assets/a.png) and ![web](https://x/y.png) ![t](../assets/b.png \"T\")\n"
        );
        // Same folder: untouched.
        assert_eq!(
            rewrite_body_image_links(text, "02-Projects/Note.md", "02-Projects/Other.md"),
            text
        );
    }

    #[test]
    fn missing_image_decodes_to_none() {
        assert!(decode_image_file(Path::new("/nonexistent/nope.png"), 128, 128).is_none());
        assert!(decode_image_bytes(b"not an image", 128, 128).is_none());
    }
}
