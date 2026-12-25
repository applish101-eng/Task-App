//! Central workspace: a tab strip across the top (everything opened is
//! a tab), the active view below it on a comfortable document canvas
//! (editor width from Settings, centered) except the calendar and
//! board, which use the full width.

use eframe::egui::{self, FontId, Rect, RichText, Sense, Stroke};
use std::time::Instant;
use sutra_core::calendar::{ad_to_bs, format_bs_en, AdDate};

use crate::app::{EditorMode, SutraApp, TabView};
use crate::calendar::today_ad;
use crate::components;
use crate::icons::Icon;
use crate::theme::Palette;
use crate::tokens::{self, DueState};

fn due_label(iso: &str) -> Option<String> {
    let mut parts = iso.split('-');
    let y: i32 = parts.next()?.parse().ok()?;
    let m: u32 = parts.next()?.parse().ok()?;
    let d: u32 = parts.next()?.parse().ok()?;
    let bs = ad_to_bs(AdDate { year: y, month: m, day: d }).ok()?;
    Some(format_bs_en(bs))
}

/// Note reading column cap (skill §3): max 680px at 16px text,
/// plus 16px before the scrollbar inside the scroll area.
const NOTE_COL_MAX: f32 = 680.0;
/// Split panes never go below this text width if the window can
/// help it (skill §3); the right rail collapses first.
const SPLIT_PANE_MIN: f32 = 360.0;
/// Home/Tasks content column.
const LIST_COL_W: f32 = 860.0;

fn plural(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        one.to_string()
    } else {
        many.to_string()
    }
}

fn count_vault_notes(entries: &[crate::vault::VaultEntry]) -> usize {
    entries
        .iter()
        .map(|e| match e {
            crate::vault::VaultEntry::Note { .. } => 1,
            crate::vault::VaultEntry::Folder { children, .. } => {
                count_vault_notes(children)
            }
        })
        .sum()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TaskGroup {
    Overdue,
    Today,
    Upcoming,
    NoDate,
    Completed,
}

impl TaskGroup {
    fn label(self) -> &'static str {
        match self {
            TaskGroup::Overdue => "Overdue",
            TaskGroup::Today => "Today",
            TaskGroup::Upcoming => "Upcoming",
            TaskGroup::NoDate => "No date",
            TaskGroup::Completed => "Completed",
        }
    }
}

/// Which group a task belongs in. ISO dates compare
/// lexicographically, so no parsing is needed here.
fn task_group(done: bool, due: Option<&str>, today_iso: &str) -> TaskGroup {
    if done {
        return TaskGroup::Completed;
    }
    match due {
        None => TaskGroup::NoDate,
        Some(d) if d < today_iso => TaskGroup::Overdue,
        Some(d) if d == today_iso => TaskGroup::Today,
        Some(_) => TaskGroup::Upcoming,
    }
}

fn iso_days(iso: &str) -> Option<i64> {
    let mut parts = iso.split('-');
    let y: i32 = parts.next()?.parse().ok()?;
    let m: u32 = parts.next()?.parse().ok()?;
    let d: u32 = parts.next()?.parse().ok()?;
    Some(crate::schedule::days_from_civil(y, m, d))
}

/// Due-badge state for a task row, same rules as board cards.
fn due_state(done: bool, due: Option<&str>, today_iso: &str) -> Option<DueState> {
    let due = due?;
    if done {
        return Some(DueState::Done);
    }
    let (d, t) = (iso_days(due)?, iso_days(today_iso)?);
    Some(if d < t && t - d >= 2 {
        DueState::Overdue2Plus
    } else if d < t {
        DueState::Overdue1
    } else if d - t <= 1 {
        DueState::TodaySoon
    } else {
        DueState::Neutral
    })
}

/// Group header: label + count, quiet. Caller adds the gap
/// before it; S2 follows before the rows.
fn group_header(ui: &mut egui::Ui, pal: &Palette, label: &str, count: usize) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = tokens::S2;
        ui.add_space(tokens::S2);
        ui.label(
            RichText::new(label)
                .size(tokens::TYPE_UI.size)
                .strong()
                .color(pal.secondary),
        );
        ui.label(
            RichText::new(count.to_string())
                .size(tokens::TYPE_CAPTION.size)
                .color(tokens::color::meta_on_canvas(pal.dark)),
        );
    });
    ui.add_space(tokens::S2);
}

/// Page title at the TYPE_TITLE role (28/36), one left edge,
/// truncated to `width`.
fn page_title(ui: &mut egui::Ui, pal: &Palette, text: &str, width: f32) {
    let mut job = egui::text::LayoutJob::default();
    job.append(
        text,
        0.0,
        egui::TextFormat {
            font_id: egui::FontId::new(
                tokens::TYPE_TITLE.size,
                egui::FontFamily::Name("Title-Bold".into()),
            ),
            line_height: Some(tokens::TYPE_TITLE.line_height),
            color: pal.text,
            ..Default::default()
        },
    );
    job.wrap.max_width = width;
    job.wrap.max_rows = 1;
    let galley = ui.fonts(|f| f.layout_job(job));
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(width, tokens::TYPE_TITLE.line_height),
        Sense::hover(),
    );
    ui.painter().galley(rect.min, galley, pal.text);
}

