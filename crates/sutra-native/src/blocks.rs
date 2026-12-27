//! Block controls core (Part C Step 4, chunk 1): pure model.
//!
//! A "block" is one top-level Markdown group with a byte range
//! (`markdown::RangedBlock`). This module is the pure half of
//! block controls — block kinds, insert/convert templates,
//! slash-menu and shortcut detection, buffer operations
//! (delete / duplicate / insert / append) and the undo stack —
//! so it is unit-testable without egui. The UI half lives in
//! `blockui.rs`; it splices results into the buffer exactly
//! like `liveedit`, so untouched bytes stay byte-identical.
//!
//! Storage formats (plain Markdown, honest round-trip):
//! - Toggle: HTML details/summary, which GitHub and most
//!   Markdown readers render foldable:
//!   `<details>\n<summary>Title</summary>\n\nBody\n\n</details>`
//!   (`<details open>` starts expanded; folding in LifeOS is
//!   view-only and never rewrites the file.)
//! - Table: a GFM pipe table.
//! - Image: `![alt](<relative/path>)`, file copied to vault
//!   `assets/` by the caller.
//! - Link to note: `[Title](<relative/path.md>)` — a plain
//!   Markdown link, not a wikilink, so other tools follow it.

use std::ops::Range;

use crate::liveedit::splice;

/// Every block kind the slash menu and "Turn into" offer,
/// in menu order (spec C6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockKind {
    Text,
    H1,
    H2,
    H3,
    Bullet,
    Numbered,
    Checkbox,
    Toggle,
    Quote,
    Code,
    Divider,
    Table,
    Image,
    LinkNote,
}

impl BlockKind {
    pub const ALL: [BlockKind; 14] = [
        BlockKind::Text,
        BlockKind::H1,
        BlockKind::H2,
        BlockKind::H3,
        BlockKind::Bullet,
        BlockKind::Numbered,
        BlockKind::Checkbox,
        BlockKind::Toggle,
        BlockKind::Quote,
        BlockKind::Code,
        BlockKind::Divider,
        BlockKind::Table,
        BlockKind::Image,
        BlockKind::LinkNote,
    ];

    pub fn label(self) -> &'static str {
        match self {
            BlockKind::Text => "Text",
            BlockKind::H1 => "Heading 1",
            BlockKind::H2 => "Heading 2",
            BlockKind::H3 => "Heading 3",
            BlockKind::Bullet => "Bulleted list",
            BlockKind::Numbered => "Numbered list",
            BlockKind::Checkbox => "Checkbox",
            BlockKind::Toggle => "Toggle",
            BlockKind::Quote => "Quote",
            BlockKind::Code => "Code",
            BlockKind::Divider => "Divider",
            BlockKind::Table => "Table",
            BlockKind::Image => "Image",
            BlockKind::LinkNote => "Link to note",
        }
    }

    /// Quiet hint shown at the menu row's right edge: the
    /// Markdown shortcut where one exists.
    pub fn hint(self) -> &'static str {
        match self {
            BlockKind::Text => "",
            BlockKind::H1 => "#",
            BlockKind::H2 => "##",
            BlockKind::H3 => "###",
            BlockKind::Bullet => "-",
            BlockKind::Numbered => "1.",
            BlockKind::Checkbox => "[]",
            BlockKind::Toggle => "",
            BlockKind::Quote => ">",
            BlockKind::Code => "```",
            BlockKind::Divider => "---",
            BlockKind::Table => "",
            BlockKind::Image => "",
            BlockKind::LinkNote => "",
        }
    }

    fn keywords(self) -> &'static str {
        match self {
            BlockKind::Text => "text paragraph plain",
            BlockKind::H1 => "h1 heading title",
            BlockKind::H2 => "h2 heading subtitle",
            BlockKind::H3 => "h3 heading",
            BlockKind::Bullet => "bullet list unordered",
            BlockKind::Numbered => "numbered list ordered",
            BlockKind::Checkbox => "checkbox todo task check",
            BlockKind::Toggle => "toggle fold details collapse",
            BlockKind::Quote => "quote blockquote",
            BlockKind::Code => "code fence snippet",
            BlockKind::Divider => "divider rule line hr separator",
            BlockKind::Table => "table grid rows columns",
            BlockKind::Image => "image picture photo img",
            BlockKind::LinkNote => "link note page reference",
        }
    }

    /// Slash-menu filter: every query word must appear in the
    /// label or keywords (so "head 2" and "todo" both work).
    pub fn matches(self, query: &str) -> bool {
        let hay = format!("{} {}", self.label().to_lowercase(), self.keywords());
        query
            .to_lowercase()
            .split_whitespace()
            .all(|word| hay.contains(word))
    }

    /// Kinds that need a second step (file / note picker)
    /// before they can be written.
    pub fn needs_picker(self) -> bool {
        matches!(self, BlockKind::Image | BlockKind::LinkNote)
    }
}

pub fn filtered_kinds(query: &str) -> Vec<BlockKind> {
    BlockKind::ALL
        .into_iter()
        .filter(|k| k.matches(query))
        .collect()
}

/// Strip one line's block markers, keeping its words:
/// heading `#`, quote `>`, list/task markers, indent.
fn strip_line_markers(line: &str) -> &str {
    let mut rest = line.trim_start_matches(' ');
    loop {
        if let Some(r) = rest.strip_prefix('>') {
            rest = r.strip_prefix(' ').unwrap_or(r).trim_start_matches(' ');
        } else {
            break;
        }
    }
    // Heading.
    let hashes = rest.chars().take_while(|c| *c == '#').count();
    if (1..=6).contains(&hashes) && rest[hashes..].starts_with(' ') {
        return rest[hashes + 1..].trim_start();
    }
    // List / task marker.
    for prefix in ["- [ ] ", "- [x] ", "- [X] ", "- ", "* ", "+ "] {
        if let Some(r) = rest.strip_prefix(prefix) {
            return r;
        }
    }
    let digits = rest.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits > 0 && (rest[digits..].starts_with(". ") || rest[digits..].starts_with(") ")) {
        let after = &rest[digits + 2..];
        for prefix in ["[ ] ", "[x] ", "[X] "] {
            if let Some(r) = after.strip_prefix(prefix) {
                return r;
            }
        }
        return after;
    }
    rest
}

