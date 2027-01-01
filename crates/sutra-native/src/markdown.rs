//! Markdown rendered view: parse with pulldown-cmark into a small block
//! model, then paint it with egui widgets. Source mode stays the plain
//! text editor; this is the reading face of the same buffer — symbols
//! hidden, structure styled. Inline images render when the caller
//! supplies a decoded texture (Step 3, vault-relative `assets/`
//! paths); missing/external/corrupt images stay a quiet chip.

use eframe::egui::{self, RichText};
use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};

use crate::theme::Palette;
use crate::tokens::{self, TypeRole};

#[derive(Clone, Debug, Default)]
pub struct Inline {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub strike: bool,
    pub link: Option<String>,
    /// (alt text, path) — rendered as the image when a
    /// texture is supplied, else a quiet chip.
    pub image: Option<(String, String)>,
}

#[derive(Clone, Debug)]
pub enum Marker {
    Bullet,
    Number(u64),
    Task(bool),
}

#[derive(Clone, Debug)]
pub enum Block {
    Heading(u8, Vec<Inline>),
    Para(Vec<Inline>),
    Item {
        depth: usize,
        marker: Marker,
        runs: Vec<Inline>,
    },
    Quote(Vec<Block>),
    Code(String),
    Rule,
    Table {
        head: Vec<Vec<Inline>>,
        rows: Vec<Vec<Vec<Inline>>>,
    },
    /// Toggle (Part C Step 4): stored as HTML
    /// `<details><summary>…</summary> body </details>` so
    /// plain-Markdown readers render it foldable too.
    /// `open_default` comes from `<details open>`; folding
    /// in LifeOS is view-only and never rewrites the file.
    Toggle {
        summary: Vec<Inline>,
        inner: Vec<Block>,
        open_default: bool,
    },
}

