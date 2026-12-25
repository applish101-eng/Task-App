//! Reusable visual components built on the theme tokens. Every screen uses
//! these — no screen invents its own button, row or tab styling.
//!
//! The taste system, applied: one button pair (primary is the only
//! filled accent in a view; every secondary takes the one tonal style),
//! one row recipe, one segmented control, sentence-case labels, and
//! quiet hover/press answers on everything clickable.

use eframe::egui::{self, Align2, Color32, FontId, Rect, Response, Sense, Stroke, Ui};

use crate::icons::{self, Icon, ICON_MD, ICON_SM};
use crate::theme::{Palette, R_MD, R_SM, T_BODY, T_LABEL};
use crate::tokens::{self, DueState};

/// A quiet sentence-case label above a group — never tracked capitals.
pub fn section_label(ui: &mut Ui, pal: &Palette, text: &str) {
    ui.label(
        egui::RichText::new(text)
            .size(T_LABEL)
            .color(tokens::color::meta_on_canvas(pal.dark))
            .strong(),
    );
    ui.add_space(tokens::S2);
}

fn paint_row_bg(ui: &Ui, rect: Rect, pal: &Palette, active: bool, hovered: bool) {
    if active {
        // Selected row: raised warm fill + cream text (Claude style),
        // never a colour block.
        ui.painter().rect_filled(rect, R_SM, pal.accent_bg);
    } else if hovered {
        ui.painter().rect_filled(rect, R_SM, pal.hover);
    }
}

/// Full-width navigation row: icon + label, 32 px, subtle active/hover.
pub fn nav_row(ui: &mut Ui, pal: &Palette, icon: Icon, label: &str, active: bool) -> Response {
    let (rect, resp) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 28.0), Sense::click());
    paint_row_bg(ui, rect, pal, active, resp.hovered());
    let p = ui.painter();
    let icon_rect = Rect::from_min_size(rect.min + egui::vec2(8.0, 6.0), egui::vec2(ICON_MD, ICON_MD));
    icons::paint(p, icon, icon_rect, if active { pal.text } else { pal.secondary });
    let text_color = if active { pal.text } else { pal.secondary };
    p.text(
        rect.min + egui::vec2(32.0, 14.0),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(T_BODY),
        text_color,
    );
    resp
}

/// Nav-style action row (New page / New note): plus icon, calmer than a button.
pub fn action_row(ui: &mut Ui, pal: &Palette, label: &str) -> Response {
    let (rect, resp) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 28.0), Sense::click());
    paint_row_bg(ui, rect, pal, false, resp.hovered());
    let p = ui.painter();
    let icon_rect = Rect::from_min_size(rect.min + egui::vec2(8.0, 6.0), egui::vec2(ICON_MD, ICON_MD));
    icons::paint(p, Icon::Plus, icon_rect, pal.secondary);
    p.text(
        rect.min + egui::vec2(32.0, 14.0),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.0),
        pal.secondary,
    );
    resp
}

/// Small square icon button with hover background.
pub fn icon_button(ui: &mut Ui, pal: &Palette, icon: Icon, tooltip: &str) -> Response {
    icon_button_active(ui, pal, icon, tooltip, false)
}

/// Icon button with an active state (raised warm fill + cream icon),
/// for icon tab rows where the open view must read at a glance.
pub fn icon_button_active(
    ui: &mut Ui,
    pal: &Palette,
    icon: Icon,
    tooltip: &str,
    active: bool,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(28.0, 28.0), Sense::click());
    paint_row_bg(ui, rect, pal, active, resp.hovered());
    let icon_rect = Rect::from_center_size(rect.center(), egui::vec2(ICON_MD, ICON_MD));
    icons::paint(
        ui.painter(),
        icon,
        icon_rect,
        if active || resp.hovered() {
            pal.text
        } else {
            pal.secondary
        },
    );
    resp.on_hover_text(tooltip)
}

