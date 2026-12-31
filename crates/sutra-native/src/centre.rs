//! Central workspace: one view at a time, no tab strip (waa,
//! 2026-12-27) — opening a note/view replaces the centre, and
//! navigation lives in the left sidebar rows,
//! Ctrl+K search and the shortcuts. The view sits on a
//! comfortable document canvas (editor width from Settings,
//! centered) except the calendar and board, which use the
//! full width.

use eframe::egui::{self, Rect, RichText, Sense, Stroke};
use std::time::Instant;
use sutra_core::calendar::{ad_to_bs, format_bs_en, AdDate};

use crate::app::{EditorMode, SutraApp, TabView};
use crate::calendar::today_ad;
use crate::components;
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

/// Dash length by heading level (longer = higher level).
fn outline_dash_w(level: u8) -> f32 {
    match level {
        1 => tokens::S6,
        2 => tokens::S4,
        _ => tokens::S3,
    }
}

/// Vertical pitch of the resting dashes: spread over the
/// middle of the editor, compressing for long notes.
fn outline_dash_pitch(editor_h: f32, n: usize) -> f32 {
    (editor_h * 0.6 / n.max(1) as f32).clamp(4.0, 12.0)
}

/// The dashes' own bounds inside the rail (Polish Part 2):
/// first dash top to last dash bottom, longest dash wide,
/// right edges aligned S2 from the rail edge. Painting and
/// the hover trigger both derive from this rect, so they
/// can never drift apart.
fn outline_dash_rect(rail: Rect, entries: &[crate::outline::OutlineEntry]) -> Rect {
    let n = entries.len().max(1);
    let pitch = outline_dash_pitch(rail.height(), n);
    let total_h = pitch * n as f32;
    let y0 = rail.center().y - total_h / 2.0;
    let w = entries
        .iter()
        .map(|e| outline_dash_w(e.level))
        .fold(0.0f32, f32::max);
    // Dashes are 2px strokes centred in their pitch slots.
    let top = y0 + pitch / 2.0 - 1.0;
    let bottom = y0 + total_h - pitch / 2.0 + 1.0;
    Rect::from_min_max(
        egui::pos2(rail.right() - tokens::S2 - w, top),
        egui::pos2(rail.right() - tokens::S2, bottom.max(top + 2.0)),
    )
}

