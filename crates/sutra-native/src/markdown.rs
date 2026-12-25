//! Markdown rendered view: parse with pulldown-cmark into a small block
//! model, then paint it with egui widgets. Source mode stays the plain
//! text editor; this is the reading face of the same buffer — symbols
//! hidden, structure styled. Images render as a quiet chip for now
//! (inline image rendering is Phase 2).

use eframe::egui::{self, RichText};
use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};

use crate::theme::Palette;

#[derive(Clone, Debug, Default)]
pub struct Inline {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub strike: bool,
    pub link: Option<String>,
    /// (alt text, path) — rendered as a chip, not the image itself.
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

// ---------- rendering ----------

fn render_runs(
    ui: &mut egui::Ui,
    pal: &Palette,
    runs: &[Inline],
    size: f32,
    base_color: egui::Color32,
    strong_base: bool,
    serif: bool,
) {
    ui.horizontal_wrapped(|ui| {
        // Claude reading rhythm: ~1.65 line height on serif body.
        ui.spacing_mut().item_spacing = egui::vec2(4.0, (size * 0.38).max(4.0));
        for run in runs {
            if let Some((alt, path)) = &run.image {
                let label = if alt.trim().is_empty() {
                    format!("Image · {path}")
                } else {
                    format!("Image · {}", alt.trim())
                };
                egui::Frame::none()
                    .fill(pal.faint)
                    .stroke(egui::Stroke::new(1.0, pal.border))
                    .rounding(8.0)
                    .inner_margin(egui::Margin::symmetric(8.0, 4.0))
                    .show(ui, |ui| {
                        ui.label(RichText::new(label).size(12.0).color(pal.secondary));
                    });
                continue;
            }
            if run.text == "\n" {
                ui.end_row();
                continue;
            }
            if run.code {
                let code_bg = if pal.dark { pal.surface } else { pal.faint };
                let rt = RichText::new(&run.text)
                    .size((size - 2.5).max(12.0))
                    .monospace()
                    .background_color(code_bg)
                    .color(pal.text);
                ui.label(rt);
                continue;
            }
            for word in run.text.split(' ') {
                if word.is_empty() {
                    continue;
                }
                let color = if run.link.is_some() {
                    pal.accent
                } else {
                    base_color
                };
                let mut rt = RichText::new(word).size(size).color(color);
                if serif {
                    // Real serif faces: bold/italic are font files,
                    // not egui's colour-only strong / faux italics.
                    let family = if run.bold || strong_base {
                        "Paragraph-Bold"
                    } else if run.italic {
                        "Paragraph-Italic"
                    } else {
                        "Paragraph"
                    };
                    rt = rt.family(egui::FontFamily::Name(family.into()));
                    if run.italic && (run.bold || strong_base) {
                        rt = rt.italics();
                    }
                } else {
                    if run.bold || strong_base {
                        rt = rt.family(egui::FontFamily::Name("Title-Bold".into()));
                    }
                    if run.italic {
                        rt = rt.italics();
                    }
                }
                if run.strike {
                    rt = rt.strikethrough();
                }
                if run.link.is_some() {
                    rt = rt.underline();
                    let resp = ui
                        .add(egui::Label::new(rt).sense(egui::Sense::click()))
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if resp.clicked() {
                        if let Some(url) = &run.link {
                            ui.ctx().open_url(egui::OpenUrl::new_tab(url.clone()));
                        }
                    }
                } else {
                    ui.label(rt);
                }
            }
        }
    });
}

fn render_block(
    ui: &mut egui::Ui,
    pal: &Palette,
    block: &Block,
    counter: &mut usize,
    base_color: egui::Color32,
) {
    match block {
        Block::Heading(level, runs) => {
            let size = match level {
                1 => 26.0,
                2 => 21.0,
                3 => 17.0,
                _ => 15.0,
            };
            ui.add_space(match level {
                1 => 24.0,
                2 => 20.0,
                3 => 16.0,
                _ => 12.0,
            });
            render_runs(ui, pal, runs, size, pal.text, true, false);
            ui.add_space(8.0);
        }
        Block::Para(runs) => {
            if runs.iter().all(|r| r.text.trim().is_empty() && r.image.is_none()) {
                ui.add_space(8.0);
            } else {
                render_runs(ui, pal, runs, 16.0, base_color, false, true);
                ui.add_space(10.0);
            }
        }
        Block::Item {
            depth,
            marker,
            runs,
        } => {
            ui.horizontal_top(|ui| {
                ui.add_space(*depth as f32 * 20.0);
                match marker {
                    Marker::Bullet => {
                        ui.allocate_ui_with_layout(
                            egui::vec2(18.0, 26.0),
                            egui::Layout::top_down(egui::Align::Center),
                            |ui| {
                                ui.label(RichText::new("•").size(13.0).color(pal.muted));
                            },
                        );
                    }
                    Marker::Number(n) => {
                        ui.allocate_ui_with_layout(
                            egui::vec2(22.0, 26.0),
                            egui::Layout::top_down(egui::Align::RIGHT),
                            |ui| {
                                ui.label(
                                    RichText::new(format!("{n}."))
                                        .size(16.0)
                                        .family(egui::FontFamily::Name("Paragraph".into()))
                                        .color(pal.secondary),
                                );
                            },
                        );
                        ui.add_space(2.0);
                    }
                    Marker::Task(done) => {
                        let (rect, _) = ui.allocate_exact_size(
                            egui::vec2(18.0, 26.0),
                            egui::Sense::hover(),
                        );
                        let box_rect = egui::Rect::from_center_size(
                            egui::pos2(rect.center().x, rect.top() + 13.0),
                            egui::vec2(15.0, 15.0),
                        );
                        if *done {
                            ui.painter().rect_filled(box_rect, 4.0, pal.accent);
                            let p = ui.painter();
                            let s = egui::Stroke::new(1.8, crate::theme::CREAM);
                            p.line_segment(
                                [
                                    box_rect.left_top() + egui::vec2(3.5, 7.5),
                                    box_rect.left_top() + egui::vec2(6.5, 10.5),
                                ],
                                s,
                            );
                            p.line_segment(
                                [
                                    box_rect.left_top() + egui::vec2(6.5, 10.5),
                                    box_rect.left_top() + egui::vec2(11.5, 4.0),
                                ],
                                s,
                            );
                        } else {
                            ui.painter().rect_stroke(
                                box_rect,
                                4.0,
                                egui::Stroke::new(1.4, pal.muted),
                            );
                        }
                    }
                }
                ui.vertical(|ui| {
                    let color = if matches!(marker, Marker::Task(true)) {
                        pal.muted
                    } else {
                        base_color
                    };
                    render_runs(ui, pal, runs, 16.0, color, false, true);
                });
            });
            ui.add_space(6.0);
        }
        Block::Quote(inner) => {
            ui.add_space(4.0);
            let resp = egui::Frame::none()
                .inner_margin(egui::Margin {
                    left: 14.0,
                    right: 0.0,
                    top: 2.0,
                    bottom: 2.0,
                })
                .show(ui, |ui| {
                    for b in inner {
                        render_block(ui, pal, b, counter, pal.secondary);
                    }
                });
            let r = resp.response.rect;
            ui.painter().rect_filled(
                egui::Rect::from_min_max(
                    egui::pos2(r.left(), r.top()),
                    egui::pos2(r.left() + 3.0, r.bottom()),
                ),
                1.5,
                egui::Color32::from_rgba_unmultiplied(0xD9, 0x77, 0x57, 140),
            );
            ui.add_space(8.0);
        }
        Block::Code(text) => {
            ui.add_space(4.0);
            *counter += 1;
            let id = *counter;
            egui::Frame::none()
                .fill(pal.well)
                .stroke(egui::Stroke::new(1.0, pal.border))
                .rounding(12.0)
                .inner_margin(egui::Margin::same(16.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    egui::ScrollArea::horizontal()
                        .id_salt(("md_code", id))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(text)
                                    .size(13.0)
                                    .monospace()
                                    .color(pal.text),
                            );
                        });
                });
            ui.add_space(8.0);
        }
        Block::Rule => {
            ui.add_space(8.0);
            let y = ui.cursor().top();
            let r = ui.max_rect();
            ui.painter()
                .hline(r.left()..=r.right(), y, egui::Stroke::new(1.0, pal.border));
            ui.add_space(12.0);
        }
        Block::Table { head, rows } => {
            ui.add_space(4.0);
            *counter += 1;
            let id = *counter;
            egui::Frame::none()
                .stroke(egui::Stroke::new(1.0, pal.border))
                .rounding(12.0)
                .inner_margin(egui::Margin::same(12.0))
                .show(ui, |ui| {
                    egui::Grid::new(("md_table", id))
                        .spacing([16.0, 6.0])
                        .show(ui, |ui| {
                            for cell in head {
                                render_runs(ui, pal, cell, 13.5, pal.text, true, true);
                            }
                            ui.end_row();
                            for row in rows {
                                for cell in row {
                                    render_runs(ui, pal, cell, 13.5, pal.secondary, false, false);
                                }
                                ui.end_row();
                            }
                        });
                });
            ui.add_space(8.0);
        }
    }
}

/// Render Markdown text as styled blocks. Empty text shows a quiet hint.
pub fn render(ui: &mut egui::Ui, pal: &Palette, text: &str) {
    if text.trim().is_empty() {
        ui.label(
            RichText::new("Nothing here yet — switch to Source and start writing.")
                .size(15.0)
                .family(egui::FontFamily::Name("Paragraph-Italic".into()))
                .color(pal.muted),
        );
        return;
    }
    let blocks = parse(text);
    let mut counter = 0usize;
    for block in &blocks {
        render_block(ui, pal, block, &mut counter, pal.text);
    }
    ui.add_space(24.0);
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
}