/// Clickable stat tile (Home): value + label, navigates on click.
fn stat_tile(
    ui: &mut egui::Ui,
    pal: &Palette,
    width: f32,
    value: &str,
    label: &str,
    tooltip: &str,
) -> egui::Response {
    let (rect, resp) =
        ui.allocate_exact_size(egui::vec2(width, tokens::S8 * 2.0), Sense::click());
    let fill = if resp.hovered() { pal.hover } else { pal.faint };
    ui.painter()
        .rect_filled(rect, tokens::RADIUS_CARD, fill);
    ui.painter().text(
        rect.min + egui::vec2(tokens::S3, tokens::S3),
        egui::Align2::LEFT_TOP,
        value,
        egui::FontId::new(
            tokens::TYPE_H2.size,
            egui::FontFamily::Name("Title-Bold".into()),
        ),
        pal.text,
    );
    ui.painter().text(
        rect.min + egui::vec2(tokens::S3, tokens::S3 + tokens::TYPE_H2.line_height),
        egui::Align2::LEFT_TOP,
        label,
        tokens::TYPE_CAPTION.font_id(),
        pal.secondary,
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.on_hover_text(tooltip)
}

/// Split-view state kept in egui temp data (no app.rs field):
/// proportional scroll sync between the panes, and whether the
/// right rail was collapsed by Split (so it can be restored when
/// leaving Split, without fighting a manual reopen).
#[derive(Clone, Copy, Default, PartialEq)]
enum RailState {
    #[default]
    Untouched,
    CollapsedBySplit,
    UserReopened,
}

#[derive(Clone, Default)]
struct SplitSync {
    src_max: f32,
    rnd_max: f32,
    last_src: f32,
    last_rnd: f32,
    pending_src: Option<f32>,
    pending_rnd: Option<f32>,
    expect_src: Option<f32>,
    expect_rnd: Option<f32>,
    rail: RailState,
}

/// Note outline state (Phase 1), kept in egui temp data.
/// Headings re-parse only when the buffer hash changes.
#[derive(Clone, Default)]
pub struct OutlineState {
    hash: u64,
    entries: Vec<crate::outline::OutlineEntry>,
    open: bool,
    keyboard: bool,
    selected: usize,
    pending: Option<usize>,
    rnd_pos: Vec<(u8, f32)>,
    qa_done: bool,
}

const OUTLINE_ID: &str = "lifeos_outline";
/// Gutter reserved right of the editor for the resting rail.
const OUTLINE_GUTTER: f32 = 48.0;
const OUTLINE_POPOVER_W: f32 = 240.0;

/// Ctrl+Shift+O (main.rs): toggle the outline popover.
pub fn toggle_outline(ctx: &egui::Context) {
    let id = egui::Id::new(OUTLINE_ID);
    let mut st: OutlineState = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    st.open = !st.open;
    st.keyboard = st.open;
    ctx.data_mut(|d| d.insert_temp(id, st));
}

/// Align rendered heading y-positions to outline entries.
/// A hidden leading H1 yields one fewer position: it maps to 0.
fn outline_targets(
    entries: &[crate::outline::OutlineEntry],
    pos: &[(u8, f32)],
) -> Vec<f32> {
    let mut ys: Vec<f32> = pos
        .iter()
        .filter(|(l, _)| *l <= 3)
        .map(|(_, y)| *y)
        .collect();
    if ys.len() + 1 == entries.len() {
        ys.insert(0, 0.0);
    }
    ys.truncate(entries.len());
    while ys.len() < entries.len() {
        ys.push(ys.last().copied().unwrap_or(0.0));
    }
    ys
}


/// Live-preview block editing state (Final Phase 1), egui temp
/// data. `start`/`text` identify the block being edited: the raw
/// Markdown in the text field, spliced back into `body_buf` at
/// `start` on every change so untouched bytes never reformat.
#[derive(Clone, Default)]
struct LiveEditState {
    key: String,
    active: bool,
    start: usize,
    text: String,
    focus_pending: bool,
    cursor_pending: Option<(usize, usize)>,
    editor_rect: Option<Rect>,
    qa_done: bool,
}

const LIVE_EDIT_ID: &str = "lifeos_live_edit";
const LIVE_EDIT_WIDGET: &str = "lifeos_live_block_edit";

enum LiveOutcome {
    None,
    Close,
    Prev,
    Next,
}

impl SutraApp {
    fn live_key(&self) -> String {
        if let Some(rel) = &self.open_note {
            format!("note:{rel}")
        } else if let Some(id) = &self.open_page_id {
            format!("page:{id}")
        } else {
            String::new()
        }
    }

    /// Rendered view, editable: blocks render formatted; click a
    /// block and only that block becomes raw Markdown in a text
    /// field. Checkboxes toggle on click, Ctrl+click opens links,
    /// click below the last block starts a new one. Returns
    /// heading positions for the outline, like
    /// `markdown::render_heading_positions`.
    fn rendered_editable(&mut self, ui: &mut egui::Ui, pal: &Palette) -> Vec<(u8, f32)> {
        let origin = ui.cursor().top();
        let clip = ui.clip_rect();
        let id = egui::Id::new(LIVE_EDIT_ID);
        let mut st: LiveEditState = ui.ctx().data(|d| d.get_temp(id)).unwrap_or_default();
        let key = self.live_key();
        if st.key != key {
            st = LiveEditState {
                key: key.clone(),
                qa_done: st.qa_done,
                ..Default::default()
            };
        }

        // Ranged groups cached by buffer hash: idle frames do
        // not re-parse a long note; typing re-parses (pulldown
        // is fast, and only the edited block's bytes change).
        let groups = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            self.body_buf.hash(&mut h);
            let hash = h.finish();
            let cache_id = egui::Id::new("lifeos_ranged_cache");
            let cached: Option<(u64, std::sync::Arc<Vec<crate::markdown::RangedBlock>>)> =
                ui.ctx().data(|d| d.get_temp(cache_id));
            match cached {
                Some((h2, g)) if h2 == hash => g,
                _ => {
                    let g = std::sync::Arc::new(crate::markdown::parse_ranged(&self.body_buf));
                    ui.ctx()
                        .data_mut(|d| d.insert_temp(cache_id, (hash, g.clone())));
                    g
                }
            }
        };
        // Leading H1 stays hidden (title shows the file name);
        // it is editable in Source.
        let skip = usize::from(groups.first().is_some_and(|g| g.is_leading_h1()));
        let visible = &groups[skip..];

        // QA hook: SUTRA_EDIT_BLOCK=<n> forces visible block n
        // into edit mode (cursor at end) for screenshots.
        if !st.qa_done {
            st.qa_done = true;
            if let Ok(n) = std::env::var("SUTRA_EDIT_BLOCK") {
                if let Ok(n) = n.parse::<usize>() {
                    if let Some(g) = visible.get(n) {
                        st.active = true;
                        st.start = g.range.start;
                        st.text = self.body_buf[g.range.clone()].to_string();
                        let end = st.text.chars().count();
                        st.cursor_pending = Some((end, end));
                        st.focus_pending = true;
                    }
                }
            }
        }

        // Validate against the buffer: Source/Split edits (or a
        // reload) may have changed the block under us. Resync
        // from the group now containing `start`, else close.
        if st.active {
            let slice_ok = self
                .body_buf
                .get(st.start..st.start + st.text.len())
                .is_some_and(|s| s == st.text);
            if !slice_ok {
                match visible
                    .iter()
                    .find(|g| g.range.start <= st.start && st.start <= g.range.end)
                {
                    Some(g) => {
                        st.start = g.range.start;
                        st.text = self.body_buf[g.range.clone()].to_string();
                    }
                    None => st.active = false,
                }
            }
        }

        let (clicked_pos, ctrl) = ui.input(|i| {
            (
                if i.pointer.primary_clicked() {
                    i.pointer.interact_pos()
                } else {
                    None
                },
                i.modifiers.ctrl,
            )
        });

        let mut ctx = crate::markdown::RenderCtx::new();
        let mut group_rects: Vec<(usize, Rect)> = Vec::new(); // visible idx, rect
        let mut pending_toggle: Option<(std::ops::Range<usize>, usize)> = None;
        let mut outcome = LiveOutcome::None;
        let mut editor_rendered = false;
        let edit_end = st.start + st.text.len();
        let (ov_active, ov_start, ov_empty) = (st.active, st.start, st.text.is_empty());
        let overlaps = move |g: &crate::markdown::RangedBlock| {
            ov_active
                && ((g.range.start < edit_end && ov_start < g.range.end)
                    || (ov_empty && g.range.start <= ov_start && ov_start <= g.range.end))
        };

        if visible.is_empty() && !st.active {
            // Empty note: click anywhere and type.
            let (rect, _) = ui.allocate_exact_size(
                egui::vec2(ui.available_width(), tokens::TYPE_BODY.line_height * 4.0),
                Sense::click(),
            );
            ui.painter().text(
                rect.min,
                egui::Align2::LEFT_TOP,
                "Click and start writing…",
                egui::FontId::new(
                    tokens::TYPE_BODY.size,
                    egui::FontFamily::Name("Paragraph-Italic".into()),
                ),
                tokens::color::meta_on_canvas(pal.dark),
            );
            if let Some(pos) = clicked_pos {
                if rect.contains(pos) || clip.contains(pos) {
                    st.active = true;
                    st.start = self.body_buf.len();
                    st.text = String::new();
                    st.cursor_pending = Some((0, 0));
                    st.focus_pending = true;
                }
            }
        }

        let mut prev_last: Option<&crate::markdown::Block> = None;
        for (vi, group) in visible.iter().enumerate() {
            let gap = match group.blocks.first() {
                Some(first) => crate::markdown::block_gap(first, prev_last),
                None => 0.0,
            };
            // Editor for a block that no longer parses as a group
            // (deleted empty, appended at end): insert by order.
            if st.active && !editor_rendered && group.range.start > edit_end {
                ui.add_space(gap);
                let top = ui.cursor().top();
                outcome = self.live_block_editor(ui, pal, &mut st, None);
                editor_rendered = true;
                group_rects.push((vi, Rect::from_min_max(
                    egui::pos2(ui.max_rect().left(), top),
                    egui::pos2(ui.max_rect().right(), ui.cursor().top()),
                )));
                prev_last = group.blocks.last();
                continue;
            }
            ui.add_space(gap);
            let top = ui.cursor().top();
            if overlaps(group) {
                if !editor_rendered {
                    let role = match group.blocks.first() {
                        Some(crate::markdown::Block::Heading(level, _)) => Some(*level),
                        _ => None,
                    };
                    outcome = self.live_block_editor(ui, pal, &mut st, role);
                    editor_rendered = true;
                }
                // Further groups overlapped by the edit range
                // (user typed a blank line splitting the block)
                // are covered by the editor; skip rendering.
            } else {
                crate::markdown::render_group(ui, pal, &group.blocks, &mut ctx);
                for action in ctx.actions.drain(..) {
                    let crate::markdown::MdAction::ToggleTask(ordinal) = action;
                    pending_toggle = Some((group.range.clone(), ordinal));
                }
            }
            let rect = Rect::from_min_max(
                egui::pos2(ui.max_rect().left(), top),
                egui::pos2(ui.max_rect().right(), ui.cursor().top()),
            );
            group_rects.push((vi, rect));
            prev_last = group.blocks.last();
        }
        if st.active && !editor_rendered {
            if prev_last.is_some() {
                ui.add_space(tokens::S3);
            }
            outcome = self.live_block_editor(ui, pal, &mut st, None);
        }

        // Checkbox toggle: rewrite [ ]/[x] in the buffer.
        if let Some((range, ordinal)) = pending_toggle {
            if let Some(raw) = self.body_buf.get(range.clone()) {
                if let Some(new_raw) = crate::liveedit::toggle_task(raw, ordinal) {
                    self.body_buf = crate::liveedit::splice(&self.body_buf, range, &new_raw);
                    self.dirty = true;
                    self.last_edit = Some(Instant::now());
                }
            }
        }

        // Arrow past the block edge: move to the neighbour block.
        match outcome {
            LiveOutcome::Close => {
                st.active = false;
                ui.ctx().memory_mut(|m| m.surrender_focus(egui::Id::new(LIVE_EDIT_WIDGET)));
            }
            LiveOutcome::Prev | LiveOutcome::Next => {
                let groups = crate::markdown::parse_ranged(&self.body_buf);
                let skip = usize::from(groups.first().is_some_and(|g| g.is_leading_h1()));
                let visible = &groups[skip..];
                let target = match outcome {
                    LiveOutcome::Prev => visible
                        .iter()
                        .rev()
                        .find(|g| g.range.end <= st.start && g.range.start < st.start),
                    _ => visible.iter().find(|g| g.range.start >= st.start + st.text.len()),
                };
                match target {
                    Some(g) => {
                        st.start = g.range.start;
                        st.text = self.body_buf[g.range.clone()].to_string();
                        let cur = if matches!(outcome, LiveOutcome::Prev) {
                            st.text.chars().count()
                        } else {
                            0
                        };
                        st.cursor_pending = Some((cur, cur));
                        st.focus_pending = true;
                    }
                    None => st.active = false,
                }
            }
            LiveOutcome::None => {}
        }

        // Click handling (Ctrl+click is for links).
        if let Some(pos) = clicked_pos.filter(|_| !ctrl) {
            let in_editor = st
                .editor_rect
                .is_some_and(|r| r.expand(tokens::S1).contains(pos));
            if !in_editor && clip.contains(pos) {
                let hit = group_rects
                    .iter()
                    .find(|(_, r)| r.contains(pos))
                    .map(|(vi, r)| (*vi, *r));
                match hit {
                    Some((vi, rect)) => {
                        if let Some(g) = visible.get(vi) {
                            let already = st.active && g.range.start == st.start;
                            if !already {
                                // Approximate cursor from click
                                // position: row by line height,
                                // column by x fraction.
                                let rows = (rect.height()
                                    / tokens::TYPE_BODY.line_height)
                                    .max(1.0);
                                let row = ((pos.y - rect.top())
                                    / tokens::TYPE_BODY.line_height)
                                    .floor()
                                    .clamp(0.0, rows - 1.0);
                                let col = if rect.width() > 0.0 {
                                    ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0)
                                } else {
                                    0.0
                                };
                                let raw = &self.body_buf[g.range.clone()];
                                let cur = crate::liveedit::cursor_from_fraction(
                                    raw,
                                    (row + col) / rows,
                                );
                                st.active = true;
                                st.start = g.range.start;
                                st.text = raw.to_string();
                                st.cursor_pending = Some((cur, cur));
                                st.focus_pending = true;
                            }
                        }
                    }
                    None => {
                        // Gap or below the content.
                        let last_bottom = group_rects.last().map(|(_, r)| r.bottom());
                        if last_bottom.is_some_and(|b| pos.y > b) {
                            // Below the last block: new block.
                            if !self.body_buf.is_empty()
                                && !self.body_buf.ends_with("\n\n")
                            {
                                self.body_buf.push_str(if self.body_buf.ends_with('\n') {
                                    "\n"
                                } else {
                                    "\n\n"
                                });
                                self.dirty = true;
                                self.last_edit = Some(Instant::now());
                            }
                            st.active = true;
                            st.start = self.body_buf.len();
                            st.text = String::new();
                            st.cursor_pending = Some((0, 0));
                            st.focus_pending = true;
                        } else if st.active {
                            // Click in a gap: close the editor.
                            st.active = false;
                        }
                    }
                }
            }
        }

        ui.ctx().data_mut(|d| d.insert_temp(id, st));
        ctx.heading_pos
            .into_iter()
            .map(|(l, y)| (l, (y - origin).max(0.0)))
            .collect()
    }

    /// The raw-Markdown field for the block being edited. Same
    /// typography as the rendered block (heading size for
    /// headings, body otherwise), symbols muted. Enter/Tab/
    /// Ctrl+B/Esc/edge-arrows are intercepted; everything else
    /// (undo, copy, paste, selection, IME) is egui's TextEdit.
    fn live_block_editor(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        st: &mut LiveEditState,
        heading_level: Option<u8>,
    ) -> LiveOutcome {
        let widget_id = egui::Id::new(LIVE_EDIT_WIDGET);
        let prev_len = st.text.len();
        let mut outcome = LiveOutcome::None;
        let mut transformed = false;

        // Current selection (char indices) from the widget state.
        let (sel_lo, sel_hi) = egui::text_edit::TextEditState::load(ui.ctx(), widget_id)
            .and_then(|s| s.cursor.char_range())
            .map(|r| {
                (
                    r.primary.index.min(r.secondary.index),
                    r.primary.index.max(r.secondary.index),
                )
            })
            .unwrap_or_else(|| {
                let end = st.text.chars().count();
                (end, end)
            });

        // Intercept keys before the TextEdit sees them.
        let events = ui.input(|i| i.events.clone());
        let mut consume: Vec<egui::Key> = Vec::new();
        for ev in &events {
            let egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } = ev
            else {
                continue;
            };
            match key {
                egui::Key::Escape => {
                    outcome = LiveOutcome::Close;
                    consume.push(*key);
                }
                egui::Key::B if modifiers.ctrl && !modifiers.shift => {
                    let (text, lo, hi) =
                        crate::liveedit::bold_toggle(&st.text, sel_lo, sel_hi);
                    st.text = text;
                    st.cursor_pending = Some((lo, hi));
                    transformed = true;
                    consume.push(*key);
                }
                egui::Key::Tab => {
                    match crate::liveedit::indent_lines(
                        &st.text,
                        sel_lo,
                        sel_hi,
                        modifiers.shift,
                    ) {
                        Some((text, lo, hi)) => {
                            st.text = text;
                            st.cursor_pending = Some((lo, hi));
                        }
                        None if !modifiers.shift => {
                            // Prose line: two spaces at cursor.
                            let (text, lo, hi) = crate::liveedit::insert_spaces(
                                &st.text, sel_lo, sel_hi,
                            );
                            st.text = text;
                            st.cursor_pending = Some((lo, hi));
                        }
                        None => {}
                    }
                    transformed = true;
                    consume.push(*key);
                }
                egui::Key::Enter if !modifiers.ctrl && !modifiers.alt => {
                    if let Some((text, cur)) =
                        crate::liveedit::enter_in_list(&st.text, sel_hi)
                    {
                        st.text = text;
                        st.cursor_pending = Some((cur, cur));
                        transformed = true;
                        consume.push(*key);
                    }
                }
                egui::Key::ArrowLeft | egui::Key::ArrowUp
                    if sel_lo == 0 && sel_hi == 0 && !modifiers.shift =>
                {
                    outcome = LiveOutcome::Prev;
                    consume.push(*key);
                }
                egui::Key::ArrowRight | egui::Key::ArrowDown
                    if sel_lo == sel_hi
                        && sel_hi >= st.text.chars().count()
                        && !modifiers.shift =>
                {
                    outcome = LiveOutcome::Next;
                    consume.push(*key);
                }
                _ => {}
            }
        }
        if !consume.is_empty() {
            ui.input_mut(|i| {
                i.events.retain(|e| {
                    !matches!(e, egui::Event::Key { key, pressed: true, .. } if consume.contains(key))
                });
            });
        }

        let role = match heading_level {
            Some(1) => tokens::TYPE_H1,
            Some(2) => tokens::TYPE_H2,
            Some(_) => tokens::TYPE_H3,
            None => tokens::TYPE_BODY,
        };
        let symbol_color = tokens::color::meta_on_canvas(pal.dark);
        let text_color = pal.text;
        let mut layouter = |ui: &egui::Ui, text: &str, wrap_width: f32| {
            let mut job = egui::text::LayoutJob::default();
            job.wrap.max_width = wrap_width;
            for span in crate::markdown::source_spans(text) {
                let (family, color) = match span.kind {
                    crate::markdown::SpanKind::Symbol => {
                        (egui::FontFamily::Name("Paragraph".into()), symbol_color)
                    }
                    crate::markdown::SpanKind::Heading => {
                        (egui::FontFamily::Name("Title-Bold".into()), text_color)
                    }
                    crate::markdown::SpanKind::Normal => {
                        if heading_level.is_some() {
                            (egui::FontFamily::Name("Title-Bold".into()), text_color)
                        } else {
                            (egui::FontFamily::Name("Paragraph".into()), text_color)
                        }
                    }
                };
                job.append(
                    &text[span.range],
                    0.0,
                    egui::TextFormat {
                        font_id: egui::FontId::new(role.size, family),
                        line_height: Some(role.line_height),
                        color,
                        ..Default::default()
                    },
                );
            }
            if job.sections.is_empty() {
                job.append(
                    "",
                    0.0,
                    egui::TextFormat {
                        font_id: egui::FontId::new(
                            role.size,
                            egui::FontFamily::Name("Paragraph".into()),
                        ),
                        line_height: Some(role.line_height),
                        color: text_color,
                        ..Default::default()
                    },
                );
            }
            ui.fonts(|f| f.layout_job(job))
        };
        let rows = st.text.matches('\n').count() + 1;
        let output = egui::TextEdit::multiline(&mut st.text)
            .id(widget_id)
            .font(egui::FontId::new(
                role.size,
                egui::FontFamily::Name("Paragraph".into()),
            ))
            .layouter(&mut layouter)
            .margin(egui::Margin::ZERO)
            .frame(false)
            .hint_text("Write…")
            .desired_width(f32::INFINITY)
            .desired_rows(rows)
            .show(ui);
        st.editor_rect = Some(output.response.rect);
        if st.focus_pending {
            output.response.request_focus();
            st.focus_pending = false;
        }
        if let Some((lo, hi)) = st.cursor_pending.take() {
            let mut state = output.state.clone();
            state.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                egui::text::CCursor::new(lo),
                egui::text::CCursor::new(hi),
            )));
            state.store(ui.ctx(), widget_id);
        }
        if transformed || output.response.changed() {
            // Splice only this block's range back into the buffer.
            self.body_buf = crate::liveedit::splice(
                &self.body_buf,
                st.start..st.start + prev_len,
                &st.text.clone(),
            );
            self.dirty = true;
            self.last_edit = Some(Instant::now());
        }
        outcome
    }
}

