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
pub(crate) fn due_state(done: bool, due: Option<&str>, today_iso: &str) -> Option<DueState> {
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
                .color(pal.meta),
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

/// Home Overdue cap (Round 3 §2.4): at most 5 rows, then
/// "Show all". Pure so the cap is unit-tested.
pub fn home_overdue_shown(total: usize, show_all: bool) -> usize {
    if show_all {
        total
    } else {
        total.min(5)
    }
}

#[cfg(test)]
mod home_overdue_tests {
    use super::home_overdue_shown;

    #[test]
    fn overdue_caps_at_five_until_show_all() {
        assert_eq!(home_overdue_shown(0, false), 0);
        assert_eq!(home_overdue_shown(3, false), 3);
        assert_eq!(home_overdue_shown(5, false), 5);
        assert_eq!(home_overdue_shown(9, false), 5);
        assert_eq!(home_overdue_shown(9, true), 9);
    }
}

/// One segment of Home's compact stats line (§2.4): bold count
/// + label, hover fill, click goes to the relevant place.
/// Replaces the three large tiles.
fn stat_segment(
    ui: &mut egui::Ui,
    pal: &Palette,
    value: &str,
    label: &str,
    tooltip: &str,
) -> egui::Response {
    let text = format!("{value} {label}");
    let galley = ui.fonts(|f| {
        f.layout_no_wrap(
            text.clone(),
            tokens::TYPE_UI.font_id(),
            pal.text,
        )
    });
    let w = galley.size().x + tokens::S3 * 2.0;
    let (rect, resp) =
        ui.allocate_exact_size(egui::vec2(w, tokens::ROW_H), Sense::click());
    let fill = crate::motion::state_fill(
        ui,
        resp.id,
        egui::Color32::TRANSPARENT,
        pal.hover,
        pal.accent_bg,
        resp.hovered(),
        resp.is_pointer_button_down_on(),
    );
    ui.painter()
        .rect_filled(rect, tokens::RADIUS_CONTROL, fill);
    // Count bold, label regular, one baseline.
    let mut job = egui::text::LayoutJob::default();
    job.append(
        value,
        0.0,
        egui::TextFormat {
            font_id: egui::FontId::new(
                tokens::TYPE_UI.size,
                egui::FontFamily::Name("Title-Bold".into()),
            ),
            line_height: Some(tokens::TYPE_UI.line_height),
            color: pal.text,
            ..Default::default()
        },
    );
    job.append(
        &format!(" {label}"),
        0.0,
        egui::TextFormat {
            font_id: tokens::TYPE_UI.font_id(),
            line_height: Some(tokens::TYPE_UI.line_height),
            color: pal.secondary,
            ..Default::default()
        },
    );
    let galley = ui.fonts(|f| f.layout_job(job));
    let pos = egui::pos2(
        rect.left() + tokens::S3,
        rect.center().y - galley.size().y / 2.0,
    );
    ui.painter().galley(pos, galley, pal.text);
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
    /// Hover opens, click/Ctrl+Shift+O pins, Esc/outside
    /// click closes (Final Phase 2, shared HoverPopup).
    popup: crate::components::HoverPopup,
    selected: usize,
    pending: Option<usize>,
    rnd_pos: Vec<(u8, f32)>,
    qa_done: bool,
    /// First visible row unit in the popover. Scrolling moves
    /// in whole ROW_H units, so a row is never cut in half at
    /// the bottom of the popover.
    scroll_units: usize,
    scroll_accum: f32,
    ensure_selected: bool,
    /// Smooth scroll to a heading (Phase 5, ≤250ms):
    /// (from, to, start time) for the rendered/source offsets.
    jump_rnd: Option<(f32, f32, f64)>,
    /// Heading flash (§3): (entry index, jump start time).
    flash: Option<(usize, f64)>,
    jump_src: Option<(f32, f32, f64)>,
    /// Last frame's editor scroll offset, the jump's start.
    last_off: f32,
}

const OUTLINE_ID: &str = "lifeos_outline";
/// Gutter reserved right of the editor for the resting rail.
/// B2: the outline dashes own a 40px gutter; note text
/// never runs under them at any width.
const OUTLINE_GUTTER: f32 = 40.0;
const OUTLINE_POPOVER_W: f32 = 240.0;

/// Ctrl+Shift+O (main.rs): toggle the outline popover.
/// Keyboard-opened means pinned (arrows/Enter work, pointer
/// may leave); toggling again closes it.
pub fn toggle_outline(ctx: &egui::Context) {
    let id = egui::Id::new(OUTLINE_ID);
    let mut st: OutlineState = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    if st.popup.open {
        st.popup.close();
    } else {
        st.popup.pin();
        st.ensure_selected = true;
    }
    ctx.data_mut(|d| d.insert_temp(id, st));
}

/// Clamp a popover scroll position (whole row units) so the
/// last window ends exactly at the content end.
fn outline_scroll_clamp(scroll: usize, content_units: usize, visible_units: usize) -> usize {
    scroll.min(content_units.saturating_sub(visible_units))
}

/// Scroll position that shows `selected` and its preview block
/// (preview_units tall, directly under the selected row).
fn outline_ensure_visible(
    scroll: usize,
    selected: usize,
    preview_units: usize,
    content_units: usize,
    visible_units: usize,
) -> usize {
    let mut scroll = scroll;
    if selected < scroll {
        scroll = selected;
    } else if selected + 1 + preview_units > scroll + visible_units {
        scroll = (selected + 1 + preview_units).saturating_sub(visible_units);
    }
    outline_scroll_clamp(scroll, content_units, visible_units)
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
    last_mode: Option<EditorMode>,
}

const LIVE_EDIT_ID: &str = "lifeos_live_edit";
const LIVE_EDIT_WIDGET: &str = "lifeos_live_block_edit";

enum LiveOutcome {
    None,
    Close,
    Prev,
    Next,
}

/// Clipboard image -> PNG in vault `assets/`, returning the
/// link as written from the open note. None when the
/// clipboard holds text (normal paste wins) or no image.
/// egui exposes only clipboard text, hence arboard (already
/// in the tree via eframe).
fn paste_clipboard_image(app: &mut SutraApp) -> Option<String> {
    let mut clipboard = arboard::Clipboard::new().ok()?;
    if clipboard
        .get_text()
        .is_ok_and(|t| !t.trim().is_empty())
    {
        return None;
    }
    let img = clipboard.get_image().ok()?;
    let rgba = image::RgbaImage::from_raw(
        img.width as u32,
        img.height as u32,
        img.bytes.into_owned(),
    )?;
    let mut png: Vec<u8> = Vec::new();
    rgba.write_to(
        &mut std::io::Cursor::new(&mut png),
        image::ImageFormat::Png,
    )
    .ok()?;
    app.block_save_pasted_image(&png)
}

/// Hash of a block's raw Markdown, for the height cache.
fn block_raw_hash(raw: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    raw.hash(&mut h);
    h.finish()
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
    fn rendered_editable(&mut self, ui: &mut egui::Ui, pal: &Palette, mode: EditorMode) -> Vec<(u8, f32)> {
        // Reserved block-controls gutter (Step 4): + and the
        // drag handle live in it on hover, so text never
        // moves. The header/title carries the same indent
        // (editor_body / page_view) — one left edge.
        egui::Frame::none()
            .inner_margin(egui::Margin {
                left: tokens::BLOCK_GUTTER,
                right: 0.0,
                top: 0.0,
                bottom: 0.0,
            })
            .show(ui, |ui| self.rendered_editable_inner(ui, pal, mode))
            .inner
    }

    fn rendered_editable_inner(&mut self, ui: &mut egui::Ui, pal: &Palette, mode: EditorMode) -> Vec<(u8, f32)> {
        let origin = ui.cursor().top();
        let content_left = ui.max_rect().left();
        // Block-controls state (menus, slash, undo arming).
        let bui_id = egui::Id::new("lifeos_block_ui");
        let mut bui: crate::blockui::BlockUiState =
            ui.ctx().data(|d| d.get_temp(bui_id)).unwrap_or_default();
        // Menu keyboard + block undo are consumed before the
        // editor widgets see them. Ctrl+Z is block undo only
        // when not typing, or right after a block action
        // (undo_armed); otherwise TextEdit owns it.
        if bui.menu.is_some() {
            use crate::blockui::MenuKey;
            let key = ui.ctx().input_mut(|i| {
                if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown) {
                    Some(MenuKey::Down)
                } else if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp) {
                    Some(MenuKey::Up)
                } else if i.consume_key(egui::Modifiers::NONE, egui::Key::Enter) {
                    Some(MenuKey::Enter)
                } else if i.consume_key(egui::Modifiers::NONE, egui::Key::Escape) {
                    Some(MenuKey::Escape)
                } else if i.consume_key(egui::Modifiers::NONE, egui::Key::Backspace)
                    && bui.menu.as_ref().is_some_and(|m| m.filter.is_empty())
                {
                    Some(MenuKey::Back)
                } else {
                    None
                }
            });
            if key.is_some() {
                bui.menu_key = key;
            }
        }
        // Peek first: consume Ctrl+Z/Y only when they mean
        // block undo (armed, or nothing focused), never eat
        // a text field's typing undo.
        let mut undo_request: Option<bool> = None; // Some(redo)
        {
            let focused = ui.ctx().memory(|m| m.focused());
            let claim = bui.menu.is_none()
                && (bui.undo_armed
                    || focused.is_none()
                    || focused == Some(egui::Id::new(LIVE_EDIT_WIDGET)) && bui.undo_armed);
            if claim {
                let (undo, redo) = ui.ctx().input_mut(|i| {
                    let redo = i.consume_key(
                        egui::Modifiers::CTRL | egui::Modifiers::SHIFT,
                        egui::Key::Z,
                    ) || i.consume_key(egui::Modifiers::CTRL, egui::Key::Y);
                    let undo = i.consume_key(egui::Modifiers::CTRL, egui::Key::Z);
                    (undo, redo)
                });
                if redo && self.block_undo.can_redo() {
                    undo_request = Some(true);
                } else if undo && self.block_undo.can_undo() {
                    undo_request = Some(false);
                }
            }
        }
        let clip = ui.clip_rect();
        let id = egui::Id::new(LIVE_EDIT_ID);
        let mut st: LiveEditState = ui.ctx().data(|d| d.get_temp(id)).unwrap_or_default();
        // Mode switch closes any live block edit: entering
        // Split must show a rendered preview, not the raw block
        // left active from Rendered (QA E2). Clicking a block
        // in Split re-opens editing there.
        if st.last_mode != Some(mode) {
            if st.last_mode.is_some() {
                st.active = false;
            }
            st.last_mode = Some(mode);
        }
        if let Some(redo) = undo_request {
            if self.block_undo_redo(redo) {
                st.active = false;
                bui.undo_armed = true;
                bui.menu = None;
            }
        }
        let key = self.live_key();
        if st.key != key {
            bui.menu = None;
            bui.slash_forced = false;
            st = LiveEditState {
                key: key.clone(),
                qa_done: st.qa_done,
                last_mode: st.last_mode,
                ..Default::default()
            };
        }

        // Ranged groups cached by buffer hash: idle frames do
        // not re-parse a long note; typing re-parses (pulldown
        // is fast, and only the edited block's bytes change).
        // Frontmatter is metadata, not content (Step 3): parse
        // the body only and shift ranges back to buffer
        // offsets, so live edits splice the right bytes and
        // Source remains the only view that shows the block.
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
                    let offset = crate::note_meta::body_start(&self.body_buf);
                    let mut parsed = crate::markdown::parse_ranged(
                        &self.body_buf[offset..],
                    );
                    if offset > 0 {
                        for g in &mut parsed {
                            g.range.start += offset;
                            g.range.end += offset;
                        }
                    }
                    let g = std::sync::Arc::new(parsed);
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
        let perf_start = Instant::now();

        // Heading folding (chunk 2, view-only): fold keys are
        // level + raw heading text + occurrence, so they
        // survive edits elsewhere in the note. Hidden blocks
        // are skipped in the render loop; the file is never
        // rewritten by folding.
        let heading_levels: Vec<Option<u8>> = visible
            .iter()
            .map(|g| match g.blocks.first() {
                Some(crate::markdown::Block::Heading(level, _)) => Some(*level),
                _ => None,
            })
            .collect();
        let fold_keys: Vec<Option<String>> = {
            let mut seen: std::collections::HashMap<String, usize> =
                std::collections::HashMap::new();
            visible
                .iter()
                .zip(heading_levels.iter())
                .map(|(g, level)| {
                    level.map(|lvl| {
                        let raw = self
                            .body_buf
                            .get(g.range.clone())
                            .unwrap_or("")
                            .trim()
                            .to_string();
                        let base = format!("{lvl}:{raw}");
                        let n = seen.entry(base.clone()).or_insert(0);
                        let key = format!("{base}#{n}");
                        *n += 1;
                        key
                    })
                })
                .collect()
        };
        // QA hooks (chunk 2): SUTRA_FOLD_HEADING=<vi> folds
        // that heading; SUTRA_MULTI_SELECT=1,2 pre-selects.
        if !bui.qa2_done {
            bui.qa2_done = true;
            if let Ok(n) = std::env::var("SUTRA_FOLD_HEADING") {
                if let Ok(n) = n.parse::<usize>() {
                    if let Some(Some(key)) = fold_keys.get(n) {
                        bui.folded.insert(key.clone());
                    }
                }
            }
            if let Ok(list) = std::env::var("SUTRA_MULTI_SELECT") {
                bui.selected = list
                    .split(',')
                    .filter_map(|v| v.trim().parse::<usize>().ok())
                    .filter(|vi| *vi < visible.len())
                    .collect();
                bui.selected.sort_unstable();
                bui.selected.dedup();
                bui.select_anchor = bui.selected.first().copied();
            }
            // SUTRA_DRAG_BLOCK=vi,dropvi paints a mid-drag
            // state (drop line) for screenshots.
            if let Ok(v) = std::env::var("SUTRA_DRAG_BLOCK") {
                let mut it = v.split(',');
                if let (Some(vi), Some(drop)) = (
                    it.next().and_then(|a| a.trim().parse::<usize>().ok()),
                    it.next().and_then(|a| a.trim().parse::<usize>().ok()),
                ) {
                    if let Some(g) = visible.get(vi) {
                        bui.drag = Some(crate::blockui::DragState {
                            vis: vec![vi],
                            ranges: vec![g.range.clone()],
                            drop_before: (drop < visible.len()).then_some(drop),
                            active: true,
                        });
                    }
                }
            }
        }
        let folded_flags: Vec<bool> = fold_keys
            .iter()
            .map(|k| k.as_ref().is_some_and(|k| bui.folded.contains(k)))
            .collect();
        let hidden = crate::blocks::heading_fold_hidden(&heading_levels, &folded_flags);
        // Selection indices must still point at visible blocks.
        bui.selected
            .retain(|vi| *vi < visible.len() && !hidden[*vi]);
        if bui.selected.is_empty() {
            bui.multi_turn_open = false;
        }
        // Folding away the block being edited closes it.
        if st.active {
            if let Some(vi) = visible.iter().position(|g| g.range.start == st.start) {
                if hidden[vi] {
                    st.active = false;
                }
            }
        }

        // QA hooks (dev only): SUTRA_HOVER_BLOCK=<n> paints
        // block n's hover controls; SUTRA_BLOCK_MENU=<n>
        // opens its handle menu. For screenshots.
        let qa_hover: Option<usize> = std::env::var("SUTRA_HOVER_BLOCK")
            .ok()
            .and_then(|v| v.parse().ok());
        if !bui.qa_done {
            bui.qa_done = true;
            if let Ok(n) = std::env::var("SUTRA_BLOCK_MENU") {
                if let Ok(n) = n.parse::<usize>() {
                    if let Some(g) = visible.get(n) {
                        bui.menu = Some(crate::blockui::BlockMenu {
                            range: g.range.clone(),
                            anchor: egui::pos2(content_left - tokens::BLOCK_GUTTER, origin),
                            view: match std::env::var("SUTRA_BLOCK_MENU_VIEW").as_deref() {
                                Ok("turn") => crate::blockui::MenuView::TurnInto,
                                Ok("move") => crate::blockui::MenuView::MoveTo,
                                _ => crate::blockui::MenuView::Root,
                            },
                            sel: 0,
                            filter: String::new(),
                            filter_focus: false,
                        });
                    }
                }
            }
        }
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
                        // SUTRA_SELECT=lo,hi selects that range
                        // (selection-toolbar screenshots).
                        st.cursor_pending = match std::env::var("SUTRA_SELECT") {
                            Ok(v) => {
                                let mut it = v.split(',');
                                match (
                                    it.next().and_then(|a| a.trim().parse().ok()),
                                    it.next().and_then(|a| a.trim().parse().ok()),
                                ) {
                                    (Some(lo), Some(hi)) => Some((lo, hi)),
                                    _ => Some((end, end)),
                                }
                            }
                            Err(_) => Some((end, end)),
                        };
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

        let (clicked_pos, ctrl, shift) = ui.input(|i| {
            (
                if i.pointer.primary_clicked() {
                    i.pointer.interact_pos()
                } else {
                    None
                },
                i.modifiers.ctrl,
                i.modifiers.shift,
            )
        });

        let mut ctx = crate::markdown::RenderCtx::new();
        // Inline body images (Step 3): resolve vault-relative
        // paths and hand decoded textures to the renderer;
        // missing/external/corrupt stay a quiet chip.
        if let Some(rel) = self.open_note.clone() {
            let mut paths: Vec<String> = Vec::new();
            // Long notes (C8): only resolve images near the
            // viewport, estimated from cached block heights.
            let mut est_y = ui.cursor().top();
            for (vi, group) in visible.iter().enumerate() {
                let raw = self.body_buf.get(group.range.clone()).unwrap_or("");
                let h = bui
                    .height_cache
                    .get(&(block_raw_hash(raw), ui.available_width() as u32))
                    .copied()
                    .unwrap_or(40.0);
                let near = visible.len() <= 120
                    || (est_y + h >= clip.top() - 1000.0
                        && est_y <= clip.bottom() + 1000.0);
                est_y += h + tokens::S3;
                if hidden[vi] || !near {
                    continue;
                }
                for path in crate::markdown::image_paths(&group.blocks) {
                    if !paths.contains(&path) {
                        paths.push(path);
                    }
                }
            }
            for path in paths {
                if let Some(asset) =
                    crate::note_meta::resolve_vault_link(Some(&rel), &path)
                {
                    if let Some(tex) =
                        self.image_texture(&asset, crate::noteui::INLINE_TEX)
                    {
                        ctx.images.insert(path, tex);
                    }
                }
            }
        }
        let mut group_rects: Vec<(usize, Rect)> = Vec::new(); // visible idx, rect
        let mut pending_toggle: Option<(std::ops::Range<usize>, usize)> = None;
        let mut fold_clicked = false;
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
                pal.meta,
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
        let mut perf_rendered = 0usize;
        let mut perf_culled = 0usize;
        for (vi, group) in visible.iter().enumerate() {
            // Folded-away blocks take no space (view-only).
            if hidden[vi] {
                let y = ui.cursor().top();
                group_rects.push((vi, Rect::from_min_max(
                    egui::pos2(ui.max_rect().left(), y),
                    egui::pos2(ui.max_rect().right(), y),
                )));
                if let Some(level) = heading_levels[vi] {
                    ctx.heading_pos.push((level, y));
                }
                continue;
            }
            let gap = match group.blocks.first() {
                Some(first) => crate::markdown::block_gap(first, prev_last),
                None => 0.0,
            };
            // Editor for a block that no longer parses as a group
            // (deleted empty, appended at end): insert by order.
            if st.active && !editor_rendered && group.range.start > edit_end {
                ui.add_space(gap);
                let top = ui.cursor().top();
                outcome = self.live_block_editor(ui, pal, &mut st, &mut bui, None);
                editor_rendered = true;
                group_rects.push((vi, Rect::from_min_max(
                    egui::pos2(ui.max_rect().left(), top),
                    egui::pos2(ui.max_rect().right(), ui.cursor().top()),
                )));
                prev_last = group.blocks.last();
                continue;
            }
            // Visible-only rendering (C8): a block far outside
            // the clip with a measured height is allocated as
            // blank space instead of laid out. Heights are
            // cached per raw-block hash + width, so typing in
            // one block does not invalidate the rest. Toggle
            // blocks always render (fold state changes height).
            let raw = self.body_buf.get(group.range.clone()).unwrap_or("");
            let cache_key = (block_raw_hash(raw), ui.available_width() as u32);
            let est_top = ui.cursor().top() + gap;
            if !overlaps(group) && !raw.contains("<details") {
                if let Some(&h) = bui.height_cache.get(&cache_key) {
                    if est_top + h < clip.top() - 400.0
                        || est_top > clip.bottom() + 400.0
                    {
                        ui.add_space(gap + h);
                        group_rects.push((vi, Rect::from_min_max(
                            egui::pos2(ui.max_rect().left(), est_top),
                            egui::pos2(ui.max_rect().right(), est_top + h),
                        )));
                        if let Some(level) = heading_levels[vi] {
                            ctx.heading_pos.push((level, est_top));
                        }
                        prev_last = group.blocks.last();
                        perf_culled += 1;
                        continue;
                    }
                }
            }
            perf_rendered += 1;
            ui.add_space(gap);
            let top = ui.cursor().top();
            // Headings carry a chevron slot inside the column
            // (fold control); the slot is always reserved so
            // folding/hover never moves the heading text.
            let is_heading = heading_levels[vi].is_some();
            let render_one = |app: &mut SutraApp,
                              ui: &mut egui::Ui,
                              st: &mut LiveEditState,
                              bui: &mut crate::blockui::BlockUiState,
                              ctx: &mut crate::markdown::RenderCtx,
                              editor_rendered: &mut bool|
             -> LiveOutcome {
                if overlaps(group) {
                    if !*editor_rendered {
                        *editor_rendered = true;
                        return app.live_block_editor(
                            ui,
                            pal,
                            st,
                            bui,
                            heading_levels[vi],
                        );
                    }
                    LiveOutcome::None
                } else {
                    ctx.fold_key = group.range.start;
                    crate::markdown::render_group(ui, pal, &group.blocks, ctx);
                    LiveOutcome::None
                }
            };
            if is_heading {
                let out = egui::Frame::none()
                    .inner_margin(egui::Margin {
                        left: tokens::BLOCK_FOLD_SLOT,
                        right: 0.0,
                        top: 0.0,
                        bottom: 0.0,
                    })
                    .show(ui, |ui| {
                        render_one(
                            self,
                            ui,
                            &mut st,
                            &mut bui,
                            &mut ctx,
                            &mut editor_rendered,
                        )
                    })
                    .inner;
                if !matches!(out, LiveOutcome::None) {
                    outcome = out;
                }
            } else {
                let out = render_one(
                    self,
                    ui,
                    &mut st,
                    &mut bui,
                    &mut ctx,
                    &mut editor_rendered,
                );
                if !matches!(out, LiveOutcome::None) {
                    outcome = out;
                }
            }
            for action in ctx.actions.drain(..) {
                match action {
                    crate::markdown::MdAction::ToggleTask(ordinal) => {
                        pending_toggle = Some((group.range.clone(), ordinal));
                    }
                    crate::markdown::MdAction::ToggleFold => {
                        fold_clicked = true;
                    }
                }
            }
            let rect = Rect::from_min_max(
                egui::pos2(ui.max_rect().left(), top),
                egui::pos2(ui.max_rect().right(), ui.cursor().top()),
            );
            if !overlaps(group) {
                bui.height_cache.insert(cache_key, rect.height());
            }
            group_rects.push((vi, rect));
            prev_last = group.blocks.last();
        }
        if st.active && !editor_rendered {
            if prev_last.is_some() {
                ui.add_space(tokens::S3);
            }
            outcome = self.live_block_editor(ui, pal, &mut st, &mut bui, None);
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
                let offset = crate::note_meta::body_start(&self.body_buf);
                let mut groups =
                    crate::markdown::parse_ranged(&self.body_buf[offset..]);
                if offset > 0 {
                    for g in &mut groups {
                        g.range.start += offset;
                        g.range.end += offset;
                    }
                }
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

        // Multi-select paint (chunk 2): quiet clay wash + a
        // clay edge, over the rendered blocks.
        for vi in bui.selected.clone() {
            if let Some((_, rect)) = group_rects.iter().find(|(i, _)| *i == vi) {
                let paint = rect.expand2(egui::vec2(tokens::S1, 2.0));
                ui.painter().rect_filled(
                    paint,
                    tokens::RADIUS_CONTROL,
                    egui::Color32::from_rgba_unmultiplied(
                        pal.accent.r(),
                        pal.accent.g(),
                        pal.accent.b(),
                        24,
                    ),
                );
                ui.painter().vline(
                    paint.left(),
                    paint.top()..=paint.bottom(),
                    egui::Stroke::new(2.0, pal.accent),
                );
            }
        }

        // Heading fold chevrons (chunk 2): always visible,
        // quiet, in the reserved slot left of the heading.
        {
            let mut toggle_fold: Option<String> = None;
            for (vi, level) in heading_levels.iter().enumerate() {
                if level.is_none() || hidden[vi] {
                    continue;
                }
                let Some((_, rect)) =
                    group_rects.iter().find(|(i, _)| *i == vi)
                else {
                    continue;
                };
                let chev_rect = Rect::from_min_size(
                    egui::pos2(content_left, rect.top()),
                    egui::vec2(
                        tokens::BLOCK_FOLD_SLOT,
                        rect.height().min(tokens::ROW_H + tokens::S1),
                    ),
                );
                let resp = ui.interact(
                    chev_rect,
                    egui::Id::new(("lifeos_heading_fold", vi)),
                    Sense::click(),
                );
                let is_folded = folded_flags[vi];
                if resp.hovered() {
                    ui.painter().rect_filled(
                        chev_rect,
                        tokens::RADIUS_CONTROL,
                        pal.hover,
                    );
                    ui.ctx()
                        .set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                let icon_rect = Rect::from_center_size(
                    chev_rect.center(),
                    egui::vec2(crate::icons::ICON_SM, crate::icons::ICON_SM),
                );
                crate::icons::paint(
                    ui.painter(),
                    if is_folded {
                        Icon::ChevronRight
                    } else {
                        Icon::ChevronDown
                    },
                    icon_rect,
                    if is_folded { pal.accent } else { pal.muted },
                );
                resp.clone().on_hover_text(if is_folded {
                    "Unfold section"
                } else {
                    "Fold section"
                });
                if resp.clicked() {
                    fold_clicked = true;
                    toggle_fold = fold_keys[vi].clone();
                }
            }
            if let Some(key) = toggle_fold {
                if !bui.folded.remove(&key) {
                    bui.folded.insert(key);
                }
                ui.ctx().request_repaint();
            }
        }

        // Hover block controls (Step 4): + and drag handle
        // in the reserved gutter; text never moves. Shown
        // for the hovered block, the block being edited, the
        // block being dragged, or the QA-forced block.
        // Grip click opens the menu; grip drag reorders.
        let pointer_pos = ui.input(|i| i.pointer.hover_pos());
        let mut gutter_clicked = false;
        {
            let hovered_vi = pointer_pos.and_then(|pos| {
                if pos.x < content_left - tokens::BLOCK_GUTTER
                    || pos.x > ui.max_rect().right()
                {
                    return None;
                }
                group_rects
                    .iter()
                    .find(|(_, r)| {
                        r.height() > 0.0 && pos.y >= r.top() && pos.y <= r.bottom()
                    })
                    .map(|(vi, _)| *vi)
            });
            let active_vi = if st.active {
                group_rects
                    .iter()
                    .find(|(vi, _)| {
                        visible
                            .get(*vi)
                            .is_some_and(|g| g.range.start == st.start)
                    })
                    .map(|(vi, _)| *vi)
            } else {
                None
            };
            let drag_vi = bui
                .drag
                .as_ref()
                .and_then(|d| d.vis.first().copied())
                .or(bui.drag_pending);
            let show_vi = drag_vi.or(qa_hover).or(hovered_vi).or(active_vi);
            if let Some(vi) = show_vi {
                if let (Some(group), Some((_, rect))) = (
                    visible.get(vi),
                    group_rects.iter().find(|(i, _)| *i == vi),
                ) {
                    let y = rect.top()
                        + ((rect.height().min(tokens::ROW_H) - tokens::HIT_MIN) / 2.0)
                            .max(0.0);
                    let plus_rect = Rect::from_min_size(
                        egui::pos2(content_left - tokens::BLOCK_GUTTER, y),
                        egui::vec2(tokens::HIT_MIN, tokens::HIT_MIN),
                    );
                    let grip_rect = Rect::from_min_size(
                        egui::pos2(
                            content_left - tokens::HIT_MIN,
                            y,
                        ),
                        egui::vec2(tokens::HIT_MIN, tokens::HIT_MIN),
                    );
                    for (rect, icon, tip) in [
                        (plus_rect, Icon::Plus, "Add block below"),
                        (grip_rect, Icon::Grip, "Drag to move · click for options"),
                    ] {
                        let sense = if icon == Icon::Grip {
                            Sense::click_and_drag()
                        } else {
                            Sense::click()
                        };
                        let resp = ui.interact(
                            rect,
                            egui::Id::new(("lifeos_block_ctl", vi, tip)),
                            sense,
                        );
                        if icon == Icon::Grip {
                            if resp.is_pointer_button_down_on() {
                                bui.drag_pending = Some(vi);
                            }
                            if resp.drag_started() {
                                let vis = if bui.selected.contains(&vi) {
                                    bui.selected.clone()
                                } else {
                                    vec![vi]
                                };
                                let ranges = vis
                                    .iter()
                                    .filter_map(|i| {
                                        visible.get(*i).map(|g| g.range.clone())
                                    })
                                    .collect();
                                bui.drag = Some(crate::blockui::DragState {
                                    vis,
                                    ranges,
                                    drop_before: Some(vi),
                                    active: false,
                                });
                                bui.menu = None;
                            }
                            if resp.dragged() {
                                if let Some(drag) = &mut bui.drag {
                                    drag.active = true;
                                    if let Some(pos) = pointer_pos {
                                        drag.drop_before = group_rects
                                            .iter()
                                            .filter(|(_, r)| r.height() > 0.0)
                                            .find(|(_, r)| pos.y < r.center().y)
                                            .map(|(i, _)| *i);
                                    }
                                }
                                ui.ctx().set_cursor_icon(
                                    egui::CursorIcon::Grabbing,
                                );
                            }
                            if resp.drag_stopped() {
                                bui.drag_pending = None;
                                gutter_clicked = true;
                                if let Some(drag) = bui.drag.take() {
                                    if drag.active {
                                        let insert_before =
                                            drag.drop_before.and_then(|i| {
                                                visible
                                                    .get(i)
                                                    .map(|g| g.range.start)
                                            });
                                        if self.block_move_ranges(
                                            &drag.ranges,
                                            insert_before,
                                        ) {
                                            bui.undo_armed = true;
                                            bui.selected.clear();
                                            bui.select_anchor = None;
                                            st.active = false;
                                        }
                                    }
                                }
                            }
                        }
                        if resp.hovered() {
                            ui.painter().rect_filled(
                                rect,
                                tokens::RADIUS_CONTROL,
                                pal.hover,
                            );
                            ui.ctx()
                                .set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        let icon_rect = Rect::from_center_size(
                            rect.center(),
                            egui::vec2(
                                crate::icons::ICON_SM,
                                crate::icons::ICON_SM,
                            ),
                        );
                        crate::icons::paint(
                            ui.painter(),
                            icon,
                            icon_rect,
                            pal.secondary,
                        );
                        resp.clone().on_hover_text(tip);
                        if icon == Icon::Grip
                            && !ui.input(|i| i.pointer.primary_down())
                        {
                            bui.drag_pending = None;
                        }
                        if resp.clicked() {
                            gutter_clicked = true;
                            if icon == Icon::Plus {
                                let start =
                                    self.block_insert_below(group.range.clone());
                                st.active = true;
                                st.start = start;
                                st.text = String::new();
                                st.cursor_pending = Some((0, 0));
                                st.focus_pending = true;
                                bui.slash_forced = true;
                                bui.slash_stage =
                                    crate::blockui::SlashStage::Kinds;
                                bui.slash_sel = 0;
                                bui.undo_armed = true;
                                bui.menu = None;
                            } else if bui
                                .menu
                                .as_ref()
                                .is_some_and(|m| m.range == group.range)
                            {
                                bui.menu = None;
                            } else {
                                let screen = ui.ctx().screen_rect();
                                let mut anchor = egui::pos2(
                                    grip_rect.left(),
                                    grip_rect.bottom() + tokens::S1,
                                );
                                // Root menu: 5 rows. Flip
                                // above only when it would
                                // actually run off-screen.
                                let est_h = 5.0 * tokens::ROW_H + tokens::S2;
                                if anchor.y + est_h
                                    > screen.bottom() - tokens::S2
                                {
                                    anchor.y = (grip_rect.top()
                                        - est_h
                                        - tokens::S1)
                                        .max(screen.top() + tokens::S2);
                                }
                                bui.menu = Some(crate::blockui::BlockMenu {
                                    range: group.range.clone(),
                                    anchor,
                                    view: crate::blockui::MenuView::Root,
                                    sel: 0,
                                    filter: String::new(),
                                    filter_focus: false,
                                });
                            }
                        }
                    }
                }
            }
        }


        // Drag overlay + drop line (chunk 2): dragged blocks
        // wash clay, the drop line is a clear 2px clay rule
        // across the column with a dot at the gutter.
        if let Some(drag) = bui.drag.clone() {
            if drag.active {
                for vi in &drag.vis {
                    if let Some((_, rect)) =
                        group_rects.iter().find(|(i, _)| i == vi)
                    {
                        ui.painter().rect_filled(
                            rect.expand2(egui::vec2(tokens::S1, 2.0)),
                            tokens::RADIUS_CONTROL,
                            egui::Color32::from_rgba_unmultiplied(
                                pal.accent.r(),
                                pal.accent.g(),
                                pal.accent.b(),
                                32,
                            ),
                        );
                    }
                }
                let y = match drag.drop_before {
                    Some(vi) => group_rects
                        .iter()
                        .find(|(i, r)| *i == vi && r.height() > 0.0)
                        .map(|(_, r)| r.top() - tokens::S1),
                    None => group_rects
                        .iter()
                        .rev()
                        .find(|(_, r)| r.height() > 0.0)
                        .map(|(_, r)| r.bottom() + tokens::S1),
                };
                if let Some(y) = y {
                    let x0 = content_left - tokens::BLOCK_GUTTER;
                    let x1 = ui.max_rect().right();
                    ui.painter().hline(
                        x0..=x1,
                        y,
                        egui::Stroke::new(tokens::BLOCK_DROP_LINE_H, pal.accent),
                    );
                    ui.painter()
                        .circle_filled(egui::pos2(x0, y), 4.0, pal.accent);
                }
            }
        }

        // Multi-select keyboard + bar (chunk 2). Keys only
        // when not typing in the block editor, so Delete/Tab
        // keep their text meaning while editing.
        let selected_ranges: Vec<std::ops::Range<usize>> = bui
            .selected
            .iter()
            .filter_map(|vi| visible.get(*vi).map(|g| g.range.clone()))
            .collect();
        let move_step = |vis: &[usize], down: bool| -> Option<Option<usize>> {
            // Some(insert_before) or None for no-op.
            if vis.is_empty() {
                return None;
            }
            if down {
                let last = *vis.iter().max()?;
                let next = (last + 1..visible.len())
                    .find(|i| !vis.contains(i) && !hidden[*i])?;
                Some(match visible.get(next + 1) {
                    Some(g) => Some(g.range.start),
                    None => None,
                })
            } else {
                let first = *vis.iter().min()?;
                let prev = (0..first)
                    .rev()
                    .find(|i| !vis.contains(i) && !hidden[*i])?;
                Some(Some(visible[prev].range.start))
            }
        };
        let mut multi_action = crate::blockui::MultiAction::None;
        if !bui.selected.is_empty() && !st.active && bui.menu.is_none() {
            let focused = ui.ctx().memory(|m| m.focused());
            if focused.is_none() {
                let (esc, del, tab, shift_tab, alt_up, alt_down) =
                    ui.ctx().input_mut(|i| {
                        (
                            i.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
                            i.consume_key(egui::Modifiers::NONE, egui::Key::Delete),
                            i.consume_key(egui::Modifiers::NONE, egui::Key::Tab),
                            i.consume_key(
                                egui::Modifiers::SHIFT,
                                egui::Key::Tab,
                            ),
                            i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowUp),
                            i.consume_key(
                                egui::Modifiers::ALT,
                                egui::Key::ArrowDown,
                            ),
                        )
                    });
                if esc {
                    multi_action = crate::blockui::MultiAction::Clear;
                } else if del {
                    multi_action = crate::blockui::MultiAction::Delete;
                } else if alt_up {
                    multi_action = crate::blockui::MultiAction::Up;
                } else if alt_down {
                    multi_action = crate::blockui::MultiAction::Down;
                } else if tab || shift_tab {
                    if self.block_indent_ranges(&selected_ranges, shift_tab) {
                        bui.undo_armed = true;
                    }
                }
            }
        }
        // Alt+↑/↓ moves the block being edited, too.
        if st.active && bui.menu.is_none() {
            let (alt_up, alt_down) = ui.ctx().input_mut(|i| {
                (
                    i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowUp),
                    i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowDown),
                )
            });
            if alt_up || alt_down {
                if let Some(vi) =
                    visible.iter().position(|g| g.range.start == st.start)
                {
                    if let Some(insert_before) = move_step(&[vi], alt_down) {
                        let range = visible[vi].range.clone();
                        if self.block_move_ranges(&[range], insert_before) {
                            bui.undo_armed = true;
                            st.active = false;
                        }
                    }
                }
            }
        }
        bui.multi_rect = None;
        if !bui.selected.is_empty() {
            let anchor = egui::pos2(
                clip.center().x - 170.0,
                clip.bottom() - tokens::BLOCK_TOOLBAR_H - tokens::S4,
            );
            let ctx = ui.ctx().clone();
            let (bar_action, rect) =
                crate::blockui::multi_bar(&ctx, pal, &mut bui, anchor);
            bui.multi_rect = Some(rect);
            if clicked_pos.is_some_and(|pos| rect.expand(tokens::S1).contains(pos)) {
                gutter_clicked = true;
            }
            if !matches!(bar_action, crate::blockui::MultiAction::None) {
                multi_action = bar_action;
            }
        }
        match multi_action {
            crate::blockui::MultiAction::None => {}
            crate::blockui::MultiAction::Clear => {
                bui.selected.clear();
                bui.select_anchor = None;
                bui.multi_turn_open = false;
            }
            crate::blockui::MultiAction::Delete => {
                if self.block_delete_ranges(&selected_ranges) {
                    bui.undo_armed = true;
                }
                bui.selected.clear();
                bui.select_anchor = None;
                st.active = false;
            }
            crate::blockui::MultiAction::Up
            | crate::blockui::MultiAction::Down => {
                let down =
                    matches!(multi_action, crate::blockui::MultiAction::Down);
                if let Some(insert_before) = move_step(&bui.selected, down) {
                    if self.block_move_ranges(&selected_ranges, insert_before) {
                        bui.undo_armed = true;
                        bui.selected.clear();
                        bui.select_anchor = None;
                        st.active = false;
                    }
                }
            }
            crate::blockui::MultiAction::TurnInto(kind) => {
                if self.block_convert_ranges(&selected_ranges, kind) {
                    bui.undo_armed = true;
                }
            }
        }

        // Dropped image files (chunk 2): copy into assets/
        // and insert below the editing/last block, one undo
        // entry for the whole drop. Hover shows a quiet
        // outline so the target is clear.
        {
            let (hovering, dropped) = ui.ctx().input(|i| {
                (
                    !i.raw.hovered_files.is_empty(),
                    i.raw.dropped_files.clone(),
                )
            });
            if hovering {
                ui.painter().rect_stroke(
                    clip.shrink(tokens::S2),
                    tokens::RADIUS_CARD,
                    egui::Stroke::new(2.0, pal.accent),
                );
                ui.painter().text(
                    clip.center(),
                    egui::Align2::CENTER_CENTER,
                    "Drop image to add it to this note",
                    tokens::TYPE_UI.font_id(),
                    pal.text,
                );
            }
            let image_paths: Vec<std::path::PathBuf> = dropped
                .iter()
                .filter_map(|f| f.path.clone())
                .filter(|path| {
                    path.extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(|e| {
                            matches!(
                                e.to_ascii_lowercase().as_str(),
                                "png" | "jpg" | "jpeg"
                            )
                        })
                })
                .collect();
            if !image_paths.is_empty() {
                let after = if st.active {
                    Some(st.start..st.start + st.text.len())
                } else {
                    visible.last().map(|g| g.range.clone())
                };
                let mut blocks_md: Vec<String> = Vec::new();
                for path in &image_paths {
                    if let Some(link) = self.block_copy_dropped_image(path) {
                        let alt = path
                            .file_stem()
                            .map(|s| s.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        blocks_md.push(format!("![{alt}](<{link}>)"));
                    }
                }
                if let (Some(range), false) = (after, blocks_md.is_empty()) {
                    let before = self.body_buf.clone();
                    let (after_buf, _) = crate::blocks::insert_after(
                        &before,
                        range,
                        &blocks_md.join("\n\n"),
                    );
                    self.block_undo.push(crate::blocks::UndoEntry {
                        label: "Insert image".to_string(),
                        docs: vec![crate::blocks::DocSnap {
                            rel: self.open_note.clone(),
                            before,
                            after: after_buf.clone(),
                        }],
                    });
                    self.body_buf = after_buf;
                    self.dirty = true;
                    self.last_edit = Some(Instant::now());
                    bui.undo_armed = true;
                    st.active = false;
                    self.status =
                        "Image added to assets/ — Ctrl+Z to undo".to_string();
                }
            }
        }

        // Handle menu (foreground popover). Outside click
        // closes it; the grip click that opened it is exempt.
        if bui.menu.is_some() {
            if let Some(pos) = clicked_pos {
                let inside = bui
                    .menu_rect
                    .is_some_and(|r| r.expand(tokens::S1).contains(pos));
                if !inside && !gutter_clicked {
                    bui.menu = None;
                    bui.menu_rect = None;
                }
            }
        }
        let menu_was_open = bui.menu.is_some();
        if bui.menu.is_some() {
            let ctx = ui.ctx().clone();
            match self.block_menu(&ctx, pal, &mut bui) {
                crate::blockui::MenuOutcome::None => {}
                crate::blockui::MenuOutcome::CloseEditor => {
                    st.active = false;
                }
                crate::blockui::MenuOutcome::FocusBlock {
                    start,
                    text,
                    cursor,
                } => {
                    st.active = true;
                    st.start = start;
                    st.text = text;
                    st.cursor_pending = Some((cursor, cursor));
                    st.focus_pending = true;
                }
            }
        }

        // Click handling (Ctrl+click is for links). Gutter
        // controls, the open menu and toggle folds own
        // their clicks.
        let click_suppressed = gutter_clicked
            || fold_clicked
            || menu_was_open
            || clicked_pos.is_some_and(|pos| {
                pos.x < content_left
                    || bui
                        .menu_rect
                        .is_some_and(|r| r.expand(tokens::S1).contains(pos))
                    || bui
                        .toolbar_rect
                        .is_some_and(|r| r.expand(tokens::S1).contains(pos))
                    || bui
                        .multi_rect
                        .is_some_and(|r| r.expand(tokens::S1).contains(pos))
            });
        // Shift+click multi-selects (chunk 2): with an anchor
        // it selects the range, otherwise it toggles the
        // block. A plain click elsewhere clears the selection.
        if shift && !ctrl && !click_suppressed {
            if let Some(pos) = clicked_pos.filter(|pos| clip.contains(*pos)) {
                let hit = group_rects
                    .iter()
                    .find(|(_, r)| r.height() > 0.0 && r.contains(pos))
                    .map(|(vi, _)| *vi);
                if let Some(vi) = hit {
                    match bui.select_anchor {
                        Some(anchor) if anchor != vi => {
                            let (lo, hi) = (anchor.min(vi), anchor.max(vi));
                            bui.selected = (lo..=hi)
                                .filter(|i| !hidden[*i])
                                .collect();
                        }
                        _ => {
                            if let Some(at) =
                                bui.selected.iter().position(|i| *i == vi)
                            {
                                bui.selected.remove(at);
                            } else {
                                bui.selected.push(vi);
                                bui.selected.sort_unstable();
                            }
                            bui.select_anchor = Some(vi);
                        }
                    }
                    st.active = false;
                    ui.ctx()
                        .memory_mut(|m| m.surrender_focus(egui::Id::new(LIVE_EDIT_WIDGET)));
                    self.status = format!(
                        "{} blocks selected — drag, Alt+↑/↓, Tab, Delete, Esc",
                        bui.selected.len()
                    );
                }
            }
        }
        if let Some(pos) = clicked_pos.filter(|_| !ctrl && !shift && !click_suppressed) {
            // Plain click clears any multi-selection.
            if !bui.selected.is_empty() && clip.contains(pos) {
                bui.selected.clear();
                bui.select_anchor = None;
                bui.multi_turn_open = false;
            }
            let in_editor = st
                .editor_rect
                .is_some_and(|r| r.expand(tokens::S1).contains(pos));
            if !in_editor && clip.contains(pos) {
                let hit = group_rects
                    .iter()
                    .find(|(_, r)| r.height() > 0.0 && r.contains(pos))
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
                                // Guard: a menu action this
                                // frame may have shrunk the
                                // buffer under stale ranges.
                                if let Some(raw) =
                                    self.body_buf.get(g.range.clone())
                                {
                                    let cur =
                                        crate::liveedit::cursor_from_fraction(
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

        // C8 perf: frame time of this rendered view, logged
        // when SUTRA_BLOCK_PERF=<path> is set (QA only).
        {
            let ms = perf_start.elapsed().as_secs_f64() * 1000.0;
            bui.perf_frames += 1;
            bui.perf_total_ms += ms;
            bui.perf_max_ms = bui.perf_max_ms.max(ms);
            if bui.perf_frames % 30 == 0 {
                if let Ok(path) = std::env::var("SUTRA_BLOCK_PERF") {
                    let avg = bui.perf_total_ms / bui.perf_frames as f64;
                    let _ = std::fs::write(
                        path,
                        format!(
                            "frames={} avg_ms={:.3} max_ms={:.3} blocks={} rendered={} culled={}\n",
                            bui.perf_frames,
                            avg,
                            bui.perf_max_ms,
                            visible.len(),
                            perf_rendered,
                            perf_culled
                        ),
                    );
                }
            }
        }
        ui.ctx().data_mut(|d| {
            d.insert_temp(id, st);
            d.insert_temp(bui_id, bui);
        });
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
        bui: &mut crate::blockui::BlockUiState,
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

        // Slash menu trigger (Step 4): `/query` alone on its
        // line, or the forced menu from the hover + button.
        let slash_trigger = if sel_lo == sel_hi {
            crate::blocks::slash_trigger(&st.text, sel_hi).or_else(|| {
                if bui.slash_forced && st.text.is_empty() {
                    Some(crate::blocks::SlashTrigger {
                        range: 0..0,
                        query: String::new(),
                    })
                } else {
                    None
                }
            })
        } else {
            None
        };
        if slash_trigger.is_none() {
            bui.slash_stage = crate::blockui::SlashStage::Kinds;
            bui.slash_dismissed = None;
            if !st.text.is_empty() {
                bui.slash_forced = false;
            }
        }
        let slash_open = slash_trigger.as_ref().is_some_and(|t| {
            bui.slash_dismissed.as_deref() != Some(t.query.as_str())
        });
        if let Some(t) = &slash_trigger {
            if bui.slash_query_seen != t.query {
                bui.slash_query_seen = t.query.clone();
                bui.slash_sel = 0;
                if bui.slash_dismissed.as_deref() != Some(t.query.as_str()) {
                    bui.slash_dismissed = None;
                }
            }
        }
        let slash_count = match bui.slash_stage {
            crate::blockui::SlashStage::Kinds => slash_trigger
                .as_ref()
                .map(|t| crate::blocks::filtered_kinds(&t.query).len())
                .unwrap_or(0),
            crate::blockui::SlashStage::Notes => slash_trigger
                .as_ref()
                .map(|t| {
                    let q = t.query.to_lowercase();
                    self.vault_note_targets()
                        .iter()
                        .filter(|(rel, title)| {
                            q.split_whitespace().all(|w| {
                                title.to_lowercase().contains(w)
                                    || rel.to_lowercase().contains(w)
                            })
                        })
                        .count()
                })
                .unwrap_or(0),
        };
        let mut slash_apply: Option<crate::blockui::SlashChoice> = None;
        let mut paste_image_link: Option<String> = None;
        let mut consume_text_space = false;

        // Intercept keys before the TextEdit sees them.
        let events = ui.input(|i| i.events.clone());
        // Shortcut-then-space (#, -, [], ```, --- …) and
        // undo-arming: plain typing hands Ctrl+Z back to
        // the TextEdit.
        for ev in &events {
            if let egui::Event::Text(t) = ev {
                if t == " " && !slash_open && sel_lo == sel_hi {
                    if let Some((text, cur)) =
                        crate::blocks::shortcut_convert(&st.text, sel_hi)
                    {
                        let before = self.body_buf.clone();
                        let after = crate::liveedit::splice(
                            &before,
                            st.start..st.start + prev_len,
                            &text,
                        );
                        self.block_undo.push(crate::blocks::UndoEntry {
                            label: "Convert block".to_string(),
                            docs: vec![crate::blocks::DocSnap {
                                rel: self.open_note.clone(),
                                before,
                                after,
                            }],
                        });
                        st.text = text;
                        st.cursor_pending = Some((cur, cur));
                        transformed = true;
                        consume_text_space = true;
                        bui.undo_armed = true;
                    }
                }
                if !consume_text_space {
                    bui.undo_armed = false;
                }
            }
        }
        if consume_text_space {
            ui.input_mut(|i| {
                i.events
                    .retain(|e| !matches!(e, egui::Event::Text(t) if t == " "));
            });
        }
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
            // The link prompt owns the keyboard while open;
            // editor intercepts must not eat its Enter/Tab.
            if bui.link_prompt.is_some() && *key != egui::Key::Escape {
                continue;
            }
            match key {
                egui::Key::Escape if bui.link_prompt.is_some() => {
                    bui.link_prompt = None;
                    st.focus_pending = true;
                    consume.push(*key);
                }
                egui::Key::Escape if slash_open => {
                    if let Some(t) = &slash_trigger {
                        bui.slash_dismissed = Some(t.query.clone());
                    }
                    bui.slash_forced = false;
                    consume.push(*key);
                }
                egui::Key::Escape => {
                    outcome = LiveOutcome::Close;
                    consume.push(*key);
                }
                egui::Key::ArrowDown if slash_open => {
                    if slash_count > 0 {
                        bui.slash_sel = (bui.slash_sel + 1).min(slash_count - 1);
                    }
                    consume.push(*key);
                }
                egui::Key::ArrowUp if slash_open => {
                    bui.slash_sel = bui.slash_sel.saturating_sub(1);
                    consume.push(*key);
                }
                egui::Key::Enter | egui::Key::Tab
                    if slash_open && !modifiers.shift =>
                {
                    if let Some(t) = &slash_trigger {
                        slash_apply = match bui.slash_stage {
                            crate::blockui::SlashStage::Kinds => {
                                crate::blocks::filtered_kinds(&t.query)
                                    .get(bui.slash_sel)
                                    .map(|k| {
                                        crate::blockui::SlashChoice::Kind(*k)
                                    })
                            }
                            crate::blockui::SlashStage::Notes => {
                                let q = t.query.to_lowercase();
                                self.vault_note_targets()
                                    .into_iter()
                                    .filter(|(rel, title)| {
                                        q.split_whitespace().all(|w| {
                                            title.to_lowercase().contains(w)
                                                || rel.to_lowercase().contains(w)
                                        })
                                    })
                                    .nth(bui.slash_sel)
                                    .map(|(rel, _)| {
                                        crate::blockui::SlashChoice::Note(rel)
                                    })
                            }
                        };
                    }
                    consume.push(*key);
                }
                egui::Key::B if modifiers.ctrl && !modifiers.shift => {
                    let (text, lo, hi) =
                        crate::liveedit::bold_toggle(&st.text, sel_lo, sel_hi);
                    let before = self.body_buf.clone();
                    let after = crate::liveedit::splice(
                        &before,
                        st.start..st.start + prev_len,
                        &text,
                    );
                    self.push_undo_entry("Format selection", before, after);
                    st.text = text;
                    st.cursor_pending = Some((lo, hi));
                    transformed = true;
                    bui.undo_armed = true;
                    consume.push(*key);
                }
                egui::Key::I if modifiers.ctrl && !modifiers.shift => {
                    let (text, lo, hi) = crate::liveedit::wrap_toggle(
                        &st.text,
                        sel_lo,
                        sel_hi,
                        "*",
                    );
                    let before = self.body_buf.clone();
                    let after = crate::liveedit::splice(
                        &before,
                        st.start..st.start + prev_len,
                        &text,
                    );
                    self.push_undo_entry("Format selection", before, after);
                    st.text = text;
                    st.cursor_pending = Some((lo, hi));
                    transformed = true;
                    bui.undo_armed = true;
                    consume.push(*key);
                }
                egui::Key::V if modifiers.ctrl && !modifiers.shift => {
                    // Image paste (chunk 2): egui only exposes
                    // clipboard text, so read the clipboard
                    // directly. Text on the clipboard wins —
                    // only an image-only clipboard inserts.
                    if let Some(link) = paste_clipboard_image(self) {
                        paste_image_link = Some(link);
                        consume.push(*key);
                    }
                }
                egui::Key::Tab => {
                    // Nest/unnest (chunk 2): list lines indent
                    // per line; a bare cursor in a nestable
                    // block indents the whole block. One undo
                    // entry either way.
                    let nested = crate::liveedit::indent_lines(
                        &st.text,
                        sel_lo,
                        sel_hi,
                        modifiers.shift,
                    )
                    .or_else(|| {
                        crate::blocks::indent_block(&st.text, modifiers.shift)
                            .map(|text| {
                                let shift = if modifiers.shift { -2isize } else { 2 };
                                let adj = |c: usize| {
                                    (c as isize + shift).max(0) as usize
                                };
                                (text, adj(sel_lo), adj(sel_hi))
                            })
                    });
                    match nested {
                        Some((text, lo, hi)) => {
                            if text != st.text {
                                let before = self.body_buf.clone();
                                let after = crate::liveedit::splice(
                                    &before,
                                    st.start..st.start + prev_len,
                                    &text,
                                );
                                self.push_undo_entry(
                                    if modifiers.shift {
                                        "Unnest block"
                                    } else {
                                        "Nest block"
                                    },
                                    before,
                                    after,
                                );
                                bui.undo_armed = true;
                            }
                            st.text = text;
                            st.cursor_pending = Some((lo, hi));
                        }
                        None if !modifiers.shift => {
                            // Heading/code/etc: two spaces at
                            // cursor (plain typing, no undo entry).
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
            let strip_paste = paste_image_link.is_some();
            ui.input_mut(|i| {
                i.events.retain(|e| {
                    !matches!(e, egui::Event::Key { key, pressed: true, .. } if consume.contains(key))
                        && !(strip_paste && matches!(e, egui::Event::Paste(_)))
                });
            });
        }

        let role = match heading_level {
            Some(1) => tokens::TYPE_H1,
            Some(2) => tokens::TYPE_H2,
            Some(_) => tokens::TYPE_H3,
            None => tokens::TYPE_BODY,
        };
        let symbol_color = pal.meta;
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
            .hint_text("Write, or type / for blocks")
            .desired_width(f32::INFINITY)
            .desired_rows(rows)
            .show(ui);
        st.editor_rect = Some(output.response.rect);
        // Slash menu popup + applying a choice (keyboard
        // choice was captured above; mouse choice comes
        // from the popup). Anchor under the slash line.
        if slash_apply.is_none() && slash_open {
            if let (Some(trigger), Some(rect)) = (&slash_trigger, st.editor_rect) {
                let line_idx = st.text[..trigger.range.start]
                    .matches('\n')
                    .count();
                let mut anchor = egui::pos2(
                    rect.left(),
                    rect.top()
                        + (line_idx as f32 + 1.0) * role.line_height
                        + tokens::S1,
                );
                let screen = ui.ctx().screen_rect();
                let est_h = (slash_count.min(11) as f32) * tokens::ROW_H
                    + tokens::S2
                    + if bui.slash_stage == crate::blockui::SlashStage::Notes {
                        tokens::TYPE_CAPTION.line_height
                    } else {
                        0.0
                    };
                if anchor.y + est_h > screen.bottom() - tokens::S2 {
                    anchor.y = (rect.top() - est_h - tokens::S1)
                        .max(screen.top() + tokens::S2);
                }
                let ctx = ui.ctx().clone();
                let query = trigger.query.clone();
                slash_apply = self.slash_menu(&ctx, pal, bui, anchor, &query);
            }
        }
        if let (Some(choice), Some(trigger)) = (slash_apply, &slash_trigger) {
            use crate::blockui::SlashChoice;
            let apply_kind = |app: &mut SutraApp,
                              st: &mut LiveEditState,
                              kind: crate::blocks::BlockKind,
                              extra: Option<&str>|
             -> bool {
                let (new_text, cur) =
                    crate::blocks::apply_slash(&st.text, trigger, kind, extra);
                // Undo restores the block without the slash
                // query; trailing words stay.
                let before = crate::liveedit::splice(
                    &app.body_buf,
                    st.start + trigger.range.start
                        ..st.start + trigger.range.end,
                    "",
                );
                let after = crate::liveedit::splice(
                    &app.body_buf,
                    st.start..st.start + prev_len,
                    &new_text,
                );
                app.block_undo.push(crate::blocks::UndoEntry {
                    label: format!(
                        "Insert {} block",
                        kind.label().to_lowercase()
                    ),
                    docs: vec![crate::blocks::DocSnap {
                        rel: app.open_note.clone(),
                        before,
                        after,
                    }],
                });
                st.text = new_text;
                st.cursor_pending = Some((cur, cur));
                true
            };
            let applied = match choice {
                SlashChoice::Kind(crate::blocks::BlockKind::LinkNote)
                    if bui.slash_stage == crate::blockui::SlashStage::Kinds =>
                {
                    // Second stage: keep `/`, filter notes
                    // with what the user types next.
                    st.text = crate::liveedit::splice(
                        &st.text,
                        trigger.range.clone(),
                        "/",
                    );
                    let cur = st.text[..trigger.range.start + 1]
                        .chars()
                        .count();
                    st.cursor_pending = Some((cur, cur));
                    bui.slash_stage = crate::blockui::SlashStage::Notes;
                    bui.slash_sel = 0;
                    bui.slash_query_seen = String::new();
                    true
                }
                SlashChoice::Kind(crate::blocks::BlockKind::Image) => {
                    match self.block_pick_image_link() {
                        Some(link) => apply_kind(
                            self,
                            st,
                            crate::blocks::BlockKind::Image,
                            Some(&link),
                        ),
                        None => {
                            bui.slash_dismissed = Some(trigger.query.clone());
                            false
                        }
                    }
                }
                SlashChoice::Kind(kind) => apply_kind(self, st, kind, None),
                SlashChoice::Note(rel) => {
                    let link = self.block_note_link(&rel);
                    apply_kind(
                        self,
                        st,
                        crate::blocks::BlockKind::LinkNote,
                        Some(&link),
                    )
                }
            };
            if applied {
                transformed = true;
                // Staying in the Notes stage (just switched
                // to it) is the one non-final apply.
                let switched_to_notes = bui.slash_stage
                    == crate::blockui::SlashStage::Notes
                    && st.text.trim_start().starts_with('/');
                if !switched_to_notes {
                    bui.slash_forced = false;
                    bui.slash_stage = crate::blockui::SlashStage::Kinds;
                    bui.undo_armed = true;
                }
            }
        }
        // Selection toolbar (chunk 2): shown while text is
        // selected in the editing block (or the link prompt
        // is open), anchored above the block — egui gives no
        // selection rect, so above-the-block is the honest
        // anchor. Ctrl+K stays search; it is never claimed.
        bui.toolbar_rect = None;
        {
            let cur_sel = output
                .state
                .cursor
                .char_range()
                .map(|r| {
                    (
                        r.primary.index.min(r.secondary.index),
                        r.primary.index.max(r.secondary.index),
                    )
                })
                .unwrap_or((sel_lo, sel_hi));
            if cur_sel.0 != cur_sel.1 {
                bui.toolbar_sel = Some(cur_sel);
            }
            let show = !slash_open
                && (cur_sel.0 != cur_sel.1 || bui.link_prompt.is_some());
            if show {
                if let Some(rect) = st.editor_rect {
                    let screen = ui.ctx().screen_rect();
                    let mut anchor = egui::pos2(
                        rect.left(),
                        rect.top() - tokens::BLOCK_TOOLBAR_H - tokens::S2,
                    );
                    if anchor.y < screen.top() + tokens::S2 {
                        anchor.y = rect.bottom() + tokens::S2;
                    }
                    let ctx = ui.ctx().clone();
                    let (action, trect) =
                        crate::blockui::selection_toolbar(&ctx, pal, bui, anchor);
                    bui.toolbar_rect = Some(trect);
                    let sel = bui.toolbar_sel.unwrap_or(cur_sel);
                    let mut apply_wrap = |app: &mut SutraApp,
                                          st: &mut LiveEditState,
                                          text: String,
                                          lo: usize,
                                          hi: usize| {
                        let before = app.body_buf.clone();
                        let after = crate::liveedit::splice(
                            &before,
                            st.start..st.start + prev_len,
                            &text,
                        );
                        app.push_undo_entry("Format selection", before, after);
                        st.text = text;
                        st.cursor_pending = Some((lo, hi));
                        st.focus_pending = true;
                    };
                    match action {
                        crate::blockui::ToolbarAction::None => {}
                        crate::blockui::ToolbarAction::Wrap(marker) => {
                            let (text, lo, hi) = crate::liveedit::wrap_toggle(
                                &st.text, sel.0, sel.1, marker,
                            );
                            apply_wrap(self, st, text, lo, hi);
                            transformed = true;
                            bui.undo_armed = true;
                            bui.toolbar_sel = Some((lo, hi));
                        }
                        crate::blockui::ToolbarAction::OpenLink => {
                            bui.link_prompt = Some(crate::blockui::LinkPrompt {
                                lo: sel.0,
                                hi: sel.1,
                                url: String::new(),
                                focus: true,
                            });
                        }
                        crate::blockui::ToolbarAction::ApplyLink(url) => {
                            if let Some(prompt) = bui.link_prompt.take() {
                                let (text, lo, hi) = crate::liveedit::link_wrap(
                                    &st.text, prompt.lo, prompt.hi, &url,
                                );
                                apply_wrap(self, st, text, lo, hi);
                                transformed = true;
                                bui.undo_armed = true;
                                bui.toolbar_sel = Some((lo, hi));
                            }
                        }
                        crate::blockui::ToolbarAction::CancelLink => {
                            if let Some(prompt) = bui.link_prompt.take() {
                                st.cursor_pending = Some((prompt.lo, prompt.hi));
                                st.focus_pending = true;
                            }
                        }
                    }
                }
            } else if bui.link_prompt.is_none() {
                bui.toolbar_sel = None;
            }
        }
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
        if let Some(link) = paste_image_link {
            // Pasted image becomes its own block below.
            let range = st.start..st.start + st.text.len();
            self.block_insert_image_after(range, "pasted image", &link);
            bui.undo_armed = true;
            outcome = LiveOutcome::Close;
        }
        outcome
    }
}

enum TabClick {
    None,
    Activate,
    Close,
}

/// What one rendered tab reported back to the strip.
struct TabOutcome {
    click: TabClick,
    rect: Rect,
    drag_started: bool,
    drag_delta_x: f32,
    drag_stopped: bool,
    pointer_x: Option<f32>,
}

/// One tab in the strip: icon + truncated label, active = cream
/// bottom border only, × on hover/active (Home has none).
/// Closable tabs always reserve TAB_CLOSE_RESERVE for the ×,
/// so hover/active never shifts this tab or its neighbours
/// (Round 3 §2.7). Non-Home tabs drag to reorder; while
/// dragging, the tab paints at `drag_offset_x` from its slot.
#[allow(clippy::too_many_arguments)]
fn render_tab(
    ui: &mut egui::Ui,
    pal: &Palette,
    icon: Icon,
    label: &str,
    active: bool,
    closable: bool,
    tab_w: f32,
    drag_offset_x: f32,
    note_icon: Option<(&str, &str)>, // (rel, icon value)
    snap: &crate::noteui::IconSnapshot,
    wanted_images: &mut std::collections::HashSet<(String, u32, u32)>,
) -> TabOutcome {
    let font = FontId::proportional(12.5);
    let text_w = tab_w
        - tokens::TAB_ICON_SLOT
        - if closable { tokens::TAB_CLOSE_RESERVE } else { 0.0 };
    let sense = if closable {
        Sense::click_and_drag()
    } else {
        Sense::click()
    };
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(tab_w, tokens::ROW_H), sense);
    let paint_rect = rect.translate(egui::vec2(drag_offset_x, 0.0));
    if drag_offset_x != 0.0 {
        // Lifted while dragging, so it reads over its neighbours.
        ui.painter()
            .rect_filled(paint_rect, tokens::RADIUS_CONTROL, pal.elevated);
    }
    // Hover brightens over 100ms; the active underline is
    // painted by the strip so it can slide between tabs.
    let hover_t = crate::motion::hover_t(ui, resp.id, resp.hovered());
    let color = if active {
        pal.text
    } else {
        crate::motion::lerp(pal.muted, pal.text, hover_t)
    };
    let icon_rect = Rect::from_min_size(
        paint_rect.min + egui::vec2(0.0, 9.0),
        egui::vec2(crate::icons::ICON_SM, crate::icons::ICON_SM),
    );
    // Note tabs show the note's own icon (Step 3); every
    // other tab keeps its view glyph.
    match note_icon {
        Some((rel, value)) => {
            crate::noteui::paint_icon_snapshot(
                ui,
                icon_rect,
                Some(value),
                Some(rel),
                snap,
                icon,
                color,
                wanted_images,
            );
        }
        None => crate::icons::paint(ui.painter(), icon, icon_rect, color),
    }
    let mut job = egui::text::LayoutJob::default();
    job.append(
        label,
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
    ui.painter().galley(
        paint_rect.min + egui::vec2(tokens::TAB_ICON_SLOT, 9.0),
        galley,
        color,
    );
    let close_rect = Rect::from_min_size(
        egui::pos2(paint_rect.right() - 20.0, paint_rect.top() + 6.0),
        egui::vec2(20.0, 20.0),
    );
    if closable && (active || resp.hovered() || drag_offset_x != 0.0) {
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
    let mut click = TabClick::None;
    if resp.clicked() {
        let on_close = closable
            && resp
                .interact_pointer_pos()
                .is_some_and(|pos| close_rect.expand(2.0).contains(pos));
        if on_close {
            click = TabClick::Close;
        } else if !active {
            click = TabClick::Activate;
        }
    }
    let outcome = TabOutcome {
        click,
        rect,
        drag_started: resp.drag_started(),
        drag_delta_x: if resp.dragged() {
            resp.drag_delta().x
        } else {
            0.0
        },
        drag_stopped: resp.drag_stopped(),
        pointer_x: resp.interact_pointer_pos().map(|pos| pos.x),
    };
    if closable {
        resp.on_hover_text(format!("{label} · drag to reorder"));
    } else {
        resp.on_hover_text(label);
    }
    outcome
}

/// Where a dragged tab lands for a pointer x: count the tab
/// centres left of the pointer, clamped so Home stays pinned
/// first and the drop stays inside the strip.
fn tab_drop_index(centres: &[f32], pointer_x: f32) -> usize {
    if centres.len() < 2 {
        return 0;
    }
    centres
        .iter()
        .filter(|c| **c < pointer_x)
        .count()
        .clamp(1, centres.len() - 1)
}

/// The active tab's cream underline, sliding to the newly
/// active tab over 220ms (§3) with ease-out. Position and
/// width glide in screen space; first sight snaps. Subtle
/// snaps (opacity only).
fn paint_tab_underline(ui: &egui::Ui, pal: &Palette, rects: &[Rect], active: usize) {
    let Some(target) = rects.get(active) else {
        return;
    };
    let x = crate::motion::glide_travel(
        ui.ctx(),
        egui::Id::new("tab_underline_x"),
        target.left(),
        tokens::MOTION_TAB_SECS,
    );
    let w = crate::motion::glide_travel(
        ui.ctx(),
        egui::Id::new("tab_underline_w"),
        target.width(),
        tokens::MOTION_TAB_SECS,
    );
    ui.painter().hline(
        x..=(x + w),
        target.bottom() - 1.0,
        Stroke::new(2.0, pal.text),
    );
}

#[cfg(test)]
mod tab_drop_tests {
    use super::tab_drop_index;

    #[test]
    fn drop_index_clamps_home_pinned_and_inside_strip() {
        let centres = [40.0, 120.0, 220.0, 320.0];
        // Far left / over Home: lands right after Home.
        assert_eq!(tab_drop_index(&centres, 0.0), 1);
        assert_eq!(tab_drop_index(&centres, 60.0), 1);
        // Between centres.
        assert_eq!(tab_drop_index(&centres, 170.0), 2);
        assert_eq!(tab_drop_index(&centres, 270.0), 3);
        // Far right: last slot, never past the end.
        assert_eq!(tab_drop_index(&centres, 999.0), 3);
        // Home alone cannot move.
        assert_eq!(tab_drop_index(&[40.0], 999.0), 0);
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
                // Switch tab/view (§3): content fades in and
                // rises 8px over 220ms while the underline
                // slides. Home staggers its sections instead
                // (home_view), so it is not double-faded.
                // Visual-only: typing/clicks are never blocked
                // or offset. Subtle fades only; Off is instant.
                let view = self.active_view();
                let view_key = match &view {
                    TabView::Home => "home".to_string(),
                    TabView::Tasks => "tasks".to_string(),
                    TabView::Board => "board".to_string(),
                    TabView::Calendar => "calendar".to_string(),
                    TabView::Page(id) => format!("page:{id}"),
                    TabView::Note(rel) => format!("note:{rel}"),
                };
                let (view_opacity, view_rise) = if view == TabView::Home {
                    (1.0, 0.0)
                } else {
                    crate::motion::view_t(ui.ctx(), &view_key)
                };
                egui::Frame::none()
                    .inner_margin(egui::Margin::symmetric(self.centre_margin, 0.0))
                    .show(ui, |ui| {
                        crate::motion::translate(
                            ui,
                            egui::vec2(0.0, view_rise),
                            |ui| {
                                ui.scope(|ui| {
                                    ui.set_opacity(view_opacity);
                                    match view {
                                        TabView::Home => self.home_view(ui),
                                        TabView::Page(_) => self.page_view(ui),
                                        TabView::Note(_) => self.note_view(ui),
                                        TabView::Tasks => self.tasks_view(ui),
                                        TabView::Board => self.board_view(ui),
                                        TabView::Calendar => {
                                            self.calendar_view(ui);
                                        }
                                    }
                                });
                            },
                        );
                    });
            });
    }

    fn tab_label_icon(&self, tab: &TabView) -> (Icon, String) {
        match tab {
            TabView::Home => (Icon::Home, "Home".to_string()),
            TabView::Calendar => (Icon::Calendar, "Calendar".to_string()),
            TabView::Tasks => (Icon::Tasks, "To Do".to_string()),
            TabView::Board => (Icon::Board, "Kanban".to_string()),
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
    /// brightens). Small × to close (Home stays, pinned first).
    /// Equal 18px gaps; closable tabs reserve close-button space
    /// at all times so nothing shifts on hover/active; non-Home
    /// tabs drag to reorder and the order persists (ui.tabs).
    /// Opening something already open focuses its tab — that
    /// logic lives in app.rs.
    fn tab_strip(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal();
        let mut activate: Option<usize> = None;
        let mut close: Option<usize> = None;
        let mut reorder: Option<(usize, usize)> = None;
        // Measure first: when the tabs fit, the strip is a plain
        // row and the empty remainder is a real widget — with the
        // title bar hidden it drags the window and double-click
        // maximises (Final Phase 3). When tabs overflow there is
        // no empty part, so the scrolling strip stays as before.
        // Note icons for tabs (Step 3), from the background
        // metadata cache; first sighting registers interest
        // and the icon appears a frame or two later.
        let snap = self.icon_snapshot(ui.ctx());
        let mut wanted_images: std::collections::HashSet<(String, u32, u32)> =
            std::collections::HashSet::new();
        let tabs: Vec<(Icon, String, bool, f32, Option<(String, String)>)> = self
            .tabs
            .clone()
            .iter()
            .map(|tab| {
                let (icon, label) = self.tab_label_icon(tab);
                let note_icon = match tab {
                    TabView::Note(rel) => {
                        self.note_meta_wanted.insert(rel.clone());
                        snap.note_icons
                            .get(rel)
                            .map(|v| (rel.clone(), v.clone()))
                    }
                    _ => None,
                };
                let closable = *tab != TabView::Home;
                let font = FontId::proportional(12.5);
                let text_w = ui
                    .fonts(|f| {
                        f.layout_no_wrap(label.clone(), font, pal.text)
                            .size()
                            .x
                    })
                    .min(tokens::TAB_LABEL_MAX);
                let tab_w = tokens::TAB_ICON_SLOT
                    + text_w
                    + if closable {
                        tokens::TAB_CLOSE_RESERVE
                    } else {
                        0.0
                    };
                (icon, label, closable, tab_w, note_icon)
            })
            .collect();
        // Inset + tabs + equal gaps (+ slack for the remainder
        // widget's own item spacing when everything fits).
        let tabs_w: f32 = 16.0
            + tabs.iter().map(|t| t.3).sum::<f32>()
            + tokens::TAB_GAP * tabs.len() as f32;
        let fits = tabs_w <= ui.available_width();
        let active_tab = self.active_tab;
        ui.add_space(8.0);

        // Render one row of tabs; returns their slot rects.
        // Drag state lives on the app so the offset survives
        // across frames; the drop index comes from the pointer
        // against the slot centres.
        let mut render_row = |ui: &mut egui::Ui,
                              app_drag: &mut Option<(usize, f32)>,
                              activate: &mut Option<usize>,
                              close: &mut Option<usize>,
                              reorder: &mut Option<(usize, usize)>|
         -> Vec<Rect> {
            ui.spacing_mut().item_spacing.x = tokens::TAB_GAP;
            ui.add_space(16.0);
            let mut rects = Vec::new();
            let mut outcomes = Vec::new();
            for (i, (icon, label, closable, tab_w, note_icon)) in
                tabs.iter().enumerate()
            {
                let offset = match *app_drag {
                    Some((from, off)) if from == i => off,
                    _ => 0.0,
                };
                let out = render_tab(
                    ui,
                    &pal,
                    *icon,
                    label,
                    i == active_tab,
                    *closable,
                    *tab_w,
                    offset,
                    note_icon
                        .as_ref()
                        .map(|(rel, value)| (rel.as_str(), value.as_str())),
                    &snap,
                    &mut wanted_images,
                );
                rects.push(out.rect);
                outcomes.push(out);
            }
            let centres: Vec<f32> = rects.iter().map(|r| r.center().x).collect();
            for (i, out) in outcomes.iter().enumerate() {
                match out.click {
                    TabClick::Close => *close = Some(i),
                    TabClick::Activate => *activate = Some(i),
                    TabClick::None => {}
                }
                if out.drag_started && tabs[i].2 {
                    *app_drag = Some((i, 0.0));
                }
                if let Some((from, off)) = app_drag.as_mut() {
                    if *from == i {
                        *off += out.drag_delta_x;
                    }
                }
                if out.drag_stopped {
                    if let Some((from, _)) = app_drag.take() {
                        if from == i {
                            if let Some(px) = out.pointer_x {
                                let to = tab_drop_index(&centres, px);
                                if to != from {
                                    *reorder = Some((from, to));
                                }
                            }
                        }
                    }
                }
            }
            // Insertion line while dragging: at the edge the
            // tab would land against, never over Home.
            if let Some((from, off)) = *app_drag {
                if let Some(dragged) = rects.get(from) {
                    let px = dragged.center().x + off;
                    let to = tab_drop_index(&centres, px);
                    if to != from {
                        let x = if to > from {
                            rects[to].right() + tokens::TAB_GAP / 2.0
                        } else {
                            rects[to].left() - tokens::TAB_GAP / 2.0
                        };
                        ui.painter().vline(
                            x,
                            dragged.top() + tokens::S1
                                ..=dragged.bottom() - tokens::S1,
                            Stroke::new(2.0, pal.accent),
                        );
                    }
                }
            }
            rects
        };

        if fits {
            ui.horizontal(|ui| {
                let rects = render_row(
                    ui,
                    &mut self.tab_drag,
                    &mut activate,
                    &mut close,
                    &mut reorder,
                );
                paint_tab_underline(ui, &pal, &rects, self.active_tab);
                // Empty strip remainder. Only a window handle
                // while the title bar is hidden; otherwise inert
                // space, exactly as before.
                let rest = ui.available_width();
                if rest > 0.0 {
                    let (_, resp) = ui.allocate_exact_size(
                        egui::vec2(rest, 32.0),
                        if self.hide_title_bar {
                            Sense::click_and_drag()
                        } else {
                            Sense::hover()
                        },
                    );
                    if self.hide_title_bar {
                        if resp.double_clicked() {
                            let maximized = ui
                                .ctx()
                                .input(|i| i.viewport().maximized)
                                .unwrap_or(false);
                            ui.ctx().send_viewport_cmd(
                                egui::ViewportCommand::Maximized(!maximized),
                            );
                        } else if resp.drag_started() {
                            ui.ctx()
                                .send_viewport_cmd(egui::ViewportCommand::StartDrag);
                        }
                        resp.on_hover_text(
                            "Drag to move window · double-click to maximise",
                        );
                    }
                }
            });
        } else {
            egui::ScrollArea::horizontal()
                .id_salt("tab_strip")
                .max_height(36.0)
                // Tab drags reorder; they must not scroll the
                // strip instead. Wheel scrolling still works.
                .drag_to_scroll(false)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let rects = render_row(
                            ui,
                            &mut self.tab_drag,
                            &mut activate,
                            &mut close,
                            &mut reorder,
                        );
                        paint_tab_underline(ui, &pal, &rects, self.active_tab);
                    });
                });
        }
        ui.add_space(8.0);
        self.image_wanted.extend(wanted_images);
        if let Some((from, to)) = reorder {
            self.reorder_tab(from, to);
        } else if let Some(i) = close {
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
    fn editor_body(
        &mut self,
        ui: &mut egui::Ui,
        mode: EditorMode,
        header_rel: Option<&str>,
    ) {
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
                // Frontmatter is not outline content; source
                // line numbers still count it (Step 3).
                let offset = crate::note_meta::body_start(&self.body_buf);
                let line_offset =
                    self.body_buf[..offset].matches('\n').count();
                outline.entries =
                    crate::outline::parse_outline(&self.body_buf[offset..]);
                for entry in &mut outline.entries {
                    entry.line += line_offset;
                    entry.offset += offset;
                }
                outline.selected = outline
                    .selected
                    .min(outline.entries.len().saturating_sub(1));
            }
        }
        if !outline.qa_done {
            outline.qa_done = true;
            // QA hook: SUTRA_OUTLINE=open forces the popover.
            if std::env::var("SUTRA_OUTLINE").as_deref() == Ok("open") {
                outline.popup.pin();
                outline.ensure_selected = true;
            }
        }
        let has_outline = outline.entries.len() >= 2;
        if !has_outline {
            outline.popup.close();
        }
        // Keyboard: arrows move, Enter jumps, Esc closes. Keys are
        // consumed before the editor widgets see them. Arrows and
        // Enter only when pinned (keyboard/click-opened), so a
        // hover-opened popover never steals editor cursor keys.
        if outline.popup.open && has_outline {
            let (down, up, enter, esc) = ui.ctx().input_mut(|i| {
                (
                    i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                    i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
                    i.consume_key(egui::Modifiers::NONE, egui::Key::Enter),
                    i.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
                )
            });
            if outline.popup.pinned && down {
                outline.selected =
                    (outline.selected + 1).min(outline.entries.len() - 1);
                outline.ensure_selected = true;
            }
            if outline.popup.pinned && up {
                outline.selected = outline.selected.saturating_sub(1);
                outline.ensure_selected = true;
            }
            if outline.popup.pinned && enter {
                outline.pending = Some(outline.selected);
                outline.popup.close();
            }
            if esc {
                outline.popup.close();
            }
        }
        // B2: the outline owns a 40px gutter at the editor's
        // right edge at every width. The old code called
        // set_max_width(editor - gutter), but egui unions the
        // new max rect with the already-allocated title width,
        // so the text column never actually narrowed and the
        // dashes sat on top of the words. Now the editor body
        // is allocated inside an exact-width region that ends
        // where the gutter begins (below).
        let editor_rect = ui.available_rect_before_wrap();
        let gutter_fits = has_outline;
        // Pending jump targets (§3): Lively glides to the
        // heading over 300ms and the heading flashes once;
        // Subtle lands instantly and only flashes (opacity
        // only); Off lands instantly with no flash.
        let rnd_targets = outline_targets(&outline.entries, &outline.rnd_pos);
        let (mut pending_rnd, mut pending_src) = (None, None);
        let now = ui.ctx().input(|i| i.time);
        if let Some(idx) = outline.pending.take() {
            if let Some(entry) = outline.entries.get(idx) {
                let to_rnd = rnd_targets.get(idx).copied();
                let to_src = entry.line as f32 * tokens::TYPE_SOURCE.line_height
                    + if mode == EditorMode::Split {
                        0.0
                    } else {
                        self.note_header_h
                    };
                if crate::motion::movement(ui.ctx()) {
                    if let Some(to) = to_rnd {
                        outline.jump_rnd = Some((outline.last_off, to, now));
                    }
                    outline.jump_src = Some((sync.last_src.max(outline.last_off), to_src, now));
                } else {
                    pending_rnd = to_rnd;
                    pending_src = Some(to_src);
                }
                if crate::motion::enabled(ui.ctx()) {
                    outline.flash = Some((idx, now));
                }
            }
        }
        let jump_offset = |jump: &mut Option<(f32, f32, f64)>| -> Option<f32> {
            let (from, to, start) = (*jump)?;
            let t = ((now - start) as f32 / tokens::MOTION_SCROLL_SECS).clamp(0.0, 1.0);
            if t >= 1.0 {
                *jump = None;
                return Some(to);
            }
            ui.ctx().request_repaint();
            Some(from + (to - from) * crate::motion::ease_out(t))
        };
        if pending_rnd.is_none() {
            pending_rnd = jump_offset(&mut outline.jump_rnd);
        }
        if pending_src.is_none() {
            pending_src = jump_offset(&mut outline.jump_src);
        }
        let mut cap_off = 0.0f32;
        let mut cap_pos: Vec<(u8, f32)> = Vec::new();

        // Exact-width editor region: full width, or full minus
        // the outline gutter. allocate_ui_with_layout pins the
        // max rect, unlike set_max_width (see above).
        let body_w = if gutter_fits {
            (editor_rect.width() - OUTLINE_GUTTER).max(0.0)
        } else {
            editor_rect.width()
        };
        ui.allocate_ui_with_layout(
            egui::vec2(body_w, avail_h),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
        match mode {
            EditorMode::Rendered => {
                let (off, _max) = Self::editor_scroll(ui, "editor_scroll", pending_rnd, |ui| {
                    // Header scrolls with the note (Step 3):
                    // a 200px cover must not pin forever.
                    if let Some(rel) = header_rel {
                        // Same gutter indent as the body: one
                        // left edge for title and blocks.
                        egui::Frame::none()
                            .inner_margin(egui::Margin {
                                left: tokens::BLOCK_GUTTER,
                                right: 0.0,
                                top: 0.0,
                                bottom: 0.0,
                            })
                            .show(ui, |ui| self.note_header(ui, &pal, rel));
                    }
                    cap_pos = self.rendered_editable(ui, &pal, mode);
                });
                cap_off = off;
            }
            EditorMode::Source => {
                let (off, _max) = Self::editor_scroll(ui, "editor_scroll", pending_src, |ui| {
                    if let Some(rel) = header_rel {
                        self.note_header(ui, &pal, rel);
                    }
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
                                        cap_pos = self.rendered_editable(ui, &pal, mode);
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
            },
        );
        if !cap_pos.is_empty() {
            outline.rnd_pos = cap_pos;
        }
        outline.last_off = cap_off;
        // Heading flash (§3): one accent wash over the target
        // heading line as the scroll lands. Starts as the
        // glide nears the heading (or at once in Subtle),
        // runs 300ms. Painted over the text at low alpha so
        // the words stay readable throughout.
        if let Some((idx, start)) = outline.flash {
            let anim_mode = crate::motion::mode(ui.ctx());
            let delay = if anim_mode.movement() {
                tokens::MOTION_SCROLL_SECS * 0.6
            } else {
                0.0
            };
            let elapsed = (now - start) as f32 - delay;
            let flash_secs = anim_mode.scaled(tokens::MOTION_SCROLL_SECS);
            if elapsed > flash_secs {
                outline.flash = None;
            } else if elapsed >= 0.0 {
                let alpha = crate::motion::flash_alpha(elapsed / flash_secs.max(0.001));
                if alpha > 0.0 {
                    if let Some(entry) = outline.entries.get(idx) {
                        let target_y = if mode == EditorMode::Source {
                            entry.line as f32 * tokens::TYPE_SOURCE.line_height
                        } else {
                            outline_targets(&outline.entries, &outline.rnd_pos)
                                .get(idx)
                                .copied()
                                .unwrap_or(0.0)
                        };
                        let line_h = match entry.level {
                            1 => tokens::TYPE_H1.line_height,
                            2 => tokens::TYPE_H2.line_height,
                            _ => tokens::TYPE_H3.line_height,
                        };
                        let y = editor_rect.top() + target_y - cap_off;
                        let flash_rect = Rect::from_min_size(
                            egui::pos2(editor_rect.left(), y - tokens::S1),
                            egui::vec2(
                                (body_w - tokens::S4).max(0.0),
                                line_h + tokens::S2,
                            ),
                        )
                        .intersect(editor_rect);
                        if flash_rect.height() > 0.0 {
                            ui.painter().rect_filled(
                                flash_rect,
                                tokens::RADIUS_CONTROL,
                                crate::motion::lerp(
                                    egui::Color32::TRANSPARENT,
                                    pal.accent,
                                    alpha * 0.35,
                                ),
                            );
                        }
                    }
                }
                ui.ctx().request_repaint();
            } else {
                ui.ctx().request_repaint();
            }
        }
        if has_outline {
            self.outline_ui(ui, &pal, mode, editor_rect, gutter_fits, cap_off, &mut outline);
        }
        ui.ctx().data_mut(|d| d.insert_temp(outline_id, outline));
        ui.ctx().data_mut(|d| d.insert_temp(sync_id, sync));
    }

    /// Resting rail (or fallback button) + popover for the note
    /// outline (Final Phase 2). The dash hit area is 28px wide;
    /// the popover sits 4px beside it (no gap to cross), and
    /// trigger + gap + popover are one hover area with a
    /// ~300ms close delay. Clicking the trigger pins it open;
    /// Esc or an outside click closes it. Inside, scrolling
    /// moves in whole row units so no row is ever cut in half
    /// at the bottom.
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

        let now = ui.ctx().input(|i| i.time);
        outline.popup.tick(now);
        let was_open = outline.popup.open;

        // Trigger geometry: the 28px-wide dash hit area in the
        // gutter, else a 28px button at the editor's top-right.
        let (trigger, rail_rect) = if gutter_fits {
            let rail = Rect::from_min_size(
                egui::pos2(editor_rect.right() - OUTLINE_GUTTER, editor_rect.top()),
                egui::vec2(OUTLINE_GUTTER, editor_rect.height()),
            );
            let hit = Rect::from_min_size(
                egui::pos2(rail.right() - tokens::HIT_MIN, rail.top()),
                egui::vec2(tokens::HIT_MIN, rail.height()),
            );
            (hit, Some(rail))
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
        let trigger_resp = ui.interact(
            trigger,
            egui::Id::new("lifeos_outline_anchor"),
            Sense::click(),
        );
        let pointer = ui.ctx().pointer_latest_pos();
        if pointer.is_some_and(|pos| trigger.contains(pos)) {
            outline.popup.trigger_hovered();
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        } else {
            outline.popup.trigger_left();
        }
        if !was_open && outline.popup.open {
            outline.selected = current;
            outline.ensure_selected = true;
        }
        if trigger_resp.clicked() {
            outline.popup.toggle_pin();
            if outline.popup.pinned {
                outline.ensure_selected = true;
            }
        }

        if let Some(rail) = rail_rect {
            // Resting dashes: longer for higher levels, current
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
                } else if trigger_resp.hovered() || outline.popup.open {
                    pal.secondary
                } else {
                    pal.meta
                };
                ui.painter().hline(
                    (rail.right() - tokens::S2 - w)..=(rail.right() - tokens::S2),
                    y,
                    Stroke::new(2.0, color),
                );
            }
        } else {
            // Fallback button: three outline lines, level widths.
            if trigger_resp.hovered() || outline.popup.open {
                ui.painter()
                    .rect_filled(trigger, tokens::RADIUS_CONTROL, pal.hover);
            }
            for (i, w) in [tokens::S4, tokens::S3, tokens::S2].iter().enumerate() {
                let y = trigger.center().y + (i as f32 - 1.0) * 6.0;
                ui.painter().hline(
                    (trigger.center().x - tokens::S2)
                        ..=(trigger.center().x - tokens::S2 + w),
                    y,
                    Stroke::new(2.0, pal.secondary),
                );
            }
        }
        trigger_resp.on_hover_text("Outline (Ctrl+Shift+O)");

        if !outline.popup.open {
            return;
        }

        // Popover geometry in whole row units. The preview block
        // under the selected row is exactly 2 units (64px:
        // three single-line previews at 20px + 4) — but only
        // when the selected heading has text of its own. Part A
        // (A3): a heading with no preview (e.g. the title above
        // the first section) gets no empty block under it.
        let screen = ui.ctx().screen_rect();
        let preview_units = if entries
            .get(outline.selected)
            .is_some_and(|e| !e.preview.is_empty())
        {
            2
        } else {
            0
        };
        let content_units = entries.len() + preview_units;
        let max_units = (((screen.height() * 0.7 - 2.0 * tokens::S4) / tokens::ROW_H)
            .floor() as usize)
            .max(1);
        let visible_units = content_units.min(max_units);
        let viewport_h = visible_units as f32 * tokens::ROW_H;
        let pop_h = viewport_h + 2.0 * tokens::S4;
        if outline.ensure_selected {
            outline.scroll_units = outline_ensure_visible(
                outline.scroll_units,
                outline.selected,
                preview_units,
                content_units,
                visible_units,
            );
            outline.ensure_selected = false;
        }
        outline.scroll_units =
            outline_scroll_clamp(outline.scroll_units, content_units, visible_units);

        // Right beside the dashes: 4px gap, no more. Fallback
        // button: 4px below it, right edges aligned.
        let pop_pos = if gutter_fits {
            egui::pos2(
                (trigger.left() - tokens::POPUP_GAP - OUTLINE_POPOVER_W)
                    .max(screen.left() + tokens::S2),
                (trigger.center().y - pop_h / 2.0).clamp(
                    screen.top() + tokens::S2,
                    (screen.bottom() - pop_h - tokens::S2).max(screen.top() + tokens::S2),
                ),
            )
        } else {
            egui::pos2(
                (trigger.right() - OUTLINE_POPOVER_W).max(screen.left() + tokens::S2),
                (trigger.bottom() + tokens::POPUP_GAP)
                    .min((screen.bottom() - pop_h - tokens::S2).max(screen.top() + tokens::S2)),
            )
        };
        let pop_rect = Rect::from_min_size(pop_pos, egui::vec2(OUTLINE_POPOVER_W, pop_h));

        // Wheel over the popover scrolls it (inside itself) in
        // whole rows; the editor behind does not move.
        if content_units > visible_units
            && pointer.is_some_and(|pos| pop_rect.contains(pos))
        {
            let delta = ui.ctx().input_mut(|i| {
                let d = i.smooth_scroll_delta.y;
                i.smooth_scroll_delta.y = 0.0;
                d
            });
            outline.scroll_accum += -delta;
            while outline.scroll_accum >= tokens::ROW_H {
                outline.scroll_units += 1;
                outline.scroll_accum -= tokens::ROW_H;
            }
            while outline.scroll_accum <= -tokens::ROW_H {
                outline.scroll_units = outline.scroll_units.saturating_sub(1);
                outline.scroll_accum += tokens::ROW_H;
            }
            outline.scroll_units =
                outline_scroll_clamp(outline.scroll_units, content_units, visible_units);
        }

        let scroll = outline.scroll_units;
        let selected = outline.selected;
        let mut jump: Option<usize> = None;
        let mut hovered_row: Option<usize> = None;
        let mut scrollbar_to: Option<usize> = None;
        // Fade and small rise (150ms). The hover zone below
        // uses the area's real rect, rise included, so the
        // trigger+gap+popover union stays one hover area.
        let (fade, rise) =
            crate::motion::popup_t(ui.ctx(), egui::Id::new("lifeos_outline_popover"));
        let area = egui::Area::new(egui::Id::new("lifeos_outline_popover"))
            .order(egui::Order::Foreground)
            .fixed_pos(pop_pos + egui::vec2(0.0, rise))
            .show(ui.ctx(), |ui| {
                ui.set_opacity(fade);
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
                        let inner_w = OUTLINE_POPOVER_W - 2.0 * tokens::S4;
                        ui.set_width(inner_w);
                        let (viewport, _) = ui.allocate_exact_size(
                            egui::vec2(inner_w, viewport_h),
                            Sense::hover(),
                        );
                        let scrollable = content_units > visible_units;
                        let row_w = if scrollable {
                            inner_w - tokens::S3
                        } else {
                            inner_w
                        };
                        // Rows and the preview block, in row
                        // units from the top of the content.
                        let mut unit = 0usize;
                        for (i, e) in entries.iter().enumerate() {
                            let indent = tokens::S3 * (e.level - 1) as f32;
                            if unit >= scroll && unit < scroll + visible_units {
                                let rect = Rect::from_min_size(
                                    egui::pos2(
                                        viewport.left(),
                                        viewport.top()
                                            + (unit - scroll) as f32 * tokens::ROW_H,
                                    ),
                                    egui::vec2(row_w, tokens::ROW_H),
                                );
                                let resp = ui.interact(
                                    rect,
                                    egui::Id::new(("lifeos_outline_row", i)),
                                    Sense::click(),
                                );
                                let is_selected = i == selected;
                                if is_selected {
                                    ui.painter().rect_filled(
                                        rect,
                                        tokens::RADIUS_CONTROL,
                                        pal.hover,
                                    );
                                } else {
                                    let t = crate::motion::hover_t(
                                        ui,
                                        resp.id,
                                        resp.hovered(),
                                    );
                                    if t > 0.0 {
                                        ui.painter().rect_filled(
                                            rect,
                                            tokens::RADIUS_CONTROL,
                                            crate::motion::lerp(
                                                egui::Color32::TRANSPARENT,
                                                pal.hover,
                                                t,
                                            ),
                                        );
                                    }
                                }
                                let color = if i == current || is_selected {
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
                                job.wrap.break_anywhere = true;
                                job.wrap.overflow_character = Some('…');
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
                                    ui.ctx()
                                        .set_cursor_icon(egui::CursorIcon::PointingHand);
                                }
                                if resp.clicked() {
                                    jump = Some(i);
                                }
                                resp.on_hover_text(&e.text);
                            }
                            unit += 1;
                            // Preview block under the selected
                            // row: exactly preview_units tall.
                            if i == selected && preview_units > 0 {
                                let vis_start = unit.max(scroll);
                                let vis_end =
                                    (unit + preview_units).min(scroll + visible_units);
                                if vis_start < vis_end {
                                    let rect = Rect::from_min_size(
                                        egui::pos2(
                                            viewport.left(),
                                            viewport.top()
                                                + (vis_start - scroll) as f32
                                                    * tokens::ROW_H,
                                        ),
                                        egui::vec2(
                                            row_w,
                                            (vis_end - vis_start) as f32
                                                * tokens::ROW_H,
                                        ),
                                    );
                                    let painter = ui.painter().with_clip_rect(rect);
                                    // Preview text wraps to fill
                                    // the reserved block: up to
                                    // three 20px text rows total,
                                    // however many preview lines
                                    // that takes.
                                    let mut rows_left = 3usize;
                                    let mut y = rect.top()
                                        + (unit as f32 - vis_start as f32)
                                            * tokens::ROW_H
                                        + tokens::S1;
                                    for line in e.preview.iter() {
                                        if rows_left == 0 {
                                            break;
                                        }
                                        let shown: String =
                                            line.chars().take(220).collect();
                                        let mut job = egui::text::LayoutJob::default();
                                        job.append(
                                            &shown,
                                            0.0,
                                            egui::TextFormat {
                                                font_id: tokens::TYPE_CAPTION.font_id(),
                                                line_height: Some(
                                                    tokens::TYPE_UI.line_height,
                                                ),
                                                color: pal.secondary,
                                                ..Default::default()
                                            },
                                        );
                                        job.wrap.max_width =
                                            (rect.width() - indent - tokens::S2).max(40.0);
                                        job.wrap.max_rows = rows_left;
                                        job.wrap.overflow_character = Some('…');
                                        let galley = ui.fonts(|f| f.layout_job(job));
                                        let used = galley.rows.len().max(1);
                                        painter.galley(
                                            egui::pos2(rect.left() + indent, y),
                                            galley,
                                            pal.secondary,
                                        );
                                        y += used as f32
                                            * tokens::TYPE_UI.line_height;
                                        rows_left = rows_left.saturating_sub(used);
                                    }
                                }
                                unit += preview_units;
                            }
                        }
                        // Scrollbar: thin thumb, drag or click
                        // the track to jump by whole rows.
                        if scrollable {
                            let track = Rect::from_min_size(
                                egui::pos2(viewport.right() - tokens::S1, viewport.top()),
                                egui::vec2(tokens::S1, viewport_h),
                            );
                            let thumb_h = (viewport_h * visible_units as f32
                                / content_units as f32)
                                .max(tokens::S6);
                            let max_scroll = content_units - visible_units;
                            let thumb_y = viewport.top()
                                + (viewport_h - thumb_h) * scroll as f32
                                    / max_scroll as f32;
                            let thumb = Rect::from_min_size(
                                egui::pos2(track.left(), thumb_y),
                                egui::vec2(tokens::S1, thumb_h),
                            );
                            ui.painter()
                                .rect_filled(thumb, tokens::S1 / 2.0, pal.muted);
                            let hit = Rect::from_min_size(
                                egui::pos2(viewport.right() - tokens::S3, viewport.top()),
                                egui::vec2(tokens::S3, viewport_h),
                            );
                            let resp = ui.interact(
                                hit,
                                egui::Id::new("lifeos_outline_scrollbar"),
                                Sense::click_and_drag(),
                            );
                            if resp.clicked() || resp.dragged() {
                                if let Some(pos) = resp.interact_pointer_pos() {
                                    let frac = ((pos.y - viewport.top() - thumb_h / 2.0)
                                        / (viewport_h - thumb_h).max(1.0))
                                        .clamp(0.0, 1.0);
                                    scrollbar_to =
                                        Some((frac * max_scroll as f32).round() as usize);
                                }
                            }
                        }
                    });
            });
        if let Some(idx) = jump {
            outline.pending = Some(idx);
            outline.popup.close();
            return;
        }
        if let Some(i) = hovered_row {
            outline.selected = i;
        }
        if let Some(to) = scrollbar_to {
            outline.scroll_units =
                outline_scroll_clamp(to, content_units, visible_units);
        }
        // One hover area: trigger + gap + popover. Leaving it
        // closes after ~300ms unless pinned; an outside click
        // closes at once either way.
        let zone = trigger.union(area.response.rect);
        if pointer.is_some_and(|pos| zone.contains(pos)) {
            outline.popup.pointer_inside();
        } else if outline.popup.pointer_outside(now) {
            ui.ctx()
                .request_repaint_after_secs(tokens::POPUP_CLOSE_DELAY_SECS as f32);
        }
        let pressed_outside = ui.ctx().input(|i| {
            i.pointer.any_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|pos| !zone.contains(pos))
        });
        if pressed_outside {
            outline.popup.close();
        }
    }

    /// Source editor: 14/22 mono (TYPE_SOURCE on every run via
    /// the layouter), zero margin so the text shares the title's
    /// left edge, Markdown symbols muted and heading lines bold.
    /// The layouter only styles spans of the same buffer text, so
    /// editing, autosave and conflict handling are unchanged.
    fn source_edit(&mut self, ui: &mut egui::Ui, avail_h: f32) {
        let pal = self.pal();
        let symbol_color = pal.meta;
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
            // Rendered reserves the block-controls gutter
            // beside the text column (Step 4), so the text
            // width itself does not shrink.
            EditorMode::Rendered => col + tokens::BLOCK_GUTTER,
            EditorMode::Source => col,
        }
    }
    fn home_view(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal();
        let today = today_ad();
        let today_iso = format!("{}-{:02}-{:02}", today.year, today.month, today.day);
        // Collect first; actions apply after the scroll closure.
        // Vault notes only (QA F4): adding SQLite pages double-
        // counted imported pages and mislabelled the tile.
        let notes_n = count_vault_notes(&self.vault_tree);
        let open_n = self.tasks.iter().filter(|t| t.status != "done").count();
        let events_today: Vec<String> = self
            .events
            .iter()
            .filter(|e| e.start_date == today_iso)
            .map(|e| e.title.clone())
            .collect();
        // A row mid-tick (§3) stays in Overdue until the
        // slide-to-Completed switch point, so the pop/draw/
        // strike plays where the user ticked it; deleted
        // ghosts fade in their old place.
        let ctx = ui.ctx().clone();
        let mut overdue: Vec<(String, String, Option<String>, bool)> = self
            .tasks
            .iter()
            .filter(|t| {
                let done = t.status == "done";
                task_group(done, t.due_date.as_deref(), &today_iso) == TaskGroup::Overdue
                    || (crate::motion::tick_holding_from(&ctx, &t.id) == Some(false)
                        && t.due_date.as_deref().is_some_and(|d| d < today_iso.as_str()))
            })
            .map(|t| {
                (
                    t.id.clone(),
                    t.title.clone(),
                    t.due_date.clone(),
                    t.status == "done",
                )
            })
            .collect();
        for (ghost, _) in crate::motion::delete_ghosts(&ctx) {
            if !ghost.done
                && ghost
                    .due
                    .as_deref()
                    .is_some_and(|d| d < today_iso.as_str())
            {
                overdue.push((ghost.id, ghost.title, ghost.due, false));
            }
        }
        overdue.sort_by(|a, b| a.2.cmp(&b.2).then(a.1.cmp(&b.1)));
        let overdue_total = overdue.len();
        // §2.4: at most 5 overdue rows, then "Show all".
        let overdue_shown =
            home_overdue_shown(overdue_total, self.home_show_all_overdue);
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
        for (ghost, _) in crate::motion::delete_ghosts(&ctx) {
            if ghost.due.as_deref() == Some(today_iso.as_str()) {
                due_today.push((ghost.id, ghost.title, ghost.done, ghost.due));
            }
        }
        due_today.sort_by(|a, b| a.2.cmp(&b.2).then(a.1.cmp(&b.1)));
        // B9: Recently opened lists vault notes only. Recents
        // entries are `note:<rel>`; bare ids are old SQLite
        // pages (not in the vault tree) and are filtered out,
        // as are notes that no longer exist in the vault.
        fn vault_has_note(entries: &[crate::vault::VaultEntry], rel: &str) -> bool {
            entries.iter().any(|e| match e {
                crate::vault::VaultEntry::Note { rel_path, .. } => rel_path == rel,
                crate::vault::VaultEntry::Folder { children, .. } => {
                    vault_has_note(children, rel)
                }
            })
        }
        let recents: Vec<(String, String)> = self
            .recents
            .iter()
            .filter_map(|id| id.strip_prefix("note:"))
            .filter(|rel| vault_has_note(&self.vault_tree, rel))
            .map(|rel| {
                let stem = rel
                    .rsplit('/')
                    .next()
                    .unwrap_or(rel)
                    .trim_end_matches(".md")
                    .to_string();
                (rel.to_string(), stem)
            })
            .collect();

        #[derive(PartialEq)]
        enum Act {
            None,
            SearchNotes,
            Tasks,
            Calendar,
            NewNote,
            OpenNote(String),
            ToggleOverdue,
            QuickAdd,
        }
        let mut act = Act::None;
        let mut toggles: Vec<(String, bool)> = Vec::new();
        let mut opens: Vec<String> = Vec::new();
        let mut deletes: Vec<(String, String)> = Vec::new();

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
                            // Home opens (§3): sections stagger
                            // 30ms apart, at most 6, 300ms total.
                            crate::motion::stagger_section(ui, 0, |ui| {
                            ui.add_space(tokens::S4);
                            page_title(ui, &pal, "My Workspace", ui.available_width());
                            // §2.4 order: date, quick-add, Overdue,
                            // Today, Recent notes. The three tiles
                            // are one compact clickable line under
                            // the date; each segment goes to its
                            // place (notes search / To Do / Calendar).
                            ui.add_space(tokens::S1);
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
                            ui.add_space(tokens::S2);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = tokens::S1;
                                if stat_segment(
                                    ui,
                                    &pal,
                                    &notes_n.to_string(),
                                    &plural(notes_n, "note", "notes"),
                                    "Search notes (Ctrl+K)",
                                )
                                .clicked()
                                {
                                    act = Act::SearchNotes;
                                }
                                ui.label(
                                    RichText::new("·")
                                        .size(tokens::TYPE_UI.size)
                                        .color(pal.meta),
                                );
                                if stat_segment(
                                    ui,
                                    &pal,
                                    &open_n.to_string(),
                                    &plural(open_n, "open to-do", "open to-dos"),
                                    "Open To Do",
                                )
                                .clicked()
                                {
                                    act = Act::Tasks;
                                }
                                ui.label(
                                    RichText::new("·")
                                        .size(tokens::TYPE_UI.size)
                                        .color(pal.meta),
                                );
                                if stat_segment(
                                    ui,
                                    &pal,
                                    &events_today.len().to_string(),
                                    &plural(
                                        events_today.len(),
                                        "event today",
                                        "events today",
                                    ),
                                    "Open Calendar",
                                )
                                .clicked()
                                {
                                    act = Act::Calendar;
                                }
                            });
                            ui.add_space(tokens::S3);
                            });
                            crate::motion::stagger_section(ui, 1, |ui| {
                            // Quick-add (§2.4): Enter creates a
                            // to-do due today, so it lands in the
                            // Today list below (and everywhere
                            // else — one dataset).
                            let quick_resp = components::text_input(
                                ui,
                                &pal,
                                &mut self.home_quick_task,
                                "Add a to-do for today…",
                                f32::INFINITY,
                            );
                            if quick_resp.lost_focus()
                                && ui.input(|i| i.key_pressed(egui::Key::Enter))
                                && !self.home_quick_task.trim().is_empty()
                            {
                                act = Act::QuickAdd;
                                quick_resp.request_focus();
                            }
                            });
                            crate::motion::stagger_section(ui, 2, |ui| {
                            // Overdue first: it is the work that
                            // needs attention, and "nothing
                            // scheduled" must never hide it.
                            if overdue_total > 0 {
                                ui.add_space(tokens::S6);
                                group_header(ui, &pal, "Overdue", overdue_total);
                                for (id, title, due, done) in
                                    overdue.iter().take(overdue_shown)
                                {
                                    let meta = due.as_deref().and_then(due_label);
                                    let action = components::task_row_due(
                                        ui,
                                        &pal,
                                        id,
                                        title,
                                        *done,
                                        meta.as_deref(),
                                        due_state(*done, due.as_deref(), &today_iso),
                                    );
                                    if let Some(new_done) = action.toggle {
                                        toggles.push((id.clone(), new_done));
                                    }
                                    if action.open {
                                        opens.push(id.clone());
                                    }
                                    if action.delete {
                                        deletes.push((id.clone(), title.clone()));
                                    }
                                }
                                if overdue_total > 5 {
                                    let label = if self.home_show_all_overdue {
                                        "Show less".to_string()
                                    } else {
                                        format!(
                                            "Show all {} overdue",
                                            overdue_total
                                        )
                                    };
                                    let (rect, resp) = ui.allocate_exact_size(
                                        egui::vec2(ui.available_width(), tokens::ROW_H),
                                        Sense::click(),
                                    );
                                    let t = crate::motion::hover_t(
                                        ui,
                                        resp.id,
                                        resp.hovered(),
                                    );
                                    if t > 0.0 {
                                        ui.painter().rect_filled(
                                            rect,
                                            tokens::RADIUS_CONTROL,
                                            crate::motion::lerp(
                                                egui::Color32::TRANSPARENT,
                                                pal.hover,
                                                t,
                                            ),
                                        );
                                    }
                                    if resp.hovered() {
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
                                        act = Act::ToggleOverdue;
                                    }
                                }
                            }
                            });
                            crate::motion::stagger_section(ui, 3, |ui| {
                            ui.add_space(tokens::S6);
                            group_header(
                                ui,
                                &pal,
                                "Today",
                                due_today.len() + events_today.len(),
                            );
                            for (id, title, done, due) in &due_today {
                                let meta = due.as_deref().and_then(due_label);
                                let action = components::task_row_due(
                                    ui,
                                    &pal,
                                    id,
                                    title,
                                    *done,
                                    meta.as_deref(),
                                    due_state(*done, due.as_deref(), &today_iso),
                                );
                                if let Some(new_done) = action.toggle {
                                    toggles.push((id.clone(), new_done));
                                }
                                if action.open {
                                    opens.push(id.clone());
                                }
                                if action.delete {
                                    deletes.push((id.clone(), title.clone()));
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

                            });
                            crate::motion::stagger_section(ui, 4, |ui| {
                            ui.add_space(tokens::S6);
                            group_header(ui, &pal, "Recent notes", recents.len());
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
                                // Recent notes show their own
                                // icon (Step 3), same row
                                // metrics as nav_row.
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
                                let icon_rect = Rect::from_min_size(
                                    rect.min
                                        + egui::vec2(
                                            tokens::S2,
                                            (tokens::ROW_H
                                                - crate::icons::ICON_MD)
                                                / 2.0,
                                        ),
                                    egui::vec2(
                                        crate::icons::ICON_MD,
                                        crate::icons::ICON_MD,
                                    ),
                                );
                                self.paint_note_icon(
                                    ui,
                                    icon_rect,
                                    id,
                                    pal.secondary,
                                );
                                ui.painter().text(
                                    egui::pos2(
                                        rect.left() + tokens::S8,
                                        rect.center().y,
                                    ),
                                    egui::Align2::LEFT_CENTER,
                                    title,
                                    tokens::TYPE_UI.font_id(),
                                    if resp.hovered() {
                                        pal.text
                                    } else {
                                        pal.secondary
                                    },
                                );
                                if resp.clicked() {
                                    act = Act::OpenNote(id.clone());
                                }
                            }
                            });
                            crate::motion::stagger_section(ui, 5, |ui| {
                            ui.add_space(tokens::S6);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = tokens::S2;
                                if components::primary_button(ui, &pal, "New note")
                                    .clicked()
                                {
                                    act = Act::NewNote;
                                }
                                if components::secondary_button(ui, &pal, "Open To Do")
                                    .clicked()
                                {
                                    act = Act::Tasks;
                                }
                            });
                            ui.add_space(tokens::S6);
                            });
                        });
                    });
            });

        for (id, done) in toggles {
            self.toggle_task(&id, done);
        }
        for id in opens {
            self.open_card_detail(&id);
        }
        for (id, title) in deletes {
            self.pending_delete_todo = Some((id, title));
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
            Act::OpenNote(rel) => self.open_view(TabView::Note(rel)),
            Act::ToggleOverdue => {
                self.home_show_all_overdue = !self.home_show_all_overdue;
            }
            Act::QuickAdd => {
                let title = self.home_quick_task.trim().to_string();
                self.home_quick_task.clear();
                if !title.is_empty() {
                    self.create_todo_everywhere(&title, Some(&today_iso));
                }
            }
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
            // edge as the body below (gutter indent in Rendered).
            let title_indent = if mode == EditorMode::Rendered {
                tokens::BLOCK_GUTTER
            } else {
                0.0
            };
            let title_resp = egui::Frame::none()
                .inner_margin(egui::Margin {
                    left: title_indent,
                    right: 0.0,
                    top: 0.0,
                    bottom: 0.0,
                })
                .show(ui, |ui| {
                    ui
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
                    .inner
                })
                .inner;
            if title_resp.changed() {
                self.dirty = true;
                self.last_edit = Some(Instant::now());
            }
            ui.add_space(tokens::S4);
            self.editor_body(ui, mode, None);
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
                            .color(pal.error),
                    );
                    if components::secondary_button(ui, &pal, "Reload").clicked() {
                        reload = true;
                    }
                });
                ui.add_space(tokens::S2);
            }
            // Note header (Step 3): cover, overlapping icon,
            // hover add-actions, editable title (renames the
            // file), description. One title in every mode; a
            // leading H1 in the body stays hidden in
            // Rendered/Split instead of showing two titles.
            let _ = &stem;
            if mode == EditorMode::Split {
                // Header keeps the reading column width above
                // the two panes instead of spanning both.
                components::canvas(ui, tokens::NOTE_COLUMN_W + tokens::S4, |ui| {
                    self.note_header(ui, &pal, &rel);
                });
                self.editor_body(ui, mode, None);
            } else {
                // Header inside the scroll (editor_body).
                self.editor_body(ui, mode, Some(&rel));
            }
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
        // Tick sequence (§3): a row mid-tick holds its old
        // group until the slide switch point, then opens in
        // Completed (or back in its active group on untick).
        // Deleted ghosts keep their old place while fading.
        let ctx = ui.ctx().clone();
        let mut rows: Vec<Row> = self
            .tasks
            .iter()
            .map(|t| {
                let done = t.status == "done";
                let group = match crate::motion::tick_group_done(&ctx, &t.id) {
                    Some(old_done) => {
                        task_group(old_done, t.due_date.as_deref(), &today_iso)
                    }
                    None => task_group(done, t.due_date.as_deref(), &today_iso),
                };
                Row {
                    id: t.id.clone(),
                    title: t.title.clone(),
                    done,
                    due: t.due_date.clone(),
                    group,
                }
            })
            .collect();
        for (ghost, _) in crate::motion::delete_ghosts(&ctx) {
            rows.push(Row {
                group: task_group(ghost.done, ghost.due.as_deref(), &today_iso),
                id: ghost.id,
                title: ghost.title,
                done: ghost.done,
                due: ghost.due,
            });
        }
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
        let mut opens: Vec<String> = Vec::new();
        let mut deletes: Vec<(String, String)> = Vec::new();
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
                                page_title(ui, &pal, "To Do", 120.0);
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
                                            .color(pal.meta),
                                        );
                                    },
                                );
                            });
                            ui.add_space(tokens::S4);
                            ui.allocate_ui_with_layout(
                                egui::vec2(280.0, tokens::CONTROL_H),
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
                            // shared text_input).
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = tokens::S2;
                                let btn_w = ui
                                    .fonts(|f| {
                                        f.layout_no_wrap(
                                            "Add to-do".to_string(),
                                            tokens::TYPE_UI.font_id(),
                                            pal.text,
                                        )
                                        .size()
                                        .x
                                    })
                                    + 2.0 * tokens::S3;
                                let input_w =
                                    (ui.available_width() - btn_w - tokens::S2).max(120.0);
                                let resp = components::text_input(
                                    ui,
                                    &pal,
                                    &mut self.new_task,
                                    "Add a to-do and press Enter…",
                                    input_w,
                                );
                                if components::primary_button(ui, &pal, "Add to-do")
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
                                            "No to-dos yet — add your first one above.",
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
                                    let t = crate::motion::hover_t(
                                        ui,
                                        resp.id,
                                        resp.hovered(),
                                    );
                                    if t > 0.0 {
                                        ui.painter().rect_filled(
                                            rect,
                                            tokens::RADIUS_CONTROL,
                                            crate::motion::lerp(
                                                egui::Color32::TRANSPARENT,
                                                pal.hover,
                                                t,
                                            ),
                                        );
                                    }
                                    if resp.hovered() {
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
                                        pal.meta,
                                    );
                                    if resp.clicked() && self.task_filter != 2 {
                                        completed_open = !completed_open;
                                        completed_toggled = true;
                                    }
                                    ui.add_space(tokens::S2);
                                } else {
                                    group_header(
                                        ui,
                                        &pal,
                                        group.label(),
                                        group_rows.len(),
                                    );
                                }
                                // Completed glides open/closed
                                // (200ms); other groups are
                                // always fully open.
                                let rows_open =
                                    group != TaskGroup::Completed || completed_open;
                                crate::motion::collapsible(
                                    ui,
                                    egui::Id::new(("task_group", group.label())),
                                    rows_open,
                                    |ui| {
                                for row in group_rows {
                                    let meta = row.due.as_deref().and_then(due_label);
                                    let action = components::task_row_due(
                                        ui,
                                        &pal,
                                        &row.id,
                                        &row.title,
                                        row.done,
                                        meta.as_deref(),
                                        due_state(
                                            row.done,
                                            row.due.as_deref(),
                                            &today_iso,
                                        ),
                                    );
                                    if let Some(new_done) = action.toggle {
                                        toggles.push((row.id.clone(), new_done));
                                    }
                                    if action.open {
                                        opens.push(row.id.clone());
                                    }
                                    if action.delete {
                                        deletes.push((row.id.clone(), row.title.clone()));
                                    }
                                }
                                    },
                                );
                            }
                            if self.task_filter == 1 && open_n == 0 && total_n > 0 {
                                ui.horizontal(|ui| {
                                    ui.add_space(tokens::S2);
                                    ui.label(
                                        RichText::new("No open to-dos.")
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
            self.new_task.clear();
            // Lands in the Kanban "To Do" column too (Phase 4).
            self.create_todo_everywhere(&title, None);
        }
        for (id, done) in toggles {
            self.toggle_task(&id, done);
        }
        for id in opens {
            self.open_card_detail(&id);
        }
        for (id, title) in deletes {
            self.pending_delete_todo = Some((id, title));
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
    fn outline_scroll_never_cuts_a_row() {
        // 60 headings + 2-unit preview, 15 units visible: the
        // last window ends exactly at the content end.
        assert_eq!(outline_scroll_clamp(999, 62, 15), 47);
        assert_eq!(outline_scroll_clamp(3, 62, 15), 3);
        assert_eq!(outline_scroll_clamp(3, 10, 15), 0);
        // Selected near the bottom: scroll so its preview shows.
        assert_eq!(outline_ensure_visible(0, 20, 2, 62, 15), 8);
        // Selected above the window: scroll up to it.
        assert_eq!(outline_ensure_visible(30, 5, 2, 62, 15), 5);
        // Already visible with preview: no move.
        assert_eq!(outline_ensure_visible(0, 3, 2, 62, 15), 0);
        // Last heading: clamped to the exact end.
        assert_eq!(outline_ensure_visible(0, 59, 2, 62, 15), 47);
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