/// The one button pair. Primary is the only filled accent in a view;
/// secondary is tonal with a hairline. Both step on hover and press
/// on click. Labels are a verb and an object ("Add event", "Sync now").
fn painted_button(
    ui: &mut Ui,
    label: &str,
    fill: impl Fn(bool, bool) -> Color32,
    stroke: Option<Stroke>,
    text_color: Color32,
) -> Response {
    let font = FontId::proportional(13.0);
    let text_w = ui.fonts(|f| f.layout_no_wrap(label.to_string(), font.clone(), text_color))
        .size()
        .x;
    let (rect, resp) =
        ui.allocate_exact_size(egui::vec2(text_w + 24.0, 32.0), Sense::click());
    let p = ui.painter();
    p.rect_filled(rect, R_SM, fill(resp.hovered(), resp.is_pointer_button_down_on()));
    if let Some(s) = stroke {
        p.rect_stroke(rect, R_SM, s);
    }
    p.text(rect.center(), Align2::CENTER_CENTER, label, font, text_color);
    resp
}

pub fn primary_button(ui: &mut Ui, pal: &Palette, label: &str) -> Response {
    let (fill, hover, press) = (pal.primary, pal.primary_hover, pal.primary_press);
    painted_button(
        ui,
        label,
        |hovered, pressed| {
            if pressed {
                press
            } else if hovered {
                hover
            } else {
                fill
            }
        },
        None,
        pal.on_primary,
    )
}

pub fn secondary_button(ui: &mut Ui, pal: &Palette, label: &str) -> Response {
    let (surface, hover, faint) = (pal.surface, pal.hover, pal.faint);
    painted_button(
        ui,
        label,
        |hovered, pressed| {
            if pressed {
                faint
            } else if hovered {
                hover
            } else {
                surface
            }
        },
        Some(Stroke::new(1.0, pal.border)),
        pal.text,
    )
}

/// Secondary button stretched to the full available width, so
/// panel actions share the panel content edges (round 13).
pub fn secondary_button_wide(ui: &mut Ui, pal: &Palette, label: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), tokens::CONTROL_H),
        Sense::click(),
    );
    let fill = if resp.is_pointer_button_down_on() {
        pal.faint
    } else if resp.hovered() {
        pal.hover
    } else {
        pal.surface
    };
    let p = ui.painter();
    p.rect_filled(rect, tokens::RADIUS_CONTROL, fill);
    p.rect_stroke(rect, tokens::RADIUS_CONTROL, Stroke::new(1.0, pal.border));
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        tokens::TYPE_UI.font_id(),
        pal.text,
    );
    resp
}

/// The one shared single-line input (Final Phase 2): 32 high,
/// 12 side padding, text and placeholder vertically centred,
/// visible edge, clay ring on focus (skill §9). Every standard
/// field uses this — schedule/board quick-add, search cards,
/// right-panel quick task, sync address/code, event/card dates,
/// location, hex. The only single-line fields that are not this
/// are heading-role titles (note/card/event title), the search
/// palette field (16px, frameless inside its modal) and the
/// inline tree rename (row-height, in place).
/// `width` is the outer width; pass `f32::INFINITY` for full width.
pub fn text_input(
    ui: &mut Ui,
    pal: &Palette,
    text: &mut String,
    hint: &str,
    width: f32,
) -> Response {
    text_input_font(ui, pal, text, hint, width, tokens::TYPE_UI.font_id())
}

/// `text_input` with a caller font (the hex field is mono).
/// Same box, padding and centring either way.
pub fn text_input_font(
    ui: &mut Ui,
    pal: &Palette,
    text: &mut String,
    hint: &str,
    width: f32,
    font: FontId,
) -> Response {
    let width = if width.is_finite() {
        width
    } else {
        ui.available_width()
    };
    let inner_w = (width - 2.0 * tokens::S3).max(0.0);
    let out = egui::Frame::none()
        .fill(pal.well)
        .stroke(Stroke::new(1.0, pal.border))
        .rounding(tokens::RADIUS_CONTROL)
        .inner_margin(egui::Margin::symmetric(tokens::S3, 0.0))
        .show(ui, |ui| {
            ui.allocate_ui_with_layout(
                egui::vec2(inner_w, tokens::CONTROL_H),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                    ui.add(
                        egui::TextEdit::singleline(text)
                            .frame(false)
                            .hint_text(hint)
                            .desired_width(inner_w)
                            .font(font),
                    )
                },
            )
            .inner
        });
    if out.inner.has_focus() {
        ui.painter().rect_stroke(
            out.response.rect,
            tokens::RADIUS_CONTROL,
            Stroke::new(2.0, pal.accent),
        );
    }
    out.inner
}