fn heading_level(l: HeadingLevel) -> u8 {
    match l {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

/// Collect inline runs until the matching end tag. `task` records a
/// task-list marker if one appears inside (pulldown-cmark emits it
/// inside the item, sometimes inside the paragraph).
fn collect_inline(
    events: &[Event],
    i: &mut usize,
    end: &dyn Fn(&TagEnd) -> bool,
    task: &mut Option<bool>,
) -> Vec<Inline> {
    let mut runs: Vec<Inline> = Vec::new();
    let mut bold = 0usize;
    let mut italic = 0usize;
    let mut strike = 0usize;
    let mut link: Option<String> = None;
    while *i < events.len() {
        let ev = &events[*i];
        *i += 1;
        match ev {
            Event::End(t) if end(t) => break,
            Event::Start(Tag::Strong) => bold += 1,
            Event::End(TagEnd::Strong) => bold = bold.saturating_sub(1),
            Event::Start(Tag::Emphasis) => italic += 1,
            Event::End(TagEnd::Emphasis) => italic = italic.saturating_sub(1),
            Event::Start(Tag::Strikethrough) => strike += 1,
            Event::End(TagEnd::Strikethrough) => strike = strike.saturating_sub(1),
            Event::Start(Tag::Link { dest_url, .. }) => {
                link = Some(dest_url.to_string());
            }
            Event::End(TagEnd::Link) => link = None,
            Event::Start(Tag::Image { dest_url, .. }) => {
                // Alt text is the inline content until End(Image).
                let mut alt_task = None;
                let alt_runs = collect_inline(
                    events,
                    i,
                    &|t| matches!(t, TagEnd::Image),
                    &mut alt_task,
                );
                let alt: String = alt_runs.iter().map(|r| r.text.as_str()).collect();
                runs.push(Inline {
                    image: Some((alt, dest_url.to_string())),
                    ..Default::default()
                });
            }
            Event::TaskListMarker(done) => *task = Some(*done),
            Event::Text(t) => runs.push(Inline {
                text: t.to_string(),
                bold: bold > 0,
                italic: italic > 0,
                strike: strike > 0,
                link: link.clone(),
                ..Default::default()
            }),
            Event::Code(t) => runs.push(Inline {
                text: t.to_string(),
                code: true,
                bold: bold > 0,
                italic: italic > 0,
                strike: strike > 0,
                link: link.clone(),
                ..Default::default()
            }),
            Event::SoftBreak => runs.push(Inline {
                text: " ".to_string(),
                ..Default::default()
            }),
            Event::HardBreak => runs.push(Inline {
                text: "\n".to_string(),
                ..Default::default()
            }),
            Event::InlineHtml(t) | Event::Html(t) => runs.push(Inline {
                text: t.to_string(),
                ..Default::default()
            }),
            _ => {}
        }
    }
    runs
}


/// Tight list items emit inline events directly under Item with no
/// Paragraph wrapper. Collect a run of inline events until a block
/// event (nested list, end of item, ...) stops it.
fn collect_stray_inline(
    events: &[Event],
    i: &mut usize,
    task: &mut Option<bool>,
) -> Vec<Inline> {
    fn is_inline(ev: &Event) -> bool {
        matches!(
            ev,
            Event::Text(_)
                | Event::Code(_)
                | Event::SoftBreak
                | Event::HardBreak
                | Event::TaskListMarker(_)
                | Event::InlineHtml(_)
                | Event::Start(
                    Tag::Strong
                        | Tag::Emphasis
                        | Tag::Strikethrough
                        | Tag::Link { .. }
                        | Tag::Image { .. }
                )
                | Event::End(
                    TagEnd::Strong
                        | TagEnd::Emphasis
                        | TagEnd::Strikethrough
                        | TagEnd::Link
                        | TagEnd::Image
                )
        )
    }
    let start = *i;
    while *i < events.len() && is_inline(&events[*i]) {
        *i += 1;
    }
    let slice = &events[start..*i];
    let mut j = 0;
    collect_inline(slice, &mut j, &|_| false, task)
}

#[derive(PartialEq, Clone, Copy)]
enum EndKind {
    Eof,
    BlockQuote,
    Item,
}

fn parse_blocks(events: &[Event], i: &mut usize, end: EndKind, depth: usize) -> Vec<Block> {
    let mut blocks: Vec<Block> = Vec::new();
    while *i < events.len() {
        let ev = &events[*i];
        match ev {
            Event::End(TagEnd::BlockQuote(_)) if end == EndKind::BlockQuote => {
                *i += 1;
                break;
            }
            Event::End(TagEnd::Item) if end == EndKind::Item => {
                *i += 1;
                break;
            }
            Event::Start(Tag::Heading { level, .. }) => {
                let level = heading_level(*level);
                *i += 1;
                let mut task = None;
                let runs = collect_inline(
                    events,
                    i,
                    &|t| matches!(t, TagEnd::Heading(_)),
                    &mut task,
                );
                blocks.push(Block::Heading(level, runs));
            }
            Event::Start(Tag::Paragraph) => {
                *i += 1;
                let mut task = None;
                let runs = collect_inline(
                    events,
                    i,
                    &|t| matches!(t, TagEnd::Paragraph),
                    &mut task,
                );
                if let Some(done) = task {
                    blocks.push(Block::Item {
                        depth,
                        marker: Marker::Task(done),
                        runs,
                    });
                } else {
                    blocks.push(Block::Para(runs));
                }
            }
            Event::Start(Tag::List(start)) => {
                let start = *start;
                *i += 1;
                blocks.extend(parse_list(events, i, depth, start));
            }
            Event::Start(Tag::BlockQuote(_)) => {
                *i += 1;
                let inner = parse_blocks(events, i, EndKind::BlockQuote, depth);
                blocks.push(Block::Quote(inner));
            }
            Event::Start(Tag::CodeBlock(_)) => {
                *i += 1;
                let mut text = String::new();
                while *i < events.len() {
                    let ev = &events[*i];
                    *i += 1;
                    match ev {
                        Event::End(TagEnd::CodeBlock) => break,
                        Event::Text(t) => text.push_str(t),
                        _ => {}
                    }
                }
                blocks.push(Block::Code(text.trim_end_matches('\n').to_string()));
            }
            Event::Rule => {
                *i += 1;
                blocks.push(Block::Rule);
            }
            Event::Start(Tag::Table(_)) => {
                *i += 1;
                blocks.push(parse_table(events, i));
            }
            Event::Start(Tag::FootnoteDefinition(_)) => {
                *i += 1;
                let inner = parse_blocks(events, i, EndKind::Eof, depth);
                blocks.extend(inner);
                break;
            }
            Event::Text(_)
            | Event::Code(_)
            | Event::TaskListMarker(_)
            | Event::Start(
                Tag::Strong
                    | Tag::Emphasis
                    | Tag::Strikethrough
                    | Tag::Link { .. }
                    | Tag::Image { .. },
            ) => {
                let mut task = None;
                let runs = collect_stray_inline(events, i, &mut task);
                if let Some(done) = task {
                    blocks.push(Block::Item {
                        depth,
                        marker: Marker::Task(done),
                        runs,
                    });
                } else if !runs.is_empty() {
                    blocks.push(Block::Para(runs));
                }
            }
            Event::Html(t) if t.trim_start().starts_with("<details") => {
                // Toggle: collect events up to the matching
                // </details>. The summary line arrives as
                // HTML (sometimes with the tags split across
                // chunks); the body parses as normal blocks.
                let open_default = t
                    .trim_start()
                    .strip_prefix("<details")
                    .and_then(|r| r.split('>').next())
                    .is_some_and(|attrs| {
                        attrs.split_whitespace().any(|a| a == "open")
                    });
                let mut summary_text = String::new();
                let mut summary_done = false;
                if let Some(after) = t.split("<summary>").nth(1) {
                    summary_text.push_str(
                        after.split("</summary>").next().unwrap_or(""),
                    );
                    summary_done = t.contains("</summary>");
                }
                *i += 1;
                let mut in_summary = false;
                let mut nest = 1usize;
                let start = *i;
                let mut end = events.len();
                let mut j = *i;
                while j < events.len() {
                    if let Event::Html(h) = &events[j] {
                        let h = h.trim();
                        if h.starts_with("<details") {
                            nest += 1;
                        } else if h.starts_with("</details") {
                            nest -= 1;
                            if nest == 0 {
                                end = j;
                                break;
                            }
                        } else if nest == 1 && h.contains("<summary>") {
                            in_summary = true;
                            let after = h.split("<summary>").nth(1).unwrap_or("");
                            summary_text.push_str(
                                after.split("</summary>").next().unwrap_or(""),
                            );
                            if h.contains("</summary>") {
                                in_summary = false;
                            }
                            // Summary HTML is not body content:
                            // mark it consumed by starting the
                            // body after this chunk when the
                            // summary closes in it.
                            if !in_summary {
                                // handled below via body_start
                            }
                        } else if nest == 1 && h.contains("</summary>") {
                            summary_text.push_str(
                                h.split("</summary>").next().unwrap_or(""),
                            );
                            in_summary = false;
                        } else if in_summary {
                            summary_text.push_str(h);
                        }
                    } else if in_summary {
                        if let Event::Text(t2) = &events[j] {
                            summary_text.push_str(t2);
                        }
                    }
                    j += 1;
                }
                // Body = events after the summary closes (or
                // after the opening tag when there is no
                // summary), before </details>.
                let mut body_start = start;
                if !summary_done {
                    for k in start..end {
                    if let Event::Html(h) = &events[k] {
                        if h.contains("</summary>") {
                            body_start = k + 1;
                            break;
                        }
                    }
                    }
                }
                let mut bi = body_start;
                let inner = parse_blocks(&events[..end], &mut bi, EndKind::Eof, depth);
                let summary = if summary_text.trim().is_empty() {
                    vec![Inline {
                        text: "Toggle".to_string(),
                        ..Default::default()
                    }]
                } else {
                    // Summary may carry inline Markdown.
                    match parse(summary_text.trim()).into_iter().next() {
                        Some(Block::Para(runs)) => runs,
                        _ => vec![Inline {
                            text: summary_text.trim().to_string(),
                            ..Default::default()
                        }],
                    }
                };
                blocks.push(Block::Toggle {
                    summary,
                    inner,
                    open_default,
                });
                *i = if end < events.len() { end + 1 } else { end };
            }
            Event::Html(t) => {
                let text = t.trim().to_string();
                *i += 1;
                if !text.is_empty() {
                    blocks.push(Block::Code(text));
                }
            }
            _ => {
                *i += 1;
            }
        }
    }
    blocks
}

fn parse_list(
    events: &[Event],
    i: &mut usize,
    depth: usize,
    start: Option<u64>,
) -> Vec<Block> {
    let mut blocks: Vec<Block> = Vec::new();
    let mut number = start.unwrap_or(1);
    while *i < events.len() {
        match &events[*i] {
            Event::End(TagEnd::List(_)) => {
                *i += 1;
                break;
            }
            Event::Start(Tag::Item) => {
                *i += 1;
                let inner = parse_blocks(events, i, EndKind::Item, depth + 1);
                // First paragraph becomes the item line; the rest
                // (nested lists, quotes, code) follows as its own blocks.
                let mut inner = inner.into_iter();
                let mut marker = match start {
                    Some(_) => Marker::Number(number),
                    None => Marker::Bullet,
                };
                number += 1;
                let mut first = true;
                for block in inner.by_ref() {
                    match block {
                        Block::Para(runs) if first => {
                            blocks.push(Block::Item {
                                depth,
                                marker: std::mem::replace(&mut marker, Marker::Bullet),
                                runs,
                            });
                        }
                        Block::Item {
                            marker: Marker::Task(done),
                            runs,
                            ..
                        } if first => {
                            blocks.push(Block::Item {
                                depth,
                                marker: Marker::Task(done),
                                runs,
                            });
                        }
                        other => blocks.push(other),
                    }
                    first = false;
                }
                if first {
                    blocks.push(Block::Item {
                        depth,
                        marker,
                        runs: Vec::new(),
                    });
                }
            }
            _ => {
                *i += 1;
            }
        }
    }
    blocks
}

fn parse_table(events: &[Event], i: &mut usize) -> Block {
    let mut head: Vec<Vec<Inline>> = Vec::new();
    let mut rows: Vec<Vec<Vec<Inline>>> = Vec::new();
    while *i < events.len() {
        match &events[*i] {
            Event::End(TagEnd::Table) => {
                *i += 1;
                break;
            }
            Event::Start(Tag::TableHead) => {
                *i += 1;
                while *i < events.len() {
                    match &events[*i] {
                        Event::End(TagEnd::TableHead) => {
                            *i += 1;
                            break;
                        }
                        Event::Start(Tag::TableCell) => {
                            *i += 1;
                            let mut task = None;
                            head.push(collect_inline(
                                events,
                                i,
                                &|t| matches!(t, TagEnd::TableCell),
                                &mut task,
                            ));
                        }
                        _ => *i += 1,
                    }
                }
            }
            Event::Start(Tag::TableRow) => {
                *i += 1;
                let mut row: Vec<Vec<Inline>> = Vec::new();
                while *i < events.len() {
                    match &events[*i] {
                        Event::End(TagEnd::TableRow) => {
                            *i += 1;
                            break;
                        }
                        Event::Start(Tag::TableCell) => {
                            *i += 1;
                            let mut task = None;
                            row.push(collect_inline(
                                events,
                                i,
                                &|t| matches!(t, TagEnd::TableCell),
                                &mut task,
                            ));
                        }
                        _ => *i += 1,
                    }
                }
                rows.push(row);
            }
            _ => *i += 1,
        }
    }
    Block::Table { head, rows }
}

pub fn parse(text: &str) -> Vec<Block> {
    let mut options = Options::empty();
    options.insert(Options::ENABLE_TABLES);
    options.insert(Options::ENABLE_TASKLISTS);
    options.insert(Options::ENABLE_STRIKETHROUGH);
    let events: Vec<Event> = Parser::new_ext(text, options).collect();
    let mut i = 0;
    parse_blocks(&events, &mut i, EndKind::Eof, 0)
}

fn md_options() -> Options {
    let mut options = Options::empty();
    options.insert(Options::ENABLE_TABLES);
    options.insert(Options::ENABLE_TASKLISTS);
    options.insert(Options::ENABLE_STRIKETHROUGH);
    options
}

/// One top-level Markdown block with its exact byte range in the
/// source (blank lines between blocks belong to no block, so an
/// edit spliced at `range` leaves them untouched). `blocks` is
/// the rendered model of the slice — a list yields one Item per
/// entry, a quote one Quote, and so on.
#[derive(Clone, Debug)]
pub struct RangedBlock {
    pub range: std::ops::Range<usize>,
    pub blocks: Vec<Block>,
}

impl RangedBlock {
    pub fn is_leading_h1(&self) -> bool {
        matches!(self.blocks.first(), Some(Block::Heading(1, _)))
    }
}

/// Split a document into top-level blocks with byte ranges, via
/// the pulldown-cmark offset iterator. Nested structure (list
/// items, quote contents, table cells) stays inside its parent
/// block's range.
pub fn parse_ranged(text: &str) -> Vec<RangedBlock> {
    #[derive(Clone, Copy, PartialEq)]
    enum Kind {
        Heading,
        Paragraph,
        CodeBlock,
        BlockQuote,
        List,
        Table,
        Footnote,
    }
    let mut spans: Vec<std::ops::Range<usize>> = Vec::new();
    let mut open: Option<(Kind, usize, usize)> = None; // kind, start, depth
    for (ev, range) in Parser::new_ext(text, md_options()).into_offset_iter() {
        match &ev {
            Event::Start(tag) => {
                let kind = match tag {
                    Tag::Heading { .. } => Some(Kind::Heading),
                    Tag::Paragraph => Some(Kind::Paragraph),
                    Tag::CodeBlock(_) => Some(Kind::CodeBlock),
                    Tag::BlockQuote(_) => Some(Kind::BlockQuote),
                    Tag::List(_) => Some(Kind::List),
                    Tag::Table(_) => Some(Kind::Table),
                    Tag::FootnoteDefinition(_) => Some(Kind::Footnote),
                    _ => None,
                };
                match (&mut open, kind) {
                    (None, Some(k)) => open = Some((k, range.start, 1)),
                    (Some((k, _, depth)), Some(k2)) if *k == k2 => *depth += 1,
                    _ => {}
                }
            }
            Event::End(end) => {
                let kind = match end {
                    TagEnd::Heading(_) => Some(Kind::Heading),
                    TagEnd::Paragraph => Some(Kind::Paragraph),
                    TagEnd::CodeBlock => Some(Kind::CodeBlock),
                    TagEnd::BlockQuote(_) => Some(Kind::BlockQuote),
                    TagEnd::List(_) => Some(Kind::List),
                    TagEnd::Table => Some(Kind::Table),
                    TagEnd::FootnoteDefinition => Some(Kind::Footnote),
                    _ => None,
                };
                if let (Some((k, start, depth)), Some(k2)) = (&mut open, kind) {
                    if *k == k2 {
                        *depth -= 1;
                        if *depth == 0 {
                            spans.push(*start..range.end);
                            open = None;
                        }
                    }
                }
            }
            Event::Rule | Event::Html(_) if open.is_none() => {
                spans.push(range.clone());
            }
            _ => {}
        }
    }
    if let Some((_, start, _)) = open {
        spans.push(start..text.len());
    }
    // A toggle arrives as several spans (opening tag, body
    // blocks, closing tag); merge them into one block so the
    // handle menu / editor treat it as a single block.
    let mut merged: Vec<std::ops::Range<usize>> = Vec::new();
    let mut idx = 0;
    while idx < spans.len() {
        let range = spans[idx].clone();
        if text[range.clone()].trim_start().starts_with("<details") {
            let mut end = range.end;
            let mut nest = 1usize;
            let mut j = idx;
            while nest > 0 && j < spans.len() {
                let slice = &text[spans[j].clone()];
                if j > idx && slice.trim_start().starts_with("<details") {
                    nest += 1;
                }
                if slice.contains("</details>") {
                    nest -= 1;
                }
                end = spans[j].end;
                j += 1;
                if nest == 0 {
                    break;
                }
            }
            if nest > 0 {
                end = text.len();
                j = spans.len();
            }
            merged.push(range.start..end);
            idx = j;
        } else {
            merged.push(range);
            idx += 1;
        }
    }
    merged
        .into_iter()
        .filter_map(|mut range| {
            // Trailing newlines are separators, not block content.
            while range.end > range.start
                && matches!(text.as_bytes()[range.end - 1], b'\n' | b'\r')
            {
                range.end -= 1;
            }
            if range.start >= range.end {
                return None;
            }
            let blocks = parse(&text[range.clone()]);
            if blocks.is_empty() {
                None
            } else {
                Some(RangedBlock { range, blocks })
            }
        })
        .collect()
}

/// Interactions collected while rendering a block group, applied
/// by the caller after the frame (rendering borrows the buffer).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MdAction {
    /// Toggle the nth task checkbox in this block group.
    ToggleTask(usize),
    /// A toggle header was clicked (fold state already
    /// flipped in temp data); the caller must not also treat
    /// the click as click-to-edit.
    ToggleFold,
}

/// Mutable rendering context shared across one document pass.
pub struct RenderCtx {
    pub counter: usize,
    pub heading_pos: Vec<(u8, f32)>,
    pub actions: Vec<MdAction>,
    /// Task ordinal within the current block group; the caller
    /// resets it per group so ToggleTask maps to the raw slice.
    pub task_ordinal: usize,
    /// Inline image textures by path as written in the note
    /// (Step 3). The caller resolves vault-relative paths
    /// and decodes off-thread; absent = quiet chip.
    pub images: std::collections::HashMap<
        String,
        (egui::TextureHandle, [usize; 2]),
    >,
    /// Fold-state key prefix for toggles: the caller sets it
    /// per block group (its byte offset) so two toggles with
    /// the same summary fold independently. View-only.
    pub fold_key: usize,
    pub fold_counter: usize,
}

impl RenderCtx {
    pub fn new() -> Self {
        RenderCtx {
            counter: 0,
            heading_pos: Vec::new(),
            actions: Vec::new(),
            task_ordinal: 0,
            images: std::collections::HashMap::new(),
            fold_key: 0,
            fold_counter: 0,
        }
    }
}

/// Every inline image path in a block tree, in order
/// (deduplicated) — the caller resolves/decodes these
/// before rendering.
pub fn image_paths(blocks: &[Block]) -> Vec<String> {
    fn from_runs(runs: &[Inline], out: &mut Vec<String>) {
        for run in runs {
            if let Some((_, path)) = &run.image {
                if !out.contains(path) {
                    out.push(path.clone());
                }
            }
        }
    }
    fn walk(blocks: &[Block], out: &mut Vec<String>) {
        for block in blocks {
            match block {
                Block::Heading(_, runs) | Block::Para(runs) => {
                    from_runs(runs, out)
                }
                Block::Item { runs, .. } => from_runs(runs, out),
                Block::Quote(inner) => walk(inner, out),
                Block::Table { head, rows } => {
                    for cell in head {
                        from_runs(cell, out);
                    }
                    for row in rows {
                        for cell in row {
                            from_runs(cell, out);
                        }
                    }
                }
                Block::Toggle { summary, inner, .. } => {
                    from_runs(summary, out);
                    walk(inner, out);
                }
                Block::Code(_) | Block::Rule => {}
            }
        }
    }
    let mut out = Vec::new();
    walk(blocks, &mut out);
    out
}

// ---------- rendering ----------
//
// One LayoutJob galley per block: every run carries an explicit
// line_height from its type role (skill §5), so a paragraph mixing
// body text, bold, links and inline code keeps one 26px rhythm
// instead of the uneven gaps word-by-word labels produced. Inline
// code is 14px mono in the same line box, baseline aligned
// (valign BOTTOM), with a ~4px background pad each side.

fn heading_role(level: u8) -> TypeRole {
    match level {
        1 => tokens::TYPE_H1,
        2 => tokens::TYPE_H2,
        _ => tokens::TYPE_H3,
    }
}

/// Plain text of the leading H1, if the document starts with one.
pub fn leading_h1(text: &str) -> Option<String> {
    match parse(text).first() {
        Some(Block::Heading(1, runs)) => {
            Some(runs.iter().map(|r| r.text.as_str()).collect())
        }
        _ => None,
    }
}

/// Drop a leading H1 block. The note view already shows the file
/// name as its 20/24 title in every mode; rendering the H1 too
/// gave two titles in a row, and hiding the file name instead
/// would make the title change text and size between Source and
/// Rendered. So the H1 is the one that goes (rendered/split only;
/// the source text itself is untouched).
fn strip_leading_h1(blocks: &mut Vec<Block>) {
    if matches!(blocks.first(), Some(Block::Heading(1, _))) {
        blocks.remove(0);
    }
}

fn run_format(
    pal: &Palette,
    run: &Inline,
    role: TypeRole,
    base_color: egui::Color32,
    strong_base: bool,
    heading: bool,
) -> egui::TextFormat {
    let family = if heading {
        egui::FontFamily::Name("Title-Bold".into())
    } else if run.bold || strong_base {
        egui::FontFamily::Name("Paragraph-Bold".into())
    } else if run.italic {
        egui::FontFamily::Name("Paragraph-Italic".into())
    } else {
        egui::FontFamily::Name("Paragraph".into())
    };
    let color = if run.link.is_some() { pal.accent } else { base_color };
    egui::TextFormat {
        font_id: egui::FontId::new(role.size, family),
        line_height: Some(role.line_height),
        color,
        italics: run.italic && (run.bold || strong_base) && !heading,
        // Link = accent text on a tonal wash, no underline.
        background: if run.link.is_some() {
            egui::Color32::from_rgba_unmultiplied(
                pal.accent.r(),
                pal.accent.g(),
                pal.accent.b(),
                36,
            )
        } else {
            egui::Color32::TRANSPARENT
        },
        strikethrough: if run.strike {
            egui::Stroke::new(1.0_f32, color)
        } else {
            egui::Stroke::NONE
        },
        ..Default::default()
    }
}

/// Render inline runs as one galley. Images break the galley:
/// with a supplied texture they render as the image itself
/// (aspect preserved, alt as caption); without one they stay
/// a quiet chip row between text segments.
#[allow(clippy::too_many_arguments)]
fn render_runs(
    ui: &mut egui::Ui,
    pal: &Palette,
    runs: &[Inline],
    role: TypeRole,
    base_color: egui::Color32,
    strong_base: bool,
    heading: bool,
    ctx: &RenderCtx,
) {
    let mut segment: Vec<&Inline> = Vec::new();
    let flush = |ui: &mut egui::Ui, segment: &mut Vec<&Inline>| {
        if segment.iter().all(|r| r.text.is_empty()) {
            segment.clear();
            return;
        }
        render_galley(ui, pal, segment, role, base_color, strong_base, heading);
        segment.clear();
    };
    for run in runs {
        if let Some((alt, path)) = &run.image {
            flush(ui, &mut segment);
            if let Some((tex, size)) = ctx.images.get(path) {
                let (iw, ih) =
                    (size[0].max(1) as f32, size[1].max(1) as f32);
                let max_w = ui.available_width();
                let max_h = 360.0;
                let scale = (max_w / iw).min(max_h / ih).min(1.0);
                let (rect, _) = ui.allocate_exact_size(
                    egui::vec2(iw * scale, ih * scale),
                    egui::Sense::hover(),
                );
                crate::noteui::paint_texture_cover(
                    ui.painter(),
                    rect,
                    tex,
                    *size,
                    0.5,
                    tokens::RADIUS_CARD,
                );
                if !alt.trim().is_empty() {
                    ui.label(
                        RichText::new(alt.trim())
                            .size(tokens::TYPE_CAPTION.size)
                            .color(pal.meta),
                    );
                }
                continue;
            }
            let label = if alt.trim().is_empty() {
                format!("Image · {path}")
            } else {
                format!("Image · {}", alt.trim())
            };
            egui::Frame::none()
                .fill(pal.faint)
                .rounding(tokens::RADIUS_CONTROL)
                .inner_margin(egui::Margin::symmetric(tokens::S2, tokens::S1))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(label)
                            .size(tokens::TYPE_CAPTION.size)
                            .color(pal.secondary),
                    );
                });
            continue;
        }
        segment.push(run);
    }
    flush(ui, &mut segment);
}

