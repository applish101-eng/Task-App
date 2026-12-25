//! Central workspace: a tab strip across the top (everything opened is
//! a tab), the active view below it on a comfortable document canvas
//! (editor width from Settings, centered) except the calendar and
//! board, which use the full width.

use eframe::egui::{self, Align2, FontId, Rect, RichText, Sense, Stroke};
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

/// Settings slider row: label + px value + custom-painted track
/// (egui's track matches the window fill in this palette and
/// disappears). Returns the new value while dragging/clicking.
fn settings_slider(
    ui: &mut egui::Ui,
    pal: &Palette,
    label: &str,
    value: f32,
    min: f32,
    max: f32,
    step: f32,
) -> Option<f32> {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(13.0).color(pal.text));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(format!("{} px", value.round() as i32))
                    .size(12.5)
                    .color(pal.secondary),
            );
        });
    });
    let (track, resp) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), 24.0),
        Sense::click_and_drag(),
    );
    let frac = ((value - min) / (max - min)).clamp(0.0, 1.0);
    let rail = Rect::from_min_size(
        egui::pos2(track.left() + 8.0, track.center().y - 2.0),
        egui::vec2(track.width() - 16.0, 4.0),
    );
    ui.painter().rect_filled(rail, 2.0, pal.faint);
    let filled = Rect::from_min_size(rail.min, egui::vec2(rail.width() * frac, rail.height()));
    ui.painter().rect_filled(filled, 2.0, pal.accent);
    let knob = egui::pos2(rail.left() + rail.width() * frac, track.center().y);
    ui.painter().circle_filled(knob, 8.0, pal.primary);
    ui.painter()
        .circle_stroke(knob, 8.0, Stroke::new(1.0, pal.border));
    if resp.dragged() || resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let f = ((pos.x - rail.left()) / rail.width()).clamp(0.0, 1.0);
            let v = ((min + f * (max - min)) / step).round() * step;
            if (v - value).abs() > f32::EPSILON {
                return Some(v.clamp(min, max));
            }
        }
    }
    None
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

        match mode {
            EditorMode::Rendered => {
                let text = self.body_buf.clone();
                Self::editor_scroll(ui, "editor_scroll", None, |ui| {
                    crate::markdown::render(ui, &pal, &text, true);
                });
            }
            EditorMode::Source => {
                Self::editor_scroll(ui, "editor_scroll", None, |ui| {
                    self.source_edit(ui, avail_h);
                });
            }
            EditorMode::Split => {
                // 24px gutter with a hairline; each pane reserves
                // its own 16px before its scrollbar.
                let pane_w = ((ui.available_width() - tokens::S6) / 2.0).max(0.0);
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    let pending_src = sync.pending_src.take();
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

                    let text = self.body_buf.clone();
                    let pending_rnd = sync.pending_rnd.take();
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
                                        crate::markdown::render(ui, &pal, &text, true);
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
                });
            }
        }
        ui.ctx().data_mut(|d| d.insert_temp(sync_id, sync));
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

    /// Settings window: editor width, appearance, Sync (status,
    /// automatic sync, pairing/conflicts via the Sync window) and
    /// Help (shortcuts). Opened from the gear by the vault switcher.
    pub fn settings_window(&mut self, ctx: &egui::Context) {
        if !self.settings_open {
            return;
        }
        let pal = self.pal();
        let mut open = true;
        egui::Window::new("Settings")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .fixed_size(egui::vec2(404.0, 700.0))
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_width(368.0);
                egui::ScrollArea::vertical()
                    .max_height(648.0)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                components::section_label(ui, &pal, "Editor");
                if let Some(w) = settings_slider(
                    ui, &pal, "Editor width", self.editor_width, 560.0, 1000.0, 10.0,
                ) {
                    self.editor_width = w;
                    self.layout_dirty = true;
                }
                ui.label(
                    RichText::new("Max width of the note column.")
                        .size(12.0)
                        .color(pal.muted),
                );
                ui.add_space(12.0);
                if let Some(m) = settings_slider(
                    ui, &pal, "Centre margin", self.centre_margin, 0.0, 96.0, 2.0,
                ) {
                    self.centre_margin = m;
                    self.layout_dirty = true;
                }
                ui.label(
                    RichText::new("Space on the left and right of the centre content. Tabs stay full width.")
                        .size(12.0)
                        .color(pal.muted),
                );
                ui.add_space(16.0);
                components::section_label(ui, &pal, "Default editor view");
                ui.horizontal(|ui| {
                    for (label, mode) in [
                        ("Source", EditorMode::Source),
                        ("Split", EditorMode::Split),
                        ("Rendered", EditorMode::Rendered),
                    ] {
                        if ui.radio(self.editor_default_mode == mode, label).clicked()
                            && self.editor_default_mode != mode
                        {
                            self.editor_default_mode = mode;
                            // Settings is the only view control now:
                            // apply everywhere, not just new notes.
                            self.editor_modes.clear();
                            self.layout_dirty = true;
                        }
                    }
                });
                ui.label(
                    RichText::new("How notes open. Rendered hides the Markdown symbols. Changing this applies everywhere; Ctrl+E still cycles the view for the open note.")
                        .size(12.0)
                        .color(pal.muted),
                );
                ui.add_space(16.0);
                components::section_label(ui, &pal, "Calendar dates");
                ui.horizontal(|ui| {
                    for (label, value) in [("BS", 0u8), ("AD", 1u8), ("Full", 2u8)] {
                        if ui.radio(self.cal_display == value, label).clicked()
                            && self.cal_display != value
                        {
                            // Persisted cal_display; the Calendar
                            // panel itself carries no control.
                            self.cal_display = value;
                            self.layout_dirty = true;
                        }
                    }
                });
                ui.label(
                    RichText::new("Dates in the right Calendar panel: Bikram Sambat, Gregorian, or both.")
                        .size(12.0)
                        .color(pal.muted),
                );
                ui.add_space(16.0);
                components::section_label(ui, &pal, "Appearance");
                let mut choice: Option<Option<crate::theme::Appearance>> = None;
                // None = System, Some(a) = explicit appearance.
                let current: Option<crate::theme::Appearance> = if self.follow_system {
                    None
                } else {
                    Some(self.appearance)
                };
                ui.horizontal(|ui| {
                    for (label, value) in [
                        ("System", None),
                        ("Dark", Some(crate::theme::Appearance::Dark)),
                        ("Light", Some(crate::theme::Appearance::Light)),
                        ("Glass", Some(crate::theme::Appearance::Glass)),
                    ] {
                        if ui.radio(current == value, label).clicked() {
                            choice = Some(value);
                        }
                    }
                });
                if let Some(value) = choice {
                    match value {
                        None => {
                            self.follow_system = true;
                            self.layout_dirty = true;
                        }
                        Some(a) => self.set_appearance(a),
                    }
                }
                ui.add_space(16.0);

                // ---- Fonts: one picker per role, system families ----
                components::section_label(ui, &pal, "Fonts");
                ui.label(
                    RichText::new("Inter everywhere by default. Pick any font installed on this system per role; Newsreader (serif) is bundled.")
                        .size(12.0)
                        .color(pal.muted),
                );
                ui.add_space(8.0);
                let families = crate::fonts::family_names();
                let mut font_changed = false;
                for (label, slot, allow_default) in [
                    ("Title", &mut self.font_choices.title, false),
                    ("Paragraph", &mut self.font_choices.paragraph, false),
                    ("Interface", &mut self.font_choices.interface, false),
                    ("Code", &mut self.font_choices.code, true),
                ] {
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            egui::vec2(84.0, 24.0),
                            egui::Label::new(
                                RichText::new(label).size(13.0).color(pal.secondary),
                            ),
                        );
                        let shown = if slot.is_empty() {
                            "Default mono".to_string()
                        } else {
                            slot.clone()
                        };
                        egui::ComboBox::from_id_salt(("font_role", label))
                            .selected_text(shown)
                            .width(240.0)
                            .height(320.0)
                            .show_ui(ui, |ui| {
                                if allow_default
                                    && ui
                                        .selectable_label(slot.is_empty(), "Default mono")
                                        .clicked()
                                {
                                    slot.clear();
                                    font_changed = true;
                                }
                                for name in families.iter() {
                                    if ui
                                        .selectable_label(slot == name, name)
                                        .clicked()
                                    {
                                        *slot = name.clone();
                                        font_changed = true;
                                    }
                                }
                            });
                    });
                    ui.add_space(4.0);
                }
                if font_changed {
                    self.fonts_dirty = true;
                    self.layout_dirty = true;
                }
                ui.add_space(12.0);

                // ---- Sync (moved here from the sidebar) ----
                components::section_label(ui, &pal, "Sync");
                let (dot_color, dot_tip) = self.status_dot();
                ui.horizontal(|ui| {
                    let (dot_rect, _) =
                        ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
                    ui.painter().circle_filled(dot_rect.center(), 4.0, dot_color);
                    ui.label(RichText::new(&dot_tip).size(12.5).color(pal.secondary));
                });
                if !self.status.is_empty() {
                    ui.label(RichText::new(&self.status).size(12.0).color(pal.muted));
                }
                let mut auto_on = self.sync_auto_enabled;
                if ui
                    .checkbox(&mut auto_on, "Sync automatically in the background")
                    .changed()
                {
                    self.set_auto_sync(auto_on);
                }
                let peers: Vec<String> = self
                    .sync_peers
                    .iter()
                    .filter(|p| !p.revoked)
                    .map(|p| p.display_name.clone())
                    .collect();
                ui.label(
                    RichText::new(if peers.is_empty() {
                        "No devices paired yet.".to_string()
                    } else {
                        format!("Paired: {}", peers.join(", "))
                    })
                    .size(12.0)
                    .color(pal.secondary),
                );
                if !self.sync_conflicts.is_empty() {
                    ui.label(
                        RichText::new(format!(
                            "{} conflict(s) to resolve in Sync & pairing.",
                            self.sync_conflicts.len()
                        ))
                        .size(12.0)
                        .color(crate::theme::DANGER),
                    );
                }
                ui.add_space(8.0);
                if components::secondary_button(ui, &pal, "Open sync & pairing").clicked() {
                    self.sync_open = true;
                    self.refresh_sync_lists();
                }
                ui.add_space(16.0);

                // ---- Help (moved here from the sidebar "?") ----
                components::section_label(ui, &pal, "Help");
                let rows = [
                    ("Ctrl+H", "Home / dashboard"),
                    ("Ctrl+K", "Search notes and tasks"),
                    ("Ctrl+N", "New note in the open note's folder"),
                    ("Ctrl+E", "Cycle Source / Split / Rendered"),
                    ("Ctrl+B", "Toggle left sidebar"),
                    ("Ctrl+Shift+B", "Toggle right panel"),
                    ("↑ / ↓ + Enter", "Move and open in search"),
                    ("Esc", "Close search / popups"),
                ];
                for (keys, what) in rows {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(keys)
                                .size(12.5)
                                .family(egui::FontFamily::Monospace)
                                .color(pal.text),
                        );
                        ui.with_layout(
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                ui.label(
                                    RichText::new(what).size(12.5).color(pal.secondary),
                                );
                            },
                        );
                    });
                    ui.add_space(4.0);
                }
                ui.add_space(8.0);
                    });
            });
        if !open {
            self.settings_open = false;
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

    /// Ctrl+K search palette: centred overlay, never a tab. Vault
    /// notes (with snippets) + tasks from the existing search
    /// logic; arrows + Enter, Esc closes, click opens.
    pub fn search_overlay(&mut self, ctx: &egui::Context) {
        if !self.search_open {
            return;
        }
        if self.search_query.trim() != self.search_ran_for {
            self.run_search();
        }
        let pal = self.pal();

        // Flatten results: (kind, id/rel, title, detail).
        #[derive(Clone)]
        struct Hit {
            kind: &'static str,
            id: String,
            title: String,
            detail: String,
        }
        let mut hits: Vec<Hit> = Vec::new();
        for (rel, snippet) in &self.search_vault_results {
            let stem = rel
                .rsplit('/')
                .next()
                .unwrap_or(rel)
                .trim_end_matches(".md")
                .to_string();
            hits.push(Hit {
                kind: "Note",
                id: rel.clone(),
                title: stem,
                detail: if snippet.is_empty() {
                    rel.clone()
                } else {
                    snippet.clone()
                },
            });
        }
        for (etype, eid, title) in &self.search_results {
            hits.push(Hit {
                kind: if etype == "page" { "Page" } else { "Task" },
                id: eid.clone(),
                title: title.clone(),
                detail: String::new(),
            });
        }
        if self.search_selected >= hits.len() && !hits.is_empty() {
            self.search_selected = hits.len() - 1;
        }

        // Keys first (consume so the editor behind never sees them).
        let (down, up, enter, esc) = ctx.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
                i.consume_key(egui::Modifiers::NONE, egui::Key::Enter),
                i.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
            )
        });
        if esc {
            self.search_open = false;
            return;
        }
        if down && !hits.is_empty() {
            self.search_selected = (self.search_selected + 1).min(hits.len() - 1);
        }
        if up {
            self.search_selected = self.search_selected.saturating_sub(1);
        }
        let mut open_hit: Option<Hit> = None;
        if enter {
            open_hit = hits.get(self.search_selected).cloned();
        }

        let screen = ctx.screen_rect();
        let width = 560.0_f32.min(screen.width() - 32.0);
        let pos = egui::pos2(
            screen.center().x - width / 2.0,
            screen.top() + 84.0,
        );
        let area = egui::Area::new(egui::Id::new("search_overlay"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                egui::Frame::none()
                    .fill(pal.elevated)
                    .stroke(Stroke::new(1.0, pal.border))
                    .rounding(12.0)
                    .inner_margin(egui::Margin::same(8.0))
                    .shadow(egui::epaint::Shadow {
                        offset: egui::vec2(0.0, 12.0),
                        blur: 32.0,
                        spread: 0.0,
                        color: egui::Color32::from_black_alpha(110),
                    })
                    .show(ui, |ui| {
                        ui.set_width(width - 16.0);
                        ui.horizontal(|ui| {
                            let (icon_rect, _) = ui.allocate_exact_size(
                                egui::vec2(16.0, 28.0),
                                Sense::hover(),
                            );
                            crate::icons::paint(
                                ui.painter(),
                                Icon::Search,
                                egui::Rect::from_center_size(
                                    icon_rect.center(),
                                    egui::vec2(crate::icons::ICON_MD, crate::icons::ICON_MD),
                                ),
                                pal.muted,
                            );
                            let resp = ui.add_sized(
                                [ui.available_width(), 28.0],
                                egui::TextEdit::singleline(&mut self.search_query)
                                    .frame(false)
                                    .hint_text("Search notes and tasks…")
                                    .font(FontId::proportional(15.0)),
                            );
                            if self.search_focus {
                                resp.request_focus();
                                self.search_focus = false;
                            }
                        });
                        ui.separator();
                        if self.search_query.trim().is_empty() {
                            ui.label(
                                RichText::new(
                                    "Type to search your notes and tasks. ↑↓ to move, Enter to open, Esc to close.",
                                )
                                .size(12.5)
                                .color(pal.muted),
                            );
                        } else if hits.is_empty() {
                            ui.label(
                                RichText::new("No results.")
                                    .size(13.0)
                                    .color(pal.muted),
                            );
                        } else {
                            egui::ScrollArea::vertical()
                                .max_height(380.0)
                                .show(ui, |ui| {
                                    for (i, hit) in hits.iter().enumerate() {
                                        let selected = i == self.search_selected;
                                        let h = if hit.detail.is_empty() {
                                            32.0
                                        } else {
                                            48.0
                                        };
                                        let (rect, resp) = ui.allocate_exact_size(
                                            egui::vec2(ui.available_width(), h),
                                            Sense::click(),
                                        );
                                        if selected {
                                            ui.painter()
                                                .rect_filled(rect, 8.0, pal.accent_bg);
                                        } else if resp.hovered() {
                                            ui.painter()
                                                .rect_filled(rect, 8.0, pal.hover);
                                        }
                                        ui.painter().text(
                                            egui::pos2(rect.left() + 10.0, rect.top() + 8.0),
                                            Align2::LEFT_TOP,
                                            &hit.title,
                                            FontId::proportional(13.5),
                                            pal.text,
                                        );
                                        if !hit.detail.is_empty() {
                                            let detail: String =
                                                hit.detail.chars().take(90).collect();
                                            ui.painter().text(
                                                egui::pos2(
                                                    rect.left() + 10.0,
                                                    rect.top() + 27.0,
                                                ),
                                                Align2::LEFT_TOP,
                                                detail,
                                                FontId::proportional(12.0),
                                                pal.muted,
                                            );
                                        }
                                        ui.painter().text(
                                            egui::pos2(rect.right() - 10.0, rect.top() + 9.0),
                                            Align2::RIGHT_TOP,
                                            if hit.kind == "Page" { "Note" } else { hit.kind },
                                            FontId::proportional(11.5),
                                            pal.muted,
                                        );
                                        if resp.hovered() {
                                            self.search_selected = i;
                                        }
                                        if resp.clicked() {
                                            open_hit = Some(hit.clone());
                                        }
                                    }
                                });
                        }
                    });
            });

        let pressed_outside = ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| !area.response.rect.contains(p))
        });
        if pressed_outside {
            self.search_open = false;
        }
        if let Some(hit) = open_hit {
            self.search_open = false;
            match hit.kind {
                "Note" => self.open_view(TabView::Note(hit.id)),
                "Page" => self.open_view(TabView::Page(hit.id)),
                _ => {
                    self.open_view(TabView::Tasks);
                    self.open_card_detail(&hit.id);
                }
            }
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