/// The words inside a raw block, markers removed, one entry
/// per non-empty line. Code fences, divider, table pipes and
/// the toggle wrapper are unwrapped; an image yields its alt
/// text. This is what "Turn into" carries across, so
/// converting never silently drops the user's words.
pub fn content_lines(raw: &str) -> Vec<String> {
    let trimmed = raw.trim();
    if let Some(toggle) = parse_toggle(trimmed) {
        let mut lines = vec![toggle.summary];
        lines.extend(content_lines(&toggle.body));
        return lines.into_iter().filter(|l| !l.trim().is_empty()).collect();
    }
    if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
        let mut lines: Vec<&str> = trimmed.lines().collect();
        if lines.len() >= 2 {
            lines.remove(0);
            if lines
                .last()
                .is_some_and(|l| l.trim().starts_with("```") || l.trim().starts_with("~~~"))
            {
                lines.pop();
            }
        } else {
            lines.clear();
        }
        return lines
            .into_iter()
            .filter(|l| !l.trim().is_empty())
            .map(|l| l.to_string())
            .collect();
    }
    if is_divider(trimmed) {
        return Vec::new();
    }
    if is_table(trimmed) {
        // Header + body cells, separator row dropped.
        let mut out = Vec::new();
        for line in trimmed.lines() {
            let cells = table_cells(line);
            if cells.iter().all(|c| {
                let c = c.trim();
                !c.is_empty() && c.chars().all(|ch| matches!(ch, '-' | ':' | ' '))
            }) {
                continue;
            }
            let joined = cells
                .iter()
                .map(|c| c.trim())
                .filter(|c| !c.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
            if !joined.is_empty() {
                out.push(joined);
            }
        }
        return out;
    }
    // A lone image/link line: keep alt / link text.
    if let Some(alt) = image_alt(trimmed) {
        return if alt.is_empty() {
            Vec::new()
        } else {
            vec![alt]
        };
    }
    trimmed
        .lines()
        .map(|l| strip_line_markers(l).trim_end().to_string())
        .filter(|l| !l.trim().is_empty())
        .collect()
}

pub fn is_divider(raw: &str) -> bool {
    let t = raw.trim();
    t.len() >= 3
        && (t.chars().all(|c| c == '-')
            || t.chars().all(|c| c == '*')
            || t.chars().all(|c| c == '_'))
}

pub fn is_table(raw: &str) -> bool {
    let mut lines = raw.trim().lines();
    let (Some(first), Some(second)) = (lines.next(), lines.next()) else {
        return false;
    };
    first.contains('|')
        && second.contains('|')
        && table_cells(second).iter().all(|c| {
            let c = c.trim();
            !c.is_empty() && c.chars().all(|ch| matches!(ch, '-' | ':' | ' '))
        })
}

fn table_cells(line: &str) -> Vec<String> {
    let t = line.trim().trim_start_matches('|').trim_end_matches('|');
    t.split('|').map(|c| c.to_string()).collect()
}

/// `![alt](path)` as the whole block -> Some(alt).
fn image_alt(raw: &str) -> Option<String> {
    let rest = raw.strip_prefix("![")?;
    let close = rest.find("](")?;
    Some(rest[..close].to_string())
}

/// A parsed toggle block (see the storage format above).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToggleParts {
    pub summary: String,
    pub body: String,
    pub open: bool,
}

/// Parse the `<details>` toggle wrapper. The summary may sit
/// on the same line or its own; body is everything between
/// `</summary>` and `</details>`, blank-line trimmed.
pub fn parse_toggle(raw: &str) -> Option<ToggleParts> {
    let t = raw.trim();
    let rest = t.strip_prefix("<details")?;
    let gt = rest.find('>')?;
    let attrs = &rest[..gt];
    let open = attrs.split_whitespace().any(|a| a == "open");
    let rest = rest[gt + 1..].trim_start();
    let rest = rest.strip_prefix("<summary>")?;
    let close = rest.find("</summary>")?;
    let summary = rest[..close].trim().to_string();
    let rest = rest[close + "</summary>".len()..].trim();
    let body = rest.strip_suffix("</details>").unwrap_or(rest).trim();
    Some(ToggleParts {
        summary,
        body: body.to_string(),
        open,
    })
}

pub fn toggle_markdown(summary: &str, body: &str) -> String {
    let summary = if summary.trim().is_empty() {
        "Toggle"
    } else {
        summary.trim()
    };
    if body.trim().is_empty() {
        format!("<details>\n<summary>{summary}</summary>\n\n\n</details>")
    } else {
        format!(
            "<details>\n<summary>{summary}</summary>\n\n{}\n\n</details>",
            body.trim()
        )
    }
}

pub fn table_markdown(lines: &[String]) -> String {
    // First line seeds the header cells (split on | when the
    // user already typed pipes), the rest seed body rows.
    let mut header = vec!["Column 1".to_string(), "Column 2".to_string()];
    let mut rows: Vec<Vec<String>> = Vec::new();
    if let Some(first) = lines.first() {
        let cells: Vec<String> = first
            .split('|')
            .map(|c| c.trim().to_string())
            .filter(|c| !c.is_empty())
            .collect();
        if cells.len() >= 2 {
            header = cells;
        } else if cells.len() == 1 {
            header[0] = cells[0].clone();
        }
    }
    for line in lines.iter().skip(1) {
        let mut cells: Vec<String> = line
            .split('|')
            .map(|c| c.trim().to_string())
            .collect();
        cells.resize(header.len(), String::new());
        rows.push(cells);
    }
    if rows.is_empty() {
        rows.push(vec![String::new(); header.len()]);
    }
    let esc = |c: &str| c.replace('|', "\\|");
    let mut out = format!(
        "| {} |\n| {} |",
        header.iter().map(|c| esc(c)).collect::<Vec<_>>().join(" | "),
        vec!["---"; header.len()].join(" | ")
    );
    for row in rows {
        out.push_str(&format!(
            "\n| {} |",
            row.iter().map(|c| esc(c)).collect::<Vec<_>>().join(" | ")
        ));
    }
    out
}