/// Top of an inline-code chip in a galley row (B10): chip
/// centre on the optical centre of the line — first glyph
/// baseline minus a third of the font size.
fn chip_top(row: &egui::epaint::text::Row, font_size: f32, chip_h: f32) -> f32 {
    let baseline = row
        .glyphs
        .iter()
        .find(|g| !g.chr.is_whitespace())
        .map(|g| g.pos.y)
        .unwrap_or(row.rect.center().y);
    baseline
        - crate::components::optical_centre_above_baseline(font_size)
        - chip_h / 2.0
}

fn render_galley(
    ui: &mut egui::Ui,
    pal: &Palette,
    runs: &[&Inline],
    role: TypeRole,
    base_color: egui::Color32,
    strong_base: bool,
    heading: bool,
) {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = ui.available_width();
    // Section index -> link target, for click hit-testing.
    let mut links: Vec<Option<String>> = Vec::new();
    // Section index -> is inline code (chip background painted
    // below; egui's own text background would step between the
    // 7px pad glyphs and the 14px code glyphs).
    let mut code_sections: Vec<bool> = Vec::new();
    for run in runs {
        if run.code {
            // 14px mono (TYPE_SOURCE) in the body line box; the
            // NBSP pads at half size give ~4px of background each
            // side without a wrap opportunity inside the chip.
            let code_size = (role.size - 2.0).max(tokens::TYPE_SOURCE.size);
            let pad = egui::TextFormat {
                font_id: egui::FontId::new(code_size / 2.0, egui::FontFamily::Monospace),
                line_height: Some(role.line_height),
                color: pal.text,
                ..Default::default()
            };
            job.append("\u{00a0}", 0.0, pad.clone());
            links.push(run.link.clone());
            code_sections.push(true);
            job.append(
                &run.text,
                0.0,
                egui::TextFormat {
                    font_id: egui::FontId::new(code_size, egui::FontFamily::Monospace),
                    line_height: Some(role.line_height),
                    color: if run.link.is_some() { pal.accent } else { pal.text },
                    ..Default::default()
                },
            );
            links.push(run.link.clone());
            code_sections.push(true);
            job.append("\u{00a0}", 0.0, pad);
            links.push(run.link.clone());
            code_sections.push(true);
            continue;
        }
        job.append(
            &run.text,
            0.0,
            run_format(pal, run, role, base_color, strong_base, heading),
        );
        links.push(run.link.clone());
        code_sections.push(false);
    }
    let galley = ui.fonts(|f| f.layout_job(job));
    let has_link = links.iter().any(|l| l.is_some());
    let sense = if has_link {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(galley.size(), sense);
    // Inline-code chip backgrounds: one rect per row-span of
    // code glyphs, centred on the text line's optical centre
    // (B10). Centring on the line box put the chip ~2px low:
    // the box includes descender space below the baseline, so
    // the code glyphs sat high inside their own chip. Centre
    // on baseline - 0.35 * font size instead, like B11.
    if code_sections.iter().any(|c| *c) {
        let chip_bg = if pal.dark { pal.surface } else { pal.faint };
        let chip_h = (role.line_height - tokens::S2).min(tokens::TYPE_SOURCE.line_height);
        for row in &galley.rows {
            let mut span: Option<(f32, f32)> = None;
            for glyph in &row.glyphs {
                let is_code = code_sections
                    .get(glyph.section_index as usize)
                    .copied()
                    .unwrap_or(false);
                if is_code {
                    let x0 = glyph.pos.x;
                    let x1 = glyph.pos.x + glyph.advance_width;
                    span = Some(match span {
                        Some((a, _)) => (a, x1),
                        None => (x0, x1),
                    });
                } else if let Some((a, b)) = span.take() {
                    let chip = egui::Rect::from_min_size(
                        rect.min + egui::vec2(a, chip_top(row, role.size, chip_h)),
                        egui::vec2(b - a, chip_h),
                    );
                    ui.painter()
                        .rect_filled(chip, tokens::RADIUS_CHIP, chip_bg);
                }
            }
            if let Some((a, b)) = span {
                let chip = egui::Rect::from_min_size(
                    rect.min + egui::vec2(a, chip_top(row, role.size, chip_h)),
                    egui::vec2(b - a, chip_h),
                );
                ui.painter()
                    .rect_filled(chip, tokens::RADIUS_CHIP, chip_bg);
            }
        }
    }
    ui.painter().galley(rect.min, galley.clone(), base_color);
    if has_link {
        let hit_link = |pos: egui::Pos2| -> Option<String> {
            let local = pos - rect.min;
            for row in &galley.rows {
                if local.y < row.rect.top() || local.y > row.rect.bottom() {
                    continue;
                }
                for glyph in &row.glyphs {
                    if local.x >= glyph.pos.x
                        && local.x <= glyph.pos.x + glyph.advance_width
                    {
                        if let Some(url) = links
                            .get(glyph.section_index as usize)
                            .cloned()
                            .flatten()
                        {
                            return Some(url);
                        }
                    }
                }
            }
            None
        };
        if let Some(pos) = resp.hover_pos() {
            if hit_link(pos).is_some() && ui.input(|i| i.modifiers.ctrl) {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
        }
        // Ctrl+click opens the link; a plain click belongs to
        // live-preview block editing (centre.rs).
        if resp.clicked() && ui.input(|i| i.modifiers.ctrl) {
            if let Some(url) = resp.interact_pointer_pos().and_then(hit_link) {
                ui.ctx().open_url(egui::OpenUrl::new_tab(url));
            }
        }
    }
}

/// Gap before a block (skill §5: paragraph 12, list item 8,
/// H2 above 32; headings belong to what follows, so the space
/// under a heading is the next block's smaller gap). The first
/// block gets no gap — the title above already spaced it.
fn gap_before(block: &Block, prev: Option<&Block>) -> f32 {
    if prev.is_none() {
        return 0.0;
    }
    match block {
        Block::Heading(1 | 2, _) => tokens::S8,
        Block::Heading(_, _) => tokens::S6,
        Block::Item { .. } if matches!(prev, Some(Block::Item { .. })) => tokens::S2,
        Block::Para(_) if matches!(prev, Some(Block::Heading(_, _))) => tokens::S3,
        _ => tokens::S3,
    }
}

fn render_blocks(
    ui: &mut egui::Ui,
    pal: &Palette,
    blocks: &[Block],
    ctx: &mut RenderCtx,
    base_color: egui::Color32,
) {
    let mut prev: Option<&Block> = None;
    for block in blocks {
        ui.add_space(gap_before(block, prev));
        if let Block::Heading(level, _) = block {
            // Outline scroll target: content-space y of the
            // heading (cursor top after its gap).
            ctx.heading_pos.push((*level, ui.cursor().top()));
        }
        render_block(ui, pal, block, ctx, base_color);
        prev = Some(block);
    }
}

/// Render one ranged block group (live-preview path). Gaps
/// between groups are the caller's job (`block_gap`); gaps
/// inside the group follow the same rules as a full render.
pub fn render_group(
    ui: &mut egui::Ui,
    pal: &Palette,
    blocks: &[Block],
    ctx: &mut RenderCtx,
) {
    ctx.task_ordinal = 0;
    ctx.fold_counter = 0;
    render_blocks(ui, pal, blocks, ctx, pal.text);
}

/// Gap before a block group, from its first block and the
/// previous group's last block.
pub fn block_gap(block: &Block, prev: Option<&Block>) -> f32 {
    gap_before(block, prev)
}

fn render_block(
    ui: &mut egui::Ui,
    pal: &Palette,
    block: &Block,
    ctx: &mut RenderCtx,
    base_color: egui::Color32,
) {
    match block {
        Block::Heading(level, runs) => {
            render_runs(ui, pal, runs, heading_role(*level), pal.text, true, true, ctx);
        }
        Block::Para(runs) => {
            if runs.iter().all(|r| r.text.trim().is_empty() && r.image.is_none()) {
                ui.add_space(tokens::S2);
            } else {
                render_runs(ui, pal, runs, tokens::TYPE_BODY, base_color, false, false, ctx);
            }
        }
        Block::Item {
            depth,
            marker,
            runs,
        } => {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_space(*depth as f32 * tokens::S6);
                // Marker slot: one body line tall, marker centred
                // on the first line's optical centre (B11):
                // baseline sits ~19px into the 26px line box,
                // optical centre a third of 16px above it, i.e.
                // ~10px from the top — not the 13px line-box
                // centre, which put boxes ~3px below the words.
                let line_c = tokens::TYPE_BODY.line_height / 2.0 - 3.0;
                match marker {
                    Marker::Bullet => {
                        let (rect, _) = ui.allocate_exact_size(
                            egui::vec2(tokens::S6, tokens::TYPE_BODY.line_height),
                            egui::Sense::hover(),
                        );
                        ui.painter().circle_filled(
                            egui::pos2(rect.left() + tokens::S2, rect.top() + line_c),
                            2.5,
                            pal.meta,
                        );
                    }
                    Marker::Number(n) => {
                        let (rect, _) = ui.allocate_exact_size(
                            egui::vec2(tokens::S6, tokens::TYPE_BODY.line_height),
                            egui::Sense::hover(),
                        );
                        ui.painter().text(
                            egui::pos2(rect.right() - tokens::S2, rect.top() + line_c),
                            egui::Align2::RIGHT_CENTER,
                            format!("{n}."),
                            egui::FontId::new(
                                tokens::TYPE_BODY.size,
                                egui::FontFamily::Name("Paragraph".into()),
                            ),
                            pal.secondary,
                        );
                    }
                    Marker::Task(done) => {
                        let ordinal = ctx.task_ordinal;
                        ctx.task_ordinal += 1;
                        // Part A (A3): 8px gap between box and
                        // text. The 16px box sits at +4..+20 in
                        // its slot, so the slot is 28 wide and
                        // the text starts 8px after the box.
                        let (rect, resp) = ui.allocate_exact_size(
                            egui::vec2(
                                tokens::S6 + tokens::S1,
                                tokens::TYPE_BODY.line_height,
                            ),
                            egui::Sense::click(),
                        );
                        if resp.hovered() {
                            ui.ctx()
                                .set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        if resp.clicked() {
                            ctx.actions.push(MdAction::ToggleTask(ordinal));
                        }
                        // 16px visual box (skill §4), centred on
                        // the first line; shared painter draws
                        // the tick over 200ms (Phase 5).
                        let box_rect = egui::Rect::from_center_size(
                            egui::pos2(rect.left() + tokens::S2 + 4.0, rect.top() + line_c),
                            egui::vec2(16.0, 16.0),
                        );
                        crate::components::paint_checkbox(
                            ui,
                            pal,
                            box_rect,
                            *done,
                            resp.hovered(),
                            egui::Id::new(("md_task_check", ordinal)),
                        );
                    }
                }
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
                    let color = if matches!(marker, Marker::Task(true)) {
                        pal.secondary
                    } else {
                        base_color
                    };
                    render_runs(ui, pal, runs, tokens::TYPE_BODY, color, false, false, ctx);
                });
            });
        }
        Block::Quote(inner) => {
            let resp = egui::Frame::none()
                .inner_margin(egui::Margin {
                    left: tokens::S4,
                    right: 0.0,
                    top: 0.0,
                    bottom: 0.0,
                })
                .show(ui, |ui| {
                    render_blocks(ui, pal, inner, ctx, pal.secondary);
                });
            let r = resp.response.rect;
            ui.painter().rect_filled(
                egui::Rect::from_min_max(
                    egui::pos2(r.left(), r.top()),
                    egui::pos2(r.left() + 3.0, r.bottom()),
                ),
                1.5,
                tokens::color::rgba(0xD9_77_57, 140),
            );
        }
        Block::Code(text) => {
            ctx.counter += 1;
            let id = ctx.counter;
            // Code well separates by tone, no border.
            egui::Frame::none()
                .fill(pal.well)
                .rounding(tokens::RADIUS_CARD)
                .inner_margin(egui::Margin::same(tokens::S4))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    egui::ScrollArea::horizontal()
                        .id_salt(("md_code", id))
                        .show(ui, |ui| {
                            let mut job = egui::text::LayoutJob::default();
                            job.append(
                                text,
                                0.0,
                                egui::TextFormat {
                                    font_id: tokens::TYPE_SOURCE.mono_id(),
                                    line_height: Some(tokens::TYPE_SOURCE.line_height),
                                    color: pal.text,
                                    ..Default::default()
                                },
                            );
                            let galley = ui.fonts(|f| f.layout_job(job));
                            let (rect, _) =
                                ui.allocate_exact_size(galley.size(), egui::Sense::hover());
                            ui.painter().galley(rect.min, galley, pal.text);
                        });
                });
        }
        Block::Rule => {
            // Content divider: a soft tonal band (filled,
            // rounded), same reserved height, no rule line.
            let (rect, _) = ui.allocate_exact_size(
                egui::vec2(ui.available_width(), tokens::S2),
                egui::Sense::hover(),
            );
            crate::components::paint_bar(
                ui.painter(),
                egui::Rect::from_min_size(
                    egui::pos2(rect.left(), rect.center().y - 1.5),
                    egui::vec2(rect.width(), 3.0),
                ),
                pal.accent_bg,
            );
        }
        Block::Table { head, rows } => {
            ctx.counter += 1;
            let id = ctx.counter;
            // Table sits on a tonal surface; header text is
            // strong, rows separate by spacing/tone — no
            // cell borders.
            egui::Frame::none()
                .fill(pal.faint)
                .rounding(tokens::RADIUS_CARD)
                .inner_margin(egui::Margin::same(tokens::S3))
                .show(ui, |ui| {
                    // Equal columns filling the note column:
                    // without an explicit width egui Grid
                    // shrinks each cell to its longest word.
                    let cols = head
                        .len()
                        .max(rows.iter().map(|r| r.len()).max().unwrap_or(0))
                        .max(1);
                    // Sensible minimum column width; wider
                    // tables scroll sideways instead of
                    // breaking words mid-way (Round 5 E).
                    let col_w = ((ui.available_width()
                        - tokens::S4 * (cols - 1) as f32)
                        / cols as f32)
                        .max(120.0);
                    egui::ScrollArea::horizontal()
                        .id_salt(("md_table_scroll", id))
                        .show(ui, |ui| {
                    egui::Grid::new(("md_table", id))
                        .spacing([tokens::S4, tokens::S2])
                        .min_col_width(col_w)
                        .max_col_width(col_w)
                        .show(ui, |ui| {
                            for cell in head {
                                render_runs(ui, pal, cell, tokens::TYPE_UI, pal.text, true, false, ctx);
                            }
                            ui.end_row();
                            for row in rows {
                                for cell in row {
                                    render_runs(
                                        ui,
                                        pal,
                                        cell,
                                        tokens::TYPE_UI,
                                        pal.secondary,
                                        false,
                                        false,
                                        ctx,
                                    );
                                }
                                ui.end_row();
                            }
                        });
                        });
                });
        }
        Block::Toggle {
            summary,
            inner,
            open_default,
        } => {
            // Foldable header: chevron + summary, one 32px
            // row; body indented under it when open. Fold
            // state is temp view state keyed by the group
            // offset — the file is never touched (C6).
            let fold_id = egui::Id::new((
                "lifeos_toggle_fold",
                ctx.fold_key,
                ctx.fold_counter,
            ));
            ctx.fold_counter += 1;
            let open: bool = ui
                .ctx()
                .data(|d| d.get_temp(fold_id))
                .unwrap_or(*open_default);
            let header = ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let (rect, resp) = ui.allocate_exact_size(
                    egui::vec2(tokens::HIT_MIN, tokens::TYPE_BODY.line_height),
                    egui::Sense::click(),
                );
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    ui.painter().rect_filled(
                        rect,
                        tokens::RADIUS_CONTROL,
                        pal.hover,
                    );
                }
                let chev = egui::Rect::from_center_size(
                    rect.center(),
                    egui::vec2(crate::icons::ICON_SM, crate::icons::ICON_SM),
                );
                crate::icons::chevron_rot(ui.painter(), chev, pal.secondary, crate::motion::collapse_t(ui.ctx(), fold_id, open));
                if resp.clicked() {
                    ui.ctx()
                        .data_mut(|d| d.insert_temp(fold_id, !open));
                    ctx.actions.push(MdAction::ToggleFold);
                }
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
                    render_runs(
                        ui,
                        pal,
                        summary,
                        tokens::TYPE_BODY,
                        pal.text,
                        true,
                        false,
                        ctx,
                    );
                });
            });
            let _ = header;
            if !inner.is_empty() {
                crate::motion::collapsible(ui, fold_id, open, |ui| {
                egui::Frame::none()
                    .inner_margin(egui::Margin {
                        left: tokens::HIT_MIN,
                        right: 0.0,
                        top: tokens::S2,
                        bottom: 0.0,
                    })
                    .show(ui, |ui| {
                        render_blocks(ui, pal, inner, ctx, base_color);
                    });
                });
            }
        }
    }
}