/// Hover/click trigger (Polish Part 2): the dashes' bounds
/// plus 8px on every side, and no taller — the old trigger
/// spanned the whole editor height, so pointing below the
/// lines opened the outline.
fn outline_trigger_rect(rail: Rect, entries: &[crate::outline::OutlineEntry]) -> Rect {
    outline_dash_rect(rail, entries).expand(tokens::OUTLINE_TRIGGER_PAD)
}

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

                // No tab strip (waa, 2026-12-27): the centre
                // starts at the top and uses the freed height;
                // each view carries its own top spacing. Only
                // with the title bar hidden is there a slim
                // drag edge here, so the window can still be
                // moved / maximised (Final Phase 3 behaviour,
                // minus the strip it used to live on).
                if self.hide_title_bar {
                    let (_, resp) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width(), tokens::S3),
                        Sense::click_and_drag(),
                    );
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

                // ---- active view ----
                // Centre margin (Settings slider, default 44 px).
                // Switch view (§3): content fades in and rises
                // 8px over 220ms. Home staggers its sections
                // instead (home_view), so it is not double-faded.
                // Visual-only: typing/clicks are never blocked
                // or offset. Subtle fades only; Off is instant.
                let view = self.active_view();
                if view != TabView::AllNotes {
                    // Re-entering All notes rebuilds its index
                    // (external edits show fresh mtimes).
                    self.all_notes.was_active = false;
                }
                if view != TabView::Graph {
                    // Re-entering Graph rescans (off-thread,
                    // positions preserved — no reshuffle).
                    self.graph.was_active = false;
                }
                let view_key = match &view {
                    TabView::Home => "home".to_string(),
                    TabView::Tasks => "tasks".to_string(),
                    TabView::Board => "board".to_string(),
                    TabView::Calendar => "calendar".to_string(),
                    TabView::AllNotes => "all-notes".to_string(),
                    TabView::Graph => "graph".to_string(),
                    TabView::Page(id) => format!("page:{id}"),
                    TabView::Note(rel) => format!("note:{rel}"),
                };
                let (view_opacity, view_rise) = if view == TabView::Home {
                    (1.0, 0.0)
                } else {
                    crate::motion::view_t(ui.ctx(), &view_key)
                };
                // Compact density: Folders / All notes use a
                // fixed 20px page margin; other views keep
                // the Settings centre-margin slider.
                let centre_margin = if view == TabView::AllNotes {
                    tokens::PAGE_MARGIN_MIN
                } else {
                    self.centre_margin
                };
                egui::Frame::none()
                    .inner_margin(egui::Margin::symmetric(centre_margin, 0.0))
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
                                        TabView::AllNotes => {
                                            self.all_notes_view(ui)
                                        }
                                        TabView::Graph => self.graph_view(ui),
                                    }
                                });
                            },
                        );
                    });
            });
    }

    /// One editor scroll pane: 16px between text and scrollbar,
    /// 48px after the last line (Part 4). `offset` is a one-shot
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
                    ui.add_space(tokens::DOC_BOTTOM_PAD);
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
                        // Same fold-slot indent as the body:
                        // one left edge for title and text.
                        egui::Frame::none()
                            .inner_margin(egui::Margin {
                                left: tokens::BLOCK_FOLD_SLOT,
                                right: 0.0,
                                top: 0.0,
                                bottom: 0.0,
                            })
                            .show(ui, |ui| self.note_header(ui, &pal, rel));
                    }
                    cap_pos = self.continuous_editor(ui, &pal, avail_h);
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
                                        cap_pos = self.continuous_editor(ui, &pal, avail_h);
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
    /// outline (Final Phase 2; Polish Part 2). The trigger is
    /// the dashes' own bounds plus 8px — pointing below the
    /// lines never opens it — and the pointer must rest there
    /// 150ms before it opens. The popover sits 4px beside the
    /// dashes; once open, trigger + gap + popover are one
    /// hover area with a ~300ms close delay. Clicking the
    /// trigger pins it open; Esc or an outside click closes
    /// it. Inside, scrolling moves in whole row units so no
    /// row is ever cut in half at the bottom.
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
        outline
            .popup
            .set_open_delay(tokens::OUTLINE_OPEN_DELAY_SECS);
        // A hover-open coming due this tick selects the
        // current section, like an instant open would.
        let opened = outline.popup.tick(now);
        if opened {
            outline.selected = current;
            outline.ensure_selected = true;
        }
        let was_open = outline.popup.open;

        // Trigger geometry (Polish Part 2): the dashes' own
        // bounds plus 8px in the gutter, else a 28px button
        // at the editor's top-right. Never the full rail
        // height — pointing below the lines must not open it.
        let (trigger, rail_rect, dash_rect) = if gutter_fits {
            let rail = Rect::from_min_size(
                egui::pos2(editor_rect.right() - OUTLINE_GUTTER, editor_rect.top()),
                egui::vec2(OUTLINE_GUTTER, editor_rect.height()),
            );
            let dashes = outline_dash_rect(rail, &entries);
            (outline_trigger_rect(rail, &entries), Some(rail), dashes)
        } else {
            let btn = Rect::from_min_size(
                egui::pos2(
                    editor_rect.right() - tokens::S4 - tokens::HIT_MIN,
                    editor_rect.top() + tokens::S2,
                ),
                egui::vec2(tokens::HIT_MIN, tokens::HIT_MIN),
            );
            (btn, None, btn)
        };
        let trigger_resp = ui.interact(
            trigger,
            egui::Id::new("lifeos_outline_anchor"),
            Sense::click(),
        );
        let pointer = ui.ctx().pointer_latest_pos();
        if pointer.is_some_and(|pos| trigger.contains(pos)) {
            // Rest 150ms on the lines before opening; book
            // the repaint that will open it.
            if let Some(wait) = outline.popup.trigger_hovered_at(now) {
                ui.ctx().request_repaint_after_secs(wait as f32);
            }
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
            // Same geometry as the trigger (outline_dash_rect).
            let pitch = outline_dash_pitch(editor_rect.height(), entries.len());
            let y0 = rail.center().y - pitch * entries.len() as f32 / 2.0;
            for (i, e) in entries.iter().enumerate() {
                let w = outline_dash_w(e.level);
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

        // Popover geometry in whole row units. Headings only
        // (v0.1.7 Part B item 6): no preview of the first
        // paragraph under the selected heading.
        let screen = ui.ctx().screen_rect();
        let preview_units = 0usize;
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

        // Right beside the dashes themselves: 4px gap, no
        // more (the trigger's 8px pad overlaps the gap, and
        // the hover zone below unions trigger + gap + popover
        // once open). Fallback button: 4px below it, right
        // edges aligned.
        let pop_pos = if gutter_fits {
            egui::pos2(
                (dash_rect.left() - tokens::POPUP_GAP - OUTLINE_POPOVER_W)
                    .max(screen.left() + tokens::S2),
                (dash_rect.center().y - pop_h / 2.0).clamp(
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
                crate::popup::popup_frame(ui, &pal, egui::Margin::same(tokens::S4), |ui, pal| {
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
                                // Icon slot reserved on every
                                // row (Polish Part 3 menus).
                                crate::icons::paint(
                                    ui.painter(),
                                    crate::icons::Icon::Hash,
                                    Rect::from_center_size(
                                        egui::pos2(
                                            rect.left()
                                                + indent
                                                + tokens::ICON_SM / 2.0,
                                            rect.center().y,
                                        ),
                                        egui::vec2(
                                            tokens::ICON_SM,
                                            tokens::ICON_SM,
                                        ),
                                    ),
                                    if i == current {
                                        pal.accent
                                    } else {
                                        pal.secondary
                                    },
                                );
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
                                job.wrap.max_width = (rect.width()
                                    - indent
                                    - tokens::ICON_SM
                                    - tokens::S2
                                    - tokens::S2)
                                    .max(40.0);
                                job.wrap.max_rows = 1;
                                job.wrap.break_anywhere = true;
                                job.wrap.overflow_character = Some('…');
                                let galley = ui.fonts(|f| f.layout_job(job));
                                ui.painter().galley(
                                    egui::pos2(
                                        rect.left()
                                            + indent
                                            + tokens::ICON_SM
                                            + tokens::S2,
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
                .lock_focus(true) // Tab indents; never focus-traverses away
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
            EditorMode::Split => col * 2.0 + tokens::S6 + tokens::BLOCK_FOLD_SLOT,
            // Rendered reserves the fold-chevron slot beside
            // the text column, so text width does not shrink.
            EditorMode::Rendered => col + tokens::BLOCK_FOLD_SLOT,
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
            .take(8)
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
        let mut duplicates: Vec<String> = Vec::new();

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
                                    if action.duplicate {
                                        duplicates.push(id.clone());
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
            self.todo_selected = Some(id.clone());
            self.open_card_detail(&id);
        }
        for (id, title) in deletes {
            self.pending_delete_todo = Some((id, title));
        }
        for id in duplicates {
            self.duplicate_todo(&id);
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
                tokens::BLOCK_FOLD_SLOT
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
        let mut duplicates: Vec<String> = Vec::new();
        let mut ctrl_clicks: Vec<String> = Vec::new();
        let mut bulk_move: Option<String> = None;
        let mut bulk_delete = false;
        let mut bulk_clear = false;
        let mut add = false;
        let mut completed_toggled = false;

        // Selection parity with All notes (Part C item 4):
        // arrows move, Enter opens, Delete asks first,
        // Ctrl+click multi-selects, Ctrl+A selects visible.
        // Keys only when no text field/drawer/modal owns them.
        self.todo_checked.retain(|id| rows.iter().any(|r| &r.id == id));
        let visible_ids: Vec<String> = [
            TaskGroup::Overdue,
            TaskGroup::Today,
            TaskGroup::Upcoming,
            TaskGroup::NoDate,
            TaskGroup::Completed,
        ]
        .iter()
        .filter(|g| {
            if **g == TaskGroup::Completed {
                self.task_filter != 1 && completed_open
            } else {
                self.task_filter != 2
            }
        })
        .flat_map(|g| {
            rows.iter()
                .filter(move |r| r.group == *g)
                .map(|r| r.id.clone())
        })
        .collect();
        let keys_free = ui.ctx().memory(|m| m.focused().is_none())
            && self.open_card.is_none()
            && self.creating_card.is_none()
            && !self.settings_open
            && !self.search_open;
        if keys_free && !visible_ids.is_empty() {
            let (down, up, enter, delete, select_all) = ui.ctx().input_mut(|i| {
                (
                    i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                    i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
                    i.consume_key(egui::Modifiers::NONE, egui::Key::Enter),
                    i.consume_key(egui::Modifiers::NONE, egui::Key::Delete),
                    i.consume_key(egui::Modifiers::COMMAND, egui::Key::A),
                )
            });
            if select_all {
                self.todo_checked = visible_ids.iter().cloned().collect();
            }
            let cur = self
                .todo_selected
                .as_ref()
                .and_then(|id| visible_ids.iter().position(|v| v == id));
            if down || up {
                let next = match (cur, down) {
                    (None, _) => 0,
                    (Some(i), true) => (i + 1).min(visible_ids.len() - 1),
                    (Some(i), false) => i.saturating_sub(1),
                };
                self.todo_selected = Some(visible_ids[next].clone());
            }
            if enter {
                if let Some(id) = self.todo_selected.clone() {
                    if visible_ids.contains(&id) {
                        opens.push(id);
                    }
                }
            }
            if delete {
                if !self.todo_checked.is_empty() {
                    bulk_delete = true;
                } else if let Some(id) = self.todo_selected.clone() {
                    if let Some(row) = rows.iter().find(|r| r.id == id) {
                        deletes.push((row.id.clone(), row.title.clone()));
                    }
                }
            }
        }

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
                            // Bulk bar for Ctrl+click selection,
                            // same pattern as All notes. The row
                            // is always reserved so rows do not
                            // shift when the bar appears (measured
                            // 2026-12-30: second Ctrl+click hit
                            // the wrong row).
                            ui.add_space(tokens::S3);
                            ui.allocate_ui_with_layout(
                                egui::vec2(ui.available_width(), tokens::CONTROL_H),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                if !self.todo_checked.is_empty() {
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing.x = tokens::S2;
                                    ui.label(
                                        RichText::new(format!(
                                            "{} selected",
                                            self.todo_checked.len()
                                        ))
                                        .size(tokens::TYPE_UI.size)
                                        .color(pal.text),
                                    );
                                    let columns = self.board_columns.clone();
                                    components::popup_menu_button(
                                        ui,
                                        &pal,
                                        "Move to…",
                                        |ui, pal| {
                                            for col in &columns {
                                                if components::menu_item(
                                                    ui,
                                                    pal,
                                                    crate::icons::Icon::Board,
                                                    &col.name,
                                                )
                                                .clicked()
                                                {
                                                    bulk_move =
                                                        Some(col.id.clone());
                                                }
                                            }
                                        },
                                    );
                                    if components::ghost_button(ui, &pal, "Delete…")
                                        .clicked()
                                    {
                                        bulk_delete = true;
                                    }
                                    if components::ghost_button(ui, &pal, "Clear")
                                        .clicked()
                                    {
                                        bulk_clear = true;
                                    }
                                });
                                }
                                },
                            );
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
                                    crate::icons::chevron_rot(
                                        ui.painter(),
                                        chev,
                                        pal.secondary,
                                        crate::motion::collapse_t(
                                            ui.ctx(),
                                            egui::Id::new(("task_group", group.label())),
                                            completed_open,
                                        ),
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
                                    let selected = self.todo_checked.contains(&row.id)
                                        || self.todo_selected.as_deref()
                                            == Some(row.id.as_str());
                                    let action = components::task_row_due_selected(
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
                                        selected,
                                    );
                                    if let Some(new_done) = action.toggle {
                                        toggles.push((row.id.clone(), new_done));
                                    }
                                    if action.open && action.ctrl {
                                        ctrl_clicks.push(row.id.clone());
                                    } else if action.open {
                                        opens.push(row.id.clone());
                                    }
                                    if action.delete {
                                        deletes.push((row.id.clone(), row.title.clone()));
                                    }
                                    if action.duplicate {
                                        duplicates.push(row.id.clone());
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
        for id in duplicates {
            self.duplicate_todo(&id);
        }
        for id in ctrl_clicks {
            if !self.todo_checked.remove(&id) {
                self.todo_checked.insert(id.clone());
            }
            self.todo_selected = Some(id);
        }
        if bulk_clear {
            self.todo_checked.clear();
        }
        if let Some(col_id) = bulk_move {
            let ids: Vec<String> = self.todo_checked.iter().cloned().collect();
            if let Some(db) = &self.db {
                for task_id in &ids {
                    if let Some(card) =
                        self.board_cards.iter().find(|c| &c.task_id == task_id)
                    {
                        let _ = db.move_card(&card.card_id, &col_id, usize::MAX);
                    }
                }
            }
            self.todo_checked.clear();
            self.reload_board();
            self.reload_tasks();
        }
        if bulk_delete && !self.todo_checked.is_empty() {
            self.pending_delete_todos = rows
                .iter()
                .filter(|r| self.todo_checked.contains(&r.id))
                .map(|r| (r.id.clone(), r.title.clone()))
                .collect();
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
    fn outline_trigger_is_dashes_plus_8px_only() {
        // Polish Part 2: pointing below (or above) the lines
        // must not open the outline; only the dashes' bounds
        // plus 8px count.
        let entries = crate::outline::parse_outline("# One\n\n## Two\n\n## Three\n");
        assert_eq!(entries.len(), 3);
        let rail = Rect::from_min_size(egui::pos2(1000.0, 0.0), egui::vec2(40.0, 768.0));
        let dashes = outline_dash_rect(rail, &entries);
        let trigger = outline_trigger_rect(rail, &entries);
        assert_eq!(trigger, dashes.expand(8.0));
        assert_eq!(trigger.center().y, rail.center().y);
        let cx = dashes.center().x;
        assert!(trigger.contains(egui::pos2(cx, dashes.center().y)));
        assert!(trigger.contains(egui::pos2(cx, dashes.bottom() + 7.0)));
        assert!(!trigger.contains(egui::pos2(cx, dashes.bottom() + 9.0)));
        assert!(!trigger.contains(egui::pos2(cx, dashes.top() - 9.0)));
        // The old full-height trigger opened from here:
        assert!(!trigger.contains(egui::pos2(cx, rail.bottom() - 4.0)));
        assert!(!trigger.contains(egui::pos2(cx, rail.top() + 4.0)));
        // Many headings: still bounded by the dash stack.
        let many: String = (0..60).map(|i| format!("## S{i}\n\n")).collect();
        let entries = crate::outline::parse_outline(&many);
        let trigger = outline_trigger_rect(rail, &entries);
        assert!(trigger.height() < rail.height() * 0.7);
        assert!(!trigger.contains(egui::pos2(cx, rail.bottom() - 4.0)));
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
