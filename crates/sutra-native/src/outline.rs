//! Note outline (Phase 1): H1–H3 headings parsed with
//! pulldown-cmark, so `#` inside code blocks never becomes a
//! heading. Each entry keeps level, plain text, byte offset and
//! source line, plus a Markdown-stripped preview of the first
//! lines under it. Rendering lives in centre.rs; this module is
//! the pure parser so it is unit-testable.

use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutlineEntry {
    pub level: u8,
    pub text: String,
    /// Byte offset of the heading in the source.
    pub offset: usize,
    /// Zero-based source line of the heading.
    pub line: usize,
    /// First 2–3 non-empty lines under the heading, Markdown
    /// stripped. Empty when the section has no body text.
    pub preview: Vec<String>,
}

fn level_of(l: HeadingLevel) -> u8 {
    match l {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        _ => 0,
    }
}

/// Plain text of a Markdown slice (symbols stripped), as lines.
fn plain_lines(slice: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut in_code_block = false;
    for ev in Parser::new_ext(slice, Options::ENABLE_TASKLISTS) {
        match ev {
            Event::Start(Tag::CodeBlock(_)) => in_code_block = true,
            Event::End(TagEnd::CodeBlock) => in_code_block = false,
            Event::Text(t) | Event::Code(t) if !in_code_block => cur.push_str(&t),
            Event::SoftBreak | Event::HardBreak => cur.push(' '),
            Event::End(
                TagEnd::Paragraph
                | TagEnd::Item
                | TagEnd::Heading(_)
                | TagEnd::BlockQuote(_),
            ) => {
                let line = strip_residual(&cur);
                if !line.is_empty() {
                    out.push(line);
                }
                cur.clear();
            }
            _ => {}
        }
    }
    let line = strip_residual(&cur);
    if !line.is_empty() {
        out.push(line);
    }
    out
}

/// Collapse whitespace and drop residual Markdown symbols an
/// unbalanced edit can leave literal (`**`, backticks, `#`)
/// so previews never show raw syntax (QA U2).
fn strip_residual(s: &str) -> String {
    let cleaned: String = s
        .chars()
        .filter(|c| !matches!(c, '*' | '`' | '#' | '~'))
        .collect();
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Parse H1–H3 headings with positions and previews.
pub fn parse_outline(text: &str) -> Vec<OutlineEntry> {
    // (level, text, offset, heading_end_offset)
    let mut raw: Vec<(u8, String, usize, usize)> = Vec::new();
    let mut current: Option<(u8, String, usize)> = None;
    for (ev, range) in Parser::new_ext(text, Options::ENABLE_TASKLISTS).into_offset_iter() {
        match ev {
            Event::Start(Tag::Heading { level, .. }) => {
                let l = level_of(level);
                if (1..=3).contains(&l) {
                    current = Some((l, String::new(), range.start));
                }
            }
            Event::Text(t) | Event::Code(t) => {
                if let Some((_, buf, _)) = &mut current {
                    buf.push_str(&t);
                }
            }
            Event::End(TagEnd::Heading(_)) => {
                if let Some((l, buf, start)) = current.take() {
                    let title = buf.split_whitespace().collect::<Vec<_>>().join(" ");
                    if !title.is_empty() {
                        raw.push((l, title, start, range.end));
                    }
                }
            }
            _ => {}
        }
    }
    // Line index: byte offset of each line start.
    let mut line_starts: Vec<usize> = vec![0];
    for (i, b) in text.bytes().enumerate() {
        if b == b'\n' {
            line_starts.push(i + 1);
        }
    }
    let line_of = |offset: usize| match line_starts.binary_search(&offset) {
        Ok(l) => l,
        Err(l) => l.saturating_sub(1),
    };
    raw.iter()
        .enumerate()
        .map(|(i, (level, title, start, end))| {
            let section_end = raw
                .get(i + 1)
                .map(|next| next.2)
                .unwrap_or(text.len());
            let body = text.get(*end..section_end).unwrap_or("");
            let mut preview = plain_lines(body);
            preview.truncate(3);
            OutlineEntry {
                level: *level,
                text: title.clone(),
                offset: *start,
                line: line_of(*start),
                preview,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_headings_no_outline() {
        assert!(parse_outline("just text\n\nmore text").is_empty());
        assert!(parse_outline("").is_empty());
    }

    #[test]
    fn sixty_headings_all_kept_in_order() {
        let mut md = String::new();
        for i in 0..60 {
            md.push_str(&format!("## Section {i}\n\nBody {i}.\n\n"));
        }
        let out = parse_outline(&md);
        assert_eq!(out.len(), 60);
        assert_eq!(out[0].text, "Section 0");
        assert_eq!(out[59].text, "Section 59");
        assert!(out.windows(2).all(|w| w[0].offset < w[1].offset));
    }

    #[test]
    fn duplicate_titles_kept_separately() {
        let out = parse_outline("# Notes\n\na\n\n# Notes\n\nb\n");
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].text, out[1].text);
        assert_ne!(out[0].offset, out[1].offset);
        assert_eq!(out[0].preview, vec!["a".to_string()]);
        assert_eq!(out[1].preview, vec!["b".to_string()]);
    }

    #[test]
    fn preview_strips_unbalanced_markdown() {
        let out = parse_outline("# T\n\nFirst **bold para with `code`.\n\n## Next\n\nx\n");
        assert_eq!(out[0].preview, vec!["First bold para with code.".to_string()]);
    }

    #[test]
    fn devanagari_titles_and_preview() {
        let out = parse_outline("# शीर्षक\n\nपहिलो लाइन।\n\n## दोस्रो\n\nअर्को।\n");
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].text, "शीर्षक");
        assert_eq!(out[1].level, 2);
        assert_eq!(out[0].preview, vec!["पहिलो लाइन।".to_string()]);
    }

    #[test]
    fn headings_in_code_blocks_ignored() {
        let md = "# Real\n\n```\n# Not a heading\n## Also not\n```\n\n## Also real\n\ntext\n";
        let out = parse_outline(md);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].text, "Real");
        assert_eq!(out[1].text, "Also real");
    }

    #[test]
    fn levels_positions_and_preview_stripping() {
        let md = "intro\n\n# One\n\n**Bold** start and `code`.\n\n- item one\n- item two\n\n### Three\n\nlast\n\n#### Four ignored\n";
        let out = parse_outline(md);
        assert_eq!(out.len(), 2);
        assert_eq!((out[0].level, out[0].line), (1, 2));
        assert_eq!(out[1].level, 3);
        assert_eq!(
            out[0].preview,
            vec![
                "Bold start and code.".to_string(),
                "item one".to_string(),
                "item two".to_string(),
            ]
        );
    }
}