/// The one shared badge pill (Final Phase 2): 20 high, 6 side
/// padding, caption text centred on the pill. Count badges and
/// due badges are this same pill with different colours.
pub fn badge_pill(ui: &mut Ui, bg: Color32, fg: Color32, text: &str) {
    let font = FontId::proportional(tokens::TYPE_CAPTION.size);
    let text_w = ui
        .fonts(|f| f.layout_no_wrap(text.to_string(), font.clone(), fg))
        .size()
        .x;
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(text_w + 2.0 * tokens::BADGE_PAD_X, tokens::BADGE_H),
        Sense::hover(),
    );
    ui.painter()
        .rect_filled(rect, tokens::BADGE_H / 2.0, bg);
    ui.painter()
        .text(rect.center(), Align2::CENTER_CENTER, text, font, fg);
}

/// Count badge beside a column/group title: the shared pill in
/// the neutral colours (text-2 on accent_bg; muted on a
/// surface would be 3.83:1). Callers centre
/// it on the title by putting both in a centre-aligned row.
pub fn count_badge(ui: &mut Ui, pal: &Palette, count: usize) {
    // accent_bg, not faint: the pill must read on canvas, on a
    // faint schedule column and on an elevated today column.
    badge_pill(ui, pal.accent_bg, pal.secondary, &format!("{count}"));
}

/// Frameless drag-and-drop zone. egui's `dnd_drop_zone` paints
/// the inactive-widget fill/stroke over its frame whatever
/// frame it is given — that was the stray box around the
/// schedule card list (and around "Nothing scheduled."). Scope
/// those visuals to nothing; callers paint their own hover
/// marker while a drag is over the zone.
pub fn drop_zone<Payload, R>(
    ui: &mut Ui,
    body: impl FnOnce(&mut Ui) -> R,
) -> (egui::InnerResponse<R>, Option<std::sync::Arc<Payload>>)
where
    Payload: std::any::Any + Send + Sync,
{
    ui.scope(|ui| {
        let v = &mut ui.style_mut().visuals;
        v.widgets.inactive.bg_fill = Color32::TRANSPARENT;
        v.widgets.inactive.bg_stroke = Stroke::NONE;
        v.widgets.active.bg_fill = Color32::TRANSPARENT;
        v.widgets.active.bg_stroke = Stroke::NONE;
        ui.dnd_drop_zone::<Payload, _>(egui::Frame::none(), body)
    })
    .inner
}

/// Hover popup state (Final Phase 2), shared by the vault
/// switcher and the note outline. The trigger, the 4px gap and
/// the popover are one hover area: hovering the trigger opens,
/// leaving the whole union starts a ~300ms close delay (so the
/// pointer can cross the gap), re-entering cancels it. Clicking
/// the trigger pins it open (pointer may leave); Esc or an
/// outside click closes it outright.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HoverPopup {
    pub open: bool,
    pub pinned: bool,
    close_at: Option<f64>,
    /// After Esc/outside-click/choosing an item while the
    /// pointer is still on the trigger, hover must not reopen
    /// it instantly; suppression clears when the pointer
    /// leaves the trigger.
    hover_suppressed: bool,
}

impl HoverPopup {
    /// Pointer is on the trigger: open (hover) and cancel any
    /// pending close.
    pub fn trigger_hovered(&mut self) {
        if !self.hover_suppressed {
            self.open = true;
        }
        self.close_at = None;
    }

    /// Pointer is no longer on the trigger.
    pub fn trigger_left(&mut self) {
        self.hover_suppressed = false;
    }

    /// Pointer is somewhere in the trigger + gap + popover union.
    pub fn pointer_inside(&mut self) {
        self.close_at = None;
    }

    /// Pointer left the union: close after the delay unless
    /// pinned. Returns true when a repaint must be scheduled
    /// for the deadline.
    pub fn pointer_outside(&mut self, now: f64) -> bool {
        if self.open && !self.pinned && self.close_at.is_none() {
            self.close_at = Some(now + tokens::POPUP_CLOSE_DELAY_SECS);
            return true;
        }
        false
    }

