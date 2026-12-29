//! PROTOTYPE (Step 1, behind SUTRA_PROTO_EDITOR=1): continuous
//! live-preview editor. One egui TextEdit over a *display* buffer:
//! markdown symbols are hidden on every line except the cursor
//! line (verbatim there), content is formatted via a custom
//! layouter. A char map translates display <-> source indices;
//! edits made by the TextEdit are diff-synced back into the
//! source, so the source is never reformatted. Not wired into
//! the real note editor; seed text only, no vault access.

use eframe::egui;

// ---------------------------------------------------------------------------
// Pure core: source -> display + maps + styles (unit-tested)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Sty {
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub link: bool,
    pub symbol: bool,
    pub heading: u8, // 0 = body, 1..=3
    pub quote: bool,
    pub placeholder: bool,
    pub table: bool,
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
    /// style per display char
    pub styles: Vec<Sty>,
    pub cursor_line: usize,
}

struct Builder {
    text: String,
    map: Vec<usize>,
    styles: Vec<Sty>,
    rev: Vec<usize>,
    src_chars: usize,
}

impl Builder {
    fn new(src_chars: usize) -> Self {
        Self {
            text: String::new(),
            map: Vec::new(),
            styles: Vec::new(),
            rev: vec![usize::MAX; src_chars + 1],
            src_chars,
        }
    }
    fn disp_len(&self) -> usize {
        self.map.len()
    }
    /// Emit one display char standing for source char `src`.
    fn emit(&mut self, ch: char, src: usize, sty: Sty) {
        if self.rev[src] == usize::MAX {
            self.rev[src] = self.disp_len();
        }
        self.text.push(ch);
        self.map.push(src);
        self.styles.push(sty);
    }
    /// Hide source chars [from, to): they map to the next display idx.
    fn hide(&mut self, from: usize, to: usize) {
        for s in from..to {
            if self.rev[s] == usize::MAX {
                self.rev[s] = self.disp_len();
            }
        }
    }
    fn finish(mut self, cursor_line: usize) -> Display {
        self.map.push(self.src_chars);
        // Any source char never touched maps to the end.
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
        }
    }
}

/// Inline scan of one line segment. `chars` are (char, source_idx).
/// Toggles **bold**, *italic*, `code`; [text](url) shows text only
/// off the cursor line; ![alt](url) shows a placeholder + alt.
fn scan_inline(b: &mut Builder, chars: &[(char, usize)], base: Sty, show: bool) {
    let mut sty = base;
    let mut i = 0usize;
    let sym = Sty { symbol: true, ..base };
    while i < chars.len() {
        let (c, src) = chars[i];
        // Inline code: no toggles inside.
        if c == '`' && !sty.code {
            if let Some(rel) = chars[i + 1..].iter().position(|&(ch, _)| ch == '`') {
                if show {
                    b.emit(c, src, sym);
                } else {
                    b.hide(src, src + 1);
                }
                sty.code = true;
                i += 1;
                let _ = rel;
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
        if !sty.code && (c == '*' || c == '_') {
            let run = chars[i..].iter().take_while(|&&(ch, _)| ch == c).count();
            let delim = run.min(2);
            // Only treat as delimiter if a closing run exists later,
            // or we are closing an open span.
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
                    if show {
                        for k in i..=bracket {
                            b.emit(chars[k].0, chars[k].1, sym);
                        }
                    } else if is_image {
                        // Placeholder glyph stands for '!', space for '['.
                        b.emit('■', chars[i].1, Sty { placeholder: true, ..base });
                        b.emit(' ', chars[bracket].1, Sty { placeholder: true, ..base });
                    } else {
                        b.hide(chars[i].1, chars[bracket].1 + 1);
                    }
                    let inner_sty = if is_image && !show {
                        Sty { placeholder: true, ..base }
                    } else {
                        Sty { link: !is_image, ..sty }
                    };
                    for k in bracket + 1..close {
                        b.emit(chars[k].0, chars[k].1, inner_sty);
                    }
                    if show {
                        for k in close..=paren {
                            b.emit(chars[k].0, chars[k].1, sym);
                        }
                    } else {
                        b.hide(chars[close].1, chars[paren].1 + 1);
                    }
                    i = paren + 1;
                    continue;
                }
            }
        }
        b.emit(c, src, sty);
        i += 1;
    }
}