/// Markdown for `kind` carrying `lines` (the block's words).
/// `extra` is the picker result for Image (relative path) /
/// LinkNote (relative path + title in lines[0] if present).
/// Returns (markdown, cursor_char) — where typing continues.
pub fn kind_markdown(kind: BlockKind, lines: &[String], extra: Option<&str>) -> (String, usize) {
    let first = lines.first().cloned().unwrap_or_default();
    let rest: Vec<String> = lines.iter().skip(1).cloned().collect();
    let tail = if rest.is_empty() {
        String::new()
    } else {
        format!("\n\n{}", rest.join("\n\n"))
    };
    match kind {
        BlockKind::Text => {
            let text = lines.join("\n\n");
            let cur = text.chars().count();
            (text, cur)
        }
        BlockKind::H1 | BlockKind::H2 | BlockKind::H3 => {
            let hashes = match kind {
                BlockKind::H1 => "#",
                BlockKind::H2 => "##",
                _ => "###",
            };
            let head = format!("{hashes} {first}");
            let cur = head.chars().count();
            (format!("{head}{tail}"), cur)
        }
        BlockKind::Bullet | BlockKind::Numbered | BlockKind::Checkbox => {
            let items: Vec<String> = if lines.is_empty() {
                vec![String::new()]
            } else {
                lines.to_vec()
            };
            let mut out = String::new();
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push('\n');
                }
                match kind {
                    BlockKind::Bullet => out.push_str(&format!("- {item}")),
                    BlockKind::Numbered => out.push_str(&format!("{}. {item}", i + 1)),
                    _ => out.push_str(&format!("- [ ] {item}")),
                }
            }
            let cur = out.chars().count();
            (format!("{out}"), cur)
        }
        BlockKind::Toggle => {
            let body = rest.join("\n\n");
            let md = toggle_markdown(&first, &body);
            // Cursor at the end of the summary text.
            let cur = "<details>\n<summary>".chars().count()
                + if first.trim().is_empty() {
                    "Toggle".len()
                } else {
                    first.trim().chars().count()
                };
            (md, cur)
        }
        BlockKind::Quote => {
            let items: Vec<String> = if lines.is_empty() {
                vec![String::new()]
            } else {
                lines.to_vec()
            };
            let out = items
                .iter()
                .map(|l| format!("> {l}"))
                .collect::<Vec<_>>()
                .join("\n");
            let cur = out.chars().count();
            (out, cur)
        }
        BlockKind::Code => {
            let body = lines.join("\n");
            let md = format!("```\n{body}\n```");
            (md, 4 + body.chars().count())
        }
        BlockKind::Divider => {
            // Words are never dropped: they continue below.
            let md = if lines.is_empty() {
                "---".to_string()
            } else {
                format!("---\n\n{}", lines.join("\n\n"))
            };
            let cur = md.chars().count();
            (md, cur)
        }
        BlockKind::Table => {
            let md = table_markdown(lines);
            let cur = md.chars().count();
            (md, cur)
        }
        BlockKind::Image => {
            let path = extra.unwrap_or("");
            let md = format!("![{first}](<{path}>)");
            let cur = md.chars().count();
            (format!("{md}{tail}"), cur)
        }
        BlockKind::LinkNote => {
            let path = extra.unwrap_or("");
            let title = if first.trim().is_empty() {
                path.rsplit('/')
                    .next()
                    .unwrap_or(path)
                    .trim_end_matches(".md")
                    .to_string()
            } else {
                first.clone()
            };
            let md = format!("[{title}](<{path}>)");
            let cur = md.chars().count();
            (format!("{md}{tail}"), cur)
        }
    }
}

/// "Turn into": rewrite a raw block as `kind`, carrying its
/// words across. Already-that-kind blocks keep their exact
/// bytes (converting a table to a table must not reformat it).
pub fn convert_block(raw: &str, kind: BlockKind, extra: Option<&str>) -> (String, usize) {
    if extra.is_none() && detect_kind(raw) == Some(kind) {
        let cur = raw.chars().count();
        return (raw.to_string(), cur);
    }
    kind_markdown(kind, &content_lines(raw), extra)
}

/// Best-effort kind of an existing raw block (for the
/// no-op-convert guard and menu checkmarks).
pub fn detect_kind(raw: &str) -> Option<BlockKind> {
    let t = raw.trim();
    if t.is_empty() {
        return Some(BlockKind::Text);
    }
    if parse_toggle(t).is_some() {
        return Some(BlockKind::Toggle);
    }
    if is_divider(t) {
        return Some(BlockKind::Divider);
    }
    if is_table(t) {
        return Some(BlockKind::Table);
    }
    if t.starts_with("```") || t.starts_with("~~~") {
        return Some(BlockKind::Code);
    }
    if image_alt(t).is_some() && t.lines().count() == 1 {
        return Some(BlockKind::Image);
    }
    let first = t.lines().next().unwrap_or("");
    let hashes = first.chars().take_while(|c| *c == '#').count();
    if (1..=3).contains(&hashes) && first[hashes..].starts_with(' ') {
        return Some(match hashes {
            1 => BlockKind::H1,
            2 => BlockKind::H2,
            _ => BlockKind::H3,
        });
    }
    if first.trim_start().starts_with('>') {
        return Some(BlockKind::Quote);
    }
    let stripped = first.trim_start();
    if stripped.starts_with("- [ ]") || stripped.starts_with("- [x]") || stripped.starts_with("- [X]") {
        return Some(BlockKind::Checkbox);
    }
    if stripped.starts_with("- ") || stripped.starts_with("* ") || stripped.starts_with("+ ") {
        return Some(BlockKind::Bullet);
    }
    let digits = stripped.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits > 0 && (stripped[digits..].starts_with(". ") || stripped[digits..].starts_with(") ")) {
        return Some(BlockKind::Numbered);
    }
    Some(BlockKind::Text)
}