    /// Advance time; closes when the delay has elapsed.
    pub fn tick(&mut self, now: f64) {
        if !self.pinned && self.close_at.is_some_and(|t| now >= t) {
            self.close();
        }
    }

    /// Click on the trigger: pin open, or unpin (it then stays
    /// until the pointer leaves the union).
    pub fn toggle_pin(&mut self) {
        if self.pinned {
            self.pinned = false;
        } else {
            self.pin();
        }
    }

    /// Open pinned (keyboard shortcut, QA hook).
    pub fn pin(&mut self) {
        self.open = true;
        self.pinned = true;
        self.close_at = None;
        self.hover_suppressed = false;
    }

    /// Esc / outside click / choosing an item.
    pub fn close(&mut self) {
        self.open = false;
        self.pinned = false;
        self.close_at = None;
        self.hover_suppressed = true;
    }
}

/// Task row: 32px (skill §4 row), hover fill with 8px inner
/// padding, 16px checkbox visual in a 28px hit area centred on
/// the title's first line, meta right-aligned. With a `DueState`
/// the meta renders as a due badge (tokens, 4.5:1); without one
/// it is quiet secondary text. Returns the new done state when
/// the checkbox is clicked.
/// What a to-do row asked for this frame (Final Phase 4: the same
/// row everywhere — tick, click to edit, right-click to delete
/// with confirmation).
#[derive(Default)]
pub struct RowAction {
    pub toggle: Option<bool>,
    pub open: bool,
    pub delete: bool,
}

pub fn task_row(
    ui: &mut Ui,
    pal: &Palette,
    title: &str,
    done: bool,
    meta: Option<&str>,
) -> RowAction {
    task_row_due(ui, pal, title, done, meta, None)
}

