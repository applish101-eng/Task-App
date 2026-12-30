//! Note outline (Phase 1): H1–H3 headings parsed with
//! pulldown-cmark, so `#` inside code blocks never becomes a
//! heading. Each entry keeps level, plain text, byte offset and
//! source line. Headings only — no preview of the paragraph
//! under a heading (v0.1.7 Part B item 6). Rendering lives in
//! centre.rs; this module is the pure parser so it is
//! unit-testable.

use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutlineEntry {
    pub level: u8,
    pub text: String,
    /// Byte offset of the heading in the source.
    pub offset: usize,
    /// Zero-based source line of the heading.
    pub line: usize,
}

fn level_of(l: HeadingLevel) -> u8 {
    match l {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        _ => 0,
    }
}

/// Parse H1–H3 headings with positions. Body text never
/// becomes an entry.
pub fn parse_outline(text: &str) -> Vec<OutlineEntry> {
    let mut raw: Vec<(u8, String, usize)> = Vec::new();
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
                        raw.push((l, title, start));
                    }
                }
            }
            _ => {}
        }
    }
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
    raw.into_iter()
        .map(|(level, title, start)| OutlineEntry {
            level,
            text: title,
            offset: start,
            line: line_of(start),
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
    fn headings_only_never_first_paragraph() {
        let out = parse_outline("# Title\n\nFirst paragraph here.\n\n## Next\n\nBody.\n");
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].text, "Title");
        assert_eq!(out[1].text, "Next");
        assert!(out.iter().all(|e| !e.text.contains("paragraph")));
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
    }

    #[test]
    fn devanagari_titles() {
        let out = parse_outline("# शीर्षक\n\nपहिलो लाइन।\n\n## दोस्रो\n\nअर्को।\n");
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].text, "शीर्षक");
        assert_eq!(out[1].level, 2);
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
    fn levels_and_positions() {
        let md = "intro\n\n# One\n\n**Bold** start.\n\n### Three\n\nlast\n\n#### Four ignored\n";
        let out = parse_outline(md);
        assert_eq!(out.len(), 2);
        assert_eq!((out[0].level, out[0].line), (1, 2));
        assert_eq!(out[1].level, 3);
    }
}