/// Render Markdown text as styled blocks. Empty text shows a quiet
/// hint. `hide_leading_h1` drops a leading H1 because the caller
/// already shows the note title (see `strip_leading_h1`).
pub fn render(ui: &mut egui::Ui, pal: &Palette, text: &str, hide_leading_h1: bool) {
    if text.trim().is_empty() {
        ui.label(
            RichText::new("Nothing here yet — switch to Source and start writing.")
                .size(tokens::TYPE_BODY.size)
                .family(egui::FontFamily::Name("Paragraph-Italic".into()))
                .color(pal.meta),
        );
        return;
    }
    let mut blocks = parse(text);
    if hide_leading_h1 {
        strip_leading_h1(&mut blocks);
    }
    let mut ctx = RenderCtx::new();
    render_blocks(ui, pal, &blocks, &mut ctx, pal.text);
}

/// Like `render`, but returns (level, content_y) for every
/// heading painted, in document order. content_y is relative to
/// the ui cursor top at entry, so it is a scroll offset target
/// for the enclosing ScrollArea. A hidden leading H1 is absent
/// (its outline entry scrolls to 0 — caller handles that).
pub fn render_heading_positions(
    ui: &mut egui::Ui,
    pal: &Palette,
    text: &str,
    hide_leading_h1: bool,
) -> Vec<(u8, f32)> {
    let origin = ui.cursor().top();
    if text.trim().is_empty() {
        render(ui, pal, text, hide_leading_h1);
        return Vec::new();
    }
    let mut blocks = parse(text);
    if hide_leading_h1 {
        strip_leading_h1(&mut blocks);
    }
    let mut ctx = RenderCtx::new();
    render_blocks(ui, pal, &blocks, &mut ctx, pal.text);
    ctx.heading_pos
        .into_iter()
        .map(|(l, y)| (l, (y - origin).max(0.0)))
        .collect()
}