/// A slash-menu trigger inside the block being edited: the
/// `/query` segment on its own line (block start, or an empty
/// line inside the block), cursor at its end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlashTrigger {
    /// Byte range of `/query` within the block text.
    pub range: Range<usize>,
    pub query: String,
}

pub fn slash_trigger(text: &str, cursor_char: usize) -> Option<SlashTrigger> {
    let cursor = char_to_byte(text, cursor_char);
    let line_start = text[..cursor].rfind('\n').map(|i| i + 1).unwrap_or(0);
    let line = &text[line_start..cursor];
    let query = line.strip_prefix('/')?;
    // Query is words only; anything else means the user is
    // typing a path or prose, not filtering a menu.
    if !query
        .chars()
        .all(|c| c.is_alphanumeric() || c == ' ' || c == '-')
    {
        return None;
    }
    Some(SlashTrigger {
        range: line_start..cursor,
        query: query.to_string(),
    })
}

/// Apply a slash-menu choice: replace the `/query` segment
/// with the kind's Markdown. Words after the cursor on that
/// line are carried into the new block; lines before/after
/// the slash line stay byte-identical. Returns the new block
/// text and cursor (char index).
pub fn apply_slash(
    text: &str,
    trigger: &SlashTrigger,
    kind: BlockKind,
    extra: Option<&str>,
) -> (String, usize) {
    let line_end = text[trigger.range.end..]
        .find('\n')
        .map(|i| trigger.range.end + i)
        .unwrap_or(text.len());
    let trailing = text[trigger.range.end..line_end].trim().to_string();
    let lines: Vec<String> = if trailing.is_empty() {
        Vec::new()
    } else {
        vec![trailing]
    };
    let (md, cur_in_md) = kind_markdown(kind, &lines, extra);
    let new = splice(text, trigger.range.start..line_end, &md);
    let cur = byte_to_char(&new, trigger.range.start) + cur_in_md;
    (new, cur)
}

/// Shortcut-then-space conversions (spec C6): the token is
/// the whole line before the cursor and the user just typed
/// a space. Returns (new block text, cursor char) or None.
/// `-`, `#`, `1.`, `>` already read as Markdown; converting
/// anyway normalises them and gives one undoable action.
pub fn shortcut_convert(text: &str, cursor_char: usize) -> Option<(String, usize)> {
    let cursor = char_to_byte(text, cursor_char);
    let line_start = text[..cursor].rfind('\n').map(|i| i + 1).unwrap_or(0);
    let token = &text[line_start..cursor];
    let line_end = text[cursor..]
        .find('\n')
        .map(|i| cursor + i)
        .unwrap_or(text.len());
    let trailing = text[cursor..line_end].trim().to_string();
    let lines: Vec<String> = if trailing.is_empty() {
        Vec::new()
    } else {
        vec![trailing]
    };
    let (md, cur_in_md) = match token {
        "#" => kind_markdown(BlockKind::H1, &lines, None),
        "##" => kind_markdown(BlockKind::H2, &lines, None),
        "###" => kind_markdown(BlockKind::H3, &lines, None),
        "-" => kind_markdown(BlockKind::Bullet, &lines, None),
        "1." => kind_markdown(BlockKind::Numbered, &lines, None),
        "[]" => kind_markdown(BlockKind::Checkbox, &lines, None),
        ">" => kind_markdown(BlockKind::Quote, &lines, None),
        "```" => kind_markdown(BlockKind::Code, &lines, None),
        "---" => {
            // Divider, then a fresh empty line to keep writing.
            let (md, _) = kind_markdown(BlockKind::Divider, &lines, None);
            let md = if lines.is_empty() {
                format!("{md}\n\n")
            } else {
                md
            };
            let cur = md.chars().count();
            (md, cur)
        }
        _ => return None,
    };
    let new = splice(text, line_start..line_end, &md);
    let cur = byte_to_char(&new, line_start) + cur_in_md;
    Some((new, cur))
}

/// Delete a block plus one adjacent blank-line separator
/// (the following one if present, else the preceding), so
/// the neighbours keep exactly one blank line between them
/// and every other byte is untouched.
pub fn delete_block(buffer: &str, range: Range<usize>) -> String {
    let mut start = range.start.min(buffer.len());
    let mut end = range.end.min(buffer.len()).max(start);
    if buffer[end..].starts_with("\n\n") {
        end += 2;
    } else if start >= 2 && buffer[..start].ends_with("\n\n") {
        start -= 2;
    } else if buffer[end..].starts_with('\n') {
        end += 1;
    } else if start >= 1 && buffer[..start].ends_with('\n') {
        start -= 1;
    }
    splice(buffer, start..end, "")
}

/// Insert `block` right after the block at `range`
/// (duplicate / "+" insert). Returns (new buffer, byte range
/// of the inserted block).
pub fn insert_after(buffer: &str, range: Range<usize>, block: &str) -> (String, Range<usize>) {
    let at = range.end.min(buffer.len());
    let insert = format!("\n\n{block}");
    let new = splice(buffer, at..at, &insert);
    (new, at + 2..at + 2 + block.len())
}