/// Build the display buffer for `source` with symbols shown only
/// on `cursor_line` (0-based). Line count is preserved exactly
/// (fence lines become empty rows) so following lines never move
/// vertically when the cursor enters/leaves a line.
pub fn build_display(source: &str, cursor_line: usize) -> Display {
    let src: Vec<char> = source.chars().collect();
    let mut b = Builder::new(src.len());
    // Split into lines keeping char indices.
    let mut lines: Vec<(usize, usize)> = Vec::new(); // [start, end) excl '\n'
    let mut start = 0usize;
    for (i, &c) in src.iter().enumerate() {
        if c == '\n' {
            lines.push((start, i));
            start = i + 1;
        }
    }
    lines.push((start, src.len()));

    let mut in_fence = false;
    for (li, &(ls, le)) in lines.iter().enumerate() {
        let show = li == cursor_line;
        let line: Vec<(char, usize)> = (ls..le).map(|i| (src[i], i)).collect();
        let text: String = line.iter().map(|x| x.0).collect();
        let trimmed = text.trim_start();
        let indent = text.len() - trimmed.len(); // ASCII spaces: chars == bytes here
        let sym = Sty { symbol: true, ..Default::default() };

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

        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            if show {
                emit_range(&mut b, 0, line.len(), sym);
            } else {
                hide_range(&mut b, 0, line.len());
            }
            in_fence = !in_fence;
        } else if in_fence {
            emit_range(&mut b, 0, line.len(), Sty { code: true, ..Default::default() });
        } else if let Some(level) = heading_level(trimmed) {
            let hashes = trimmed.chars().take_while(|&c| c == '#').count();
            let sym_len = indent + hashes + usize::from(trimmed[hashes..].starts_with(' '));
            let hsty = Sty { heading: level, bold: true, ..Default::default() };
            if show {
                emit_range(&mut b, 0, sym_len, Sty { symbol: true, heading: level, ..Default::default() });
            } else {
                hide_range(&mut b, 0, sym_len);
            }
            scan_inline(&mut b, &line[sym_len..], hsty, show);
        } else if trimmed.starts_with('|') && trimmed.ends_with('|') && trimmed.len() > 1 {
            // Table placeholder: verbatim monospace row (no column
            // layout in the prototype); selection maps 1:1.
            let sep = trimmed.chars().all(|c| matches!(c, '|' | '-' | ':' | ' '));
            let sty = Sty { table: true, symbol: sep, ..Default::default() };
            emit_range(&mut b, 0, line.len(), sty);
        } else {
            // Block markers: quote / bullet / checkbox / ordered.
            let t = &line[indent..];
            let ttext: String = t.iter().map(|x| x.0).collect();
            let mut marker = 0usize; // chars of marker incl trailing space
            let mut replacement: Option<Vec<char>> = None;
            let mut base = Sty::default();
            if ttext.starts_with("> ") || ttext == ">" {
                marker = if ttext.len() > 1 { 2 } else { 1 };
                replacement = Some(vec!['|', ' '][..marker].to_vec());
                base.quote = true;
            } else if ttext.starts_with("- [ ] ") || ttext.starts_with("- [x] ") || ttext.starts_with("- [X] ") {
                marker = 6;
                let done = !ttext.starts_with("- [ ]");
                replacement = Some(vec![if done { '✓' } else { '□' }, ' ']);
            } else if ttext.starts_with("- ") || ttext.starts_with("* ") || ttext.starts_with("+ ") {
                marker = 2;
                replacement = Some(vec!['•', ' ']);
            } else {
                let digits = ttext.chars().take_while(|c| c.is_ascii_digit()).count();
                if digits > 0
                    && matches!(ttext[digits..].chars().next(), Some('.' | ')'))
                    && ttext[digits + 1..].starts_with(' ')
                {
                    marker = digits + 2; // ordered marker stays visible
                }
            }
            if indent > 0 {
                emit_range(&mut b, 0, indent, Sty::default());
            }
            if marker > 0 {
                if show {
                    emit_range(&mut b, indent, indent + marker, sym);
                } else if let Some(rep) = replacement {
                    // Replacement chars stand for the first and last
                    // marker source chars, so selecting the glyph +
                    // space selects the whole marker in the source.
                    let first = line[indent].1;
                    let last = line[indent + marker - 1].1;
                    b.hide(first, last + 1);
                    // rev for the endpoints must point at the glyphs:
                    b.rev[first] = b.disp_len();
                    b.emit(rep[0], first, Sty { symbol: false, quote: base.quote, ..Default::default() });
                    if rep.len() > 1 {
                        b.rev[last] = b.disp_len();
                        b.emit(rep[1], last, Sty::default());
                    }
                } else {
                    emit_range(&mut b, indent, indent + marker, Sty::default());
                }
            }
            scan_inline(&mut b, &line[indent + marker..], base, show);
        }

        if li + 1 < lines.len() {
            // The '\n' itself: display char mapping to source '\n'.
            b.emit('\n', le, Sty::default());
        }
    }
    b.finish(cursor_line)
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