// ---------- source tinting ----------
//
// Pure span scanner for the Source editor's layouter: Markdown
// symbols muted, heading text bold, everything else normal. The
// spans cover the whole input contiguously, so the layouter can
// append them in order and the galley text is byte-identical to
// the buffer (editing, cursor and selection are untouched).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpanKind {
    Normal,
    /// Markdown punctuation: #, -, *, >, `, link brackets/URL.
    Symbol,
    /// Heading line text (after the #'s).
    Heading,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceSpan {
    pub range: std::ops::Range<usize>,
    pub kind: SpanKind,
}

fn push_span(spans: &mut Vec<SourceSpan>, range: std::ops::Range<usize>, kind: SpanKind) {
    if range.is_empty() {
        return;
    }
    if let Some(last) = spans.last_mut() {
        if last.kind == kind && last.range.end == range.start {
            last.range.end = range.end;
            return;
        }
    }
    spans.push(SourceSpan { range, kind });
}

/// Inline symbols inside one line segment: `code`, **bold**,
/// *italic*, [text](url). Delimiters are Symbol, content Normal.
fn scan_inline(spans: &mut Vec<SourceSpan>, text: &str, base: usize) {
    let bytes = text.as_bytes();
    let mut i = 0usize;
    let mut normal_start = 0usize;
    let flush = |spans: &mut Vec<SourceSpan>, from: usize, to: usize| {
        push_span(spans, base + from..base + to, SpanKind::Normal);
    };
    while i < bytes.len() {
        let c = bytes[i] as char;
        // Inline code: `...`
        if c == '`' {
            if let Some(end) = text[i + 1..].find('`') {
                flush(spans, normal_start, i);
                push_span(spans, base + i..base + i + 1, SpanKind::Symbol);
                push_span(
                    spans,
                    base + i + 1..base + i + 1 + end,
                    SpanKind::Normal,
                );
                push_span(
                    spans,
                    base + i + 1 + end..base + i + 2 + end,
                    SpanKind::Symbol,
                );
                i += end + 2;
                normal_start = i;
                continue;
            }
        }
        // Link / image: [text](url) — brackets, parens and URL muted.
        if c == '[' || (c == '!' && bytes.get(i + 1) == Some(&b'[')) {
            let bracket = if c == '!' { i + 1 } else { i };
            if let Some(close) = text[bracket..].find("](") {
                if let Some(paren) = text[bracket + close + 2..].find(')') {
                    flush(spans, normal_start, i);
                    push_span(spans, base + i..base + bracket + 1, SpanKind::Symbol);
                    push_span(
                        spans,
                        base + bracket + 1..base + bracket + close,
                        SpanKind::Normal,
                    );
                    let url_end = bracket + close + 2 + paren;
                    push_span(spans, base + bracket + close..base + url_end + 1, SpanKind::Symbol);
                    i = url_end + 1;
                    normal_start = i;
                    continue;
                }
            }
        }
        // Emphasis delimiters: **, __, *, _
        if matches!(c, '*' | '_') {
            let run = text[i..].chars().take_while(|&ch| ch == c).count();
            let delim = run.min(2);
            // Only tint when a closing delimiter exists on the line.
            if text[i + delim..].contains(&text[i..i + delim]) {
                flush(spans, normal_start, i);
                push_span(spans, base + i..base + i + delim, SpanKind::Symbol);
                i += delim;
                normal_start = i;
                continue;
            }
        }
        i += text[i..].chars().next().map_or(1, |ch| ch.len_utf8());
    }
    flush(spans, normal_start, text.len());
}

