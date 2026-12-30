//! Live-preview block editing: pure text transforms.
//!
//! The rendered note is a list of top-level Markdown blocks with
//! byte ranges (see `markdown::parse_ranged`). Clicking a block
//! swaps it for a raw-Markdown text field holding exactly that
//! block's source; every keystroke splices the field back into
//! the buffer at the block's range, so bytes outside the edited
//! block are never touched or reformatted. This module is the
//! pure half — splice, list continuation, indent, bold wrap,
//! checkbox toggle — so it is unit-testable without egui.
//! Cursor positions here are char indices (egui's CCursor unit).

use std::ops::Range;

/// Replace `range` in `buffer` with `new`. Everything outside the
/// range stays byte-identical. Range is clamped to char bounds.
pub fn splice(buffer: &str, range: Range<usize>, new: &str) -> String {
    let start = clamp_boundary(buffer, range.start.min(buffer.len()));
    let end = clamp_boundary(buffer, range.end.min(buffer.len())).max(start);
    let mut out = String::with_capacity(buffer.len() - (end - start) + new.len());
    out.push_str(&buffer[..start]);
    out.push_str(new);
    out.push_str(&buffer[end..]);
    out
}

fn clamp_boundary(s: &str, mut i: usize) -> usize {
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn char_to_byte(s: &str, char_idx: usize) -> usize {
    s.char_indices()
        .nth(char_idx)
        .map(|(b, _)| b)
        .unwrap_or(s.len())
}

fn byte_to_char(s: &str, byte_idx: usize) -> usize {
    s[..clamp_boundary(s, byte_idx.min(s.len()))].chars().count()
}

/// A parsed list-item line: `> - [ ] text`, `  3. text`, `- text`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListLine {
    /// Byte range of the line within the text.
    pub line: Range<usize>,
    /// Quote prefix, e.g. "> " (empty outside quotes).
    pub quote: String,
    /// Indent before the marker, in spaces.
    pub indent: usize,
    /// Marker text without trailing space: "-", "*", "3.", "3)".
    pub marker: String,
    /// Some(done) for task items.
    pub task: Option<bool>,
    /// Byte offset where the item content starts.
    pub content_start: usize,
    /// Item content (rest of the line).
    pub content: String,
}

/// Parse the line containing byte offset `at` as a list item.
pub fn list_line_at(text: &str, at: usize) -> Option<ListLine> {
    let at = clamp_boundary(text, at.min(text.len()));
    let line_start = text[..at].rfind('\n').map(|i| i + 1).unwrap_or(0);
    let line_end = text[at..]
        .find('\n')
        .map(|i| at + i)
        .unwrap_or(text.len());
    parse_list_line(&text[line_start..line_end], line_start)
}

fn parse_list_line(line: &str, base: usize) -> Option<ListLine> {
    let mut rest = line;
    let mut quote = String::new();
    // Blockquote prefix(es): "> ", ">> ", ">".
    loop {
        let t = rest.trim_start_matches(' ');
        if let Some(r) = t.strip_prefix('>') {
            quote.push_str(&rest[..rest.len() - t.len()]);
            quote.push('>');
            rest = r;
            if let Some(r2) = rest.strip_prefix(' ') {
                quote.push(' ');
                rest = r2;
            }
        } else {
            break;
        }
    }
    let indent = rest.len() - rest.trim_start_matches(' ').len();
    if indent > 8 {
        return None; // indented code, not a list
    }
    let rest = &rest[indent..];
    let (marker, after) = if let Some(r) = rest
        .strip_prefix("- ")
        .or_else(|| rest.strip_prefix("* "))
        .or_else(|| rest.strip_prefix("+ "))
    {
        (rest[..1].to_string(), r)
    } else {
        // Ordered: digits then '.' or ')' then space.
        let digits: usize = rest.chars().take_while(|c| c.is_ascii_digit()).count();
        if digits == 0 || digits > 9 {
            return None;
        }
        let tail = &rest[digits..];
        if !(tail.starts_with(". ") || tail.starts_with(") ")) {
            return None;
        }
        (rest[..digits + 1].to_string(), &tail[2..])
    };
    let (task, content) = if let Some(r) = after.strip_prefix("[ ] ") {
        (Some(false), r)
    } else if let Some(r) = after
        .strip_prefix("[x] ")
        .or_else(|| after.strip_prefix("[X] "))
    {
        (Some(true), r)
    } else if after == "[ ]" {
        (Some(false), "")
    } else if after == "[x]" || after == "[X]" {
        (Some(true), "")
    } else {
        (None, after)
    };
    let content_start = base + (line.len() - content.len());
    Some(ListLine {
        line: base..base + line.len(),
        quote,
        indent,
        marker,
        task,
        content_start,
        content: content.to_string(),
    })
}