pub fn task_row_due(
    ui: &mut Ui,
    pal: &Palette,
    title: &str,
    done: bool,
    meta: Option<&str>,
    due_state: Option<DueState>,
) -> RowAction {
    let (rect, row_resp) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), tokens::ROW_H),
        Sense::click(),
    );
    if ui.rect_contains_pointer(rect) {
        ui.painter()
            .rect_filled(rect, tokens::RADIUS_CONTROL, pal.hover);
    }
    // Checkbox: 16 visual, 28 hit, both centred on the row —
    // the title's single line is centred too, so box and text
    // share one optical centre (skill §2).
    let cb_center = egui::pos2(
        rect.left() + tokens::S2 + 8.0,
        rect.center().y,
    );
    let hit = Rect::from_center_size(cb_center, egui::vec2(tokens::HIT_MIN, tokens::HIT_MIN));
    let cb_resp = ui.interact(hit, ui.next_auto_id(), Sense::click());
    let box_rect = Rect::from_center_size(cb_center, egui::vec2(16.0, 16.0));
    if done {
        ui.painter()
            .rect_filled(box_rect, tokens::RADIUS_CHIP, pal.accent);
        let p = ui.painter();
        let stroke = Stroke::new(1.8_f32, tokens::color::today_disc(pal.dark).1);
        p.line_segment(
            [
                box_rect.left_top() + egui::vec2(4.0, 8.0),
                box_rect.left_top() + egui::vec2(7.0, 11.0),
            ],
            stroke,
        );
        p.line_segment(
            [
                box_rect.left_top() + egui::vec2(7.0, 11.0),
                box_rect.left_top() + egui::vec2(12.0, 4.5),
            ],
            stroke,
        );
    } else {
        ui.painter().rect_stroke(
            box_rect,
            tokens::RADIUS_CHIP,
            Stroke::new(1.4_f32, if cb_resp.hovered() { pal.text } else { pal.secondary }),
        );
    }
    if cb_resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    // Meta / due badge, right inset by s2.
    let mut meta_w = 0.0;
    if let Some(m) = meta {
        let font = FontId::proportional(tokens::TYPE_CAPTION.size);
        let text_w = ui
            .fonts(|f| f.layout_no_wrap(m.to_string(), font.clone(), pal.text))
            .size()
            .x;
        if let Some(state) = due_state {
            // Same pill as count badges (badge_pill geometry),
            // painted right-aligned in the row instead of flowed.
            let badge = tokens::due_badge(state, pal.dark);
            meta_w = text_w + 2.0 * tokens::BADGE_PAD_X;
            let badge_rect = Rect::from_min_size(
                egui::pos2(
                    rect.right() - tokens::S2 - meta_w,
                    rect.center().y - tokens::BADGE_H / 2.0,
                ),
                egui::vec2(meta_w, tokens::BADGE_H),
            );
            ui.painter()
                .rect_filled(badge_rect, tokens::BADGE_H / 2.0, badge.bg);
            ui.painter()
                .text(badge_rect.center(), Align2::CENTER_CENTER, m, font, badge.fg);
        } else {
            meta_w = text_w;
            ui.painter().text(
                egui::pos2(rect.right() - tokens::S2, rect.center().y),
                Align2::RIGHT_CENTER,
                m,
                font,
                pal.secondary,
            );
        }
    }
    // Title: one line, truncated before the meta, vertically
    // centred on the row (line_height from the UI role).
    let title_color = if done { pal.secondary } else { pal.text };
    let title_x = rect.left() + tokens::S2 + 16.0 + tokens::S2;
    let mut job = egui::text::LayoutJob::default();
    job.append(
        title,
        0.0,
        egui::TextFormat {
            font_id: tokens::TYPE_UI.font_id(),
            line_height: Some(tokens::TYPE_UI.line_height),
            color: title_color,
            strikethrough: if done {
                Stroke::new(1.0_f32, pal.secondary)
            } else {
                Stroke::NONE
            },
            ..Default::default()
        },
    );
    let reserve = if meta.is_some() {
        meta_w + 2.0 * tokens::S2
    } else {
        tokens::S2
    };
    job.wrap.max_width = (rect.right() - title_x - reserve).max(40.0);
    job.wrap.max_rows = 1;
    let galley = ui.fonts(|f| f.layout_job(job));
    let title_y = rect.center().y - galley.size().y / 2.0;
    ui.painter()
        .galley(egui::pos2(title_x, title_y), galley, title_color);
    // A truncated title carries its full text as a tooltip
    // (Final Phase 3: long titles truncate, never clip silently).
    let natural_w = ui
        .fonts(|f| {
            f.layout_no_wrap(
                title.to_string(),
                tokens::TYPE_UI.font_id(),
                title_color,
            )
            .size()
            .x
        });
    if natural_w > (rect.right() - title_x - reserve).max(40.0) {
        let title_rect = Rect::from_min_max(
            egui::pos2(title_x, rect.top()),
            egui::pos2(rect.right() - reserve, rect.bottom()),
        );
        ui.interact(title_rect, ui.next_auto_id(), Sense::hover())
            .on_hover_text(title);
    }
    let mut action = RowAction::default();
    if cb_resp.clicked() {
        action.toggle = Some(!done);
    } else if row_resp.clicked() {
        action.open = true;
    }
    row_resp.context_menu(|ui| {
        if ui.button("Open").clicked() {
            action.open = true;
            ui.close_menu();
        }
        if ui.button("Delete to-do…").clicked() {
            action.delete = true;
            ui.close_menu();
        }
    });
    action
}

/// One line of text that truncates with an ellipsis instead of
/// wrapping or clipping, with the full text as a tooltip when
/// truncated (Final Phase 3 right-panel reflow). Height is the
/// UI line height; width is whatever the caller allocated.
pub fn truncated_label(ui: &mut Ui, text: &str, font: FontId, color: Color32) {
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2(width, tokens::TYPE_UI.line_height),
        Sense::hover(),
    );
    let mut job = egui::text::LayoutJob::default();
    job.append(
        text,
        0.0,
        egui::TextFormat {
            font_id: font.clone(),
            line_height: Some(tokens::TYPE_UI.line_height),
            color,
            ..Default::default()
        },
    );
    job.wrap.max_width = width;
    job.wrap.max_rows = 1;
    let galley = ui.fonts(|f| f.layout_job(job));
    ui.painter().galley(rect.min, galley, color);
    let natural_w = ui
        .fonts(|f| f.layout_no_wrap(text.to_string(), font, color).size().x);
    if natural_w > width {
        resp.on_hover_text(text);
    }
}