pub fn source_spans(text: &str) -> Vec<SourceSpan> {
    let mut spans: Vec<SourceSpan> = Vec::new();
    let mut in_fence = false;
    let mut offset = 0usize;
    for line in text.split_inclusive('\n') {
        let content = line.trim_end_matches(['\n', '\r']);
        let trimmed = content.trim_start();
        let indent = content.len() - trimmed.len();
        let line_end = offset + content.len();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            push_span(&mut spans, offset..line_end, SpanKind::Symbol);
            in_fence = !in_fence;
        } else if in_fence {
            push_span(&mut spans, offset..line_end, SpanKind::Normal);
        } else if let Some(rest) = heading_rest(trimmed) {
            let hashes = trimmed.len() - rest.len();
            // Symbol run is "# " — hashes plus the space.
            let sym = hashes + usize::from(rest.starts_with(' '));
            push_span(&mut spans, offset..offset + indent + sym, SpanKind::Symbol);
            push_span(
                &mut spans,
                offset + indent + sym..line_end,
                SpanKind::Heading,
            );
        } else {
            // Block markers at line start: >, -, *, +, 1., - [ ]
            let mut marker_len = 0usize;
            let t = trimmed;
            if t.starts_with('>') {
                marker_len = 1 + usize::from(t[1..].starts_with(' '));
            } else if (t.starts_with("- ") || t.starts_with("* ") || t.starts_with("+ "))
                || t == "-"
            {
                marker_len = if t.len() > 1 { 2 } else { 1 };
                // Task checkbox: - [ ] / - [x]
                let after = &t[marker_len.min(t.len())..];
                if after.starts_with("[ ] ")
                    || after.starts_with("[x] ")
                    || after.starts_with("[X] ")
                {
                    marker_len += 4;
                }
            } else {
                // Ordered marker: digits then '.' or ')' then space.
                let digits = t.chars().take_while(|c| c.is_ascii_digit()).count();
                if digits > 0
                    && matches!(t[digits..].chars().next(), Some('.' | ')'))
                    && t[digits + 1..].starts_with(' ')
                {
                    marker_len = digits + 2;
                }
            }
            if marker_len > 0 {
                push_span(
                    &mut spans,
                    offset..offset + indent + marker_len,
                    SpanKind::Symbol,
                );
                scan_inline(
                    &mut spans,
                    &content[indent + marker_len..],
                    offset + indent + marker_len,
                );
            } else {
                scan_inline(&mut spans, content, offset);
            }
        }
        // The newline itself.
        if line_end < offset + line.len() {
            push_span(&mut spans, line_end..offset + line.len(), SpanKind::Normal);
        }
        offset += line.len();
    }
    spans
}