/// Next marker for a continued list: bullets keep their char,
/// ordered markers increment, tasks restart unchecked.
fn next_marker(item: &ListLine) -> String {
    let digits: usize = item
        .marker
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .count();
    if digits > 0 {
        let n: u64 = item.marker[..digits].parse().unwrap_or(1);
        let punct = &item.marker[digits..];
        format!("{}{}", n + 1, punct)
    } else {
        item.marker.clone()
    }
}

/// Enter inside a list item. Returns (new_text, cursor_char) or
/// None when the line is not a list item (caller lets the text
/// field insert a plain newline). Enter on an empty item ends
/// the list (outdenting first when nested); otherwise the list
/// continues with the same indent/marker, splitting content at
/// the cursor.
pub fn enter_in_list(text: &str, cursor_char: usize) -> Option<(String, usize)> {
    let cursor = char_to_byte(text, cursor_char);
    let item = list_line_at(text, cursor)?;
    if cursor < item.content_start {
        return None; // cursor inside the marker: plain newline
    }
    if item.content.trim().is_empty() {
        if item.indent >= 2 {
            // Nested empty item: outdent one level, keep marker.
            let cut = item.line.start + item.quote.len();
            let new = splice(text, cut..cut + 2, "");
            let new_cursor = byte_to_char(&new, item.content_start - 2);
            return Some((new, new_cursor));
        }
        // End the list: the whole line becomes empty (quote kept).
        let keep = item.line.start + item.quote.len();
        let new = splice(text, keep..item.line.end, "");
        return Some((new.clone(), byte_to_char(&new, keep)));
    }
    let mut insert = String::from("\n");
    insert.push_str(&item.quote);
    insert.push_str(&" ".repeat(item.indent));
    insert.push_str(&next_marker(&item));
    insert.push(' ');
    if item.task.is_some() {
        insert.push_str("[ ] ");
    }
    let new = splice(text, cursor..cursor, &insert);
    let new_cursor = byte_to_char(&new, cursor + insert.len());
    Some((new, new_cursor))
}