/// Collapsible section on the panel background itself — no box. A heading
/// row, the body, and one hairline divider underneath, so the right sidebar
/// reads as one unified companion panel instead of stacked cards.
pub fn section(
    ui: &mut Ui,
    pal: &Palette,
    title: &str,
    open: &mut bool,
    body: impl FnOnce(&mut Ui),
) {
    section_extra(ui, pal, title, open, 0.0, |_| {}, body)
}

/// Section whose header carries a right-aligned control (icon button,
/// small segmented toggle). Clicks on the control never collapse the
/// section; the rest of the header row still toggles it.
pub fn section_extra(
    ui: &mut Ui,
    pal: &Palette,
    title: &str,
    open: &mut bool,
    extra_w: f32,
    extra: impl FnOnce(&mut Ui),
    body: impl FnOnce(&mut Ui),
) {
    let (rect, resp) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 24.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, R_SM, pal.hover);
    }
    let chev = Rect::from_min_size(rect.min + egui::vec2(0.0, 5.0), egui::vec2(ICON_SM, ICON_SM));
    icons::chevron(ui.painter(), chev, pal.muted, *open);
    ui.painter().text(
        rect.min + egui::vec2(22.0, 12.0),
        Align2::LEFT_CENTER,
        title,
        FontId::proportional(13.0),
        pal.text,
    );
    let extra_left = rect.right() - extra_w;
    if extra_w > 0.0 {
        let extra_rect = Rect::from_min_size(
            egui::pos2(extra_left, rect.top() - 2.0),
            egui::vec2(extra_w, 28.0),
        );
        ui.allocate_ui_at_rect(extra_rect, |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), extra);
        });
    }
    if resp.clicked() {
        let on_extra = resp
            .interact_pointer_pos()
            .is_some_and(|pos| extra_w > 0.0 && pos.x >= extra_left);
        if !on_extra {
            *open = !*open;
        }
    }
    if *open {
        ui.add_space(4.0);
        body(ui);
    }
    ui.add_space(8.0);
    let y = ui.cursor().top();
    let r = ui.max_rect();
    ui.painter().hline(r.left()..=r.right(), y, Stroke::new(1.0, pal.border));
    ui.add_space(8.0);
}

/// Segmented control: equal segments on a faint track; the
/// selected segment is an elevated pill. 32px outside with 28px
/// segments, so it shares a centre line with buttons and inputs
/// in the same toolbar row (Final Phase 3 board header; the one
/// height everywhere). Returns the clicked index.
pub fn segmented(ui: &mut Ui, pal: &Palette, labels: &[&str], selected: usize) -> Option<usize> {
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), tokens::CONTROL_H),
        Sense::click(),
    );
    ui.painter()
        .rect_filled(rect, tokens::RADIUS_CONTROL, pal.faint);
    let seg_w = rect.width() / labels.len() as f32;
    let mut clicked = None;
    for (i, label) in labels.iter().enumerate() {
        let seg = Rect::from_min_size(
            rect.min + egui::vec2(seg_w * i as f32 + 2.0, 2.0),
            egui::vec2(seg_w - 4.0, rect.height() - 4.0),
        );
        if i == selected {
            ui.painter().rect_filled(seg, 6.0, pal.elevated);
            ui.painter().rect_stroke(seg, 6.0, Stroke::new(1.0, pal.border));
        }
        ui.painter().text(
            seg.center(),
            Align2::CENTER_CENTER,
            label,
            tokens::TYPE_UI.font_id(),
            if i == selected { pal.text } else { pal.muted },
        );
        if resp.clicked() {
            if let Some(pos) = resp.interact_pointer_pos() {
                if seg.contains(pos) {
                    clicked = Some(i);
                }
            }
        }
    }
    clicked
}

/// Thin progress bar (timer): track + accent fill.
pub fn progress_bar(ui: &mut Ui, pal: &Palette, frac: f32) {
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 6.0), Sense::hover());
    ui.painter().rect_filled(rect, 3.0, pal.faint);
    let w = rect.width() * frac.clamp(0.0, 1.0);
    if w > 0.5 {
        let fill_rect = Rect::from_min_size(rect.min, egui::vec2(w, rect.height()));
        ui.painter().rect_filled(fill_rect, 3.0, pal.accent);
    }
}