pub fn line_of(source: &str, char_idx: usize) -> usize {
    source.chars().take(char_idx).filter(|&c| c == '\n').count()
}

/// Char-wise diff old -> new, anchored at the cursor when the
/// change is a pure insertion/deletion (typing/backspace), which
/// disambiguates repeated characters. Returns (start, old_end,
/// new_end): old[start..old_end] replaced by new[start..new_end].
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
    // Cursor anchoring: pure insertion ending at the cursor, or
    // pure deletion ending at the cursor, is the true edit site
    // even when prefix/suffix matching slid it sideways.
    if b == a && c > a {
        // insertion of (c-a) chars; try ending at cursor
        let ins = c - a;
        if cursor_new >= ins {
            let a2 = cursor_new - ins;
            if a2 <= o.len()
                && n[..a2] == o[..a2.min(o.len())]
                && n[cursor_new..] == o[a2..]
            {
                a = a2;
                b = a2;
                c = cursor_new;
            }
        }
    } else if c == a && b > a {
        // deletion of (b-a) chars ending at cursor in new coords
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

/// Apply a display edit to the source. Returns new source and the
/// source cursor corresponding to `cursor_new` (display coords).
pub fn apply_display_edit(
    source: &str,
    disp: &Display,
    new_display: &str,
    cursor_new: usize,
) -> (String, usize) {
    let (a, b, c) = diff(&disp.text, new_display, cursor_new);
    let mut src_a = disp.map[a.min(disp.map.len() - 1)];
    let mut src_b = disp.map[b.min(disp.map.len() - 1)];
    // Deleting a whole line's visible content also deletes its
    // hidden markers: extend the source range to the line bounds
    // when the display range starts/ends at a line boundary.
    // (Partial inline deletion leaves markers, e.g. **** — that
    // is ordinary markdown editing.)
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
    // Cursor in source coords.
    let ins_chars = c - a;
    let src_cursor = if ins_chars > 0 && a < cursor_new && cursor_new <= c {
        // Cursor inside / at the end of freshly inserted text.
        src_a + (cursor_new - a)
    } else if cursor_new == a && b > a {
        src_a // deletion site (may include hidden line markers)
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

// ---------------------------------------------------------------------------
// egui shell
// ---------------------------------------------------------------------------

const SEED: &str = "\
# LifeOS continuous editor
## Heading two stays put
Plain line with **bold words** and *italic* and `code` and [a link](https://example.com) inside.
- bullet item one
- [ ] open checkbox task
- [x] done checkbox task
> quoted line with **bold** inside
1. ordered item
नेपाली पाठ: तत्त्व, क्षत्रिय, ज्ञानी — काठमाडौं शहर
![diagram alt](assets/diagram.png)
| Name | Value |
| --- | --- |
| alpha | 42 |
A longer paragraph line that wraps at this width so we can watch whether entering it with **bold symbols** appearing pushes the following line down by reflowing the wrap point.
Last line after the wrap paragraph.";

pub struct ProtoApp {
    source: String,
    disp: Display,
    disp_text: String,
    undo: Vec<(String, usize)>,
    redo: Vec<(String, usize)>,
    status: String,
    frame: u64,
    /// row tops (y) from the last rendered galley + editor rect top
    last_rows: Vec<f32>,
    pending_shift_check: Option<(usize, Vec<f32>)>, // (cursor_line, rows before)
    focused_once: bool,
}

impl ProtoApp {
    pub fn new() -> Self {
        let source = if std::env::var("SUTRA_PROTO_SEED").as_deref() == Ok("big") {
            (0..2000)
                .map(|i| format!("Line {i} with **bold** and [link](http://x) and `code` text here."))
                .collect::<Vec<_>>()
                .join("\n")
        } else {
            SEED.to_string()
        };
        // Start with the cursor on the plain line (line 2).
        let disp = build_display(&source, 2);
        let disp_text = disp.text.clone();
        Self {
            source,
            disp,
            disp_text,
            undo: Vec::new(),
            redo: Vec::new(),
            status: "start".into(),
            frame: 0,
            last_rows: Vec::new(),
            pending_shift_check: None,
            focused_once: false,
        }
    }

    fn log(&mut self, msg: String) {
        self.status = msg.clone();
        if let Ok(path) = std::env::var("SUTRA_PROTO_LOG") {
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
                let _ = writeln!(f, "f{} {}", self.frame, msg);
            }
        }
    }

    fn rebuild(&mut self, cursor_line: usize, src_primary: usize, src_secondary: usize, ctx: &egui::Context, id: egui::Id) {
        let t0 = std::time::Instant::now();
        self.disp = build_display(&self.source, cursor_line);
        if std::env::var("SUTRA_PROTO_SEED").as_deref() == Ok("big") {
            self.log(format!(
                "rebuild_ms={:.2} chars={}",
                t0.elapsed().as_secs_f64() * 1000.0,
                self.source.chars().count()
            ));
        }
        self.disp_text = self.disp.text.clone();
        let p = self.disp.rev[src_primary.min(self.disp.rev.len() - 1)];
        let s = self.disp.rev[src_secondary.min(self.disp.rev.len() - 1)];
        if let Some(mut state) = egui::text_edit::TextEditState::load(ctx, id) {
            // NB: CCursorRange::two(min, max) forces primary=max,
            // which flips backward selections; build it directly.
            state.cursor.set_char_range(Some(egui::text::CCursorRange {
                primary: egui::text::CCursor::new(p),
                secondary: egui::text::CCursor::new(s),
            }));
            state.store(ctx, id);
        }
    }
}

fn layout_job(text: &str, styles: &[Sty], wrap: f32) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = wrap;
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        let sty = styles.get(i).copied().unwrap_or_default();
        let mut j = i + 1;
        while j < chars.len() && styles.get(j).copied().unwrap_or_default() == sty {
            j += 1;
        }
        let seg: String = chars[i..j].iter().collect();
        let (size, line_height) = match sty.heading {
            1 => (24.0, 32.0),
            2 => (20.0, 28.0),
            3 => (16.0, 24.0),
            _ => (16.0, 26.0),
        };
        let family = if sty.code || sty.table {
            egui::FontFamily::Monospace
        } else if sty.heading > 0 || sty.bold {
            egui::FontFamily::Name("Paragraph-Bold".into())
        } else if sty.italic {
            egui::FontFamily::Name("Paragraph-Italic".into())
        } else {
            egui::FontFamily::Name("Paragraph".into())
        };
        let color = if sty.symbol {
            egui::Color32::from_rgb(0x8a, 0x7f, 0x70)
        } else if sty.link {
            egui::Color32::from_rgb(0xd9, 0x77, 0x57)
        } else if sty.placeholder {
            egui::Color32::from_rgb(0xa8, 0x9a, 0x88)
        } else if sty.quote {
            egui::Color32::from_rgb(0xc9, 0xbc, 0xa8)
        } else {
            egui::Color32::from_rgb(0xe8, 0xe0, 0xd2)
        };
        job.append(
            &seg,
            0.0,
            egui::TextFormat {
                font_id: egui::FontId::new(size, family),
                line_height: Some(line_height),
                color,
                underline: if sty.link {
                    egui::Stroke::new(1.0, color)
                } else {
                    egui::Stroke::NONE
                },
                background: if sty.code {
                    egui::Color32::from_rgb(0x33, 0x2c, 0x26)
                } else {
                    egui::Color32::TRANSPARENT
                },
                ..Default::default()
            },
        );
        i = j;
    }
    if job.sections.is_empty() {
        job.append("", 0.0, egui::TextFormat::default());
    }
    job
}

impl eframe::App for ProtoApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let t0 = std::time::Instant::now();
        self.frame += 1;
        ctx.set_visuals(egui::Visuals::dark());
        let id = egui::Id::new("proto-editor");

        // 1. Cursor line changed? Rebuild before rendering so the
        //    frame we draw is already expanded/collapsed.
        let state = egui::text_edit::TextEditState::load(ctx, id);
        let (disp_primary, disp_secondary) = state
            .as_ref()
            .and_then(|s| s.cursor.char_range())
            .map(|r| (r.primary.index, r.secondary.index))
            .unwrap_or((0, 0));
        let src_primary = self.disp.map[disp_primary.min(self.disp.map.len() - 1)];
        let src_secondary = self.disp.map[disp_secondary.min(self.disp.map.len() - 1)];
        let cursor_line = line_of(&self.source, src_primary);
        if cursor_line != self.disp.cursor_line && self.focused_once {
            let old_line = self.disp.cursor_line;
            self.pending_shift_check = Some((cursor_line, self.last_rows.clone()));
            self.rebuild(cursor_line, src_primary, src_secondary, ctx, id);
            self.log(format!(
                "cursor-line {} -> {} src_cursor={} sel_src={}..{}",
                old_line, cursor_line, src_primary, src_secondary, src_primary
            ));
        }

        // 2. Intercept undo/redo/copy/cut at source level (the
        //    TextEdit's own undo would record display rebuilds).
        let mut action: Option<&str> = None;
        ctx.input_mut(|i| {
            i.events.retain(|e| match e {
                egui::Event::Copy => {
                    action = Some("copy");
                    false
                }
                egui::Event::Cut => {
                    action = Some("cut");
                    false
                }
                egui::Event::Key { key, pressed: true, modifiers, .. }
                    if modifiers.ctrl || modifiers.command =>
                {
                    match key {
                        egui::Key::Z if modifiers.shift => {
                            action = Some("redo");
                            false
                        }
                        egui::Key::Z => {
                            action = Some("undo");
                            false
                        }
                        egui::Key::Y => {
                            action = Some("redo");
                            false
                        }
                        _ => true,
                    }
                }
                _ => true,
            });
        });
        match action {
            Some("copy") | Some("cut") => {
                let (lo, hi) = (src_primary.min(src_secondary), src_primary.max(src_secondary));
                let text: String = self.source.chars().skip(lo).take(hi - lo).collect();
                ctx.copy_text(text.clone());
                self.log(format!("{} src {}..{} {:?}", action.unwrap(), lo, hi, text));
                if action == Some("cut") && lo != hi {
                    self.undo.push((self.source.clone(), lo));
                    self.source = self
                        .source
                        .chars()
                        .take(lo)
                        .chain(self.source.chars().skip(hi))
                        .collect();
                    let line = line_of(&self.source, lo);
                    self.rebuild(line, lo, lo, ctx, id);
                }
            }
            Some("undo") => {
                if let Some((prev, cur)) = self.undo.pop() {
                    self.redo.push((self.source.clone(), src_primary));
                    self.source = prev;
                    let line = line_of(&self.source, cur);
                    self.rebuild(line, cur, cur, ctx, id);
                    self.log(format!("undo -> src_cursor={cur}"));
                }
            }
            Some("redo") => {
                if let Some((next, cur)) = self.redo.pop() {
                    self.undo.push((self.source.clone(), src_primary));
                    self.source = next;
                    let line = line_of(&self.source, cur);
                    self.rebuild(line, cur, cur, ctx, id);
                    self.log(format!("redo -> src_cursor={cur}"));
                }
            }
            _ => {}
        }

        // 3. The one text surface.
        let styles = self.disp.styles.clone();
        let mut layouter = |ui: &egui::Ui, text: &str, wrap: f32| {
            ui.fonts(|f| f.layout_job(layout_job(text, &styles, wrap)))
        };
        let mut output = None;
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.set_max_width(760.0);
                ui.add_space(24.0);
                ui.label(
                    egui::RichText::new("PROTO continuous editor — symbols only on cursor line")
                        .small()
                        .color(egui::Color32::from_rgb(0x8a, 0x7f, 0x70)),
                );
                ui.add_space(12.0);
                let out = egui::TextEdit::multiline(&mut self.disp_text)
                    .id(id)
                    .layouter(&mut layouter)
                    .frame(false)
                    .margin(egui::Margin::ZERO)
                    .desired_width(760.0)
                    .desired_rows(20)
                    .show(ui);
                if !self.focused_once {
                    out.response.request_focus();
                    // Place cursor at end of the plain line (line 2).
                    let src = self
                        .source
                        .lines()
                        .take(3)
                        .map(|l| l.chars().count() + 1)
                        .sum::<usize>()
                        - 1;
                    let d = self.disp.rev[src];
                    if let Some(mut st) = egui::text_edit::TextEditState::load(ctx, id) {
                        st.cursor.set_char_range(Some(egui::text::CCursorRange::one(
                            egui::text::CCursor::new(d),
                        )));
                        st.store(ctx, id);
                    }
                    self.focused_once = true;
                }
                output = Some(out);
                ui.add_space(16.0);
                ui.separator();
                ui.label(
                    egui::RichText::new(format!(
                        "line={} src_cursor={} sel_src={}..{} undo={} | {}",
                        self.disp.cursor_line,
                        src_primary,
                        src_secondary.min(src_primary),
                        src_secondary.max(src_primary),
                        self.undo.len(),
                        self.status
                    ))
                    .small()
                    .monospace(),
                );
            });
        });

        // 4. Sync edits back to source; rebuild display.
        if let Some(out) = output {
            let rows: Vec<f32> = out
                .galley
                .rows
                .iter()
                .map(|r| r.rect.min.y)
                .collect();
            if let Some((line, before)) = self.pending_shift_check.take() {
                if before.len() == rows.len() {
                    let shifts: Vec<String> = before
                        .iter()
                        .zip(&rows)
                        .enumerate()
                        .filter(|(_, (a, b))| (*a - *b).abs() > 0.01)
                        .map(|(i, (a, b))| format!("row{i}:{:.1}->{:.1}", a, b))
                        .collect();
                    self.log(format!(
                        "shift-check line={line} rows={} moved=[{}]",
                        rows.len(),
                        shifts.join(" ")
                    ));
                } else {
                    self.log(format!(
                        "shift-check line={line} row-count {} -> {}",
                        before.len(),
                        rows.len()
                    ));
                }
            }
            self.last_rows = rows;

            if self.disp_text != self.disp.text {
                let (p, s) = egui::text_edit::TextEditState::load(ctx, id)
                    .and_then(|st| st.cursor.char_range())
                    .map(|r| (r.primary.index, r.secondary.index))
                    .unwrap_or((0, 0));
                let (new_source, src_cur) =
                    apply_display_edit(&self.source, &self.disp, &self.disp_text, p);
                let (_, src_sec) =
                    apply_display_edit(&self.source, &self.disp, &self.disp_text, s);
                if new_source != self.source {
                    self.undo.push((self.source.clone(), src_cur));
                    if self.undo.len() > 200 {
                        self.undo.remove(0);
                    }
                    self.redo.clear();
                    self.source = new_source;
                }
                let line = line_of(&self.source, src_cur);
                self.rebuild(line, src_cur, src_sec, ctx, id);
                self.log(format!(
                    "edit src_cursor={} line={} source={:?}",
                    src_cur, line, self.source
                ));
                ctx.request_repaint();
            }
        }
        if std::env::var("SUTRA_PROTO_SEED").as_deref() == Ok("big") && self.frame % 30 == 0 {
            self.log(format!("frame_ms={:.2}", t0.elapsed().as_secs_f64() * 1000.0));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &str = "# Title\nPlain **bold** and *it* and `c` and [txt](http://x).\n- item\n- [ ] task\n> quote\n![alt](img.png)\n| A | B |\n| --- | --- |\nनेपाली तत्त्व";

    #[test]
    fn symbols_hidden_off_cursor_line() {
        let d = build_display(SRC, 1);
        let lines: Vec<&str> = d.text.lines().collect();
        assert_eq!(lines[0], "Title");
        assert_eq!(lines[1], "Plain **bold** and *it* and `c` and [txt](http://x).");
        assert_eq!(lines[2], "• item");
        assert_eq!(lines[3], "□ task");
        assert_eq!(lines[4], "| quote");
        assert_eq!(lines[5], "■ alt");
        assert_eq!(lines[6], "| A | B |");
        assert_eq!(lines[8], "नेपाली तत्त्व");
        // map monotonic, covers source
        assert!(d.map.windows(2).all(|w| w[0] <= w[1]));
        assert_eq!(*d.map.last().unwrap(), SRC.chars().count());
        assert_eq!(d.styles.len(), d.text.chars().count());
    }

    #[test]
    fn cursor_line_verbatim_and_roundtrip() {
        for line in 0..9 {
            let d = build_display(SRC, line);
            // Every visible display char maps to a source char;
            // rev[map[i]] <= i, and map[rev[s]] >= s.
            for (i, &s) in d.map.iter().enumerate().take(d.map.len() - 1) {
                assert!(d.rev[s] <= i, "line {line} disp {i} src {s}");
            }
        }
        let d = build_display(SRC, 0);
        assert_eq!(d.text.lines().next().unwrap(), "# Title");
    }

    #[test]
    fn typing_on_cursor_line_syncs() {
        let d = build_display(SRC, 1);
        // Type "X" at end of line 1 (display coords).
        let pos = d.text.lines().take(2).map(|l| l.chars().count() + 1).sum::<usize>() - 1;
        let mut new_disp: Vec<char> = d.text.chars().collect();
        new_disp.insert(pos, 'X');
        let new_disp: String = new_disp.into_iter().collect();
        let (src, cur) = apply_display_edit(SRC, &d, &new_disp, pos + 1);
        assert!(src.lines().nth(1).unwrap().ends_with(").X"));
        assert_eq!(line_of(&src, cur), 1);
    }

    #[test]
    fn delete_selection_spanning_hidden_symbols() {
        // Select display "Title\nPlain" (cursor on line 8, so both
        // lines hidden-symbol) and delete: source must lose
        // "# Title\nPlain" exactly, leaving " **bold**...".
        let d = build_display(SRC, 8);
        let sel_end = "Title\nPlain".chars().count();
        let new_disp: String = d.text.chars().skip(sel_end).collect();
        let (src, cur) = apply_display_edit(SRC, &d, &new_disp, 0);
        assert!(src.starts_with(" **bold**"), "got {src:?}");
        assert_eq!(cur, 0);
    }

    #[test]
    fn backspace_at_line_start_joins_previous() {
        // Cursor at start of line 2 ("- item", verbatim), backspace
        // deletes the newline only.
        let d = build_display(SRC, 2);
        let pos = d.text.lines().take(2).map(|l| l.chars().count() + 1).sum::<usize>();
        let mut chars: Vec<char> = d.text.chars().collect();
        assert_eq!(chars[pos - 1], '\n');
        chars.remove(pos - 1);
        let new_disp: String = chars.into_iter().collect();
        let (src, _) = apply_display_edit(SRC, &d, &new_disp, pos - 1);
        assert!(src.contains(").- item"), "got {src:?}");
    }

    #[test]
    fn repeated_char_typing_anchored_at_cursor() {
        // Type 'a' before existing 'a' in "aa": insertion must land
        // at the cursor, not slide right past hidden symbols.
        let src = "**aa** bb";
        let d = build_display(src, 5); // no such line: symbols hidden
        assert_eq!(d.text, "aa bb");
        let (out, cur) = apply_display_edit(src, &d, "aaa bb", 1);
        assert_eq!(out, "**aaa** bb");
        assert_eq!(cur, 3); // after first inserted a, inside bold
    }

    #[test]
    fn devanagari_mapping() {
        let src = "- तत्त्व क्षत्रिय\n**ज्ञानी** काठमाडौं";
        let d = build_display(src, 0);
        assert_eq!(d.text.lines().nth(1).unwrap(), "ज्ञानी काठमाडौं");
        // Click-equivalent: display index of क maps to its source idx.
        let disp_idx = d.text.chars().position(|c| c == 'क').unwrap();
        let src_idx = d.map[disp_idx];
        assert_eq!(src.chars().nth(src_idx), Some('क'));
        assert_eq!(d.rev[src_idx], disp_idx);
    }

    #[test]
    fn fence_lines_keep_row_count() {
        let src = "a\n```\ncode\n```\nb";
        let d = build_display(src, 0);
        assert_eq!(d.text, "a\n\ncode\n\nb");
        let d2 = build_display(src, 1);
        assert_eq!(d2.text.lines().count(), 5);
    }
}