/// If `line` is an ATX heading, the text after "# ".
fn heading_rest(line: &str) -> Option<&str> {
    let hashes = line.chars().take_while(|&c| c == '#').count();
    if (1..=6).contains(&hashes)
        && (line.len() == hashes || line[hashes..].starts_with(' '))
    {
        Some(&line[hashes..])
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_headings_lists_tasks_links_code() {
        let md = "# Title\n\nHello **bold** and [link](https://example.com).\n\n- one\n- [x] done thing\n- [ ] open thing\n\n1. first\n2. second\n\n> quoted\n\n```\ncode line\n```\n\n---\n";
        let blocks = parse(md);
        assert!(matches!(&blocks[0], Block::Heading(1, _)));
        assert!(matches!(&blocks[1], Block::Para(_)));
        let tasks: Vec<bool> = blocks
            .iter()
            .filter_map(|b| match b {
                Block::Item {
                    marker: Marker::Task(d),
                    ..
                } => Some(*d),
                _ => None,
            })
            .collect();
        assert_eq!(tasks, vec![true, false]);
        assert!(blocks.iter().any(|b| matches!(b, Block::Quote(_))));
        assert!(blocks.iter().any(|b| matches!(b, Block::Code(t) if t == "code line")));
        assert!(blocks.iter().any(|b| matches!(b, Block::Rule)));
        // Link run carries its URL.
        let has_link = blocks.iter().any(|b| match b {
            Block::Para(runs) => runs
                .iter()
                .any(|r| r.link.as_deref() == Some("https://example.com")),
            _ => false,
        });
        assert!(has_link);
    }

    #[test]
    fn parses_table_and_nested_list() {
        let md = "| A | B |\n|---|---|\n| 1 | 2 |\n\n- outer\n  - inner\n";
        let blocks = parse(md);
        assert!(matches!(&blocks[0], Block::Table { head, rows } if head.len() == 2 && rows.len() == 1));
        let depths: Vec<usize> = blocks
            .iter()
            .filter_map(|b| match b {
                Block::Item { depth, .. } => Some(*depth),
                _ => None,
            })
            .collect();
        assert_eq!(depths, vec![0, 1]);
    }

    #[test]
    fn leading_h1_detected_and_stripped() {
        assert_eq!(
            leading_h1("# Waa — Career Map\n\nBody.\n").as_deref(),
            Some("Waa — Career Map")
        );
        assert_eq!(leading_h1("Body first.\n\n# Later\n"), None);
        assert_eq!(leading_h1("## Not H1\n"), None);
        assert_eq!(leading_h1(""), None);
        let mut blocks = parse("# Title\n\nBody.\n\n# Second H1 stays\n");
        strip_leading_h1(&mut blocks);
        assert!(matches!(&blocks[0], Block::Para(_)));
        assert!(blocks
            .iter()
            .any(|b| matches!(b, Block::Heading(1, _))));
        // No leading H1: nothing stripped.
        let mut blocks = parse("Body.\n");
        strip_leading_h1(&mut blocks);
        assert_eq!(blocks.len(), 1);
    }

    fn kinds(text: &str) -> Vec<(String, SpanKind)> {
        source_spans(text)
            .iter()
            .map(|s| (text[s.range.clone()].to_string(), s.kind))
            .collect()
    }

    #[test]
    fn source_spans_cover_text_contiguously() {
        let md = "# Title\n\n- [ ] task with `code` and [link](https://x.dev)\n> quote **bold**\n\n```\n# not heading\n```\n";
        let spans = source_spans(md);
        let mut joined = String::new();
        let mut expect = 0;
        for s in &spans {
            assert_eq!(s.range.start, expect, "gap before {s:?}");
            joined.push_str(&md[s.range.clone()]);
            expect = s.range.end;
        }
        assert_eq!(joined, md);
    }

    #[test]
    fn source_spans_tint_symbols_and_headings() {
        let got = kinds("# Title\n- item `x` [a](u)\n");
        assert!(got.contains(&("# ".to_string(), SpanKind::Symbol)));
        assert!(got.contains(&("Title".to_string(), SpanKind::Heading)));
        assert!(got.contains(&("- ".to_string(), SpanKind::Symbol)));
        assert!(got.contains(&("`".to_string(), SpanKind::Symbol)));
        assert!(got.contains(&("x".to_string(), SpanKind::Normal)));
        // Link brackets + URL are one muted run.
        assert!(got.contains(&("](u)".to_string(), SpanKind::Symbol)));
        assert!(got.contains(&("[".to_string(), SpanKind::Symbol)));
        // Fenced code: # is not a heading.
        let got = kinds("```\n# code\n```\n");
        assert!(!got.iter().any(|(_, k)| *k == SpanKind::Heading));
        // A lone * with no closing delimiter stays normal text.
        let got = kinds("2 * 3\n");
        assert!(got.iter().all(|(_, k)| *k == SpanKind::Normal));
    }
    #[test]
    fn ranged_blocks_cover_top_level_with_exact_slices() {
        let md = "# Title\n\nFirst **para** here.\n\n- one\n- [ ] two\n  - nested\n\n> quoted\n> more\n\n```rust\nfn main() {}\n```\n\n| A | B |\n|---|---|\n| 1 | 2 |\n\n---\n\nLast.\n";
        let groups = parse_ranged(md);
        let slices: Vec<&str> = groups.iter().map(|g| &md[g.range.clone()]).collect();
        assert_eq!(
            slices,
            vec![
                "# Title",
                "First **para** here.",
                "- one\n- [ ] two\n  - nested",
                "> quoted\n> more",
                "```rust\nfn main() {}\n```",
                "| A | B |\n|---|---|\n| 1 | 2 |",
                "---",
                "Last.",
            ]
        );
        assert!(groups[0].is_leading_h1());
        // The list group renders as three items, nested included.
        assert_eq!(groups[2].blocks.len(), 3);
        // Ranges are ordered and non-overlapping.
        for w in groups.windows(2) {
            assert!(w[0].range.end <= w[1].range.start);
        }
    }

    #[test]
    fn toggle_is_one_ranged_block_and_parses() {
        let md = "Before.\n\n<details>\n<summary>Plan **bold**</summary>\n\nFirst step\n\n- [ ] nested task\n\n</details>\n\nAfter.\n";
        let groups = parse_ranged(md);
        let slices: Vec<&str> = groups.iter().map(|g| &md[g.range.clone()]).collect();
        assert_eq!(slices.len(), 3);
        assert!(slices[1].starts_with("<details>"));
        assert!(slices[1].ends_with("</details>"));
        match &groups[1].blocks[0] {
            Block::Toggle { summary, inner, open_default } => {
                let text: String = summary.iter().map(|r| r.text.as_str()).collect();
                assert_eq!(text, "Plan bold");
                assert!(!open_default);
                assert_eq!(inner.len(), 2);
            }
            other => panic!("expected toggle, got {other:?}"),
        }
        // <details open> starts expanded; summary on one line.
        let md2 = "<details open><summary>X</summary>\n\nbody\n\n</details>\n";
        let groups = parse_ranged(md2);
        assert_eq!(groups.len(), 1);
        assert!(matches!(
            &groups[0].blocks[0],
            Block::Toggle { open_default: true, .. }
        ));
    }

    #[test]
    fn ranged_blocks_devanagari_and_empty() {
        assert!(parse_ranged("").is_empty());
        assert!(parse_ranged("\n\n  \n").is_empty());
        let md = "नमस्ते संसार।\n\n- [ ] काम गर्ने\n";
        let groups = parse_ranged(md);
        assert_eq!(groups.len(), 2);
        assert_eq!(&md[groups[1].range.clone()], "- [ ] काम गर्ने");
    }
}