/// Tab / Shift+Tab: indent or outdent every line touched by the
/// selection by two spaces. Returns (new_text, sel_start, sel_end)
/// in char indices. A bare cursor on a non-list line returns None
/// (caller inserts spaces / does nothing).
pub fn indent_lines(
    text: &str,
    sel_start: usize,
    sel_end: usize,
    outdent: bool,
) -> Option<(String, usize, usize)> {
    let (lo, hi) = (sel_start.min(sel_end), sel_start.max(sel_end));
    let lo_b = char_to_byte(text, lo);
    let hi_b = char_to_byte(text, hi);
    // Expand to whole lines. A selection ending exactly at a line
    // start does not touch that last line.
    let first = text[..lo_b].rfind('\n').map(|i| i + 1).unwrap_or(0);
    let mut last_end = text[hi_b..]
        .find('\n')
        .map(|i| hi_b + i)
        .unwrap_or(text.len());
    if hi_b > lo_b && hi_b > first && text.as_bytes().get(hi_b - 1) == Some(&b'\n') {
        last_end = hi_b - 1;
    }
    let block = &text[first..last_end];
    let single_cursor = lo == hi;
    if single_cursor && list_line_at(text, lo_b).is_none() {
        return None;
    }
    let mut new_block = String::new();
    let mut delta_first = 0isize; // char delta on the first line
    let mut delta_total = 0isize;
    for (idx, line) in block.split('\n').enumerate() {
        if idx > 0 {
            new_block.push('\n');
        }
        if outdent {
            let strip = if line.starts_with("  ") {
                2
            } else if line.starts_with(' ') || line.starts_with('\t') {
                1
            } else {
                0
            };
            new_block.push_str(&line[strip..]);
            delta_total -= strip as isize;
            if idx == 0 {
                delta_first = -(strip as isize);
            }
        } else if line.trim().is_empty() && block.contains('\n') {
            new_block.push_str(line); // don't pad blank lines
        } else {
            new_block.push_str("  ");
            new_block.push_str(line);
            delta_total += 2;
            if idx == 0 {
                delta_first = 2;
            }
        }
    }
    if new_block == block {
        return Some((text.to_string(), lo, hi));
    }
    let new = splice(text, first..last_end, &new_block);
    let first_char = byte_to_char(text, first);
    let shift = |c: usize, d: isize| -> usize {
        (c as isize + d).max(first_char as isize).max(0) as usize
    };
    let new_lo = if lo == first_char && !outdent {
        lo // cursor stays at line start, before the new indent
    } else {
        shift(lo, delta_first)
    };
    let new_hi = if single_cursor {
        new_lo
    } else {
        shift(hi, delta_total)
    };
    Some((new, new_lo, new_hi))
}

/// Wrap/unwrap the selection in an inline marker (`**`,
/// `*`, `~~`, `` ` ``): unwrap when the markers are inside
/// or immediately outside the selection, insert an empty
/// pair with the cursor between for a bare cursor.
/// Returns (new_text, sel_start, sel_end) in char indices.
pub fn wrap_toggle(
    text: &str,
    sel_start: usize,
    sel_end: usize,
    marker: &str,
) -> (String, usize, usize) {
    let (lo, hi) = (sel_start.min(sel_end), sel_start.max(sel_end));
    let lo_b = char_to_byte(text, lo);
    let hi_b = char_to_byte(text, hi);
    let m = marker.chars().count();
    let selected = &text[lo_b..hi_b];
    if selected.len() >= 2 * marker.len()
        && selected.starts_with(marker)
        && selected.ends_with(marker)
        && lo != hi
    {
        let inner = &selected[marker.len()..selected.len() - marker.len()];
        let new = splice(text, lo_b..hi_b, inner);
        return (new, lo, lo + inner.chars().count());
    }
    if lo_b >= marker.len()
        && text[..lo_b].ends_with(marker)
        && text[hi_b..].starts_with(marker)
        && lo != hi
    {
        let new = splice(text, hi_b..hi_b + marker.len(), "");
        let new = splice(&new, lo_b - marker.len()..lo_b, "");
        return (new, lo - m, hi - m);
    }
    if lo == hi {
        let pair = format!("{marker}{marker}");
        let new = splice(text, lo_b..lo_b, &pair);
        return (new, lo + m, lo + m);
    }
    let wrapped = format!("{marker}{selected}{marker}");
    let new = splice(text, lo_b..hi_b, &wrapped);
    (new, lo + m, hi + m)
}

/// Ctrl+B: bold wrap/unwrap (see `wrap_toggle`).
pub fn bold_toggle(text: &str, sel_start: usize, sel_end: usize) -> (String, usize, usize) {
    wrap_toggle(text, sel_start, sel_end, "**")
}