/// Append a block to another note's text ("Move to note"):
/// one blank line of separation, trailing newline kept,
/// existing bytes never reformatted.
pub fn append_block(doc: &str, block: &str) -> String {
    if doc.trim().is_empty() {
        return format!("{block}\n");
    }
    let mut out = doc.to_string();
    if !out.ends_with('\n') {
        out.push('\n');
    }
    if !out.ends_with("\n\n") {
        out.push('\n');
    }
    out.push_str(block);
    out.push('\n');
    out
}

fn char_to_byte(s: &str, char_idx: usize) -> usize {
    s.char_indices()
        .nth(char_idx)
        .map(|(b, _)| b)
        .unwrap_or(s.len())
}

fn byte_to_char(s: &str, byte_idx: usize) -> usize {
    let mut end = byte_idx.min(s.len());
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].chars().count()
}


// ---------- chunk 2: move / multi / nest / fold (pure) ----------

fn sorted_ranges(ranges: &[Range<usize>]) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = ranges.to_vec();
    out.sort_by_key(|r| r.start);
    out.dedup();
    out
}

/// Move one or more blocks so they sit immediately before
/// byte `insert_before` (None = end of document), keeping
/// their relative order and exact bytes. Every other block
/// stays byte-identical; only the blank-line separators
/// around the moved region are normalised to one blank line.
/// Returns the buffer unchanged for a no-op move.
pub fn move_blocks(
    buffer: &str,
    ranges: &[Range<usize>],
    insert_before: Option<usize>,
) -> String {
    let ranges = sorted_ranges(ranges);
    if ranges.is_empty() {
        return buffer.to_string();
    }
    let raws: Vec<&str> = match ranges.iter().map(|r| buffer.get(r.clone())).collect() {
        Some(v) => v,
        None => return buffer.to_string(),
    };
    let moved = raws.join("\n\n");
    // Removal spans: block + following blank-line separator,
    // else the preceding one (same rule as delete_block).
    let mut spans: Vec<Range<usize>> = Vec::new();
    for r in &ranges {
        let (mut start, mut end) = (r.start, r.end);
        if buffer[end..].starts_with("\n\n") {
            end += 2;
        } else if start >= 2 && buffer[..start].ends_with("\n\n") {
            start -= 2;
        } else if buffer[end..].starts_with('\n') {
            end += 1;
        } else if start >= 1 && buffer[..start].ends_with('\n') {
            start -= 1;
        }
        if let Some(last) = spans.last_mut() {
            if start <= last.end {
                last.end = last.end.max(end);
                continue;
            }
        }
        spans.push(start..end);
    }
    let mut remaining = String::with_capacity(buffer.len());
    let mut cursor = 0;
    for span in &spans {
        remaining.push_str(&buffer[cursor..span.start]);
        cursor = span.end;
    }
    remaining.push_str(&buffer[cursor..]);
    // Map the insertion point into the remaining text.
    let pos = match insert_before {
        None => remaining.len(),
        Some(at) => {
            let mut removed_before = 0usize;
            let mut mapped = at;
            for span in &spans {
                if span.end <= at {
                    removed_before += span.end - span.start;
                } else if span.start < at {
                    mapped = span.start;
                    break;
                } else {
                    break;
                }
            }
            mapped - removed_before.min(mapped)
        }
    };
    let pos = pos.min(remaining.len());
    let (head, tail) = remaining.split_at(pos);
    let mut out = String::with_capacity(buffer.len() + 4);
    out.push_str(head);
    // A frontmatter close keeps its single newline: the
    // moved block takes the place of the block that was
    // there, so the untouched prefix stays byte-identical.
    if !head.is_empty() && !head.ends_with("\n\n") && !head.ends_with("---\n") {
        out.push_str(if head.ends_with('\n') { "\n" } else { "\n\n" });
    }
    out.push_str(&moved);
    if !tail.is_empty() {
        if tail.starts_with("\n\n") {
            // separator already there
        } else if tail.starts_with('\n') {
            out.push('\n');
        } else {
            out.push_str("\n\n");
        }
        out.push_str(tail);
    } else if buffer.ends_with('\n') && !out.ends_with('\n') {
        out.push('\n');
    }
    if out == buffer {
        buffer.to_string()
    } else {
        out
    }
}

/// Delete several blocks at once (multi-select). Descending
/// order keeps earlier ranges valid; neighbours keep one
/// blank line between them.
pub fn delete_blocks(buffer: &str, ranges: &[Range<usize>]) -> String {
    let mut out = buffer.to_string();
    for r in sorted_ranges(ranges).into_iter().rev() {
        out = delete_block(&out, r);
    }
    out
}

/// Convert several blocks to `kind` in one buffer (one undo
/// entry at the caller). Words carry across per block.
pub fn convert_blocks(buffer: &str, ranges: &[Range<usize>], kind: BlockKind) -> String {
    let mut out = buffer.to_string();
    for r in sorted_ranges(ranges).into_iter().rev() {
        if let Some(raw) = out.get(r.clone()).map(|s| s.to_string()) {
            let (new_raw, _) = convert_block(&raw, kind, None);
            out = splice(&out, r, &new_raw);
        }
    }
    out
}