/// A card: the one card recipe — elevated surface, one hairline,
/// R_MD corners, soft shadow. Used where a block of content needs to
/// read as one thing; panels themselves stay unboxed.
pub fn card(ui: &mut Ui, pal: &Palette, body: impl FnOnce(&mut Ui)) {
    egui::Frame::none()
        .fill(pal.elevated)
        .stroke(Stroke::new(1.0, pal.border))
        .rounding(R_MD)
        .shadow(egui::epaint::Shadow {
            offset: egui::vec2(0.0, 1.0),
            blur: 6.0,
            spread: 0.0,
            color: if pal.dark {
                Color32::from_rgba_unmultiplied(0, 0, 0, 70)
            } else {
                Color32::from_rgba_unmultiplied(40, 32, 24, 16)
            },
        })
        .inner_margin(egui::Margin::same(12.0))
        .show(ui, body);
}

/// Constrain content to a comfortable reading width, centered.
pub fn canvas(ui: &mut Ui, max_w: f32, body: impl FnOnce(&mut Ui)) {
    let avail = ui.available_width();
    if avail > max_w + 32.0 {
        let margin = (avail - max_w) / 2.0;
        ui.horizontal(|ui| {
            ui.add_space(margin);
            ui.with_layout(egui::Layout::top_down(egui::Align::LEFT), |ui| {
                ui.set_width(max_w);
                body(ui);
            });
        });
    } else {
        body(ui);
    }
}

/// Nav row with a quiet right-aligned hint (e.g. a keyboard shortcut).
pub fn nav_row_hint(
    ui: &mut Ui,
    pal: &Palette,
    icon: Icon,
    label: &str,
    hint: &str,
    active: bool,
) -> Response {
    let (rect, resp) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 28.0), Sense::click());
    paint_row_bg(ui, rect, pal, active, resp.hovered());
    let p = ui.painter();
    let icon_rect = Rect::from_min_size(rect.min + egui::vec2(8.0, 6.0), egui::vec2(ICON_MD, ICON_MD));
    icons::paint(p, icon, icon_rect, if active { pal.text } else { pal.secondary });
    p.text(
        rect.min + egui::vec2(32.0, 14.0),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(T_BODY),
        if active { pal.text } else { pal.secondary },
    );
    p.text(
        rect.right_center() - egui::vec2(8.0, 0.0),
        Align2::RIGHT_CENTER,
        hint,
        FontId::proportional(11.5),
        pal.muted,
    );
    resp
}

#[cfg(test)]
mod tests {
    use super::HoverPopup;

    #[test]
    fn hover_opens_and_close_waits_300ms() {
        let mut p = HoverPopup::default();
        assert!(!p.open);
        p.trigger_hovered();
        assert!(p.open && !p.pinned);
        // Pointer crosses the gap: still open, delay running.
        assert!(p.pointer_outside(10.0));
        p.tick(10.29);
        assert!(p.open, "must not close before ~300ms");
        // Re-entering the popover cancels the close.
        p.pointer_inside();
        p.tick(11.0);
        assert!(p.open);
        // Leaving for good closes after the delay.
        assert!(p.pointer_outside(11.0));
        p.tick(11.30);
        assert!(!p.open);
    }

    #[test]
    fn click_pins_esc_closes() {
        let mut p = HoverPopup::default();
        p.trigger_hovered();
        p.toggle_pin();
        assert!(p.open && p.pinned);
        // Pinned: pointer may leave, no close is scheduled.
        assert!(!p.pointer_outside(0.0));
        p.tick(100.0);
        assert!(p.open);
        // Second click unpins; leaving then closes it.
        p.toggle_pin();
        assert!(p.open && !p.pinned);
        assert!(p.pointer_outside(100.0));
        p.tick(100.31);
        assert!(!p.open);
        // Esc / outside click closes even when pinned, and
        // hover does not reopen it while the pointer is still
        // on the trigger.
        p.pin();
        p.close();
        assert!(!p.open && !p.pinned);
        p.trigger_hovered();
        assert!(!p.open, "Esc while hovering must stay closed");
        p.trigger_left();
        p.trigger_hovered();
        assert!(p.open);
    }
}