/// Selection toolbar link: `[selection](url)`; a bare
/// cursor inserts `[text](url)` with `text` selected, and
/// a URL containing spaces uses the `<url>` form so the
/// Markdown stays parseable.
pub fn link_wrap(
    text: &str,
    sel_start: usize,
    sel_end: usize,
    url: &str,
) -> (String, usize, usize) {
    let (lo, hi) = (sel_start.min(sel_end), sel_start.max(sel_end));
    let lo_b = char_to_byte(text, lo);
    let hi_b = char_to_byte(text, hi);
    let label = if lo == hi { "text" } else { &text[lo_b..hi_b] };
    let dest = if url.contains(char::is_whitespace) {
        format!("<{url}>")
    } else {
        url.to_string()
    };
    let wrapped = format!("[{label}]({dest})");
    let new = splice(text, lo_b..hi_b, &wrapped);
    (new, lo + 1, lo + 1 + label.chars().count())
}

/// Toggle the nth task checkbox (`[ ]` <-> `[x]`) in a raw block,
/// in document order. Only list-item lines count, so `[ ]` in
/// prose or code is untouched. None when there is no nth task.
pub fn toggle_task(raw: &str, ordinal: usize) -> Option<String> {
    let mut seen = 0usize;
    let mut offset = 0usize;
    for line in raw.split('\n') {
        if let Some(item) = parse_list_line(line, offset) {
            if let Some(done) = item.task {
                if seen == ordinal {
                    // The bracket sits just before the content.
                    let bracket = item.content_start - 4; // "[ ] " / "[x] "
                    let at = if line.ends_with("[ ]") || line.ends_with("[x]") {
                        offset + line.len() - 2
                    } else {
                        bracket + 1
                    };
                    let replacement = if done { " " } else { "x" };
                    return Some(splice(raw, at..at + 1, replacement));
                }
                seen += 1;
            }
        }
        offset += line.len() + 1;
    }
    None
}

/// Insert two spaces replacing the selection (Tab in prose).
pub fn insert_spaces(text: &str, sel_start: usize, sel_end: usize) -> (String, usize, usize) {
    let (lo, hi) = (sel_start.min(sel_end), sel_start.max(sel_end));
    let lo_b = char_to_byte(text, lo);
    let hi_b = char_to_byte(text, hi);
    (splice(text, lo_b..hi_b, "  "), lo + 2, lo + 2)
}