/// Tab / Shift+Tab on one block: indent or outdent every
/// line by two spaces. Only kinds whose Markdown survives
/// indentation nest (text, lists, quote — an indented
/// paragraph/list is how Markdown nests); headings, code,
/// tables, dividers, toggles and images return None rather
/// than break. Outdent strips up to two leading spaces from
/// any block that has them.
pub fn indent_block(raw: &str, outdent: bool) -> Option<String> {
    if outdent {
        if !raw.lines().any(|l| l.starts_with(' ')) {
            return None;
        }
        let out = raw
            .lines()
            .map(|l| {
                if let Some(r) = l.strip_prefix("  ") {
                    r
                } else {
                    l.strip_prefix(' ').unwrap_or(l)
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        return (out != raw).then_some(out);
    }
    match detect_kind(raw) {
        Some(
            BlockKind::Text
            | BlockKind::Bullet
            | BlockKind::Numbered
            | BlockKind::Checkbox
            | BlockKind::Quote,
        ) => {}
        _ => return None,
    }
    let out = raw
        .lines()
        .map(|l| {
            if l.trim().is_empty() {
                l.to_string()
            } else {
                format!("  {l}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    (out != raw).then_some(out)
}

/// Indent/outdent several blocks; None when none can move.
pub fn indent_blocks(
    buffer: &str,
    ranges: &[Range<usize>],
    outdent: bool,
) -> Option<String> {
    let mut out = buffer.to_string();
    let mut changed = false;
    for r in sorted_ranges(ranges).into_iter().rev() {
        if let Some(raw) = out.get(r.clone()).map(|s| s.to_string()) {
            if let Some(new_raw) = indent_block(&raw, outdent) {
                out = splice(&out, r, &new_raw);
                changed = true;
            }
        }
    }
    changed.then_some(out)
}

/// Heading folding (view-only): given each visible block's
/// heading level (None = not a heading) and whether that
/// heading is folded, which blocks are hidden. A folded
/// heading hides everything until the next heading of the
/// same or higher level; deeper headings hide with it.
pub fn heading_fold_hidden(levels: &[Option<u8>], folded: &[bool]) -> Vec<bool> {
    let mut hidden = vec![false; levels.len()];
    let mut active: Option<u8> = None;
    for (i, level) in levels.iter().enumerate() {
        match level {
            Some(lvl) => {
                if active.is_some_and(|fold_lvl| *lvl > fold_lvl) {
                    hidden[i] = true;
                } else {
                    active = if folded.get(i).copied().unwrap_or(false) {
                        Some(*lvl)
                    } else {
                        None
                    };
                }
            }
            None => hidden[i] = active.is_some(),
        }
    }
    hidden
}

// ---------- undo ----------

/// One document's before/after text in an undo entry.
/// `rel` is the vault-relative note path; None means a
/// SQLite page (the open buffer is its only home).
#[derive(Clone, Debug)]
pub struct DocSnap {
    pub rel: Option<String>,
    pub before: String,
    pub after: String,
}

/// One undoable block action. Chunk 2 (drag reorder,
/// multi-select, selection toolbar, heading fold is
/// view-only) pushes the same shape: capture `before` for
/// every document the action touches, apply, fill `after`.
#[derive(Clone, Debug)]
pub struct UndoEntry {
    pub label: String,
    pub docs: Vec<DocSnap>,
}

/// Snapshot undo/redo for block actions. Typing keeps egui
/// TextEdit's own undo; this stack covers the structural
/// actions (insert, convert, duplicate, delete, move).
/// Capped so a long session cannot grow it without bound;
/// note-sized snapshots are cheap at this cap.
#[derive(Clone, Debug, Default)]
pub struct UndoStack {
    undo: Vec<UndoEntry>,
    redo: Vec<UndoEntry>,
}

pub const UNDO_CAP: usize = 100;

impl UndoStack {
    pub fn push(&mut self, entry: UndoEntry) {
        if entry.docs.iter().all(|d| d.before == d.after) {
            return; // no-op actions are not undoable steps
        }
        self.undo.push(entry);
        if self.undo.len() > UNDO_CAP {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo_label(&self) -> Option<&str> {
        self.undo.last().map(|e| e.label.as_str())
    }

    pub fn redo_label(&self) -> Option<&str> {
        self.redo.last().map(|e| e.label.as_str())
    }

    /// Pop the next undo entry (caller applies `before`,
    /// then calls `commit_undo` on success or `restore_undo`
    /// when a guard refuses, so a refused undo loses nothing).
    pub fn take_undo(&mut self) -> Option<UndoEntry> {
        self.undo.pop()
    }

    pub fn commit_undo(&mut self, entry: UndoEntry) {
        self.redo.push(entry);
    }

    pub fn restore_undo(&mut self, entry: UndoEntry) {
        self.undo.push(entry);
    }

    pub fn take_redo(&mut self) -> Option<UndoEntry> {
        self.redo.pop()
    }

    pub fn commit_redo(&mut self, entry: UndoEntry) {
        self.undo.push(entry);
    }

    pub fn restore_redo(&mut self, entry: UndoEntry) {
        self.redo.push(entry);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slash_filter_matches_words() {
        assert!(BlockKind::Checkbox.matches("todo"));
        assert!(BlockKind::H2.matches("head 2"));
        assert!(BlockKind::LinkNote.matches("link"));
        assert!(!BlockKind::H1.matches("table"));
        assert_eq!(filtered_kinds("").len(), 14);
        assert_eq!(filtered_kinds("tab"), vec![BlockKind::Table]);
    }

    #[test]
    fn convert_carries_words() {
        assert_eq!(convert_block("Hello", BlockKind::H2, None).0, "## Hello");
        assert_eq!(convert_block("## Hello", BlockKind::Text, None).0, "Hello");
        assert_eq!(
            convert_block("- one\n- two", BlockKind::Checkbox, None).0,
            "- [ ] one\n- [ ] two"
        );
        assert_eq!(
            convert_block("- [x] done", BlockKind::Bullet, None).0,
            "- done"
        );
        assert_eq!(
            convert_block("a\nb", BlockKind::Numbered, None).0,
            "1. a\n2. b"
        );
        assert_eq!(convert_block("words", BlockKind::Quote, None).0, "> words");
        assert_eq!(
            convert_block("> words", BlockKind::Code, None).0,
            "```\nwords\n```"
        );
        // Divider keeps the words below it.
        assert_eq!(
            convert_block("words", BlockKind::Divider, None).0,
            "---\n\nwords"
        );
        // Heading keeps following lines as paragraphs.
        assert_eq!(
            convert_block("Title\nbody", BlockKind::H1, None).0,
            "# Title\n\nbody"
        );
    }

    #[test]
    fn convert_same_kind_is_byte_identical() {
        let table = "| A  | B |\n|---|---|\n| 1 | 2 |";
        assert_eq!(convert_block(table, BlockKind::Table, None).0, table);
        let list = "- one\n  - nested";
        assert_eq!(convert_block(list, BlockKind::Bullet, None).0, list);
    }

    #[test]
    fn toggle_round_trip() {
        let (md, _) = convert_block("Plan\nFirst step\nSecond step", BlockKind::Toggle, None);
        assert_eq!(
            md,
            "<details>\n<summary>Plan</summary>\n\nFirst step\n\nSecond step\n\n</details>"
        );
        let parts = parse_toggle(&md).unwrap();
        assert_eq!(parts.summary, "Plan");
        assert_eq!(parts.body, "First step\n\nSecond step");
        assert!(!parts.open);
        // And back to text without losing words.
        assert_eq!(
            convert_block(&md, BlockKind::Text, None).0,
            "Plan\n\nFirst step\n\nSecond step"
        );
        // Empty toggle still has a summary to click.
        let (md, cur) = kind_markdown(BlockKind::Toggle, &[], None);
        assert!(md.contains("<summary>Toggle</summary>"));
        assert_eq!(cur, "<details>\n<summary>Toggle".chars().count());
        // open attribute parses.
        assert!(parse_toggle("<details open>\n<summary>X</summary>\n\ny\n\n</details>")
            .unwrap()
            .open);
    }

    #[test]
    fn table_template_and_convert() {
        let (md, _) = kind_markdown(BlockKind::Table, &[], None);
        assert_eq!(md, "| Column 1 | Column 2 |\n| --- | --- |\n|  |  |");
        assert!(is_table(&md));
        let (md, _) = convert_block("Name | Role\nWaa | Designer", BlockKind::Table, None);
        assert_eq!(
            md,
            "| Name | Role |\n| --- | --- |\n| Waa | Designer |"
        );
        // Table back to text keeps cell words.
        assert_eq!(
            convert_block(&md, BlockKind::Text, None).0,
            "Name · Role\n\nWaa · Designer"
        );
    }

    #[test]
    fn image_and_link_templates() {
        let (md, _) = kind_markdown(
            BlockKind::Image,
            &["Dawn".to_string()],
            Some("../assets/dawn.png"),
        );
        assert_eq!(md, "![Dawn](<../assets/dawn.png>)");
        let (md, _) = kind_markdown(BlockKind::LinkNote, &[], Some("02-Projects/Billing UI.md"));
        assert_eq!(md, "[Billing UI](<02-Projects/Billing UI.md>)");
    }

    #[test]
    fn slash_trigger_and_apply() {
        let t = slash_trigger("/tab", 4).unwrap();
        assert_eq!(t.query, "tab");
        let (new, _) = apply_slash("/tab", &t, BlockKind::Table, None);
        assert!(new.starts_with("| Column 1"));
        // Not at line start / not words: no menu.
        assert!(slash_trigger("a /tab", 6).is_none());
        assert!(slash_trigger("/path/to", 8).is_none());
        // Empty line inside a block works; neighbours untouched.
        let text = "First\n\n/hea";
        let t = slash_trigger(text, text.chars().count()).unwrap();
        let (new, cur) = apply_slash(text, &t, BlockKind::H1, None);
        assert_eq!(new, "First\n\n# ");
        assert_eq!(cur, new.chars().count());
        // Trailing words ride into the new block.
        let text = "/h2 My heading";
        let t = slash_trigger(text, 3).unwrap();
        let (new, _) = apply_slash(text, &t, BlockKind::H2, None);
        assert_eq!(new, "## My heading");
    }

    #[test]
    fn shortcuts_convert_on_space() {
        assert_eq!(shortcut_convert("#", 1).unwrap().0, "# ");
        assert_eq!(shortcut_convert("##", 2).unwrap().0, "## ");
        assert_eq!(shortcut_convert("-", 1).unwrap().0, "- ");
        assert_eq!(shortcut_convert("1.", 2).unwrap().0, "1. ");
        assert_eq!(shortcut_convert("[]", 2).unwrap().0, "- [ ] ");
        assert_eq!(shortcut_convert(">", 1).unwrap().0, "> ");
        let (md, cur) = shortcut_convert("```", 3).unwrap();
        assert_eq!(md, "```\n\n```");
        assert_eq!(cur, 4);
        let (md, cur) = shortcut_convert("---", 3).unwrap();
        assert_eq!(md, "---\n\n");
        assert_eq!(cur, 5);
        // Mid-line tokens and prose never convert.
        assert!(shortcut_convert("a #", 3).is_none());
        assert!(shortcut_convert("hello", 5).is_none());
        // Devanagari trailing words survive.
        let (md, _) = shortcut_convert("[] नमस्ते", 2).unwrap();
        assert_eq!(md, "- [ ] नमस्ते");
    }

    #[test]
    fn delete_and_duplicate_keep_neighbours_byte_identical() {
        let doc = "# T\n\nFirst.\n\n- a\n- b\n\nLast.\n";
        let start = doc.find("- a").unwrap();
        let end = doc.find("\n\nLast").unwrap();
        assert_eq!(delete_block(doc, start..end), "# T\n\nFirst.\n\nLast.\n");
        // Last block: preceding separator goes.
        let start = doc.find("Last.").unwrap();
        assert_eq!(
            delete_block(doc, start..start + 5),
            "# T\n\nFirst.\n\n- a\n- b\n"
        );
        // Only block.
        assert_eq!(delete_block("Solo", 0..4), "");
        let (new, range) = insert_after(doc, start..start + 5, "Last.");
        assert_eq!(&new[range], "Last.");
        assert!(new.ends_with("Last.\n\nLast.\n"));
    }

    #[test]
    fn append_block_separation() {
        assert_eq!(append_block("", "X"), "X\n");
        assert_eq!(append_block("# A\n", "X"), "# A\n\nX\n");
        assert_eq!(append_block("# A", "X"), "# A\n\nX\n");
        assert_eq!(append_block("# A\n\n", "X"), "# A\n\nX\n");
        // Existing bytes are a strict prefix.
        let doc = "---\nicon: x\n---\n# A\n\nBody  \n";
        assert!(append_block(doc, "X").starts_with(doc));
    }

    #[test]
    fn undo_stack_push_undo_redo() {
        let mut stack = UndoStack::default();
        let entry = |before: &str, after: &str| UndoEntry {
            label: "Delete block".to_string(),
            docs: vec![DocSnap {
                rel: Some("A.md".to_string()),
                before: before.to_string(),
                after: after.to_string(),
            }],
        };
        stack.push(entry("a", "a")); // no-op: not recorded
        assert!(!stack.can_undo());
        stack.push(entry("a", "b"));
        stack.push(entry("b", "c"));
        let e = stack.take_undo().unwrap();
        assert_eq!(e.docs[0].before, "b");
        stack.commit_undo(e);
        assert!(stack.can_redo());
        // A fresh action clears redo.
        stack.push(entry("b", "d"));
        assert!(!stack.can_redo());
        // Refused undo restores the entry.
        let e = stack.take_undo().unwrap();
        stack.restore_undo(e);
        assert_eq!(stack.undo_label(), Some("Delete block"));
    }

    #[test]
    fn detect_kind_covers_menu_types() {
        assert_eq!(detect_kind("plain"), Some(BlockKind::Text));
        assert_eq!(detect_kind("### Deep"), Some(BlockKind::H3));
        assert_eq!(detect_kind("- [ ] task"), Some(BlockKind::Checkbox));
        assert_eq!(detect_kind("2. second"), Some(BlockKind::Numbered));
        assert_eq!(detect_kind("> quoted"), Some(BlockKind::Quote));
        assert_eq!(detect_kind("---"), Some(BlockKind::Divider));
        assert_eq!(
            detect_kind("<details>\n<summary>X</summary>\n\ny\n\n</details>"),
            Some(BlockKind::Toggle)
        );
    }

    #[test]
    fn move_block_reorders_byte_identical_others() {
        let doc = "# T\n\nFirst.\n\n- a\n- b\n\nLast.\n";
        let first = doc.find("First.").unwrap();
        let last = doc.find("Last.").unwrap();
        // First -> end.
        assert_eq!(
            move_blocks(doc, &[first..first + 6], None),
            "# T\n\n- a\n- b\n\nLast.\n\nFirst.\n"
        );
        // Last -> before First.
        assert_eq!(
            move_blocks(doc, &[last..last + 5], Some(first)),
            "# T\n\nLast.\n\nFirst.\n\n- a\n- b\n"
        );
        // No-op: before itself / before the next block.
        assert_eq!(move_blocks(doc, &[first..first + 6], Some(first)), doc);
        let list = doc.find("- a").unwrap();
        assert_eq!(move_blocks(doc, &[first..first + 6], Some(list)), doc);
        // Frontmatter stays put when moving the first body block up.
        let doc2 = "---\nicon: x\n---\nAlpha\n\nBeta\n";
        let beta = doc2.find("Beta").unwrap();
        let alpha = doc2.find("Alpha").unwrap();
        assert_eq!(
            move_blocks(doc2, &[beta..beta + 4], Some(alpha)),
            "---\nicon: x\n---\nBeta\n\nAlpha\n"
        );
    }

    #[test]
    fn move_several_blocks_keeps_order() {
        let doc = "A\n\nB\n\nC\n\nD\n";
        // B and D (non-contiguous) before A.
        assert_eq!(
            move_blocks(doc, &[3..4, 9..10], Some(0)),
            "B\n\nD\n\nA\n\nC\n"
        );
        // A and B to the end.
        assert_eq!(move_blocks(doc, &[0..1, 3..4], None), "C\n\nD\n\nA\n\nB\n");
        assert_eq!(delete_blocks(doc, &[0..1, 6..7]), "B\n\nD\n");
        assert_eq!(
            convert_blocks(doc, &[0..1, 6..7], BlockKind::Bullet),
            "- A\n\nB\n\n- C\n\nD\n"
        );
    }

    #[test]
    fn indent_block_nests_lists_and_text_only() {
        assert_eq!(indent_block("- a\n- b", false).unwrap(), "  - a\n  - b");
        assert_eq!(indent_block("  - a", true).unwrap(), "- a");
        assert_eq!(indent_block("para", false).unwrap(), "  para");
        assert_eq!(indent_block("> quote", false).unwrap(), "  > quote");
        // Kinds indentation would break do not nest.
        assert!(indent_block("## Head", false).is_none());
        assert!(indent_block("```\ncode\n```", false).is_none());
        assert!(indent_block("---", false).is_none());
        assert!(indent_block("para", true).is_none());
        let doc = "- a\n\n- b\n";
        assert_eq!(
            indent_blocks(doc, &[0..3, 5..8], false).unwrap(),
            "  - a\n\n  - b\n"
        );
    }

    #[test]
    fn heading_fold_hides_until_same_or_higher() {
        // H2 A, para, H3 B, para, H2 C, para
        let levels = [Some(2), None, Some(3), None, Some(2), None];
        let folded = [true, false, false, false, false, false];
        assert_eq!(
            heading_fold_hidden(&levels, &folded),
            [false, true, true, true, false, false]
        );
        // Folding the H3 only hides its own body.
        let folded = [false, false, true, false, false, false];
        assert_eq!(
            heading_fold_hidden(&levels, &folded),
            [false, false, false, true, false, false]
        );
        // Nothing folded: nothing hidden.
        assert!(heading_fold_hidden(&levels, &[false; 6])
            .iter()
            .all(|h| !h));
    }
}