impl SutraApp {
    pub fn show_centre(&mut self, ctx: &egui::Context) {
        let pal = self.pal();
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(pal.workspace))
            .show(ctx, |ui| {
                if let Some(err) = &self.db_error {
                    ui.add_space(16.0);
                    ui.heading("Database problem");
                    ui.label(err.clone());
                    ui.label("Your data has not been touched. Fix the problem and restart LifeOS.");
                    return;
                }

                // Tab strip: full-bleed edge to edge, no negative
                // space. Content below gets comfortable left/right
                // negative space instead.
                self.tab_strip(ui);

                // ---- active view ----
                // Centre margin (Settings slider, default 44 px);
                // the tab strip above stays full-bleed.
                egui::Frame::none()
                    .inner_margin(egui::Margin::symmetric(self.centre_margin, 0.0))
                    .show(ui, |ui| match self.active_view() {
                        TabView::Home => self.home_view(ui),
                        TabView::Page(_) => self.page_view(ui),
                        TabView::Note(_) => self.note_view(ui),
                        TabView::Tasks => self.tasks_view(ui),
                        TabView::Board => self.board_view(ui),
                        TabView::Calendar => {
                            self.calendar_view(ui);
                        }
                    });
            });
    }

    fn tab_label_icon(&self, tab: &TabView) -> (Icon, String) {
        match tab {
            TabView::Home => (Icon::Home, "Home".to_string()),
            TabView::Calendar => (Icon::Calendar, "Calendar".to_string()),
            TabView::Tasks => (Icon::Tasks, "Tasks".to_string()),
            TabView::Board => (Icon::Board, "Board".to_string()),
            TabView::Page(id) => (Icon::Page, self.page_title(id)),
            TabView::Note(rel) => (
                Icon::Page,
                rel.rsplit('/')
                    .next()
                    .unwrap_or(rel)
                    .trim_end_matches(".md")
                    .to_string(),
            ),
        }
    }

    /// Tab strip across the top of the centre: icon + short label per
    /// open tab, kept simple — the active tab gets a bottom border
    /// only, inactive tabs have no style at all (muted text, hover
    /// brightens). Small × to close (Home stays). Opening something
    /// already open focuses its tab — that logic lives in app.rs.
    fn tab_strip(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal();
        let mut activate: Option<usize> = None;
        let mut close: Option<usize> = None;
        ui.add_space(8.0);
        egui::ScrollArea::horizontal()
            .id_salt("tab_strip")
            .max_height(36.0)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 18.0;
                    ui.add_space(16.0);
                    for (i, tab) in self.tabs.clone().iter().enumerate() {
                        let (icon, label) = self.tab_label_icon(tab);
                        let active = i == self.active_tab;
                        let closable = *tab != TabView::Home;
                        let font = FontId::proportional(12.5);
                        let text_w = ui
                            .fonts(|f| {
                                f.layout_no_wrap(label.clone(), font.clone(), pal.text)
                                    .size()
                                    .x
                            })
                            .min(130.0);
                        let tab_w = 22.0 + text_w + if closable { 24.0 } else { 0.0 };
                        let (rect, resp) =
                            ui.allocate_exact_size(egui::vec2(tab_w, 32.0), Sense::click());
                        // Simple tabs: no fill, no neumorphism.
                        // Active = 2 px cream bottom border only;
                        // inactive = plain muted text/icon.
                        if active {
                            ui.painter().hline(
                                rect.left()..=rect.right(),
                                rect.bottom() - 1.0,
                                Stroke::new(2.0, pal.text),
                            );
                        }
                        let color = if active || resp.hovered() { pal.text } else { pal.muted };
                        let icon_rect = Rect::from_min_size(
                            rect.min + egui::vec2(0.0, 9.0),
                            egui::vec2(crate::icons::ICON_SM, crate::icons::ICON_SM),
                        );
                        crate::icons::paint(ui.painter(), icon, icon_rect, color);
                        // Truncated label (layout job, one row).
                        let mut job = egui::text::LayoutJob::default();
                        job.append(
                            &label,
                            0.0,
                            egui::TextFormat {
                                font_id: font,
                                color,
                                ..Default::default()
                            },
                        );
                        job.wrap.max_width = text_w;
                        job.wrap.max_rows = 1;
                        let galley = ui.fonts(|f| f.layout_job(job));
                        ui.painter()
                            .galley(rect.min + egui::vec2(22.0, 9.0), galley, color);
                        let close_rect = Rect::from_min_size(
                            egui::pos2(rect.right() - 20.0, rect.top() + 6.0),
                            egui::vec2(20.0, 20.0),
                        );
                        if closable && (active || resp.hovered()) {
                            crate::icons::paint(
                                ui.painter(),
                                Icon::X,
                                Rect::from_center_size(
                                    close_rect.center(),
                                    egui::vec2(crate::icons::ICON_SM, crate::icons::ICON_SM),
                                ),
                                pal.muted,
                            );
                        }
                        if resp.clicked() {
                            let on_close = closable
                                && resp
                                    .interact_pointer_pos()
                                    .is_some_and(|pos| close_rect.expand(2.0).contains(pos));
                            if on_close {
                                close = Some(i);
                            } else if !active {
                                activate = Some(i);
                            }
                        }
                        resp.on_hover_text(&label);
                    }
                });
            });
        ui.add_space(8.0);
        if let Some(i) = close {
            self.close_tab(i);
        } else if let Some(i) = activate {
            self.activate_tab(i);
            self.layout_dirty = true;
        }
    }

    /// One editor scroll pane: 16px between text and scrollbar,
    /// 24px bottom padding (skill §3). `offset` is a one-shot
    /// scroll position (split sync); passing it every frame would
    /// fight the user's own scrolling, so callers pass it only
    /// when the other pane moved. Returns (offset, max offset).
    fn editor_scroll(
        ui: &mut egui::Ui,
        id: &str,
        offset: Option<f32>,
        body: impl FnOnce(&mut egui::Ui),
    ) -> (f32, f32) {
        let mut area = egui::ScrollArea::vertical()
            .id_salt(id)
            .auto_shrink([false, false]);
        if let Some(o) = offset {
            area = area.vertical_scroll_offset(o);
        }
        let out = area.show(ui, |ui| {
            egui::Frame::none()
                .inner_margin(egui::Margin {
                    left: 0.0,
                    right: tokens::S4,
                    top: 0.0,
                    bottom: 0.0,
                })
                .show(ui, |ui| {
                    body(ui);
                    ui.add_space(tokens::S6);
                });
        });
        let max = (out.content_size.y - out.inner_rect.height()).max(0.0);
        (out.state.offset.y, max)
    }

    /// Editor body in the chosen view. Source and Split edit the
    /// same buffer; Split shows rendered live on the right. The
    /// reading column is capped at 680px (skill §3) whatever the
    /// Settings slider says above that.
    fn editor_body(&mut self, ui: &mut egui::Ui, mode: EditorMode) {
        let pal = self.pal();
        let avail_h = ui.available_height();
        let sync_id = egui::Id::new("lifeos_split_sync");
        let mut sync: SplitSync = ui
            .ctx()
            .data(|d| d.get_temp::<SplitSync>(sync_id))
            .unwrap_or_default();

        // Right rail: collapse it while Split cannot give each
        // pane 360px of text; restore it when leaving Split. A
        // manual reopen during Split is respected until the mode
        // changes. (The rail is drawn before the centre, so the
        // collapse lands next frame.)
        if mode != EditorMode::Split {
            if sync.rail == RailState::CollapsedBySplit && !self.right_open {
                self.right_open = true;
            }
            sync.rail = RailState::Untouched;
        } else {
            let needed = 2.0 * (SPLIT_PANE_MIN + tokens::S4) + tokens::S6;
            if ui.available_width() < needed {
                match sync.rail {
                    RailState::Untouched if self.right_open => {
                        self.right_open = false;
                        sync.rail = RailState::CollapsedBySplit;
                        ui.ctx().request_repaint();
                    }
                    RailState::CollapsedBySplit if self.right_open => {
                        sync.rail = RailState::UserReopened;
                    }
                    _ => {}
                }
            }
        }

        // ---- note outline (Phase 1) ----
        let outline_id = egui::Id::new(OUTLINE_ID);
        let mut outline: OutlineState =
            ui.ctx().data(|d| d.get_temp(outline_id)).unwrap_or_default();
        {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            self.body_buf.hash(&mut h);
            let hash = h.finish();
            if hash != outline.hash {
                outline.hash = hash;
                outline.entries = crate::outline::parse_outline(&self.body_buf);
                outline.selected = outline
                    .selected
                    .min(outline.entries.len().saturating_sub(1));
            }
        }
        if !outline.qa_done {
            outline.qa_done = true;
            // QA hook: SUTRA_OUTLINE=open forces the popover.
            if std::env::var("SUTRA_OUTLINE").as_deref() == Ok("open") {
                outline.open = true;
                outline.keyboard = true;
            }
        }
        let has_outline = outline.entries.len() >= 2;
        if !has_outline {
            outline.open = false;
        }
        // Keyboard: arrows move, Enter jumps, Esc closes. Keys are
        // consumed before the editor widgets see them.
        if outline.open && has_outline {
            let (down, up, enter, esc) = ui.ctx().input_mut(|i| {
                (
                    i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                    i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
                    i.consume_key(egui::Modifiers::NONE, egui::Key::Enter),
                    i.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
                )
            });
            if down {
                outline.selected =
                    (outline.selected + 1).min(outline.entries.len() - 1);
            }
            if up {
                outline.selected = outline.selected.saturating_sub(1);
            }
            if enter {
                outline.pending = Some(outline.selected);
                outline.open = false;
            }
            if esc {
                outline.open = false;
            }
        }
        // Gutter: reserve a rail right of the editor when it fits
        // without squeezing the text (Split needs 360px panes);
        // otherwise a single outline button is shown instead.
        let editor_rect = ui.available_rect_before_wrap();
        let gutter_fits = has_outline
            && match mode {
                EditorMode::Split => {
                    editor_rect.width() >= 2.0 * SPLIT_PANE_MIN + tokens::S6 + OUTLINE_GUTTER
                }
                _ => editor_rect.width() >= 520.0,
            };
        if gutter_fits {
            ui.set_max_width(editor_rect.width() - OUTLINE_GUTTER);
        }
        // Pending jump targets (one-shot scroll offsets).
        let rnd_targets = outline_targets(&outline.entries, &outline.rnd_pos);
        let (mut pending_rnd, mut pending_src) = (None, None);
        if let Some(idx) = outline.pending.take() {
            if let Some(entry) = outline.entries.get(idx) {
                pending_rnd = rnd_targets.get(idx).copied();
                pending_src = Some(entry.line as f32 * tokens::TYPE_SOURCE.line_height);
            }
        }
        let mut cap_off = 0.0f32;
        let mut cap_pos: Vec<(u8, f32)> = Vec::new();

        match mode {
            EditorMode::Rendered => {
                let (off, _max) = Self::editor_scroll(ui, "editor_scroll", pending_rnd, |ui| {
                    cap_pos = self.rendered_editable(ui, &pal);
                });
                cap_off = off;
            }
            EditorMode::Source => {
                let (off, _max) = Self::editor_scroll(ui, "editor_scroll", pending_src, |ui| {
                    self.source_edit(ui, avail_h);
                });
                cap_off = off;
            }
            EditorMode::Split => {
                // 24px gutter with a hairline; each pane reserves
                // its own 16px before its scrollbar.
                let pane_w = ((ui.available_width() - tokens::S6) / 2.0).max(0.0);
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    let pending_src = pending_src.or_else(|| sync.pending_src.take());
                    let (src_off, src_max) = ui
                        .allocate_ui_with_layout(
                            egui::vec2(pane_w, avail_h),
                            egui::Layout::top_down(egui::Align::LEFT),
                            |ui| {
                                Self::editor_scroll(
                                    ui,
                                    "editor_scroll_src",
                                    pending_src,
                                    |ui| self.source_edit(ui, avail_h),
                                )
                            },
                        )
                        .inner;
                    sync.src_max = src_max;
                    // Proportional sync: source moved -> preview
                    // follows to the same fraction of its scroll
                    // range. An offset we applied ourselves
                    // (expect_*) does not bounce back.
                    if (src_off - sync.last_src).abs() > 0.5 {
                        let applied = sync
                            .expect_src
                            .is_some_and(|e| (e - src_off).abs() <= 2.0);
                        sync.expect_src = None;
                        if !applied && src_max > 0.0 {
                            let target = src_off / src_max * sync.rnd_max;
                            sync.pending_rnd = Some(target);
                            sync.expect_rnd = Some(target);
                        }
                    }
                    sync.last_src = src_off;

                    let (div, _) = ui
                        .allocate_exact_size(egui::vec2(tokens::S6, avail_h), Sense::hover());
                    ui.painter().vline(
                        div.center().x,
                        div.top()..=div.bottom(),
                        Stroke::new(1.0, pal.border),
                    );

                    let pending_rnd = pending_rnd.or_else(|| sync.pending_rnd.take());
                    let (rnd_off, rnd_max) = ui
                        .allocate_ui_with_layout(
                            egui::vec2(pane_w, avail_h),
                            egui::Layout::top_down(egui::Align::LEFT),
                            |ui| {
                                Self::editor_scroll(
                                    ui,
                                    "editor_scroll_rnd",
                                    pending_rnd,
                                    |ui| {
                                        cap_pos = self.rendered_editable(ui, &pal);
                                    },
                                )
                            },
                        )
                        .inner;
                    sync.rnd_max = rnd_max;
                    if (rnd_off - sync.last_rnd).abs() > 0.5 {
                        let applied = sync
                            .expect_rnd
                            .is_some_and(|e| (e - rnd_off).abs() <= 2.0);
                        sync.expect_rnd = None;
                        if !applied && rnd_max > 0.0 {
                            let target = rnd_off / rnd_max * sync.src_max;
                            sync.pending_src = Some(target);
                            sync.expect_src = Some(target);
                        }
                    }
                    sync.last_rnd = rnd_off;
                    cap_off = rnd_off;
                });
            }
        }
        if !cap_pos.is_empty() {
            outline.rnd_pos = cap_pos;
        }
        if has_outline {
            self.outline_ui(ui, &pal, mode, editor_rect, gutter_fits, cap_off, &mut outline);
        }
        ui.ctx().data_mut(|d| d.insert_temp(outline_id, outline));
        ui.ctx().data_mut(|d| d.insert_temp(sync_id, sync));
    }

    /// Resting rail (or fallback button) + popover for the note
    /// outline. The rail sits in its own gutter right of the
    /// editor, vertically centred; it never covers text or the
    /// scrollbar. Hover or Ctrl+Shift+O opens the popover.
    #[allow(clippy::too_many_arguments)]
    fn outline_ui(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        mode: EditorMode,
        editor_rect: Rect,
        gutter_fits: bool,
        scroll_off: f32,
        outline: &mut OutlineState,
    ) {
        let entries = outline.entries.clone();
        // Current section from scroll position.
        let targets = outline_targets(&entries, &outline.rnd_pos);
        let current = entries
            .iter()
            .enumerate()
            .rposition(|(i, e)| {
                let y = match mode {
                    EditorMode::Source => e.line as f32 * tokens::TYPE_SOURCE.line_height,
                    _ => targets.get(i).copied().unwrap_or(0.0),
                };
                y <= scroll_off + tokens::S3
            })
            .unwrap_or(0);

        // Anchor geometry: rail in the gutter, else a button at
        // the editor's top-right (left of the scrollbar reserve).
        let (anchor, rail_rect) = if gutter_fits {
            let rail = Rect::from_min_size(
                egui::pos2(editor_rect.right() - OUTLINE_GUTTER, editor_rect.top()),
                egui::vec2(OUTLINE_GUTTER, editor_rect.height()),
            );
            (rail, Some(rail))
        } else {
            let btn = Rect::from_min_size(
                egui::pos2(
                    editor_rect.right() - tokens::S4 - tokens::HIT_MIN,
                    editor_rect.top() + tokens::S2,
                ),
                egui::vec2(tokens::HIT_MIN, tokens::HIT_MIN),
            );
            (btn, None)
        };
        let anchor_resp = ui.interact(
            anchor,
            egui::Id::new("lifeos_outline_anchor"),
            Sense::click(),
        );
        if let Some(rail) = rail_rect {
            // Resting lines: longer for higher levels, current
            // section brighter. Pitch compresses for long notes.
            let n = entries.len() as f32;
            let pitch = (editor_rect.height() * 0.6 / n).clamp(4.0, 12.0);
            let total_h = pitch * n;
            let y0 = rail.center().y - total_h / 2.0;
            for (i, e) in entries.iter().enumerate() {
                let w = match e.level {
                    1 => tokens::S6,
                    2 => tokens::S4,
                    _ => tokens::S3,
                };
                let y = y0 + pitch * i as f32 + pitch / 2.0;
                let color = if i == current {
                    pal.text
                } else if anchor_resp.hovered() || outline.open {
                    pal.secondary
                } else {
                    tokens::color::meta_on_canvas(pal.dark)
                };
                ui.painter().hline(
                    (rail.right() - tokens::S2 - w)..=(rail.right() - tokens::S2),
                    y,
                    Stroke::new(2.0, color),
                );
            }
            if anchor_resp.hovered() && !outline.open {
                outline.open = true;
                outline.keyboard = false;
                outline.selected = current;
            }
            if anchor_resp.clicked() {
                if let Some(pos) = anchor_resp.interact_pointer_pos() {
                    let idx = ((pos.y - y0) / pitch).floor() as i32;
                    if idx >= 0 && (idx as usize) < entries.len() {
                        outline.pending = Some(idx as usize);
                        outline.open = false;
                    }
                }
            }
        } else {
            // Fallback button: three outline lines, level widths.
            if anchor_resp.hovered() || outline.open {
                ui.painter()
                    .rect_filled(anchor, tokens::RADIUS_CONTROL, pal.hover);
            }
            for (i, w) in [tokens::S4, tokens::S3, tokens::S2].iter().enumerate() {
                let y = anchor.center().y + (i as f32 - 1.0) * 6.0;
                ui.painter().hline(
                    (anchor.center().x - tokens::S2)..=(anchor.center().x - tokens::S2 + w),
                    y,
                    Stroke::new(2.0, pal.secondary),
                );
            }
            if anchor_resp.clicked() {
                outline.open = !outline.open;
                outline.keyboard = outline.open;
                outline.selected = current;
            }
        }
        anchor_resp.on_hover_text("Outline (Ctrl+Shift+O)");

        if !outline.open {
            return;
        }
        // Popover: level-2 elevation, left of the anchor.
        let screen = ui.ctx().screen_rect();
        let pop_h = (entries.len() as f32 * tokens::ROW_H + 2.0 * tokens::S4)
            .min(screen.height() * 0.7);
        let pop_pos = if gutter_fits {
            egui::pos2(
                (anchor.left() - OUTLINE_POPOVER_W - tokens::S2).max(screen.left() + tokens::S2),
                (anchor.center().y - pop_h / 2.0)
                    .clamp(screen.top() + tokens::S2, screen.bottom() - pop_h - tokens::S2),
            )
        } else {
            egui::pos2(
                (anchor.right() - OUTLINE_POPOVER_W).max(screen.left() + tokens::S2),
                anchor.bottom() + tokens::S2,
            )
        };
        let mut jump: Option<usize> = None;
        let mut hovered_row: Option<usize> = None;
        let area = egui::Area::new(egui::Id::new("lifeos_outline_popover"))
            .order(egui::Order::Foreground)
            .fixed_pos(pop_pos)
            .show(ui.ctx(), |ui| {
                egui::Frame::none()
                    .fill(pal.elevated)
                    .stroke(Stroke::new(1.0, pal.border))
                    .rounding(tokens::RADIUS_CARD)
                    .shadow(egui::epaint::Shadow {
                        offset: egui::vec2(0.0, 6.0),
                        blur: 18.0,
                        spread: 0.0,
                        color: egui::Color32::from_black_alpha(90),
                    })
                    .inner_margin(egui::Margin::same(tokens::S4))
                    .show(ui, |ui| {
                        ui.set_width(OUTLINE_POPOVER_W - 2.0 * tokens::S4);
                        egui::ScrollArea::vertical()
                            .max_height(pop_h - 2.0 * tokens::S4)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                for (i, e) in entries.iter().enumerate() {
                                    let indent = tokens::S3 * (e.level - 1) as f32;
                                    let (rect, resp) = ui.allocate_exact_size(
                                        egui::vec2(ui.available_width(), tokens::ROW_H),
                                        Sense::click(),
                                    );
                                    let selected = i == outline.selected;
                                    if selected || resp.hovered() {
                                        ui.painter().rect_filled(
                                            rect,
                                            tokens::RADIUS_CONTROL,
                                            pal.hover,
                                        );
                                    }
                                    let color = if i == current || selected {
                                        pal.text
                                    } else {
                                        pal.secondary
                                    };
                                    let mut job = egui::text::LayoutJob::default();
                                    job.append(
                                        &e.text,
                                        0.0,
                                        egui::TextFormat {
                                            font_id: tokens::TYPE_UI.font_id(),
                                            line_height: Some(tokens::TYPE_UI.line_height),
                                            color,
                                            ..Default::default()
                                        },
                                    );
                                    job.wrap.max_width =
                                        (rect.width() - indent - tokens::S2).max(40.0);
                                    job.wrap.max_rows = 1;
                                    let galley = ui.fonts(|f| f.layout_job(job));
                                    ui.painter().galley(
                                        egui::pos2(
                                            rect.left() + indent,
                                            rect.center().y - galley.size().y / 2.0,
                                        ),
                                        galley,
                                        color,
                                    );
                                    if resp.hovered() {
                                        hovered_row = Some(i);
                                        outline.selected = i;
                                        ui.ctx()
                                            .set_cursor_icon(egui::CursorIcon::PointingHand);
                                    }
                                    if resp.clicked() {
                                        jump = Some(i);
                                    }
                                    resp.on_hover_text(&e.text);
                                    // Preview: first lines under the
                                    // hovered/selected heading.
                                    if (hovered_row == Some(i)
                                        || (hovered_row.is_none() && selected))
                                        && !e.preview.is_empty()
                                    {
                                        for line in &e.preview {
                                            // Explicit line height +
                                            // wrap width: plain labels
                                            // overlapped wrapped lines.
                                            let shown: String =
                                                line.chars().take(110).collect();
                                            let mut job = egui::text::LayoutJob::default();
                                            job.append(
                                                &shown,
                                                0.0,
                                                egui::TextFormat {
                                                    font_id: tokens::TYPE_CAPTION.font_id(),
                                                    // UI line height: caption
                                                    // leading read cramped
                                                    // in the popover preview.
                                                    line_height: Some(
                                                        tokens::TYPE_UI.line_height,
                                                    ),
                                                    color: pal.secondary,
                                                    ..Default::default()
                                                },
                                            );
                                            job.wrap.max_width = (ui.available_width()
                                                - indent
                                                - tokens::S2)
                                                .max(40.0);
                                            job.wrap.max_rows = 3;
                                            let galley = ui.fonts(|f| f.layout_job(job));
                                            let (rect, _) = ui.allocate_exact_size(
                                                egui::vec2(
                                                    ui.available_width(),
                                                    galley.size().y,
                                                ),
                                                Sense::hover(),
                                            );
                                            ui.painter().galley(
                                                egui::pos2(rect.left() + indent, rect.top()),
                                                galley,
                                                pal.secondary,
                                            );
                                        }
                                        ui.add_space(tokens::S1);
                                    }
                                }
                            });
                    });
            });
        if let Some(idx) = jump {
            outline.pending = Some(idx);
            outline.open = false;
            return;
        }
        // Hover-opened popovers close when the pointer leaves the
        // anchor + popover union; keyboard-opened stay until
        // Esc / Enter / Ctrl+Shift+O.
        if !outline.keyboard {
            let zone = anchor.union(area.response.rect);
            if !ui.rect_contains_pointer(zone) {
                outline.open = false;
            }
        }
    }

    /// Source editor: 14/22 mono (TYPE_SOURCE on every run via
    /// the layouter), zero margin so the text shares the title's
    /// left edge, Markdown symbols muted and heading lines bold.
    /// The layouter only styles spans of the same buffer text, so
    /// editing, autosave and conflict handling are unchanged.
    fn source_edit(&mut self, ui: &mut egui::Ui, avail_h: f32) {
        let pal = self.pal();
        let symbol_color = tokens::color::meta_on_canvas(pal.dark);
        let text_color = pal.text;
        let mut layouter = |ui: &egui::Ui, text: &str, wrap_width: f32| {
            let mut job = egui::text::LayoutJob::default();
            job.wrap.max_width = wrap_width;
            for span in crate::markdown::source_spans(text) {
                let format = match span.kind {
                    crate::markdown::SpanKind::Normal => egui::TextFormat {
                        font_id: tokens::TYPE_SOURCE.mono_id(),
                        line_height: Some(tokens::TYPE_SOURCE.line_height),
                        color: text_color,
                        ..Default::default()
                    },
                    crate::markdown::SpanKind::Symbol => egui::TextFormat {
                        font_id: tokens::TYPE_SOURCE.mono_id(),
                        line_height: Some(tokens::TYPE_SOURCE.line_height),
                        color: symbol_color,
                        ..Default::default()
                    },
                    // No bold mono face is bundled; the Title
                    // bold face at source size carries headings.
                    crate::markdown::SpanKind::Heading => egui::TextFormat {
                        font_id: egui::FontId::new(
                            tokens::TYPE_SOURCE.size,
                            egui::FontFamily::Name("Title-Bold".into()),
                        ),
                        line_height: Some(tokens::TYPE_SOURCE.line_height),
                        color: text_color,
                        ..Default::default()
                    },
                };
                job.append(&text[span.range], 0.0, format);
            }
            if job.sections.is_empty() {
                job.append(
                    "",
                    0.0,
                    egui::TextFormat {
                        font_id: tokens::TYPE_SOURCE.mono_id(),
                        line_height: Some(tokens::TYPE_SOURCE.line_height),
                        color: text_color,
                        ..Default::default()
                    },
                );
            }
            ui.fonts(|f| f.layout_job(job))
        };
        let rows = ((avail_h - tokens::S6) / tokens::TYPE_SOURCE.line_height)
            .ceil()
            .max(1.0) as usize;
        let resp = ui.add(
            egui::TextEdit::multiline(&mut self.body_buf)
                .font(tokens::TYPE_SOURCE.mono_id())
                .layouter(&mut layouter)
                .margin(egui::Margin::ZERO)
                .frame(false)
                .hint_text("Start writing…")
                .desired_width(f32::INFINITY)
                .desired_rows(rows),
        );
        if resp.changed() {
            self.dirty = true;
            self.last_edit = Some(Instant::now());
        }
    }

    /// Canvas width for the editor: reading column capped at
    /// 680px plus 16px before the scrollbar; Split doubles the
    /// pane and adds the 24px gutter.
    fn editor_canvas_w(&self, mode: EditorMode) -> f32 {
        let col = self.editor_width.min(NOTE_COL_MAX) + tokens::S4;
        match mode {
            EditorMode::Split => col * 2.0 + tokens::S6,
            _ => col,
        }
    }
    fn home_view(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal();
        let today = today_ad();
        let today_iso = format!("{}-{:02}-{:02}", today.year, today.month, today.day);
        // Collect first; actions apply after the scroll closure.
        let notes_n = self.pages.len() + count_vault_notes(&self.vault_tree);
        let open_n = self.tasks.iter().filter(|t| t.status != "done").count();
        let events_today: Vec<String> = self
            .events
            .iter()
            .filter(|e| e.start_date == today_iso)
            .map(|e| e.title.clone())
            .collect();
        let mut overdue: Vec<(String, String, Option<String>)> = self
            .tasks
            .iter()
            .filter(|t| {
                task_group(t.status == "done", t.due_date.as_deref(), &today_iso)
                    == TaskGroup::Overdue
            })
            .map(|t| (t.id.clone(), t.title.clone(), t.due_date.clone()))
            .collect();
        overdue.sort_by(|a, b| a.2.cmp(&b.2).then(a.1.cmp(&b.1)));
        let overdue_total = overdue.len();
        overdue.truncate(5);
        let mut due_today: Vec<(String, String, bool, Option<String>)> = self
            .tasks
            .iter()
            .filter(|t| t.due_date.as_deref() == Some(today_iso.as_str()))
            .map(|t| {
                (
                    t.id.clone(),
                    t.title.clone(),
                    t.status == "done",
                    t.due_date.clone(),
                )
            })
            .collect();
        due_today.sort_by(|a, b| a.2.cmp(&b.2).then(a.1.cmp(&b.1)));
        let recents: Vec<(String, String)> = self
            .recents
            .iter()
            .map(|id| (id.clone(), self.page_title(id)))
            .collect();

        #[derive(PartialEq)]
        enum Act {
            None,
            SearchNotes,
            Tasks,
            Calendar,
            NewNote,
            OpenPage(String),
        }
        let mut act = Act::None;
        let mut toggles: Vec<(String, bool)> = Vec::new();

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Frame::none()
                    .inner_margin(egui::Margin {
                        left: 0.0,
                        right: tokens::S4,
                        top: 0.0,
                        bottom: 0.0,
                    })
                    .show(ui, |ui| {
                        components::canvas(ui, LIST_COL_W, |ui| {
                            ui.add_space(tokens::S4);
                            page_title(ui, &pal, "My Workspace", ui.available_width());
                            ui.add_space(tokens::S1);
                            ui.label(
                                RichText::new("Your notes, projects and work")
                                    .size(tokens::TYPE_UI.size)
                                    .color(pal.secondary),
                            );
                            ui.add_space(tokens::S4);
                            let bs = ad_to_bs(today).ok();
                            ui.label(
                                RichText::new(format!(
                                    "Today · {} · AD {}-{:02}-{:02}",
                                    bs.map(format_bs_en).unwrap_or_default(),
                                    today.year,
                                    today.month,
                                    today.day
                                ))
                                .size(tokens::TYPE_UI.size)
                                .color(pal.secondary),
                            );
                            ui.add_space(tokens::S6);
                            // Clickable stats; the event tile counts
                            // today's events and says so.
                            let tile_w =
                                (ui.available_width() - 2.0 * tokens::S3) / 3.0;
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = tokens::S3;
                                if stat_tile(
                                    ui,
                                    &pal,
                                    tile_w,
                                    &notes_n.to_string(),
                                    &plural(notes_n, "Note", "Notes"),
                                    "Search notes (Ctrl+K)",
                                )
                                .clicked()
                                {
                                    act = Act::SearchNotes;
                                }
                                if stat_tile(
                                    ui,
                                    &pal,
                                    tile_w,
                                    &open_n.to_string(),
                                    &plural(open_n, "Open task", "Open tasks"),
                                    "Open Tasks",
                                )
                                .clicked()
                                {
                                    act = Act::Tasks;
                                }
                                if stat_tile(
                                    ui,
                                    &pal,
                                    tile_w,
                                    &events_today.len().to_string(),
                                    &plural(
                                        events_today.len(),
                                        "Event today",
                                        "Events today",
                                    ),
                                    "Open Calendar",
                                )
                                .clicked()
                                {
                                    act = Act::Calendar;
                                }
                            });

                            // Overdue first: it is the work that
                            // needs attention, and "nothing
                            // scheduled" must never hide it.
                            if overdue_total > 0 {
                                ui.add_space(tokens::S6);
                                group_header(ui, &pal, "Overdue", overdue_total);
                                for (id, title, due) in &overdue {
                                    let meta = due.as_deref().and_then(due_label);
                                    if let Some(new_done) = components::task_row_due(
                                        ui,
                                        &pal,
                                        title,
                                        false,
                                        meta.as_deref(),
                                        due_state(false, due.as_deref(), &today_iso),
                                    ) {
                                        toggles.push((id.clone(), new_done));
                                    }
                                }
                                if overdue_total > overdue.len() {
                                    let label = format!(
                                        "+{} more overdue",
                                        overdue_total - overdue.len()
                                    );
                                    let (rect, resp) = ui.allocate_exact_size(
                                        egui::vec2(ui.available_width(), tokens::ROW_H),
                                        Sense::click(),
                                    );
                                    if resp.hovered() {
                                        ui.painter().rect_filled(
                                            rect,
                                            tokens::RADIUS_CONTROL,
                                            pal.hover,
                                        );
                                        ui.ctx().set_cursor_icon(
                                            egui::CursorIcon::PointingHand,
                                        );
                                    }
                                    ui.painter().text(
                                        egui::pos2(
                                            rect.left() + tokens::S2 + 16.0 + tokens::S2,
                                            rect.center().y,
                                        ),
                                        egui::Align2::LEFT_CENTER,
                                        label,
                                        tokens::TYPE_UI.font_id(),
                                        pal.secondary,
                                    );
                                    if resp.clicked() {
                                        act = Act::Tasks;
                                    }
                                }
                            }

                            ui.add_space(tokens::S6);
                            group_header(
                                ui,
                                &pal,
                                "Today",
                                due_today.len() + events_today.len(),
                            );
                            for (id, title, done, due) in &due_today {
                                let meta = due.as_deref().and_then(due_label);
                                if let Some(new_done) = components::task_row_due(
                                    ui,
                                    &pal,
                                    title,
                                    *done,
                                    meta.as_deref(),
                                    due_state(*done, due.as_deref(), &today_iso),
                                ) {
                                    toggles.push((id.clone(), new_done));
                                }
                            }
                            for title in &events_today {
                                let (rect, _) = ui.allocate_exact_size(
                                    egui::vec2(ui.available_width(), tokens::ROW_H),
                                    Sense::hover(),
                                );
                                ui.painter().circle_filled(
                                    egui::pos2(
                                        rect.left() + tokens::S2 + 8.0,
                                        rect.center().y,
                                    ),
                                    tokens::S1,
                                    pal.accent,
                                );
                                ui.painter().text(
                                    egui::pos2(
                                        rect.left() + tokens::S2 + 16.0 + tokens::S2,
                                        rect.center().y,
                                    ),
                                    egui::Align2::LEFT_CENTER,
                                    title,
                                    tokens::TYPE_UI.font_id(),
                                    pal.text,
                                );
                            }
                            if due_today.is_empty() && events_today.is_empty() {
                                ui.horizontal(|ui| {
                                    ui.add_space(tokens::S2);
                                    ui.label(
                                        RichText::new("Nothing scheduled for today.")
                                            .size(tokens::TYPE_UI.size)
                                            .color(pal.secondary),
                                    );
                                });
                            }

                            ui.add_space(tokens::S6);
                            group_header(ui, &pal, "Recently opened", recents.len());
                            if recents.is_empty() {
                                ui.horizontal(|ui| {
                                    ui.add_space(tokens::S2);
                                    ui.label(
                                        RichText::new(
                                            "Notes you open will appear here.",
                                        )
                                        .size(tokens::TYPE_UI.size)
                                        .color(pal.secondary),
                                    );
                                });
                            }
                            for (id, title) in &recents {
                                if components::nav_row(ui, &pal, Icon::Page, title, false)
                                    .clicked()
                                {
                                    act = Act::OpenPage(id.clone());
                                }
                            }

                            ui.add_space(tokens::S6);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = tokens::S2;
                                if components::primary_button(ui, &pal, "New note")
                                    .clicked()
                                {
                                    act = Act::NewNote;
                                }
                                if components::secondary_button(ui, &pal, "Open tasks")
                                    .clicked()
                                {
                                    act = Act::Tasks;
                                }
                            });
                            ui.add_space(tokens::S6);
                        });
                    });
            });

        for (id, done) in toggles {
            self.toggle_task(&id, done);
        }
        match act {
            Act::None => {}
            Act::SearchNotes => {
                self.search_open = true;
                self.search_focus = true;
            }
            Act::Tasks => self.open_view(TabView::Tasks),
            Act::Calendar => self.open_view(TabView::Calendar),
            Act::NewNote => self.new_note(),
            Act::OpenPage(id) => self.open_view(TabView::Page(id)),
        }
    }

    fn page_view(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal();
        let Some(page_id) = self.open_page_id.clone() else {
            ui.label("This page is no longer available.");
            return;
        };
        if self.active_view() != TabView::Page(page_id.clone()) {
            return;
        }
        let mode_key = format!("page:{page_id}");
        let mode = self.editor_mode(&mode_key);
        let canvas_w = self.editor_canvas_w(mode);
        components::canvas(ui, canvas_w, |ui| {
            // No header row: view choice lives in Settings
            // (Default editor view); Ctrl+E cycles per page.
            ui.add_space(tokens::S4);
            // Title at TYPE_TITLE (28/36), zero margin: same left
            // edge as the body below.
            let title_resp = ui
                .allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), tokens::TYPE_TITLE.line_height),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.title_buf)
                                .font(egui::FontId::new(
                                    tokens::TYPE_TITLE.size,
                                    egui::FontFamily::Name("Title-Bold".into()),
                                ))
                                .text_color(pal.text)
                                .margin(egui::Margin::ZERO)
                                .frame(false)
                                .hint_text("Untitled")
                                .desired_width(f32::INFINITY),
                        )
                    },
                )
                .inner;
            if title_resp.changed() {
                self.dirty = true;
                self.last_edit = Some(Instant::now());
            }
            ui.add_space(tokens::S4);
            self.editor_body(ui, mode);
        });
    }

    fn note_view(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal();
        let Some(rel) = self.open_note.clone() else {
            ui.label("This note is no longer available.");
            return;
        };
        if self.active_view() != TabView::Note(rel.clone()) {
            return;
        }
        let file_name = rel.rsplit('/').next().unwrap_or(&rel).to_string();
        let stem = file_name.trim_end_matches(".md").to_string();
        let mode_key = format!("note:{rel}");
        let mode = self.editor_mode(&mode_key);
        let mut reload = false;
        let canvas_w = self.editor_canvas_w(mode);
        components::canvas(ui, canvas_w, |ui| {
            ui.add_space(tokens::S4);
            // No header row: view choice lives in Settings
            // (Default editor view); Ctrl+E cycles per note.
            // Only a real conflict speaks up, with Reload.
            if self.note_conflict {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = tokens::S2;
                    ui.label(
                        RichText::new("Changed on disk — reload to see the other version")
                            .size(tokens::TYPE_CAPTION.size)
                            .color(tokens::color::error_text(pal.dark)),
                    );
                    if components::secondary_button(ui, &pal, "Reload").clicked() {
                        reload = true;
                    }
                });
                ui.add_space(tokens::S2);
            }
            // One title in every mode: the file name at
            // TYPE_TITLE. A leading H1 in the body is hidden in
            // Rendered/Split (markdown::render) instead of
            // showing two titles in a row.
            page_title(ui, &pal, &stem, ui.available_width());
            ui.add_space(tokens::S4);
            self.editor_body(ui, mode);
        });
        if reload {
            self.load_note(&rel);
        }
    }

    fn tasks_view(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal();
        let today = today_ad();
        let today_iso = format!("{}-{:02}-{:02}", today.year, today.month, today.day);
        let open_n = self.tasks.iter().filter(|t| t.status != "done").count();
        let total_n = self.tasks.len();

        // Rows grouped Overdue / Today / Upcoming / No date /
        // Completed, sorted by due date then title inside a group.
        #[derive(Clone)]
        struct Row {
            id: String,
            title: String,
            done: bool,
            due: Option<String>,
            group: TaskGroup,
        }
        let mut rows: Vec<Row> = self
            .tasks
            .iter()
            .map(|t| Row {
                id: t.id.clone(),
                title: t.title.clone(),
                done: t.status == "done",
                due: t.due_date.clone(),
                group: task_group(t.status == "done", t.due_date.as_deref(), &today_iso),
            })
            .collect();
        let order = |g: TaskGroup| match g {
            TaskGroup::Overdue => 0,
            TaskGroup::Today => 1,
            TaskGroup::Upcoming => 2,
            TaskGroup::NoDate => 3,
            TaskGroup::Completed => 4,
        };
        rows.sort_by(|a, b| {
            order(a.group)
                .cmp(&order(b.group))
                .then(a.due.cmp(&b.due))
                .then(a.title.to_lowercase().cmp(&b.title.to_lowercase()))
        });
        let completed_n = rows.iter().filter(|r| r.done).count();
        // Completed collapses; default collapsed when there are
        // many, expanded when few. The Completed filter always
        // shows them expanded — that is what it was picked for.
        let completed_id = egui::Id::new("lifeos_tasks_completed_open");
        let mut completed_open: bool = ui
            .ctx()
            .data(|d| d.get_temp::<bool>(completed_id))
            .unwrap_or(completed_n <= 5);
        if self.task_filter == 2 {
            completed_open = true;
        }

        let mut toggles: Vec<(String, bool)> = Vec::new();
        let mut add = false;
        let mut completed_toggled = false;

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Frame::none()
                    .inner_margin(egui::Margin {
                        left: 0.0,
                        right: tokens::S4,
                        top: 0.0,
                        bottom: 0.0,
                    })
                    .show(ui, |ui| {
                        components::canvas(ui, LIST_COL_W, |ui| {
                            ui.add_space(tokens::S4);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = tokens::S3;
                                page_title(ui, &pal, "Tasks", 120.0);
                                ui.allocate_ui_with_layout(
                                    egui::vec2(
                                        ui.available_width(),
                                        tokens::TYPE_TITLE.line_height,
                                    ),
                                    egui::Layout::left_to_right(egui::Align::Center),
                                    |ui| {
                                        ui.label(
                                            RichText::new(format!(
                                                "{open_n} open · {total_n} total"
                                            ))
                                            .size(tokens::TYPE_CAPTION.size)
                                            .color(tokens::color::meta_on_canvas(
                                                pal.dark,
                                            )),
                                        );
                                    },
                                );
                            });
                            ui.add_space(tokens::S4);
                            ui.allocate_ui_with_layout(
                                egui::vec2(280.0, tokens::CONTROL_COMPACT_H),
                                egui::Layout::left_to_right(egui::Align::TOP),
                                |ui| {
                                    if let Some(idx) = components::segmented(
                                        ui,
                                        &pal,
                                        &["All", "Active", "Completed"],
                                        self.task_filter as usize,
                                    ) {
                                        self.task_filter = idx as u8;
                                    }
                                },
                            );
                            ui.add_space(tokens::S4);
                            // Input at control height with the
                            // placeholder vertically centred (the
                            // board's text_input recipe).
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = tokens::S2;
                                let btn_w = ui
                                    .fonts(|f| {
                                        f.layout_no_wrap(
                                            "Add task".to_string(),
                                            tokens::TYPE_UI.font_id(),
                                            pal.text,
                                        )
                                        .size()
                                        .x
                                    })
                                    + 2.0 * tokens::S3;
                                let input_w =
                                    (ui.available_width() - btn_w - tokens::S2).max(120.0);
                                let resp = crate::board::text_input(
                                    ui,
                                    &pal,
                                    &mut self.new_task,
                                    "Add a task and press Enter…",
                                    input_w,
                                );
                                if components::primary_button(ui, &pal, "Add task")
                                    .clicked()
                                {
                                    add = true;
                                }
                                if resp.lost_focus()
                                    && ui.input(|i| i.key_pressed(egui::Key::Enter))
                                {
                                    add = true;
                                }
                            });
                            ui.add_space(tokens::S6);

                            if rows.is_empty() {
                                ui.horizontal(|ui| {
                                    ui.add_space(tokens::S2);
                                    ui.label(
                                        RichText::new(
                                            "No tasks yet — add your first one above.",
                                        )
                                        .size(tokens::TYPE_UI.size)
                                        .color(pal.secondary),
                                    );
                                });
                            }

                            let mut first_group = true;
                            for group in [
                                TaskGroup::Overdue,
                                TaskGroup::Today,
                                TaskGroup::Upcoming,
                                TaskGroup::NoDate,
                                TaskGroup::Completed,
                            ] {
                                if group == TaskGroup::Completed {
                                    if self.task_filter == 1 {
                                        continue;
                                    }
                                } else if self.task_filter == 2 {
                                    continue;
                                }
                                let group_rows: Vec<&Row> =
                                    rows.iter().filter(|r| r.group == group).collect();
                                if group_rows.is_empty() {
                                    continue;
                                }
                                if !first_group {
                                    ui.add_space(tokens::S5);
                                }
                                first_group = false;
                                if group == TaskGroup::Completed {
                                    // Collapsible header.
                                    let (rect, resp) = ui.allocate_exact_size(
                                        egui::vec2(
                                            ui.available_width(),
                                            tokens::ROW_H,
                                        ),
                                        Sense::click(),
                                    );
                                    if resp.hovered() {
                                        ui.painter().rect_filled(
                                            rect,
                                            tokens::RADIUS_CONTROL,
                                            pal.hover,
                                        );
                                        ui.ctx().set_cursor_icon(
                                            egui::CursorIcon::PointingHand,
                                        );
                                    }
                                    let chev = Rect::from_min_size(
                                        egui::pos2(
                                            rect.left() + tokens::S2,
                                            rect.center().y - tokens::ICON_SM / 2.0,
                                        ),
                                        egui::vec2(tokens::ICON_SM, tokens::ICON_SM),
                                    );
                                    crate::icons::chevron(
                                        ui.painter(),
                                        chev,
                                        pal.secondary,
                                        completed_open,
                                    );
                                    ui.painter().text(
                                        egui::pos2(
                                            rect.left()
                                                + tokens::S2
                                                + tokens::ICON_SM
                                                + tokens::S2,
                                            rect.center().y,
                                        ),
                                        egui::Align2::LEFT_CENTER,
                                        group.label(),
                                        egui::FontId::new(
                                            tokens::TYPE_UI.size,
                                            egui::FontFamily::Name(
                                                "Paragraph-Bold".into(),
                                            ),
                                        ),
                                        pal.secondary,
                                    );
                                    ui.painter().text(
                                        egui::pos2(
                                            rect.left()
                                                + tokens::S2
                                                + tokens::ICON_SM
                                                + tokens::S2
                                                + ui.fonts(|f| {
                                                    f.layout_no_wrap(
                                                        group.label().to_string(),
                                                        egui::FontId::new(
                                                            tokens::TYPE_UI.size,
                                                            egui::FontFamily::Name(
                                                                "Paragraph-Bold".into(),
                                                            ),
                                                        ),
                                                        pal.text,
                                                    )
                                                    .size()
                                                    .x
                                                })
                                                + tokens::S2,
                                            rect.center().y,
                                        ),
                                        egui::Align2::LEFT_CENTER,
                                        group_rows.len().to_string(),
                                        tokens::TYPE_CAPTION.font_id(),
                                        tokens::color::meta_on_canvas(pal.dark),
                                    );
                                    if resp.clicked() && self.task_filter != 2 {
                                        completed_open = !completed_open;
                                        completed_toggled = true;
                                    }
                                    ui.add_space(tokens::S2);
                                    if !completed_open {
                                        continue;
                                    }
                                } else {
                                    group_header(
                                        ui,
                                        &pal,
                                        group.label(),
                                        group_rows.len(),
                                    );
                                }
                                for row in group_rows {
                                    let meta = row.due.as_deref().and_then(due_label);
                                    if let Some(new_done) = components::task_row_due(
                                        ui,
                                        &pal,
                                        &row.title,
                                        row.done,
                                        meta.as_deref(),
                                        due_state(
                                            row.done,
                                            row.due.as_deref(),
                                            &today_iso,
                                        ),
                                    ) {
                                        toggles.push((row.id.clone(), new_done));
                                    }
                                }
                            }
                            if self.task_filter == 1 && open_n == 0 && total_n > 0 {
                                ui.horizontal(|ui| {
                                    ui.add_space(tokens::S2);
                                    ui.label(
                                        RichText::new("No open tasks.")
                                            .size(tokens::TYPE_UI.size)
                                            .color(pal.secondary),
                                    );
                                });
                            }
                            ui.add_space(tokens::S6);
                        });
                    });
            });

        if completed_toggled {
            ui.ctx()
                .data_mut(|d| d.insert_temp(completed_id, completed_open));
        }
        if add && !self.new_task.trim().is_empty() {
            let title = self.new_task.trim().to_string();
            let created = match &self.db {
                Some(db) => db.create_task(&self.workspace_id, &title).ok(),
                None => None,
            };
            if created.is_some() {
                self.new_task.clear();
                self.reload_tasks();
            }
        }
        for (id, done) in toggles {
            self.toggle_task(&id, done);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_grouping_by_due_date() {
        let today = "2026-12-25";
        assert_eq!(task_group(false, Some("2026-12-24"), today), TaskGroup::Overdue);
        assert_eq!(task_group(false, Some("2026-12-25"), today), TaskGroup::Today);
        assert_eq!(task_group(false, Some("2026-12-26"), today), TaskGroup::Upcoming);
        assert_eq!(task_group(false, None, today), TaskGroup::NoDate);
        // Done wins over every date.
        assert_eq!(task_group(true, Some("2026-12-01"), today), TaskGroup::Completed);
        assert_eq!(task_group(true, None, today), TaskGroup::Completed);
    }

    #[test]
    fn due_state_boundaries() {
        let today = "2026-12-25";
        assert_eq!(due_state(false, Some("2026-12-23"), today), Some(DueState::Overdue2Plus));
        assert_eq!(due_state(false, Some("2026-12-24"), today), Some(DueState::Overdue1));
        assert_eq!(due_state(false, Some("2026-12-25"), today), Some(DueState::TodaySoon));
        assert_eq!(due_state(false, Some("2026-12-26"), today), Some(DueState::TodaySoon));
        assert_eq!(due_state(false, Some("2026-12-27"), today), Some(DueState::Neutral));
        assert_eq!(due_state(true, Some("2026-12-01"), today), Some(DueState::Done));
        assert_eq!(due_state(false, None, today), None);
    }

    #[test]
    fn plural_and_vault_count() {
        assert_eq!(plural(1, "Event today", "Events today"), "Event today");
        assert_eq!(plural(0, "Event today", "Events today"), "Events today");
        assert_eq!(plural(2, "Note", "Notes"), "Notes");
        use crate::vault::VaultEntry;
        let tree = vec![
            VaultEntry::Note { name: "a".into(), rel_path: "a.md".into() },
            VaultEntry::Folder {
                name: "f".into(),
                rel_path: "f".into(),
                children: vec![
                    VaultEntry::Note { name: "b".into(), rel_path: "f/b.md".into() },
                    VaultEntry::Note { name: "c".into(), rel_path: "f/c.md".into() },
                ],
            },
        ];
        assert_eq!(count_vault_notes(&tree), 3);
    }
}