/// Approximate cursor char index from a click fraction (0..1)
/// through a block's raw text, snapped to a word-ish boundary:
/// the nearest char index, never inside a multi-byte char.
pub fn cursor_from_fraction(raw: &str, fraction: f32) -> usize {
    let total = raw.chars().count();
    if total == 0 {
        return 0;
    }
    ((fraction.clamp(0.0, 1.0) * total as f32).round() as usize).min(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splice_leaves_rest_byte_identical() {
        let doc = "# Title\n\nFirst para.\n\n- a\n- b\n\nLast.\n";
        let start = doc.find("- a").unwrap();
        let end = doc.find("\n\nLast").unwrap();
        let out = splice(doc, start..end, "- a\n- changed\n- c");
        assert_eq!(out, "# Title\n\nFirst para.\n\n- a\n- changed\n- c\n\nLast.\n");
        assert!(out.starts_with("# Title\n\nFirst para.\n\n"));
        assert!(out.ends_with("\n\nLast.\n"));
    }

    #[test]
    fn splice_devanagari_no_boundary_panic() {
        let doc = "नमस्ते संसार\n\nदोस्रो अनुच्छेद।\n";
        let start = doc.find("दोस्रो").unwrap();
        let out = splice(doc, start..doc.len() - 1, "तेस्रो।");
        assert!(out.starts_with("नमस्ते संसार\n\nतेस्रो।"));
        // Clamped mid-char range does not panic.
        let _ = splice(doc, 1..3, "x");
    }

    #[test]
    fn enter_continues_bullet_and_task_and_ordered() {
        let (t, c) = enter_in_list("- one", 5).unwrap();
        assert_eq!(t, "- one\n- ");
        assert_eq!(c, 8);
        let (t, _) = enter_in_list("- [x] done", 10).unwrap();
        assert_eq!(t, "- [x] done\n- [ ] ");
        let (t, _) = enter_in_list("3. three", 8).unwrap();
        assert_eq!(t, "3. three\n4. ");
        // Mid-content split: tail follows the new marker.
        let (t, c) = enter_in_list("- hello world", 7).unwrap();
        assert_eq!(t, "- hello\n-  world");
        assert_eq!(c, 10);
        // Nested indent kept.
        let (t, _) = enter_in_list("  - sub", 7).unwrap();
        assert_eq!(t, "  - sub\n  - ");
        // Quote prefix kept.
        let (t, _) = enter_in_list("> - quoted", 10).unwrap();
        assert_eq!(t, "> - quoted\n> - ");
    }

    #[test]
    fn enter_on_empty_item_ends_or_outdents() {
        let (t, c) = enter_in_list("- one\n- ", 8).unwrap();
        assert_eq!(t, "- one\n");
        assert_eq!(c, 6);
        let (t, _) = enter_in_list("- one\n  - ", 10).unwrap();
        assert_eq!(t, "- one\n- ");
        let (t, _) = enter_in_list("- [ ] ", 6).unwrap();
        assert_eq!(t, "");
    }

    #[test]
    fn enter_outside_list_is_none() {
        assert!(enter_in_list("plain text", 5).is_none());
        assert!(enter_in_list("## Heading", 5).is_none());
        assert!(enter_in_list("- item", 1).is_none()); // in marker
    }

    #[test]
    fn tab_indents_and_shift_tab_outdents() {
        let (t, lo, hi) = indent_lines("- a\n- b", 2, 6, false).unwrap();
        assert_eq!(t, "  - a\n  - b");
        assert_eq!((lo, hi), (4, 10));
        let (t, _, _) = indent_lines("  - a\n  - b", 4, 10, true).unwrap();
        assert_eq!(t, "- a\n- b");
        // Bare cursor on a list line indents that line.
        let (t, c, _) = indent_lines("- a", 3, 3, false).unwrap();
        assert_eq!(t, "  - a");
        assert_eq!(c, 5);
        // Bare cursor in prose: not ours.
        assert!(indent_lines("hello", 2, 2, false).is_none());
        // Outdent with nothing to strip is a no-op, not an error.
        let (t, _, _) = indent_lines("- a", 2, 2, true).unwrap();
        assert_eq!(t, "- a");
    }

    #[test]
    fn indent_outdent_roundtrip_and_edges() {
        // Nested list: Tab then Shift+Tab returns byte-identical.
        let src = "- a\n  - b\n    - c";
        let (t, lo, hi) = indent_lines(src, 6, 6, false).unwrap();
        assert_eq!(t, "- a\n    - b\n    - c");
        let (t2, _, _) = indent_lines(&t, lo, hi, true).unwrap();
        assert_eq!(t2, src);
        // Selection ending exactly at a line start leaves
        // that last line untouched, both directions.
        let (t, _, _) = indent_lines("- a\n- b\n- c", 0, 4, false).unwrap();
        assert_eq!(t, "  - a\n- b\n- c");
        let (t, _, _) = indent_lines("  - a\n  - b", 0, 6, true).unwrap();
        assert_eq!(t, "- a\n  - b");
        // Mixed indents outdent by up to two spaces each;
        // a leading tab counts as one level.
        let (t, _, _) = indent_lines("    - a\n - b\n\t- c\n- d", 0, 20, true).unwrap();
        assert_eq!(t, "  - a\n- b\n- c\n- d");
        // Prose selection indents (bare prose cursor does not).
        let (t, lo, hi) = indent_lines("one\ntwo", 0, 7, false).unwrap();
        assert_eq!(t, "  one\n  two");
        assert_eq!((lo, hi), (0, 11)); // start at line start stays, covering new indent
        // Cursor inside the indent stays on its line, clamped.
        let (t, lo, _) = indent_lines("  - a", 1, 1, true).unwrap();
        assert_eq!(t, "- a");
        assert_eq!(lo, 0);
        // Blank lines inside a selection are not padded.
        let (t, _, _) = indent_lines("- a\n\n- b", 0, 8, false).unwrap();
        assert_eq!(t, "  - a\n\n  - b");
    }

    #[test]
    fn bold_wraps_unwraps_and_inserts() {
        let (t, lo, hi) = bold_toggle("make this bold", 5, 9);
        assert_eq!(t, "make **this** bold");
        assert_eq!((lo, hi), (7, 11));
        // Unwrap with markers outside the selection.
        let (t, lo, hi) = bold_toggle("make **this** bold", 7, 11);
        assert_eq!(t, "make this bold");
        assert_eq!((lo, hi), (5, 9));
        // Unwrap with markers inside the selection.
        let (t, _, _) = bold_toggle("make **this** bold", 5, 13);
        assert_eq!(t, "make this bold");
        // Bare cursor inserts an empty pair, cursor between.
        let (t, lo, hi) = bold_toggle("ab", 1, 1);
        assert_eq!(t, "a****b");
        assert_eq!((lo, hi), (3, 3));
        // Devanagari selection.
        let (t, _, _) = bold_toggle("नमस्ते संसार", 0, 6);
        assert_eq!(t, "**नमस्ते** संसार");
    }

    #[test]
    fn toggle_task_by_ordinal() {
        let raw = "- [ ] first\n- plain\n  - [x] nested\n- [ ] third";
        assert_eq!(
            toggle_task(raw, 0).unwrap(),
            "- [x] first\n- plain\n  - [x] nested\n- [ ] third"
        );
        assert_eq!(
            toggle_task(raw, 1).unwrap(),
            "- [ ] first\n- plain\n  - [ ] nested\n- [ ] third"
        );
        assert!(toggle_task(raw, 3).is_none());
        // Brackets in prose are not tasks.
        assert!(toggle_task("see [ ] here", 0).is_none());
        // Quote tasks count too.
        assert_eq!(toggle_task("> - [ ] q", 0).unwrap(), "> - [x] q");
    }

    #[test]
    fn cursor_fraction_snaps() {
        assert_eq!(cursor_from_fraction("hello", 0.0), 0);
        assert_eq!(cursor_from_fraction("hello", 1.0), 5);
        assert_eq!(cursor_from_fraction("", 0.5), 0);
        assert_eq!(cursor_from_fraction("नमस्ते", 1.0), 6);
    }

    #[test]
    fn wrap_toggle_markers_and_link() {
        assert_eq!(wrap_toggle("a word b", 2, 6, "*").0, "a *word* b");
        assert_eq!(wrap_toggle("a *word* b", 3, 7, "*").0, "a word b");
        assert_eq!(wrap_toggle("a word b", 2, 6, "~~").0, "a ~~word~~ b");
        assert_eq!(wrap_toggle("a word b", 2, 6, "`").0, "a `word` b");
        // Selecting the whole **word** and toggling * removes
        // one marker layer (bold+italic -> bold).
        assert_eq!(wrap_toggle("**word**", 0, 8, "*").0, "*word*");
        let (t, lo, hi) = link_wrap("see docs here", 4, 8, "https://example.com");
        assert_eq!(t, "see [docs](https://example.com) here");
        assert_eq!(&t.chars().skip(lo).take(hi - lo).collect::<String>(), "docs");
        assert_eq!(
            link_wrap("see docs", 4, 8, "My Note.md").0,
            "see [docs](<My Note.md>) here".replace(" here", "")
        );
    }
}
