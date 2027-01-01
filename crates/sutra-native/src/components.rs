//! Reusable visual components built on the theme tokens. Every
//! screen uses these — no screen invents its own button, input,
//! dropdown, row or tab styling (Final Phase 5).
//!
//! The one button system (compact, app-wide since overhaul
//! Pass 2): every button, input and dropdown is CONTROL_H
//! (28) high with CONTROL_PAD_X (8) side padding,
//! RADIUS_CONTROL (6) corners and TYPE_C_CONTROL (12) text.
//! Icon-only buttons are ICON_BTN (28×28) with a visible
//! hover fill; the vertical ⋮ (more_menu_button) is the one
//! menu button everywhere. Segmented controls are 28 outside
//! with 24 equal-width
//! segments. Controls in a row share one height and centre
//! line with CONTROL_GAP (8) gaps — callers put them in a
//! centre-aligned row and set item_spacing.x to the gap token.
//!
//! Motion (motion.rs, Round 3 §3): hover fill fades 120ms
//! (cards lift 2px), press darkens and travels 1px over
//! 80ms, the segmented highlight slides 180ms, ticking pops,
//! draws, strikes and slides to Completed over 450ms, added
//! rows open and glow, deleted rows fade as the gap closes.
//! Movement is visual-only: layout and hit rects never move
//! on hover. Animations Off = instant; Subtle = fades only.

use eframe::egui::{self, Align2, Color32, FontId, Rect, Response, Sense, Stroke, Ui};

use crate::icons::{self, Icon, ICON_MD};
use crate::motion;
use crate::theme::{Palette, R_MD};
use crate::tokens::{self, DueState};

/// Keyboard-focus / selected glow (v0.1.12 no-borders):
/// layered translucent accent fills expanding past the
/// control — a soft halo, never a stroke or ring. Paint
/// before the control fill so the halo sits behind it;
/// the innermost layer tints the edge zone. Geometry of
/// the control itself never changes (no layout shift).
pub fn paint_focus_glow(
    painter: &egui::Painter,
    rect: Rect,
    rounding: impl Into<egui::Rounding>,
    accent: Color32,
) {
    let rounding = rounding.into();
    for (expand, alpha) in tokens::FOCUS_GLOW_LAYERS {
        let r = rect.expand(expand);
        let rad = egui::Rounding {
            nw: rounding.nw + expand,
            ne: rounding.ne + expand,
            sw: rounding.sw + expand,
            se: rounding.se + expand,
        };
        painter.rect_filled(
            r,
            rad,
            Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), alpha),
        );
    }
}

/// Accent wash over a focused/selected fill, so focus
/// reads even where the halo is clipped by a scroll area.
pub fn paint_focus_wash(painter: &egui::Painter, rect: Rect, radius: f32, accent: Color32) {
    painter.rect_filled(
        rect,
        radius,
        Color32::from_rgba_unmultiplied(
            accent.r(),
            accent.g(),
            accent.b(),
            tokens::FOCUS_FILL_ALPHA,
        ),
    );
}

/// A filled tonal bar (drop marker, accent bar, strike):
/// separation/marks are fills, never line strokes.
pub fn paint_bar(painter: &egui::Painter, rect: Rect, color: Color32) {
    let r = (rect.height().min(rect.width()) / 2.0).min(2.0);
    painter.rect_filled(rect, r, color);
}

/// A quiet sentence-case label above a group — never tracked capitals.
pub fn section_label(ui: &mut Ui, pal: &Palette, text: &str) {
    ui.label(
        egui::RichText::new(text)
            .size(tokens::TYPE_CAPTION.size)
            .color(pal.meta)
            .strong(),
    );
    ui.add_space(tokens::S2);
}

/// Row background with the shared hover fade: active fill wins,
/// otherwise transparent fades to the hover fill (100ms).
fn paint_row_bg(ui: &Ui, id: egui::Id, rect: Rect, pal: &Palette, active: bool, hovered: bool) {
    paint_row_bg_r(ui, id, rect, pal, active, hovered, tokens::RADIUS_CONTROL)
}

fn paint_row_bg_r(ui: &Ui, id: egui::Id, rect: Rect, pal: &Palette, active: bool, hovered: bool, radius: f32) {
    if active {
        // Selected row: raised warm fill + cream text (Claude
        // style), never a colour block.
        ui.painter()
            .rect_filled(rect, radius, pal.accent_bg);
    } else {
        let t = motion::hover_t(ui, id, hovered);
        if t > 0.0 {
            ui.painter().rect_filled(
                rect,
                radius,
                motion::lerp(Color32::TRANSPARENT, pal.hover, t),
            );
        }
    }
}

/// Full-width navigation row: icon + label, ROW_H, subtle
/// active/hover. Used in popups and Home recents.
pub fn nav_row(ui: &mut Ui, pal: &Palette, icon: Icon, label: &str, active: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), tokens::ROW_H),
        Sense::click(),
    );
    paint_row_bg(ui, resp.id, rect, pal, active, resp.hovered());
    let p = ui.painter();
    let icon_rect = Rect::from_min_size(
        rect.min + egui::vec2(tokens::S2, (tokens::ROW_H - ICON_MD) / 2.0),
        egui::vec2(ICON_MD, ICON_MD),
    );
    icons::paint(p, icon, icon_rect, if active { pal.text } else { pal.secondary });
    let text_color = if active || resp.hovered() {
        pal.text
    } else {
        pal.secondary
    };
    p.text(
        egui::pos2(rect.left() + tokens::S8, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        tokens::TYPE_UI.font_id(),
        text_color,
    );
    resp
}

/// Corner radius for a square icon button: compact 28px
/// buttons get radius 6 (compact, app-wide).
fn btn_radius(size: f32) -> f32 {
    if size <= tokens::COMPACT_ICON_BTN {
        tokens::COMPACT_RADIUS
    } else {
        tokens::RADIUS_CONTROL
    }
}

/// Compact icon button: 28x28, radius 6, 16px icon
/// (Folders / All notes / right column only).
pub fn icon_button_c(ui: &mut Ui, pal: &Palette, icon: Icon, tooltip: &str) -> Response {
    icon_button_active_sized(ui, pal, icon, tooltip, false, tokens::COMPACT_ICON_BTN)
}

/// Small square icon button (28×28) with a visible hover fill
/// that fades in, and a press shade.
pub fn icon_button(ui: &mut Ui, pal: &Palette, icon: Icon, tooltip: &str) -> Response {
    icon_button_active(ui, pal, icon, tooltip, false)
}

/// Fold chevron button: the chevron rotates with the fold
/// progress `t` (0 shut .. 1 open) in step with the height
/// glide (Round 5 Part A).
pub fn fold_button(ui: &mut Ui, pal: &Palette, t: f32, tooltip: &str) -> Response {
    fold_button_sized(ui, pal, t, tooltip, tokens::ICON_BTN)
}

/// Compact fold chevron: 28x28, radius 6 (right column).
pub fn fold_button_compact(ui: &mut Ui, pal: &Palette, t: f32, tooltip: &str) -> Response {
    fold_button_sized(ui, pal, t, tooltip, tokens::COMPACT_ICON_BTN)
}

fn fold_button_sized(ui: &mut Ui, pal: &Palette, t: f32, tooltip: &str, size: f32) -> Response {
    let (rect, resp) =
        ui.allocate_exact_size(egui::vec2(size, size), Sense::click());
    let (fill, press) = motion::state_fill_press(
        ui,
        resp.id,
        Color32::TRANSPARENT,
        pal.hover,
        pal.accent_bg,
        resp.hovered(),
        resp.is_pointer_button_down_on(),
    );
    let dy = if motion::movement(ui.ctx()) { press } else { 0.0 };
    if resp.has_focus() {
        paint_focus_glow(ui.painter(), rect, btn_radius(size), pal.accent);
    }
    motion::translate(ui, egui::vec2(0.0, dy), |ui| {
        if fill.a() > 0 {
            ui.painter().rect_filled(rect, btn_radius(size), fill);
        }
        if resp.has_focus() {
            paint_focus_wash(ui.painter(), rect, btn_radius(size), pal.accent);
        }
        let icon_rect = Rect::from_center_size(rect.center(), egui::vec2(ICON_MD, ICON_MD));
        icons::chevron_rot(
            ui.painter(),
            icon_rect,
            if resp.hovered() { pal.text } else { pal.secondary },
            t,
        );
    });
    resp.on_hover_text(tooltip)
}

/// Icon button with an active state (warm fill + cream icon
/// + a clay bar under the icon), for the sidebar navigation
/// row and right-panel toggles, where the open view/panel
/// must read at a glance — with no tab strip, this is the
/// centre's only "you are here" mark.
pub fn icon_button_active(
    ui: &mut Ui,
    pal: &Palette,
    icon: Icon,
    tooltip: &str,
    active: bool,
) -> Response {
    icon_button_active_sized(ui, pal, icon, tooltip, active, tokens::ICON_BTN)
}

/// Compact icon button (SIDEBAR_ICON_BTN square) for the left
/// sidebar's top icon row, where seven actions share one row
/// at the default sidebar width (Round 6 chunk 2). Same
/// hover/active treatment as the 28px button.
pub fn icon_button_compact(
    ui: &mut Ui,
    pal: &Palette,
    icon: Icon,
    tooltip: &str,
    active: bool,
) -> Response {
    icon_button_active_sized(ui, pal, icon, tooltip, active, tokens::SIDEBAR_ICON_BTN)
}

fn icon_button_active_sized(
    ui: &mut Ui,
    pal: &Palette,
    icon: Icon,
    tooltip: &str,
    active: bool,
    size: f32,
) -> Response {
    let (rect, resp) =
        ui.allocate_exact_size(egui::vec2(size, size), Sense::click());
    let (fill, press) = if active {
        (pal.accent_bg, motion::press_t(ui, resp.id, resp.is_pointer_button_down_on()))
    } else {
        motion::state_fill_press(
            ui,
            resp.id,
            Color32::TRANSPARENT,
            pal.hover,
            pal.accent_bg,
            resp.hovered(),
            resp.is_pointer_button_down_on(),
        )
    };
    // Press: down 1px and darken (80ms, Lively travel only).
    let dy = if motion::movement(ui.ctx()) { press } else { 0.0 };
    if resp.has_focus() {
        paint_focus_glow(ui.painter(), rect, btn_radius(size), pal.accent);
    }
    motion::translate(ui, egui::vec2(0.0, dy), |ui| {
        if fill.a() > 0 {
            ui.painter().rect_filled(rect, btn_radius(size), fill);
        }
        if resp.has_focus() {
            paint_focus_wash(ui.painter(), rect, btn_radius(size), pal.accent);
        }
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
        if active {
            // Clay bar: shape as well as fill, so the active
            // view never reads by colour alone (skill §6).
            let bar = Rect::from_center_size(
                egui::pos2(rect.center().x, rect.bottom() - 3.0),
                egui::vec2(16.0, 2.0),
            );
            ui.painter().rect_filled(bar, 1.0, pal.accent);
        }
    });
    resp.on_hover_text(tooltip)
}

// ---------------------------------------------------------------------------
// The button family. One painter, four tones. Labels are a verb
// and an object ("Add event", "Sync now").
// ---------------------------------------------------------------------------

struct ButtonTone {
    base: Color32,
    hover: Color32,
    press: Color32,
    /// Selected tone (chip): accent wash + glow, no stroke.
    selected: bool,
    text: Color32,
    hover_text: Option<Color32>,
}

fn painted_button(ui: &mut Ui, label: &str, tone: ButtonTone, width: Option<f32>) -> Response {
    painted_button_capped(ui, label, tone, width, f32::INFINITY, false)
}

/// Compact-density button: 28 high, 12px text, 8 side
/// padding, radius 6. Same tones as the base family.
fn painted_button_compact(
    ui: &mut Ui,
    label: &str,
    tone: ButtonTone,
    width: Option<f32>,
) -> Response {
    painted_button_capped(ui, label, tone, width, f32::INFINITY, true)
}

/// `painted_button` with a hard outer-width cap: a long label
/// truncates inside the cap instead of widening its container
/// (B4/B7: chips must never push a card or strip wider).
fn painted_button_capped(
    ui: &mut Ui,
    label: &str,
    tone: ButtonTone,
    width: Option<f32>,
    max_w: f32,
    compact: bool,
) -> Response {
    let (font, line_h, pad_x, height, radius) = if compact {
        (
            tokens::TYPE_C_CONTROL.font_id(),
            tokens::TYPE_C_CONTROL.line_height,
            tokens::COMPACT_PAD_X,
            tokens::COMPACT_CONTROL_H,
            tokens::COMPACT_RADIUS,
        )
    } else {
        (
            tokens::TYPE_C_CONTROL.font_id(),
            tokens::TYPE_C_CONTROL.line_height,
            tokens::CONTROL_PAD_X,
            tokens::CONTROL_H,
            tokens::RADIUS_CONTROL,
        )
    };
    let w = match width {
        Some(w) => w,
        None => {
            ui.fonts(|f| f.layout_no_wrap(label.to_string(), font.clone(), tone.text))
                .size()
                .x
                + 2.0 * pad_x
        }
    }
    .min(max_w);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, height), Sense::click());
    let (fill, press) = motion::state_fill_press(
        ui,
        resp.id,
        tone.base,
        tone.hover,
        tone.press,
        resp.hovered(),
        resp.is_pointer_button_down_on(),
    );
    // Press travel is applied to the painting below (visual
    // only): down 1px while held, Lively only.
    let press_dy = if motion::movement(ui.ctx()) { press } else { 0.0 };
    let p = ui.painter();
    let paint_rect = rect.translate(egui::vec2(0.0, press_dy));
    // No borders (v0.1.12): tone separates the button;
    // keyboard focus / selected state is a soft glow.
    if resp.has_focus() || tone.selected {
        // Accent is read from the published palette via
        // the tone text fallback: use the theme accent.
        let accent = crate::theme::palette_of(ui.ctx()).accent;
        paint_focus_glow(p, paint_rect, radius, accent);
    }
    if fill.a() > 0 {
        p.rect_filled(paint_rect, radius, fill);
    }
    if resp.has_focus() {
        let accent = crate::theme::palette_of(ui.ctx()).accent;
        paint_focus_wash(p, paint_rect, radius, accent);
    }
    let text_color = match tone.hover_text {
        Some(ht) => motion::lerp(
            tone.text,
            ht,
            motion::hover_t(ui, resp.id, resp.hovered()),
        ),
        None => tone.text,
    };
    // Long labels in a fixed-width button truncate, never spill.
    let mut job = egui::text::LayoutJob::default();
    job.append(
        label,
        0.0,
        egui::TextFormat {
            font_id: font,
            line_height: Some(line_h),
            color: text_color,
            ..Default::default()
        },
    );
    job.wrap.max_width = w.max(0.0);
    job.wrap.max_rows = 1;
    let galley = ui.fonts(|f| f.layout_job(job));
    p.with_clip_rect(rect.translate(egui::vec2(0.0, press_dy))).galley(
        egui::pos2(
            rect.center().x - galley.size().x / 2.0,
            rect.center().y - galley.size().y / 2.0 + press_dy,
        ),
        galley,
        text_color,
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

fn primary_tone(pal: &Palette) -> ButtonTone {
    ButtonTone {
        base: pal.primary,
        hover: pal.primary_hover,
        press: pal.primary_press,
        selected: false,
        text: pal.on_primary,
        hover_text: None,
    }
}

fn secondary_tone(pal: &Palette) -> ButtonTone {
    // Tonal surface one step above the canvas/card it sits
    // on; hover steps a tone further. No border.
    ButtonTone {
        base: pal.surface,
        hover: pal.hover,
        press: pal.accent_bg,
        selected: false,
        text: pal.text,
        hover_text: None,
    }
}

/// Primary: the only filled accent in a view (cream on dark).
pub fn primary_button(ui: &mut Ui, pal: &Palette, label: &str) -> Response {
    painted_button(ui, label, primary_tone(pal), None)
}

/// Primary stretched to `width` (timer Start/Pause shares its
/// row with Reset; both stay CONTROL_H on one centre line).
pub fn primary_button_wide(ui: &mut Ui, pal: &Palette, label: &str, width: f32) -> Response {
    painted_button(ui, label, primary_tone(pal), Some(width))
}

/// Secondary: tonal surface, no border.
pub fn secondary_button(ui: &mut Ui, pal: &Palette, label: &str) -> Response {
    painted_button(ui, label, secondary_tone(pal), None)
}

/// Secondary stretched to the full available width, so panel
/// actions share the panel content edges.
pub fn secondary_button_wide(ui: &mut Ui, pal: &Palette, label: &str) -> Response {
    let w = ui.available_width();
    painted_button(ui, label, secondary_tone(pal), Some(w))
}

/// Ghost: no fill at rest, hover fill fades in, text brightens.
/// For quiet actions that must still be a real 28px button.
pub fn ghost_button(ui: &mut Ui, pal: &Palette, label: &str) -> Response {
    painted_button(
        ui,
        label,
        ButtonTone {
            base: Color32::TRANSPARENT,
            hover: pal.hover,
            press: pal.accent_bg,
            selected: false,
            text: pal.secondary,
            hover_text: Some(pal.text),
        },
        None,
    )
}

/// Ghost stretched to `width` (timer Reset beside the
/// primary Start; same 28px control height).
pub fn ghost_button_wide(ui: &mut Ui, pal: &Palette, label: &str, width: f32) -> Response {
    painted_button(
        ui,
        label,
        ButtonTone {
            base: Color32::TRANSPARENT,
            hover: pal.hover,
            press: pal.accent_bg,
            selected: false,
            text: pal.secondary,
            hover_text: Some(pal.text),
        },
        Some(width),
    )
}

// Compact-density button family (28/12/8/radius 6), used
// only on All notes / the right column.
pub fn primary_button_c(ui: &mut Ui, pal: &Palette, label: &str) -> Response {
    painted_button_compact(ui, label, primary_tone(pal), None)
}
pub fn primary_button_c_wide(ui: &mut Ui, pal: &Palette, label: &str, width: f32) -> Response {
    painted_button_compact(ui, label, primary_tone(pal), Some(width))
}
pub fn secondary_button_c(ui: &mut Ui, pal: &Palette, label: &str) -> Response {
    painted_button_compact(ui, label, secondary_tone(pal), None)
}
pub fn secondary_button_c_wide(ui: &mut Ui, pal: &Palette, label: &str) -> Response {
    let w = ui.available_width();
    painted_button_compact(ui, label, secondary_tone(pal), Some(w))
}
fn ghost_tone(pal: &Palette) -> ButtonTone {
    ButtonTone {
        base: Color32::TRANSPARENT,
        hover: pal.hover,
        press: pal.accent_bg,
        selected: false,
        text: pal.secondary,
        hover_text: Some(pal.text),
    }
}
pub fn ghost_button_c(ui: &mut Ui, pal: &Palette, label: &str) -> Response {
    painted_button_compact(ui, label, ghost_tone(pal), None)
}
pub fn ghost_button_c_wide(ui: &mut Ui, pal: &Palette, label: &str, width: f32) -> Response {
    painted_button_compact(ui, label, ghost_tone(pal), Some(width))
}
pub fn danger_button_c(ui: &mut Ui, pal: &Palette, label: &str) -> Response {
    let mut tone = secondary_tone(pal);
    tone.text = pal.error;
    painted_button_compact(ui, label, tone, None)
}

/// Focus Timer progress (Part 5): a calm thin bar — quiet
/// track, clay fill for the elapsed fraction. No round
/// play button; Start/Pause + Reset beside the time are
/// the controls. Fills once per second while running
/// (skill §10); no idle repainting.
pub fn timer_progress(ui: &mut Ui, pal: &Palette, frac: f32) {
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), tokens::TIMER_PROGRESS_H),
        Sense::hover(),
    );
    let radius = tokens::TIMER_PROGRESS_H / 2.0;
    let p = ui.painter();
    p.rect_filled(rect, radius, pal.accent_bg);
    let frac = frac.clamp(0.0, 1.0);
    if frac > 0.001 {
        let fill = egui::Rect::from_min_size(
            rect.min,
            egui::vec2((rect.width() * frac).max(tokens::TIMER_PROGRESS_H), rect.height()),
        );
        p.rect_filled(fill, radius, pal.accent);
    }
}


/// Danger: secondary shape, error-text label (measured 4.5:1
/// on the raised surface). Delete confirmations use this —
/// never a raw egui button with its own metrics.
pub fn danger_button(ui: &mut Ui, pal: &Palette, label: &str) -> Response {
    let mut tone = secondary_tone(pal);
    tone.text = pal.error;
    painted_button(ui, label, tone, None)
}

/// Selectable chip-button (column picker, event category,
/// overdue strip): same 32/12/8/13 metrics, selected = filled.
/// `selected_fill` lets categories keep their tint; None uses
/// the accent background.
pub fn chip_button(
    ui: &mut Ui,
    pal: &Palette,
    label: &str,
    selected: bool,
    selected_fill: Option<Color32>,
) -> Response {
    chip_button_capped(ui, pal, label, selected, selected_fill, f32::INFINITY)
}

/// Chip-button that never exceeds `max_w` outer width; the label
/// truncates with an ellipsis inside the cap (B7 overdue strip).
pub fn chip_button_capped(
    ui: &mut Ui,
    pal: &Palette,
    label: &str,
    selected: bool,
    selected_fill: Option<Color32>,
    max_w: f32,
) -> Response {
    let tone = if selected {
        ButtonTone {
            base: selected_fill.unwrap_or(pal.accent_bg),
            hover: selected_fill.unwrap_or(pal.accent_bg),
            press: pal.accent_bg,
            selected: true,
            text: pal.text,
            hover_text: None,
        }
    } else {
        ButtonTone {
            base: pal.faint,
            hover: pal.hover,
            press: pal.accent_bg,
            selected: false,
            text: pal.secondary,
            hover_text: Some(pal.text),
        }
    };
    painted_button_capped(ui, label, tone, None, max_w, false)
}

/// Filter chip (All notes folder chips, Part 2): CHIP_H
/// (24) high, S2 side padding, RADIUS_CHIP corners, caption
/// text with a quiet count. Selected = selected-tone fill
/// + accent glow (no border); `drop_target` paints the
/// drag-over state while a note is dragged onto it.
/// Click-and-drag sense so callers can context-menu it and
/// read its rect as a drop zone.
pub fn filter_chip_width(ui: &Ui, label: &str, count: Option<usize>) -> f32 {
    filter_chip_width_icon(ui, label, count, false)
}

/// Chip width with an optional leading 14px icon slot
/// (folder icons on All notes chips, icon refresh).
pub fn filter_chip_width_icon(
    ui: &Ui,
    label: &str,
    count: Option<usize>,
    icon_slot: bool,
) -> f32 {
    let font = tokens::TYPE_CAPTION.font_id();
    let label_w = ui
        .fonts(|f| f.layout_no_wrap(label.to_string(), font.clone(), Color32::WHITE))
        .size()
        .x;
    let count_w = match count {
        Some(n) => {
            ui.fonts(|f| f.layout_no_wrap(n.to_string(), font, Color32::WHITE))
                .size()
                .x
                + tokens::S1
        }
        None => 0.0,
    };
    label_w + count_w + 2.0 * tokens::S2
        + if icon_slot { crate::icons::ICON_SM + tokens::S1 } else { 0.0 }
}

pub fn filter_chip(
    ui: &mut Ui,
    pal: &Palette,
    label: &str,
    count: Option<usize>,
    selected: bool,
    drop_target: bool,
    max_w: f32,
) -> Response {
    filter_chip_icon(ui, pal, label, count, selected, drop_target, max_w, false)
}

/// Filter chip reserving a leading icon slot; the caller
/// paints the icon value into `chip_icon_rect(resp.rect)`.
#[allow(clippy::too_many_arguments)]
pub fn filter_chip_icon(
    ui: &mut Ui,
    pal: &Palette,
    label: &str,
    count: Option<usize>,
    selected: bool,
    drop_target: bool,
    max_w: f32,
    icon_slot: bool,
) -> Response {
    let w = filter_chip_width_icon(ui, label, count, icon_slot).min(max_w.max(48.0));
    let (rect, resp) =
        ui.allocate_exact_size(egui::vec2(w, tokens::CHIP_H), Sense::click_and_drag());
    let fill = if drop_target {
        pal.accent_bg
    } else if selected {
        pal.accent_bg
    } else {
        motion::lerp(
            pal.faint,
            pal.hover,
            motion::hover_t(ui, resp.id, resp.hovered()),
        )
    };
    if selected || drop_target || resp.has_focus() {
        paint_focus_glow(ui.painter(), rect, tokens::RADIUS_CHIP, pal.accent);
    }
    ui.painter().rect_filled(rect, tokens::RADIUS_CHIP, fill);
    if drop_target || resp.has_focus() {
        paint_focus_wash(ui.painter(), rect, tokens::RADIUS_CHIP, pal.accent);
    }
    let text_color = if selected || resp.hovered() {
        pal.text
    } else {
        pal.secondary
    };
    // Label truncates inside the cap; the count keeps its slot.
    let count_w = match count {
        Some(n) => {
            ui.fonts(|f| {
                f.layout_no_wrap(
                    n.to_string(),
                    tokens::TYPE_CAPTION.font_id(),
                    Color32::WHITE,
                )
                .size()
                .x
            }) + tokens::S1
        }
        None => 0.0,
    };
    let mut job = egui::text::LayoutJob::default();
    job.append(
        label,
        0.0,
        egui::TextFormat {
            font_id: tokens::TYPE_CAPTION.font_id(),
            line_height: Some(tokens::TYPE_CAPTION.line_height),
            color: text_color,
            ..Default::default()
        },
    );
    let icon_w = if icon_slot { crate::icons::ICON_SM + tokens::S1 } else { 0.0 };
    job.wrap.max_width = (rect.width() - 2.0 * tokens::S2 - count_w - icon_w).max(12.0);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    job.wrap.overflow_character = Some('…');
    let galley = ui.fonts(|f| f.layout_job(job));
    ui.painter().galley(
        egui::pos2(
            rect.left() + tokens::S2 + icon_w,
            rect.center().y - tokens::TYPE_CAPTION.line_height / 2.0,
        ),
        galley,
        text_color,
    );
    if let Some(n) = count {
        ui.painter().text(
            egui::pos2(rect.right() - tokens::S2, rect.center().y),
            Align2::RIGHT_CENTER,
            n.to_string(),
            tokens::TYPE_CAPTION.font_id(),
            pal.muted,
        );
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

// ---------------------------------------------------------------------------
// Grouped menus (Polish Part 3): an icon on every item,
// dividers between groups (open/pin; edit/move/duplicate;
// destructive last in the warning colour), no box around
// each item — hover/focus change fill colour only, in a
// fixed ROW_H slot, so nothing ever shifts.
// ---------------------------------------------------------------------------

/// What a menu row reports: clicked (mouse, or Enter/Space
/// while focused). Call sites read `.clicked()` as before.
#[derive(Clone, Copy, Debug, Default)]
pub struct MenuResponse {
    clicked: bool,
}

impl MenuResponse {
    pub fn clicked(&self) -> bool {
        self.clicked
    }
}

#[derive(Clone, Copy)]
struct MenuRowOpts {
    danger: bool,
    checked: Option<bool>,
    enabled: bool,
    submenu: bool,
    compact: bool,
}

impl Default for MenuRowOpts {
    fn default() -> Self {
        MenuRowOpts { danger: false, checked: None, enabled: true, submenu: false, compact: false }
    }
}

/// Hover/selected fills stepped from the popup surface, so a
/// menu row matches the themed surface it sits on (native
/// egui menu frame or own frosted popup alike).
fn menu_fills(ui: &Ui, pal: &Palette) -> (Color32, Color32) {
    match crate::popup::of(ui.ctx()) {
        Some(theme) => {
            let surface = crate::popup::composite(
                theme.surface,
                if theme.dark { tokens::color::CANVAS } else { tokens::color::IVORY },
            );
            (
                crate::popup::blend(surface, pal.text, 0.17),
                crate::popup::blend(surface, pal.text, 0.22),
            )
        }
        None => (pal.hover, pal.accent_bg),
    }
}

fn menu_row(
    ui: &mut Ui,
    pal: &Palette,
    icon: Icon,
    label: &str,
    opts: MenuRowOpts,
) -> (MenuResponse, Rect) {
    let (font, line_h, row_h, radius) = if opts.compact {
        (
            tokens::TYPE_C_CONTROL.font_id(),
            tokens::TYPE_C_CONTROL.line_height,
            tokens::COMPACT_ROW_H,
            tokens::COMPACT_RADIUS,
        )
    } else {
        (
            tokens::TYPE_C_CONTROL.font_id(),
            tokens::TYPE_C_CONTROL.line_height,
            tokens::ROW_H,
            tokens::RADIUS_CONTROL,
        )
    };
    let label_w = ui
        .fonts(|f| f.layout_no_wrap(label.to_string(), font.clone(), pal.text))
        .size()
        .x;
    // Reserve every slot up front: icon, label, and the
    // check/chevron slot when this row kind has one.
    let tail_w = if opts.checked.is_some() || opts.submenu {
        tokens::S2 + crate::icons::ICON_SM
    } else {
        0.0
    };
    let desired_w =
        tokens::S2 + ICON_MD + tokens::S2 + label_w + tail_w + tokens::S2;
    // Fill a real menu's width, but hug content in a free Area
    // (submenu / ... popup), whose available width is the screen.
    let avail = ui.available_width();
    let width = if avail > 420.0 {
        desired_w.max(200.0)
    } else {
        avail.max(desired_w)
    };
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2(width, row_h),
        if opts.enabled { Sense::click() } else { Sense::hover() },
    );
    let (hover_fill, selected_fill) = menu_fills(ui, pal);
    let selected = opts.checked == Some(true);
    if selected {
        ui.painter().rect_filled(rect, radius, selected_fill);
    } else if opts.enabled && resp.hovered() {
        let t = motion::hover_t(ui, resp.id, true);
        ui.painter().rect_filled(
            rect,
            radius,
            motion::lerp(Color32::TRANSPARENT, hover_fill, t),
        );
    } else {
        let _ = motion::hover_t(ui, resp.id, false);
    }
    if resp.has_focus() {
        // Keyboard focus: accent glow + wash inside the
        // reserved row — fill only, no ring, no shift.
        paint_focus_glow(ui.painter(), rect.shrink(2.0), radius, pal.accent);
        paint_focus_wash(ui.painter(), rect, radius, pal.accent);
    }
    let dim = if opts.enabled { 1.0 } else { 0.4 };
    let text_color = if opts.danger {
        pal.error
    } else if resp.hovered() && opts.enabled {
        pal.text
    } else {
        pal.secondary
    }
    .gamma_multiply(dim);
    let icon_color = if opts.danger { pal.error } else { pal.secondary }.gamma_multiply(dim);
    let icon_sz = crate::icons::ICON_SM; // 14px menu icons (Pass 2)
    let icon_rect = Rect::from_center_size(
        egui::pos2(rect.left() + tokens::S2 + ICON_MD / 2.0, rect.center().y),
        egui::vec2(icon_sz, icon_sz),
    );
    icons::paint(ui.painter(), icon, icon_rect, icon_color);
    let label_x = rect.left() + tokens::S2 + ICON_MD + tokens::S2;
    let mut job = egui::text::LayoutJob::default();
    job.append(
        label,
        0.0,
        egui::TextFormat {
            font_id: font,
            line_height: Some(line_h),
            color: text_color,
            ..Default::default()
        },
    );
    job.wrap.max_width = (rect.right() - tokens::S2 - tail_w - label_x).max(12.0);
    job.wrap.max_rows = 1;
    job.wrap.overflow_character = Some('…');
    let galley = ui.fonts(|f| f.layout_job(job));
    ui.painter().galley(
        egui::pos2(label_x, rect.center().y - galley.size().y / 2.0),
        galley,
        text_color,
    );
    if opts.checked == Some(true) || opts.submenu {
        let tail_icon = if opts.submenu { Icon::ChevronRight } else { Icon::Check };
        let tail_rect = Rect::from_center_size(
            egui::pos2(
                rect.right() - tokens::S2 - crate::icons::ICON_SM / 2.0,
                rect.center().y,
            ),
            egui::vec2(crate::icons::ICON_SM, crate::icons::ICON_SM),
        );
        icons::paint(
            ui.painter(),
            tail_icon,
            tail_rect,
            if opts.submenu { pal.secondary } else { pal.accent }.gamma_multiply(dim),
        );
    }
    if opts.enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let keyboard = resp.has_focus()
        && ui.input(|i| {
            i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Space)
        });
    (
        MenuResponse { clicked: opts.enabled && (resp.clicked() || keyboard) },
        rect,
    )
}

/// One menu item: icon + label, no box, hover fill only.
pub fn menu_item(ui: &mut Ui, pal: &Palette, icon: Icon, label: &str) -> MenuResponse {
    menu_row(ui, pal, icon, label, MenuRowOpts::default()).0
}

/// Destructive menu item: warning colour, grouped last.
pub fn menu_item_danger(ui: &mut Ui, pal: &Palette, icon: Icon, label: &str) -> MenuResponse {
    menu_row(
        ui,
        pal,
        icon,
        label,
        MenuRowOpts { danger: true, ..Default::default() },
    )
    .0
}

/// Choice row (move destination, colour, dropdown option):
/// icon + label + a reserved check slot for the current one.
pub fn check_menu_button(
    ui: &mut Ui,
    pal: &Palette,
    icon: Icon,
    checked: bool,
    label: &str,
    enabled: bool,
) -> MenuResponse {
    menu_row(
        ui,
        pal,
        icon,
        label,
        MenuRowOpts { checked: Some(checked), enabled, ..Default::default() },
    )
    .0
}

// Compact menu rows (28 high, 12px, 14px icon) for the
// in-scope screens' menus.
pub fn menu_item_c(ui: &mut Ui, pal: &Palette, icon: Icon, label: &str) -> MenuResponse {
    menu_row(ui, pal, icon, label, MenuRowOpts { compact: true, ..Default::default() }).0
}
pub fn menu_item_c_danger(ui: &mut Ui, pal: &Palette, icon: Icon, label: &str) -> MenuResponse {
    menu_row(
        ui,
        pal,
        icon,
        label,
        MenuRowOpts { danger: true, compact: true, ..Default::default() },
    )
    .0
}
pub fn check_menu_button_c(
    ui: &mut Ui,
    pal: &Palette,
    icon: Icon,
    checked: bool,
    label: &str,
    enabled: bool,
) -> MenuResponse {
    menu_row(
        ui,
        pal,
        icon,
        label,
        MenuRowOpts { checked: Some(checked), enabled, compact: true, ..Default::default() },
    )
    .0
}

/// Gap between menu groups (v0.1.12 no-borders): the
/// same reserved slot the divider line used, now pure
/// spacing — groups separate by space, never a line.
/// Height is unchanged, so menus do not shift.
pub fn menu_divider(ui: &mut Ui, _pal: &Palette) {
    let avail = ui.available_width();
    let width = if avail > 420.0 { 200.0 } else { avail };
    let _ = ui.allocate_exact_size(
        egui::vec2(width, tokens::S2 + 1.0),
        Sense::hover(),
    );
}

/// Submenu row (Move to…, Colour): icon + label + chevron,
/// opening its own frosted popup beside the row on hover.
/// Trigger + gap + popup are one hover area with the shared
/// ~300ms close delay; choosing an item closes it (and the
/// parent menu, via the item's `ui.close_menu()`).
pub fn submenu_item<R>(
    ui: &mut Ui,
    pal: &Palette,
    icon: Icon,
    label: &str,
    body: impl FnOnce(&mut Ui, &Palette) -> R,
) -> Option<R> {
    submenu_item_impl(ui, pal, icon, label, false, body)
}

/// Compact submenu row (28 high) for in-scope menus.
pub fn submenu_item_c<R>(
    ui: &mut Ui,
    pal: &Palette,
    icon: Icon,
    label: &str,
    body: impl FnOnce(&mut Ui, &Palette) -> R,
) -> Option<R> {
    submenu_item_impl(ui, pal, icon, label, true, body)
}

fn submenu_item_impl<R>(
    ui: &mut Ui,
    pal: &Palette,
    icon: Icon,
    label: &str,
    compact: bool,
    body: impl FnOnce(&mut Ui, &Palette) -> R,
) -> Option<R> {
    #[derive(Clone, Default)]
    struct SubState {
        open: Option<egui::Id>,
        popup: HoverPopup,
        size: egui::Vec2,
        last_seen: f64,
    }
    let key = egui::Id::new("lifeos_submenu_state");
    let mut state: SubState = ui.ctx().data(|d| d.get_temp(key)).unwrap_or_default();
    let now = ui.input(|i| i.time);
    if now > state.last_seen + 0.5 {
        // Parent menu was closed since this row last drew:
        // never reopen with a stale submenu showing.
        state.open = None;
        state.popup = HoverPopup::default();
    }
    state.last_seen = now;
    state.popup.tick(now);
    if !state.popup.open {
        state.open = None;
    }
    let (_, row) = menu_row(
        ui,
        pal,
        icon,
        label,
        MenuRowOpts { submenu: true, compact, ..Default::default() },
    );
    let row_id = ui.id().with(("submenu", label));
    let pointer = ui.ctx().pointer_latest_pos();
    let on_row = pointer.is_some_and(|p| row.contains(p));
    if on_row {
        state.open = Some(row_id);
        state.popup.trigger_hovered();
    }
    let mut result = None;
    if state.open == Some(row_id) && state.popup.open {
        let screen = ui.ctx().screen_rect();
        let size = if state.size.x > 0.0 { state.size } else { egui::vec2(220.0, 160.0) };
        let mut x = row.right() + tokens::S1;
        if x + size.x > screen.right() - tokens::S2 {
            x = row.left() - size.x - tokens::S1;
        }
        let y = (row.top() - tokens::S1).clamp(
            screen.top() + tokens::S2,
            (screen.bottom() - tokens::S2 - size.y).max(screen.top() + tokens::S2),
        );
        let area = egui::Area::new(row_id.with("popup"))
            .order(egui::Order::Foreground)
            .fixed_pos(egui::pos2(x, y))
            .constrain_to(screen.shrink(tokens::S2))
            .show(ui.ctx(), |ui| {
                crate::popup::popup_frame(ui, pal, egui::Margin::same(tokens::S1), |ui, pal| {
                    ui.set_min_width(200.0);
                    ui.with_layout(
                        egui::Layout::top_down_justified(egui::Align::LEFT),
                        |ui| body(ui, pal),
                    )
                    .inner
                })
                .inner
            });
        state.size = area.response.rect.size();
        result = Some(area.inner);
        let zone = row.union(area.response.rect);
        if pointer.is_some_and(|p| zone.contains(p)) {
            state.popup.pointer_inside();
        } else if state.popup.pointer_outside(now) {
            ui.ctx()
                .request_repaint_after_secs(tokens::POPUP_CLOSE_DELAY_SECS as f32);
        }
        let released_inside = ui.ctx().input(|i| {
            i.pointer.any_released()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| area.response.rect.contains(p))
        });
        if released_inside || ui.ctx().input(|i| i.key_pressed(egui::Key::Escape)) {
            state.popup.close();
            state.open = None;
        }
    }
    ui.ctx().data_mut(|d| d.insert_temp(key, state));
    result
}

/// Leading icon slot inside a filter chip rect.
pub fn chip_icon_rect(rect: Rect) -> Rect {
    Rect::from_center_size(
        egui::pos2(
            rect.left() + tokens::S2 + crate::icons::ICON_SM / 2.0,
            rect.center().y,
        ),
        egui::vec2(crate::icons::ICON_SM, crate::icons::ICON_SM),
    )
}

/// The one shared single-line input: 28 high,
/// 12 side padding, text and placeholder vertically centred,
/// recessed tonal well, accent glow on focus (no border).
/// Every standard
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
    text_input_font(ui, pal, text, hint, width, tokens::TYPE_C_CONTROL.font_id())
}

/// `text_input` with a caller font (the hex field is mono).
/// Same box, padding and centring either way.
/// Compact input: 28 high, 12px text, 8 side padding,
/// radius 6 (search / quick-add on in-scope screens).
pub fn text_input_c(
    ui: &mut Ui,
    pal: &Palette,
    text: &mut String,
    hint: &str,
    width: f32,
) -> Response {
    text_input_impl(ui, pal, text, hint, width, tokens::TYPE_C_CONTROL.font_id(), true)
}

pub fn text_input_font(
    ui: &mut Ui,
    pal: &Palette,
    text: &mut String,
    hint: &str,
    width: f32,
    font: FontId,
) -> Response {
    text_input_impl(ui, pal, text, hint, width, font, false)
}

fn text_input_impl(
    ui: &mut Ui,
    pal: &Palette,
    text: &mut String,
    hint: &str,
    width: f32,
    font: FontId,
    compact: bool,
) -> Response {
    let (pad_x, height, radius) = if compact {
        (tokens::COMPACT_PAD_X, tokens::COMPACT_CONTROL_H, tokens::COMPACT_RADIUS)
    } else {
        (tokens::CONTROL_PAD_X, tokens::CONTROL_H, tokens::RADIUS_CONTROL)
    };
    let width = if width.is_finite() {
        width
    } else {
        ui.available_width()
    };
    let inner_w = (width - 2.0 * pad_x).max(0.0);
    let out = egui::Frame::none()
        .fill(pal.well)
        .rounding(radius)
        .inner_margin(egui::Margin::symmetric(pad_x, 0.0))
        .show(ui, |ui| {
            ui.allocate_ui_with_layout(
                egui::vec2(inner_w, height),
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
        paint_focus_glow(ui.painter(), out.response.rect, radius, pal.accent);
        paint_focus_wash(ui.painter(), out.response.rect, radius, pal.accent);
    }
    out.inner
}

/// The one shared dropdown: CONTROL_H high, CONTROL_PAD_X
/// side padding, RADIUS_CONTROL, TYPE_UI text — the same box
/// as a secondary button, with a chevron in a reserved slot.
/// Polish Part 3: own frosted popup (egui's ComboBox frame
/// cannot crop the blurred background), choice rows are
/// `check_menu_button`s with icons. Opens below, or above
/// near the bottom edge; Esc/outside press/choosing closes.
/// Registered as an egui popup so Settings/drawer outside-
/// click and Esc handling treat it as the top layer.
pub fn dropdown<R>(
    ui: &mut Ui,
    pal: &Palette,
    id_salt: impl std::hash::Hash,
    shown: &str,
    width: f32,
    body: impl FnOnce(&mut Ui, &Palette) -> R,
) -> Option<R> {
    dropdown_impl(ui, pal, id_salt, shown, width, false, body)
}

/// Compact dropdown: 28 high, 12px, 8 padding, radius 6.
pub fn dropdown_c<R>(
    ui: &mut Ui,
    pal: &Palette,
    id_salt: impl std::hash::Hash,
    shown: &str,
    width: f32,
    body: impl FnOnce(&mut Ui, &Palette) -> R,
) -> Option<R> {
    dropdown_impl(ui, pal, id_salt, shown, width, true, body)
}

fn dropdown_impl<R>(
    ui: &mut Ui,
    pal: &Palette,
    id_salt: impl std::hash::Hash,
    shown: &str,
    width: f32,
    compact: bool,
    body: impl FnOnce(&mut Ui, &Palette) -> R,
) -> Option<R> {
    let (height, pad_x, radius, ty) = if compact {
        (tokens::COMPACT_CONTROL_H, tokens::COMPACT_PAD_X, tokens::COMPACT_RADIUS, tokens::TYPE_C_CONTROL)
    } else {
        (tokens::CONTROL_H, tokens::CONTROL_PAD_X, tokens::RADIUS_CONTROL, tokens::TYPE_C_CONTROL)
    };
    let id = ui.id().with(("lifeos_dropdown", id_salt));
    let open_key = egui::Id::new("lifeos_dropdown_open");
    let size_key = id.with("popup_size");
    let mut open_id: Option<egui::Id> =
        ui.ctx().data(|d| d.get_temp(open_key)).unwrap_or(None);
    let is_open = open_id == Some(id);
    let (rect, resp) =
        ui.allocate_exact_size(egui::vec2(width, height), Sense::click());
    let fill = if is_open {
        pal.accent_bg
    } else {
        motion::lerp(
            pal.surface,
            pal.hover,
            motion::hover_t(ui, resp.id, resp.hovered()),
        )
    };
    if resp.has_focus() {
        paint_focus_glow(ui.painter(), rect, radius, pal.accent);
    }
    ui.painter().rect_filled(rect, radius, fill);
    if resp.has_focus() {
        paint_focus_wash(ui.painter(), rect, radius, pal.accent);
    }
    let chevron_slot = tokens::S2 + crate::icons::ICON_SM;
    let mut job = egui::text::LayoutJob::default();
    job.append(
        shown,
        0.0,
        egui::TextFormat {
            font_id: ty.font_id(),
            line_height: Some(ty.line_height),
            color: pal.text,
            ..Default::default()
        },
    );
    job.wrap.max_width =
        (rect.width() - pad_x - chevron_slot - tokens::S2).max(12.0);
    job.wrap.max_rows = 1;
    job.wrap.overflow_character = Some('…');
    let galley = ui.fonts(|f| f.layout_job(job));
    ui.painter().galley(
        egui::pos2(
            rect.left() + pad_x,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        pal.text,
    );
    icons::paint(
        ui.painter(),
        Icon::ChevronDown,
        Rect::from_center_size(
            egui::pos2(
                rect.right() - tokens::S2 - crate::icons::ICON_SM / 2.0,
                rect.center().y,
            ),
            egui::vec2(crate::icons::ICON_SM, crate::icons::ICON_SM),
        ),
        pal.secondary,
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let keyboard = resp.has_focus()
        && ui.input(|i| i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Space));
    if resp.clicked() || keyboard {
        open_id = if is_open { None } else { Some(id) };
        ui.ctx().data_mut(|d| d.insert_temp(open_key, open_id));
        ui.ctx().memory_mut(|m| {
            if open_id.is_some() {
                m.open_popup(id);
            } else {
                m.close_popup();
            }
        });
        if open_id.is_none() {
            return None;
        }
    }
    if open_id != Some(id) {
        return None;
    }
    if ui.ctx().input(|i| i.key_pressed(egui::Key::Escape)) {
        ui.ctx().data_mut(|d| d.insert_temp(open_key, None::<egui::Id>));
        ui.ctx().memory_mut(|m| m.close_popup());
        return None;
    }
    let screen = ui.ctx().screen_rect();
    let last_size: egui::Vec2 = ui
        .ctx()
        .data(|d| d.get_temp(size_key))
        .unwrap_or(egui::vec2(width.max(200.0), 160.0));
    let popup_w = width.max(200.0).min(screen.width() - 2.0 * tokens::S2);
    let x = rect
        .left()
        .clamp(screen.left() + tokens::S2, (screen.right() - tokens::S2 - popup_w).max(screen.left() + tokens::S2));
    let mut y = rect.bottom() + tokens::S1;
    if y + last_size.y > screen.bottom() - tokens::S2 {
        y = (rect.top() - tokens::S1 - last_size.y).max(screen.top() + tokens::S2);
    }
    let area = egui::Area::new(id.with("popup"))
        .order(egui::Order::Foreground)
        .fixed_pos(egui::pos2(x, y))
        .constrain_to(screen.shrink(tokens::S2))
        .show(ui.ctx(), |ui| {
            crate::popup::popup_frame(ui, pal, egui::Margin::same(tokens::S1), |ui, pal| {
                ui.set_width(popup_w - 2.0 * tokens::S1);
                egui::ScrollArea::vertical()
                    .id_salt(id.with("scroll"))
                    .max_height(320.0)
                    .show(ui, |ui| {
                        ui.with_layout(
                            egui::Layout::top_down_justified(egui::Align::LEFT),
                            |ui| body(ui, pal),
                        )
                        .inner
                    })
                    .inner
            })
            .inner
        });
    ui.ctx()
        .data_mut(|d| d.insert_temp(size_key, area.response.rect.size()));
    let (pressed_outside, released_inside) = ui.ctx().input(|i| {
        let pos = i.pointer.interact_pos();
        (
            i.pointer.any_pressed()
                && pos.is_some_and(|p| !area.response.rect.contains(p) && !rect.contains(p)),
            i.pointer.any_released()
                && pos.is_some_and(|p| area.response.rect.contains(p)),
        )
    });
    if pressed_outside || released_inside {
        ui.ctx().data_mut(|d| d.insert_temp(open_key, None::<egui::Id>));
        ui.ctx().memory_mut(|m| m.close_popup());
    }
    Some(area.inner)
}

/// Toolbar button opening a grouped menu below it (bulk
/// Move to…): secondary-button box, chevron slot reserved,
/// same frosted popup as `dropdown`.
pub fn popup_menu_button<R>(
    ui: &mut Ui,
    pal: &Palette,
    label: &str,
    body: impl FnOnce(&mut Ui, &Palette) -> R,
) -> Option<R> {
    let label_w = ui
        .fonts(|f| {
            f.layout_no_wrap(label.to_string(), tokens::TYPE_C_CONTROL.font_id(), pal.text)
        })
        .size()
        .x;
    let width = label_w + 2.0 * tokens::CONTROL_PAD_X + tokens::S2 + crate::icons::ICON_SM;
    dropdown(ui, pal, ("popup_menu", label), label, width, body)
}

/// Compact popup-menu button (28 high, 12px).
pub fn popup_menu_button_c<R>(
    ui: &mut Ui,
    pal: &Palette,
    label: &str,
    body: impl FnOnce(&mut Ui, &Palette) -> R,
) -> Option<R> {
    let label_w = ui
        .fonts(|f| {
            f.layout_no_wrap(label.to_string(), tokens::TYPE_C_CONTROL.font_id(), pal.text)
        })
        .size()
        .x;
    let width = label_w + 2.0 * tokens::COMPACT_PAD_X + tokens::S2 + crate::icons::ICON_SM;
    dropdown_c(ui, pal, ("popup_menu_c", label), label, width, body)
}

/// Paint the shared checkbox box (16 visual, RADIUS_CHIP) at
/// tick-draw progress `draw` (0..1) and pop `scale` (1 = rest;
/// the §3 tick pop swells it briefly, Lively only). Fill fades
/// in as the tick strokes on, by arc length.
pub fn paint_checkbox_t(
    ui: &Ui,
    pal: &Palette,
    box_rect: Rect,
    draw: f32,
    scale: f32,
    hovered: bool,
) {
    let t = draw.clamp(0.0, 1.0);
    let box_rect = Rect::from_center_size(box_rect.center(), box_rect.size() * scale);
    let p = ui.painter();
    // No outline (v0.1.12): the unchecked box is a filled
    // tonal well stepped clear of card/canvas; hover steps
    // it a tone lighter; checking fills it with accent.
    // The tick itself is a glyph (like an icon stroke).
    let rest = if hovered { pal.accent_bg } else { pal.well };
    // On a well-coloured ground the box must still read:
    // blend the rest tone toward the text colour a step.
    let rest = crate::popup::blend(rest, pal.text, if pal.dark { 0.10 } else { 0.04 });
    p.rect_filled(
        box_rect,
        tokens::RADIUS_CHIP * scale,
        motion::lerp(rest, pal.accent, t),
    );
    if t > 0.0 {
        let a = box_rect.left_top() + egui::vec2(4.0, 8.0) * scale;
        let b = box_rect.left_top() + egui::vec2(7.0, 11.0) * scale;
        let c = box_rect.left_top() + egui::vec2(12.0, 4.5) * scale;
        let stroke = Stroke::new(1.8_f32 * scale, tokens::color::today_disc(pal.dark).1);
        let l1 = a.distance(b);
        let l2 = b.distance(c);
        let total = (l1 + l2) * t;
        if total <= l1 {
            p.line_segment([a, a + (b - a) * (total / l1)], stroke);
        } else {
            p.line_segment([a, b], stroke);
            p.line_segment([b, b + (c - b) * ((total - l1) / l2)], stroke);
        }
    }
}

/// Shared checkbox for settings/markdown (no row sequence):
/// the tick draws over 250ms. `id` must be stable.
pub fn paint_checkbox(
    ui: &Ui,
    pal: &Palette,
    box_rect: Rect,
    checked: bool,
    hovered: bool,
    id: egui::Id,
) -> f32 {
    let t = motion::bool_t(ui.ctx(), id.with("check"), checked, tokens::MOTION_ADD_SECS);
    paint_checkbox_t(ui, pal, box_rect, t, 1.0, hovered);
    t
}

/// Checkbox for a to-do row/card: driven by the §3 tick
/// sequence (pop + draw) when the row registry is animating
/// this task, instant otherwise. Returns (draw, strike).
pub fn paint_checkbox_task(
    ui: &Ui,
    pal: &Palette,
    box_rect: Rect,
    done: bool,
    hovered: bool,
    task_id: &str,
) -> (f32, f32) {
    match motion::row_anim(ui.ctx(), task_id) {
        Some((motion::RowAnimKind::Tick { to_done }, t)) => {
            let ph = motion::tick_phases(t, to_done, motion::mode(ui.ctx()));
            paint_checkbox_t(ui, pal, box_rect, ph.draw, ph.pop_scale, hovered);
            (ph.draw, ph.strike)
        }
        _ => {
            let t = if done { 1.0 } else { 0.0 };
            paint_checkbox_t(ui, pal, box_rect, t, 1.0, hovered);
            (t, t)
        }
    }
}

/// Optical centre of a text line, relative to its baseline:
/// cap/x-height sits above the baseline, so the visual centre
/// is about a third of the font size above it — not the line
/// box centre, which includes descender space below (B11:
/// boxes centred on the line box sat below the words).
pub fn optical_centre_above_baseline(font_size: f32) -> f32 {
    font_size * 0.35
}

/// First-line baseline of a laid-out galley (glyph pos.y is the
/// baseline), or None for an empty galley.
pub fn galley_baseline(galley: &egui::text::Galley) -> Option<f32> {
    galley
        .rows
        .first()
        .and_then(|r| r.glyphs.iter().find(|g| !g.chr.is_whitespace()))
        .map(|g| g.pos.y)
}

/// The one shared checkbox row: CONTROL_H high, 16 box in a
/// HIT_MIN hit area, S2 gap, TYPE_UI label. Returns true when
/// clicked (the caller flips the value). Replaces every raw
/// egui checkbox (Settings, card/event editors, sync).
pub fn checkbox(ui: &mut Ui, pal: &Palette, checked: bool, label: &str) -> bool {
    let font = tokens::TYPE_UI.font_id();
    let text_w = ui
        .fonts(|f| f.layout_no_wrap(label.to_string(), font.clone(), pal.text))
        .size()
        .x;
    let w = tokens::HIT_MIN + tokens::S2 + text_w;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, tokens::CONTROL_H), Sense::click());
    // B11: centre the box on the label's optical centre, which
    // sits above the row centre (descender space is below the
    // baseline); measured 2px at TYPE_UI.
    let box_rect = Rect::from_center_size(
        egui::pos2(rect.left() + tokens::HIT_MIN / 2.0, rect.center().y - 2.0),
        egui::vec2(16.0, 16.0),
    );
    if resp.has_focus() {
        paint_focus_glow(ui.painter(), box_rect.expand(2.0), tokens::RADIUS_CHIP, pal.accent);
    }
    paint_checkbox(ui, pal, box_rect, checked, resp.hovered(), resp.id);
    ui.painter().text(
        egui::pos2(rect.left() + tokens::HIT_MIN + tokens::S2, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        pal.text,
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.clicked()
}

/// The one shared badge pill (Final Phase 2): 20 high, 6 side
/// padding, caption text centred on the pill. Count badges and
/// due badges are this same pill with different colours.
pub fn badge_pill(ui: &mut Ui, bg: Color32, fg: Color32, text: &str) {
    badge_pill_capped(ui, bg, fg, text, ui.available_width())
}

/// Badge pill with a hard outer-width cap (B4): a long due-range
/// label truncates inside the cap instead of widening its card.
pub fn badge_pill_capped(ui: &mut Ui, bg: Color32, fg: Color32, text: &str, max_w: f32) {
    let font = FontId::proportional(tokens::TYPE_CAPTION.size);
    let measure = |ui: &Ui, t: &str| {
        ui.fonts(|f| f.layout_no_wrap(t.to_string(), font.clone(), fg))
            .size()
            .x
    };
    let cap = if max_w.is_finite() && max_w > 0.0 {
        max_w
    } else {
        f32::INFINITY
    };
    let mut shown = text.to_string();
    if measure(ui, &shown) + 2.0 * tokens::BADGE_PAD_X > cap {
        // Ellipsis-truncate by characters until it fits the cap.
        let mut chars: Vec<char> = text.chars().collect();
        while !chars.is_empty() {
            chars.pop();
            shown = chars.iter().collect::<String>() + "…";
            if measure(ui, &shown) + 2.0 * tokens::BADGE_PAD_X <= cap {
                break;
            }
        }
    }
    let text_w = measure(ui, &shown);
    let w = (text_w + 2.0 * tokens::BADGE_PAD_X).min(cap);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(w, tokens::BADGE_H), Sense::hover());
    ui.painter()
        .rect_filled(rect, tokens::BADGE_H / 2.0, bg);
    ui.painter()
        .text(rect.center(), Align2::CENTER_CENTER, shown, font, fg);
}

/// Count badge beside a column/group title: the shared pill in
/// the neutral colours (text-2 on accent_bg; muted on a
/// surface would be 3.83:1). Callers centre
/// it on the title by putting both in a centre-aligned row.
pub fn count_badge(ui: &mut Ui, pal: &Palette, count: usize) {
    // accent_bg, not faint: the pill must read on canvas, on a
    // faint schedule column and on an elevated today column.
    // Light/Glass accent_bg is near-ivory on ivory (QA U2: pill
    // invisible); use a deeper warm fill there.
    let bg = if pal.dark {
        pal.accent_bg
    } else {
        Color32::from_rgb(0xD8, 0xD2, 0xC4)
    };
    badge_pill(ui, bg, pal.secondary, &format!("{count}"));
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
) -> (
    egui::InnerResponse<R>,
    Option<std::sync::Arc<Payload>>,
    Option<std::sync::Arc<Payload>>,
)
where
    Payload: std::any::Any + Send + Sync,
{
    let (zone, egui_released) = ui
        .scope(|ui| {
            let v = &mut ui.style_mut().visuals;
            v.widgets.inactive.bg_fill = Color32::TRANSPARENT;
            v.widgets.inactive.bg_stroke = Stroke::NONE;
            v.widgets.active.bg_fill = Color32::TRANSPARENT;
            v.widgets.active.bg_stroke = Stroke::NONE;
            ui.dnd_drop_zone::<Payload, _>(egui::Frame::none(), body)
        })
        .inner;
    // Geometric hover/release, NOT Response::contains_pointer:
    // that flag goes to the topmost hover widget, and the
    // enclosing ScrollArea (registered after its contents)
    // wins it — so drops inside board/schedule columns never
    // committed (QA T4). Pointer-in-rect (clipped to what is
    // actually visible) is the truth for a drop target.
    let rect = zone.response.rect.intersect(ui.clip_rect());
    let inside = ui
        .ctx()
        .pointer_latest_pos()
        .is_some_and(|pos| rect.contains(pos));
    let hover = if inside {
        egui::DragAndDrop::payload::<Payload>(ui.ctx())
    } else {
        None
    };
    // egui's own drop zone already TAKEs the payload on
    // release when its contains_pointer is true; the original
    // code discarded that and took again (always None) — the
    // actual QA T4 root cause. Honour either path.
    let released = egui_released.or_else(|| {
        if inside && ui.ctx().input(|i| i.pointer.any_released()) {
            egui::DragAndDrop::take_payload::<Payload>(ui.ctx())
        } else {
            None
        }
    });
    (zone, hover, released)
}

/// Hover popup state (Final Phase 2), shared by the vault
/// switcher and the note outline. The trigger, the 4px gap and
/// the popover are one hover area: hovering the trigger opens
/// (after the popup's open delay — 0 for the vault switcher,
/// 150ms for the outline, Polish Part 2), leaving the whole
/// union starts a ~300ms close delay (so the pointer can cross
/// the gap), re-entering cancels it. Clicking the trigger pins
/// it open (pointer may leave); Esc or an outside click closes
/// it outright.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HoverPopup {
    pub open: bool,
    pub pinned: bool,
    close_at: Option<f64>,
    /// When a hover-open becomes due (open delay running).
    open_at: Option<f64>,
    open_delay_secs: f64,
    /// After Esc/outside-click/choosing an item while the
    /// pointer is still on the trigger, hover must not reopen
    /// it instantly; suppression clears when the pointer
    /// leaves the trigger.
    hover_suppressed: bool,
}

impl HoverPopup {
    /// Rest-on-trigger time before a hover opens this popup.
    /// Idempotent; the outline sets it every frame.
    pub fn set_open_delay(&mut self, secs: f64) {
        self.open_delay_secs = secs.max(0.0);
    }

    /// Pointer is on the trigger: open at once (no open
    /// delay) and cancel any pending close.
    pub fn trigger_hovered(&mut self) {
        if !self.hover_suppressed {
            self.open = true;
        }
        self.open_at = None;
        self.close_at = None;
    }

    /// Pointer is on the trigger at time `now`: with an open
    /// delay, schedule the open instead of opening now (the
    /// pointer must still be resting there when it comes due;
    /// leaving cancels it). Returns the seconds until the
    /// scheduled open when a repaint must be booked for it.
    pub fn trigger_hovered_at(&mut self, now: f64) -> Option<f64> {
        self.close_at = None;
        if self.open || self.hover_suppressed {
            self.open_at = None;
            return None;
        }
        if self.open_delay_secs <= 0.0 {
            self.open = true;
            self.open_at = None;
            return None;
        }
        let due = *self.open_at.get_or_insert(now + self.open_delay_secs);
        Some((due - now).max(0.0))
    }

    /// Pointer is no longer on the trigger: a pending
    /// hover-open is cancelled, suppression clears.
    pub fn trigger_left(&mut self) {
        self.hover_suppressed = false;
        self.open_at = None;
    }

    /// Pointer is somewhere in the trigger + gap + popover union.
    pub fn pointer_inside(&mut self) {
        self.close_at = None;
    }

    /// Pointer left the union: close after the delay unless
    /// pinned. Returns true when a repaint must be scheduled
    /// for the deadline.
    pub fn pointer_outside(&mut self, now: f64) -> bool {
        self.open_at = None;
        if self.open && !self.pinned && self.close_at.is_none() {
            self.close_at = Some(now + tokens::POPUP_CLOSE_DELAY_SECS);
            return true;
        }
        false
    }

    /// Advance time: a due hover-open opens, a due close
    /// closes. Returns true when this tick opened the popup.
    pub fn tick(&mut self, now: f64) -> bool {
        let mut opened = false;
        if !self.open
            && !self.hover_suppressed
            && self.open_at.is_some_and(|t| now >= t)
        {
            self.open = true;
            self.open_at = None;
            opened = true;
        }
        if !self.pinned && self.close_at.is_some_and(|t| now >= t) {
            self.close();
        }
        opened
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
        self.open_at = None;
        self.close_at = None;
        self.hover_suppressed = false;
    }

    /// Esc / outside click / choosing an item.
    pub fn close(&mut self) {
        self.open = false;
        self.pinned = false;
        self.open_at = None;
        self.close_at = None;
        self.hover_suppressed = true;
    }
}

/// What a to-do row asked for this frame (Final Phase 4: the same
/// row everywhere — tick, click to edit, right-click to delete
/// with confirmation).
#[derive(Default)]
pub struct RowAction {
    pub toggle: Option<bool>,
    pub open: bool,
    pub delete: bool,
    pub duplicate: bool,
    /// Ctrl/Cmd was held for the click (multi-select).
    pub ctrl: bool,
}

/// Task row: ROW_H (32), hover fill fades in (120ms), 16px
/// checkbox visual in a HIT_MIN hit area centred on the
/// title's first line, meta right-aligned. With a `DueState`
/// the meta renders as a due badge (tokens, 4.5:1); without
/// one it is quiet secondary text. Row animations (§3) come
/// from the motion registry, keyed by the task's stable `id`:
/// added rows open from zero height and glow once, ticking
/// pops/draws/strikes then slides to Completed (the caller
/// holds the old group until the switch point), deleted
/// ghosts fade as the gap closes. Height is the only layout
/// an animation ever moves, and only for its own row.
#[allow(clippy::too_many_arguments)]
pub fn task_row_due(
    ui: &mut Ui,
    pal: &Palette,
    id: &str,
    title: &str,
    done: bool,
    meta: Option<&str>,
    due_state: Option<DueState>,
) -> RowAction {
    task_row_impl(ui, pal, id, title, done, meta, due_state, false, false)
}

/// Right-panel to-do row (Part A A2): the title gets the full
/// row width and may wrap to two lines, with the full title
/// in a tooltip. The date never sits beside the title (that
/// starved it to "Prep..."): callers under a "For <date>"
/// heading pass no date at all, and elsewhere the date badge
/// goes on its own line under the title. Row height grows
/// only when the title wraps or a date line shows.
#[allow(clippy::too_many_arguments)]
pub fn task_row_panel(
    ui: &mut Ui,
    pal: &Palette,
    id: &str,
    title: &str,
    done: bool,
    date: Option<&str>,
    due_state: Option<DueState>,
) -> RowAction {
    task_row_impl(ui, pal, id, title, done, date, due_state, true, false)
}

/// Inline to-do row with selection state (To Do page
/// multi-select, Part C item 4): selected/checked rows get
/// the warm fill + clay bar, like All notes.
#[allow(clippy::too_many_arguments)]
pub fn task_row_due_selected(
    ui: &mut Ui,
    pal: &Palette,
    id: &str,
    title: &str,
    done: bool,
    meta: Option<&str>,
    due_state: Option<DueState>,
    selected: bool,
) -> RowAction {
    task_row_impl(ui, pal, id, title, done, meta, due_state, false, selected)
}

#[allow(clippy::too_many_arguments)]
fn task_row_impl(
    ui: &mut Ui,
    pal: &Palette,
    id: &str,
    title: &str,
    done: bool,
    meta: Option<&str>,
    due_state: Option<DueState>,
    panel: bool,
    selected: bool,
) -> RowAction {
    // Row animation state (§3): height fraction, opacity,
    // glow and slide for add/tick/delete; rest otherwise.
    let anim = motion::row_anim(ui.ctx(), id);
    let mode = motion::mode(ui.ctx());
    let (height_frac, opacity, glow, slide_x, tick) = match anim {
        Some((motion::RowAnimKind::Add, t)) => {
            let (h, o, g) = motion::add_phases(t, mode);
            (h, o, g, 0.0, None)
        }
        Some((motion::RowAnimKind::Delete, t)) => {
            let (h, o) = motion::delete_phases(t, mode);
            (h, o, 0.0, 0.0, None)
        }
        Some((motion::RowAnimKind::Tick { to_done }, t)) => {
            let ph = motion::tick_phases(t, to_done, mode);
            (ph.height_frac, ph.opacity, ph.glow, ph.slide_x, Some(ph))
        }
        None => (1.0, 1.0, 0.0, 0.0, None),
    };
    let deleting = matches!(anim, Some((motion::RowAnimKind::Delete, _)));
    // Compact density everywhere (Pass 2): 28px single-line
    // row, 13px title, 11px meta, radius 6, reserved ⋮ slot.
    let (ty, row_h, radius, meta_size) = if panel {
        (tokens::TYPE_C_BODY, tokens::COMPACT_ROW_H, tokens::COMPACT_RADIUS, tokens::TYPE_C_META.size)
    } else {
        (tokens::TYPE_UI, tokens::ROW_H, tokens::RADIUS_CONTROL, tokens::TYPE_CAPTION.size)
    };
    // Meta width first (measure only): in the inline row the
    // title truncates before it; in the panel row the badge
    // moves under the title, so it reserves no title width.
    let mut meta_w = 0.0;
    if let Some(m) = meta {
        let font = FontId::proportional(meta_size);
        let text_w = ui
            .fonts(|f| f.layout_no_wrap(m.to_string(), font, pal.text))
            .size()
            .x;
        meta_w = if due_state.is_some() {
            text_w + 2.0 * tokens::BADGE_PAD_X
        } else {
            text_w
        };
    }
    // Title galley before allocating: the panel row's height
    // depends on how many lines the title wraps to (max two),
    // and the checkbox centres on the first line's optical
    // centre (B11), so the galley comes before the box.
    let draw_t = tick.map(|ph| ph.draw).unwrap_or(if done { 1.0 } else { 0.0 });
    let title_color = motion::lerp(pal.text, pal.secondary, draw_t);
    let row_w = ui.available_width();
    // Panel rows (spacing round): the checkbox sits on the
    // panel's one left edge, title one gap after it; the
    // hover fill extends S2 left of the edge (into the panel
    // padding) so fill never touches the box. Inline rows
    // keep the S2 row inner padding.
    let title_offset = if panel {
        tokens::CHECKBOX + tokens::S2
    } else {
        tokens::S2 + tokens::CHECKBOX + tokens::S2
    };
    // Reserved ⋮ slot at the row end (Pass 2): always held,
    // glyph shows on hover/selection — nothing shifts.
    let menu_slot = tokens::COMPACT_ICON_BTN + tokens::S1;
    let reserve = if panel {
        menu_slot
    } else if meta.is_some() {
        meta_w + tokens::S2 + menu_slot
    } else {
        menu_slot
    };
    let wrap_w = (row_w - title_offset - reserve).max(40.0);
    let mut job = egui::text::LayoutJob::default();
    job.append(
        title,
        0.0,
        egui::TextFormat {
            font_id: ty.font_id(),
            line_height: Some(ty.line_height),
            color: title_color,
            ..Default::default()
        },
    );
    job.wrap.max_width = wrap_w;
    job.wrap.max_rows = if panel { 2 } else { 1 };
    job.wrap.overflow_character = Some('…');
    let galley = ui.fonts(|f| f.layout_job(job));
    let title_cut_off = !title.contains('…')
        && galley
            .rows
            .iter()
            .any(|row| row.glyphs.iter().any(|g| g.chr == '…'));
    let title_lines = galley.rows.len().max(1);
    let title_h = title_lines as f32 * ty.line_height;
    // Panel rows grow for a second title line and/or the date
    // line under it; inline rows stay ROW_H.
    let full_h = if panel && (title_lines > 1 || meta.is_some()) {
        2.0 * tokens::S1
            + title_h
            + if meta.is_some() {
                tokens::S1 + tokens::BADGE_H
            } else {
                0.0
            }
    } else {
        row_h
    };
    let (alloc_rect, row_resp) = ui.allocate_exact_size(
        egui::vec2(row_w, full_h * height_frac),
        Sense::click(),
    );
    // Content paints at full row height, clipped to the
    // animated allocation, so opening/closing reveals the row
    // instead of squashing it. Opacity/clip are restored
    // before returning so siblings are untouched.
    let prev_opacity = ui.opacity();
    let prev_clip = ui.clip_rect();
    ui.multiply_opacity(opacity);
    ui.set_clip_rect(prev_clip.intersect(alloc_rect.expand(2.0)));
    let rect = Rect::from_min_size(
        alloc_rect.min + egui::vec2(slide_x, 0.0),
        egui::vec2(alloc_rect.width(), full_h),
    );
    // Panel hover/selected fill reaches S2 into the panel
    // padding; content stays on the panel left edge.
    let bg_rect = if panel {
        Rect::from_min_max(
            egui::pos2(rect.left() - tokens::S2, rect.top()),
            rect.max,
        )
    } else {
        rect
    };
    if glow > 0.0 {
        ui.painter().rect_filled(
            alloc_rect,
            radius,
            motion::lerp(Color32::TRANSPARENT, pal.accent, glow * 0.30),
        );
    }
    paint_row_bg_r(
        ui,
        row_resp.id,
        bg_rect,
        pal,
        selected,
        ui.rect_contains_pointer(rect),
        radius,
    );
    if selected {
        let bar = Rect::from_min_size(
            egui::pos2(rect.left() + 2.0, rect.center().y - tokens::S2),
            egui::vec2(2.0, tokens::S4),
        );
        ui.painter().rect_filled(bar, 1.0, pal.accent);
    }
    let title_x = rect.left() + title_offset;
    let title_y = if panel && full_h > row_h {
        rect.top() + tokens::S1
    } else {
        rect.center().y - galley.size().y / 2.0
    };
    // B11: centre the box (and strike) on the first line's
    // optical centre — baseline minus a third of the font
    // size — not the row/line-box centre, which sat ~2px
    // below the words (descender space under the baseline).
    let optical_y = galley_baseline(&galley)
        .map(|b| title_y + b - optical_centre_above_baseline(ty.size))
        .unwrap_or(rect.center().y);
    let cb_center = egui::pos2(
        rect.left()
            + if panel { 0.0 } else { tokens::S2 }
            + tokens::CHECKBOX / 2.0,
        optical_y,
    );
    let hit = Rect::from_center_size(
        egui::pos2(cb_center.x, rect.top() + row_h / 2.0),
        egui::vec2(tokens::HIT_MIN, tokens::HIT_MIN),
    );
    // No second overlapping interact for the checkbox: two
    // click senses over one rect resolved to the row in the
    // centre lists (QA T3 — modal opened instead of ticking).
    // The row response alone decides, by click position below.
    let cb_hovered = ui.rect_contains_pointer(hit);
    let box_rect = Rect::from_center_size(
        cb_center,
        egui::vec2(tokens::CHECKBOX, tokens::CHECKBOX),
    );
    paint_checkbox_t(
        ui,
        pal,
        box_rect,
        draw_t,
        tick.map(|ph| ph.pop_scale).unwrap_or(1.0),
        cb_hovered,
    );
    if cb_hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    // Meta / due badge. Inline: right inset by s2, centred on
    // the title's optical line. Panel (A2): its own line
    // under the title, aligned with the title's left edge.
    if let Some(m) = meta {
        let font = FontId::proportional(meta_size);
        if let Some(state) = due_state {
            let badge = tokens::due_badge(state, pal.dark);
            let badge_rect = if panel {
                Rect::from_min_size(
                    egui::pos2(title_x, title_y + title_h + tokens::S1),
                    egui::vec2(meta_w, tokens::BADGE_H),
                )
            } else {
                Rect::from_min_size(
                    egui::pos2(
                        rect.right() - menu_slot - meta_w,
                        optical_y - tokens::BADGE_H / 2.0,
                    ),
                    egui::vec2(meta_w, tokens::BADGE_H),
                )
            };
            ui.painter()
                .rect_filled(badge_rect, tokens::BADGE_H / 2.0, badge.bg);
            ui.painter()
                .text(badge_rect.center(), Align2::CENTER_CENTER, m, font, badge.fg);
        } else if panel {
            ui.painter().text(
                egui::pos2(title_x, title_y + title_h + tokens::S1),
                Align2::LEFT_TOP,
                m,
                font,
                pal.secondary,
            );
        } else {
            ui.painter().text(
                egui::pos2(rect.right() - menu_slot, optical_y),
                Align2::RIGHT_CENTER,
                m,
                font,
                pal.secondary,
            );
        }
    }
    let first_line_w = galley
        .rows
        .first()
        .map(|r| r.rect.width())
        .unwrap_or_else(|| galley.size().x);
    ui.painter()
        .galley(egui::pos2(title_x, title_y), galley, title_color);
    let strike_t = tick
        .map(|ph| ph.strike)
        .unwrap_or(if done { 1.0 } else { 0.0 });
    if strike_t > 0.0 {
        // Strike is a filled bar (text decoration), not a
        // border stroke.
        paint_bar(
            ui.painter(),
            Rect::from_min_size(
                egui::pos2(title_x, optical_y - 0.5),
                egui::vec2(first_line_w * strike_t, 1.0),
            ),
            pal.secondary,
        );
    }
    // Tooltip only when the title is actually cut off
    // (spacing round: never repeat visible text). The
    // overflow ellipsis in the laid-out galley is the proof.
    if title_cut_off {
        let title_rect = Rect::from_min_max(
            egui::pos2(title_x, rect.top()),
            egui::pos2(rect.right() - tokens::S2, rect.bottom()),
        );
        ui.interact(title_rect, ui.next_auto_id(), Sense::hover())
            .on_hover_text(title);
    }
    // Restore painter state before the context menu (its own
    // layer) and before siblings paint.
    ui.set_opacity(prev_opacity);
    ui.set_clip_rect(prev_clip);
    let mut action = RowAction::default();
    if deleting {
        // A fading ghost: visible, not interactive.
        return action;
    }
    let menu_rect = Rect::from_min_size(
        egui::pos2(
            rect.right() - tokens::COMPACT_ICON_BTN,
            rect.top() + (row_h - tokens::COMPACT_ICON_BTN) / 2.0,
        ),
        egui::vec2(tokens::COMPACT_ICON_BTN, tokens::COMPACT_ICON_BTN),
    );
    if row_resp.clicked() {
        action.ctrl = ui.input(|i| i.modifiers.ctrl || i.modifiers.command);
        let pos = row_resp.interact_pointer_pos();
        let on_checkbox = pos.is_some_and(|pos| hit.contains(pos));
        let on_menu = pos.is_some_and(|pos| menu_rect.contains(pos));
        if on_menu {
            // The ⋮ button owns this click.
        } else if on_checkbox && !action.ctrl {
            action.toggle = Some(!done);
        } else {
            action.open = true;
        }
    }
    row_resp.context_menu(|ui| {
        let (item, danger): (
            fn(&mut Ui, &Palette, Icon, &str) -> MenuResponse,
            fn(&mut Ui, &Palette, Icon, &str) -> MenuResponse,
        ) = if panel {
            (menu_item_c, menu_item_c_danger)
        } else {
            (menu_item, menu_item_danger)
        };
        if item(ui, pal, Icon::ListTodo, "Open").clicked() {
            action.open = true;
            ui.close_menu();
        }
        menu_divider(ui, pal);
        if item(ui, pal, Icon::CopyPlus, "Duplicate").clicked() {
            action.duplicate = true;
            ui.close_menu();
        }
        menu_divider(ui, pal);
        if danger(ui, pal, Icon::Trash, "Delete to-do…").clicked() {
            action.delete = true;
            ui.close_menu();
        }
    });
    // Visible ⋮ (Pass 2): same grouped menu as right-click.
    let show_glyph = selected || ui.rect_contains_pointer(rect);
    more_menu_button_at(ui, pal, menu_rect, ("task_row", id), "More actions", show_glyph, |ui, pal| {
        if menu_item_c(ui, pal, Icon::ListTodo, "Open").clicked() {
            action.open = true;
        }
        menu_divider(ui, pal);
        if menu_item_c(ui, pal, Icon::CopyPlus, "Duplicate").clicked() {
            action.duplicate = true;
        }
        menu_divider(ui, pal);
        if menu_item_c_danger(ui, pal, Icon::Trash, "Delete to-do…").clicked() {
            action.delete = true;
        }
    });
    action
}

/// Where a "..." menu opens: right edge aligned with the
/// button, below it — or above it when below would leave
/// the window (the Focus Timer menu at the bottom edge,
/// v0.1.7 Part B item 3). Always clamped 8px inside the
/// screen. Pure so the clamping is unit-tested.
pub fn menu_pos(button: Rect, menu_size: egui::Vec2, screen: Rect) -> egui::Pos2 {
    let gap = tokens::S1;
    let mut x = button.right() - menu_size.x;
    let mut y = button.bottom() + gap;
    if y + menu_size.y > screen.bottom() - tokens::S2 {
        y = button.top() - gap - menu_size.y;
    }
    x = x.clamp(
        screen.left() + tokens::S2,
        (screen.right() - tokens::S2 - menu_size.x).max(screen.left() + tokens::S2),
    );
    y = y.clamp(
        screen.top() + tokens::S2,
        (screen.bottom() - tokens::S2 - menu_size.y).max(screen.top() + tokens::S2),
    );
    egui::pos2(x, y)
}

/// The vertical "..." (⋮) overflow menu button: 28x28,
/// radius 6, Lucide ellipsis-vertical 16px — the one menu
/// button everywhere (headers, cards, rows, panels; overhaul
/// Pass 2 — no horizontal "..." anywhere). Own popup (not
/// egui's menu) so the menu opens beside the button and
/// always stays inside the window: right-aligned to the
/// button, opening upward near the bottom edge, clamped.
pub fn more_menu_button<R>(
    ui: &mut Ui,
    pal: &Palette,
    tooltip: &str,
    body: impl FnOnce(&mut Ui, &Palette) -> R,
) -> Option<R> {
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2(tokens::COMPACT_ICON_BTN, tokens::COMPACT_ICON_BTN),
        Sense::click(),
    );
    more_menu_popup(ui, pal, rect, &resp, tooltip, true, body)
}

/// Same ⋮ menu anchored to a caller-reserved rect (card
/// header, row end). The slot is always reserved so
/// nothing shifts; `paint` controls whether the glyph/fill
/// show this frame (hover/selected/open), the hit area and
/// popup work either way.
pub fn more_menu_button_at<R>(
    ui: &mut Ui,
    pal: &Palette,
    rect: Rect,
    id_salt: impl std::hash::Hash,
    tooltip: &str,
    paint: bool,
    body: impl FnOnce(&mut Ui, &Palette) -> R,
) -> Option<R> {
    let resp = ui.interact(rect, ui.id().with(("more_menu_at", id_salt)), Sense::click());
    more_menu_popup(ui, pal, rect, &resp, tooltip, paint, body)
}

fn more_menu_popup<R>(
    ui: &mut Ui,
    pal: &Palette,
    rect: Rect,
    resp: &Response,
    tooltip: &str,
    paint: bool,
    body: impl FnOnce(&mut Ui, &Palette) -> R,
) -> Option<R> {
    let open_key = egui::Id::new("lifeos_more_menu_open");
    let size_key = resp.id.with("menu_size");
    let mut open_id: Option<egui::Id> =
        ui.ctx().data(|d| d.get_temp(open_key)).unwrap_or(None);
    let is_open = open_id == Some(resp.id);
    if resp.hovered() || is_open {
        ui.painter()
            .rect_filled(rect, tokens::COMPACT_RADIUS, pal.hover);
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if paint || is_open {
        icons::paint(
            ui.painter(),
            Icon::MoreVertical,
            Rect::from_center_size(rect.center(), egui::vec2(ICON_MD, ICON_MD)),
            if resp.hovered() || is_open { pal.text } else { pal.secondary },
        );
    }
    resp.clone().on_hover_text(tooltip);
    if resp.clicked() {
        open_id = if is_open { None } else { Some(resp.id) };
        ui.ctx().data_mut(|d| d.insert_temp(open_key, open_id));
        if open_id.is_none() {
            return None;
        }
    }
    if open_id != Some(resp.id) {
        return None;
    }
    if ui.ctx().input(|i| i.key_pressed(egui::Key::Escape)) {
        ui.ctx()
            .data_mut(|d| d.insert_temp(open_key, None::<egui::Id>));
        return None;
    }
    let screen = ui.ctx().screen_rect();
    let last_size: egui::Vec2 = ui
        .ctx()
        .data(|d| d.get_temp(size_key))
        .unwrap_or(egui::vec2(192.0, 132.0));
    let pos = menu_pos(rect, last_size, screen);
    let area = egui::Area::new(resp.id.with("menu"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos)
        .constrain_to(screen.shrink(tokens::S2))
        .show(ui.ctx(), |ui| {
            crate::popup::popup_frame(ui, &pal, egui::Margin::same(tokens::S1), |ui, pal| {
                    ui.set_min_width(176.0);
                    ui.with_layout(
                        egui::Layout::top_down(egui::Align::LEFT),
                        |ui| body(ui, pal),
                    )
                    .inner
                })
                .inner
        });
    ui.ctx()
        .data_mut(|d| d.insert_temp(size_key, area.response.rect.size()));
    // Close on an outside press, or after an item click
    // (items also call ui.close_menu(), a no-op here).
    let (pressed_outside, released_inside) = ui.ctx().input(|i| {
        let pos = i.pointer.interact_pos();
        (
            i.pointer.any_pressed()
                && pos.is_some_and(|p| !area.response.rect.contains(p) && !rect.contains(p)),
            i.pointer.any_released()
                && pos.is_some_and(|p| area.response.rect.contains(p)),
        )
    });
    if pressed_outside || released_inside {
        ui.ctx()
            .data_mut(|d| d.insert_temp(open_key, None::<egui::Id>));
    }
    Some(area.inner)
}

/// What the shared Undo toast asks for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum UndoToastAction {
    Undo,
    Dismiss,
}

/// The one Undo message (v0.1.7 Part C item 3): every
/// undoable action, everywhere, shows the same toast —
/// bottom centre, `"{label}"` in the shared wording
/// (past-tense verb, named things in “quotes”), an Undo
/// button and a dismiss ×. Callers own expiry (8s) and
/// what Undo does.
pub fn undo_toast(
    ctx: &egui::Context,
    pal: &Palette,
    id: &str,
    label: &str,
) -> Option<UndoToastAction> {
    let screen = ctx.screen_rect();
    let (fade, rise) = motion::popup_t(ctx, egui::Id::new(id));
    let label_w = ctx.fonts(|f| {
        f.layout_no_wrap(label.to_string(), tokens::TYPE_UI.font_id(), pal.text)
            .size()
            .x
    });
    let toast_w = label_w + 64.0 + tokens::ICON_BTN + 2.0 * tokens::S2 + 2.0 * tokens::S3;
    let x = (screen.center().x - toast_w / 2.0).clamp(
        screen.left() + tokens::S3,
        (screen.right() - toast_w - tokens::S3).max(screen.left() + tokens::S3),
    );
    let mut action = None;
    egui::Area::new(egui::Id::new(id))
        .order(egui::Order::Foreground)
        .fixed_pos(egui::pos2(
            x,
            screen.bottom() - tokens::S4 - tokens::CONTROL_H - 2.0 * tokens::S2 + rise,
        ))
        .show(ctx, |ui| {
            ui.set_opacity(fade);
            crate::popup::popup_frame(ui, &pal, egui::Margin::symmetric(tokens::S3, tokens::S2), |ui, pal| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = tokens::S2;
                        ui.label(
                            egui::RichText::new(label)
                                .size(tokens::TYPE_UI.size)
                                .color(pal.text),
                        );
                        if secondary_button(ui, pal, "Undo").clicked() {
                            action = Some(UndoToastAction::Undo);
                        }
                        if icon_button(ui, pal, Icon::X, "Dismiss").clicked() {
                            action = Some(UndoToastAction::Dismiss);
                        }
                    });
                });
        });
    action
}

/// Fade at the bottom edge of a scroll area when more
/// content sits below the fold (sidebar Pinned/Recent, right
/// To Do list — v0.1.7 Part B item 5). `color` is the surface
/// the list sits on; the fade is stepped alpha bands of it.
/// No fade when everything fits or the end is reached.
pub fn scroll_fade_bottom(
    ui: &Ui,
    color: Color32,
    inner_rect: Rect,
    content_h: f32,
    offset_y: f32,
) {
    if content_h <= inner_rect.height() + 1.0
        || offset_y + inner_rect.height() >= content_h - 1.0
    {
        return;
    }
    let h = tokens::WIDGET_FADE_H.min(inner_rect.height());
    for i in 0..6 {
        let t = (i + 1) as f32 / 6.0;
        let y0 = inner_rect.bottom() - h + h * i as f32 / 6.0;
        ui.painter().rect_filled(
            Rect::from_min_max(
                egui::pos2(inner_rect.left(), y0),
                egui::pos2(inner_rect.right(), y0 + h / 6.0 + 1.0),
            ),
            0.0,
            color.gamma_multiply(t * 0.95),
        );
    }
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
    job.wrap.break_anywhere = false;
    job.wrap.overflow_character = Some('…');
    let galley = ui.fonts(|f| f.layout_job(job));
    ui.painter().galley(rect.min, galley, color);
    let natural_w = ui.fonts(|f| f.layout_no_wrap(text.to_string(), font, color).size().x);
    if natural_w > width {
        resp.on_hover_text(text);
    }
}

/// Segmented control: equal segments on a faint track; the
/// selected segment is an elevated pill that slides to the new
/// segment over 180ms. CONTROL_H outside, SEGMENT_H segments,
/// so it shares a centre line with buttons and inputs in the
/// same toolbar row. Width is the caller's available width.
/// Returns the clicked index.
pub fn segmented(ui: &mut Ui, pal: &Palette, labels: &[&str], selected: usize) -> Option<usize> {
    segmented_sized(ui, pal, labels, selected, ui.available_width(), tokens::RADIUS_CONTROL, false)
}

/// Compact segmented control: 28 outer, 12px labels.
pub fn segmented_c(ui: &mut Ui, pal: &Palette, labels: &[&str], selected: usize) -> Option<usize> {
    segmented_sized(ui, pal, labels, selected, ui.available_width(), tokens::COMPACT_RADIUS, true)
}

/// Pill switch (Polish Part 5: Folders | All notes): the
/// segmented control at a fixed width with fully round ends.
/// Hover/press change colour only; the box never moves.
pub fn pill_switch(
    ui: &mut Ui,
    pal: &Palette,
    labels: &[&str],
    selected: usize,
    width: f32,
) -> Option<usize> {
    segmented_sized(ui, pal, labels, selected, width, tokens::CONTROL_H / 2.0, false)
}

/// Compact pill switch (object tabs): 28 high,
/// 12px labels, fully round ends.
pub fn pill_switch_c(
    ui: &mut Ui,
    pal: &Palette,
    labels: &[&str],
    selected: usize,
    width: f32,
) -> Option<usize> {
    segmented_sized(ui, pal, labels, selected, width, tokens::COMPACT_CONTROL_H / 2.0, true)
}

fn segmented_sized(
    ui: &mut Ui,
    pal: &Palette,
    labels: &[&str],
    selected: usize,
    width: f32,
    radius: f32,
    compact: bool,
) -> Option<usize> {
    let (height, seg_h, font) = if compact {
        (
            tokens::COMPACT_CONTROL_H,
            tokens::COMPACT_CONTROL_H - 2.0 * tokens::SEGMENT_PAD,
            tokens::TYPE_C_CONTROL.font_id(),
        )
    } else {
        (tokens::CONTROL_H, tokens::SEGMENT_H, tokens::TYPE_C_CONTROL.font_id())
    };
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2(width, height),
        Sense::click(),
    );
    ui.painter().rect_filled(rect, radius, pal.faint);
    let seg_w = rect.width() / labels.len() as f32;
    // Highlight slides between segments (§3: 180ms, ease-out;
    // index space, so a resize mid-slide still lands exactly).
    // Subtle snaps it — opacity only.
    let anim = motion::glide_travel(
        ui.ctx(),
        resp.id.with("segment"),
        selected as f32,
        tokens::MOTION_SEGMENT_SECS,
    );
    let hl = Rect::from_min_size(
        rect.min + egui::vec2(seg_w * anim + tokens::SEGMENT_PAD, tokens::SEGMENT_PAD),
        egui::vec2(seg_w - 2.0 * tokens::SEGMENT_PAD, seg_h),
    );
    // Press darkens the highlight while held (80ms).
    let seg_press = motion::press_t(ui, resp.id, resp.is_pointer_button_down_on());
    let hl_radius = (radius - tokens::SEGMENT_PAD).max(0.0);
    ui.painter().rect_filled(
        hl,
        hl_radius,
        motion::lerp(pal.elevated, pal.accent_bg, seg_press),
    );
    // Selected segment separates by tone (elevated on the
    // faint track); keyboard focus adds the accent glow.
    if resp.has_focus() {
        paint_focus_glow(ui.painter(), hl, hl_radius, pal.accent);
    }
    let pointer = resp.hover_pos();
    let mut clicked = None;
    for (i, label) in labels.iter().enumerate() {
        let seg = Rect::from_min_size(
            rect.min + egui::vec2(seg_w * i as f32 + tokens::SEGMENT_PAD, tokens::SEGMENT_PAD),
            egui::vec2(seg_w - 2.0 * tokens::SEGMENT_PAD, seg_h),
        );
        let hovered = pointer.is_some_and(|pos| seg.contains(pos)) && i != selected;
        if hovered {
            let t = motion::hover_t(ui, resp.id.with(("seg_hover", i)), true);
            ui.painter().rect_filled(
                seg,
                hl_radius,
                motion::lerp(Color32::TRANSPARENT, pal.hover, t),
            );
        } else {
            let _ = motion::hover_t(ui, resp.id.with(("seg_hover", i)), false);
        }
        ui.painter().text(
            seg.center(),
            Align2::CENTER_CENTER,
            label,
            font.clone(),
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
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    clicked
}


/// Icon segmented control (Polish Part 5 layout switch:
/// Grid / List / Table): fixed 28px segments on the same
/// faint track, tooltips name each layout, hover and press
/// change colour only. Returns the clicked index.
pub fn icon_segmented(
    ui: &mut Ui,
    pal: &Palette,
    items: &[(Icon, &str)],
    selected: usize,
) -> Option<usize> {
    icon_segmented_impl(ui, pal, items, selected, false)
}

/// Compact icon segmented (Gallery/List/Table): 28px segments,
/// radius 6, 16px icons.
pub fn icon_segmented_c(
    ui: &mut Ui,
    pal: &Palette,
    items: &[(Icon, &str)],
    selected: usize,
) -> Option<usize> {
    icon_segmented_impl(ui, pal, items, selected, true)
}

fn icon_segmented_impl(
    ui: &mut Ui,
    pal: &Palette,
    items: &[(Icon, &str)],
    selected: usize,
    compact: bool,
) -> Option<usize> {
    let (seg_w, radius) = if compact {
        (tokens::COMPACT_CONTROL_H, tokens::COMPACT_RADIUS)
    } else {
        (tokens::CONTROL_H, tokens::RADIUS_CONTROL)
    };
    let seg_h = seg_w - 2.0 * tokens::SEGMENT_PAD;
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2(seg_w * items.len() as f32, seg_w),
        Sense::click(),
    );
    ui.painter()
        .rect_filled(rect, radius, pal.faint);
    let anim = motion::glide_travel(
        ui.ctx(),
        resp.id.with("icon_segment"),
        selected as f32,
        tokens::MOTION_SEGMENT_SECS,
    );
    let hl = Rect::from_min_size(
        rect.min + egui::vec2(seg_w * anim + tokens::SEGMENT_PAD, tokens::SEGMENT_PAD),
        egui::vec2(seg_w - 2.0 * tokens::SEGMENT_PAD, seg_h),
    );
    let seg_press = motion::press_t(ui, resp.id, resp.is_pointer_button_down_on());
    ui.painter().rect_filled(
        hl,
        (radius - tokens::SEGMENT_PAD).max(0.0),
        motion::lerp(pal.elevated, pal.accent_bg, seg_press),
    );
    if resp.has_focus() {
        paint_focus_glow(
            ui.painter(),
            hl,
            (radius - tokens::SEGMENT_PAD).max(0.0),
            pal.accent,
        );
    }
    let pointer = resp.hover_pos();
    let mut clicked = None;
    for (i, (icon, tip)) in items.iter().enumerate() {
        let seg = Rect::from_min_size(
            rect.min + egui::vec2(seg_w * i as f32 + tokens::SEGMENT_PAD, tokens::SEGMENT_PAD),
            egui::vec2(seg_w - 2.0 * tokens::SEGMENT_PAD, seg_h),
        );
        let hovered = pointer.is_some_and(|pos| seg.contains(pos));
        if hovered && i != selected {
            let t = motion::hover_t(ui, resp.id.with(("icon_seg_hover", i)), true);
            ui.painter().rect_filled(
                seg,
                (radius - tokens::SEGMENT_PAD).max(0.0),
                motion::lerp(Color32::TRANSPARENT, pal.hover, t),
            );
        } else {
            let _ = motion::hover_t(ui, resp.id.with(("icon_seg_hover", i)), false);
        }
        let icon_rect = Rect::from_center_size(
            seg.center(),
            egui::vec2(crate::icons::ICON_MD, crate::icons::ICON_MD),
        );
        icons::paint(
            ui.painter(),
            *icon,
            icon_rect,
            if i == selected || hovered { pal.text } else { pal.muted },
        );
        if resp.clicked() {
            if let Some(pos) = resp.interact_pointer_pos() {
                if seg.contains(pos) {
                    clicked = Some(i);
                }
            }
        }
        if hovered {
            resp.clone().on_hover_text(*tip);
        }
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    clicked
}

/// Thin progress bar (timer, §3: fills once per second):
/// visible track + accent fill. The track is accent_bg, not
/// faint — faint vanished on the sidebar.
pub fn progress_bar(ui: &mut Ui, pal: &Palette, frac: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 6.0), Sense::hover());
    ui.painter().rect_filled(rect, 3.0, pal.accent_bg);
    let w = rect.width() * frac.clamp(0.0, 1.0);
    if w > 0.5 {
        let fill_rect = Rect::from_min_size(rect.min, egui::vec2(w, rect.height()));
        ui.painter().rect_filled(fill_rect, 3.0, pal.accent);
    }
}

/// A card: the one card recipe — elevated tonal surface,
/// R_MD corners, soft shadow, no border (v0.1.12). Used
/// where a block of content needs to read as one thing;
/// panels themselves stay unboxed.
pub fn card(ui: &mut Ui, pal: &Palette, body: impl FnOnce(&mut Ui)) {
    egui::Frame::none()
        .fill(pal.elevated)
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
        .inner_margin(egui::Margin::same(tokens::S3))
        .show(ui, body);
}

/// One split row (spacing round): left group on the page's
/// left edge, right group ending exactly on the right edge,
/// CONTROL_GAP between controls in each group, one centre
/// line. Page headers and toolbars compose this instead of
/// hand-rolling horizontal + right_to_left each time.
/// Returns the row rect (full available width).
pub fn split_row<L, R>(
    ui: &mut Ui,
    left: impl FnOnce(&mut Ui) -> L,
    right: impl FnOnce(&mut Ui) -> R,
) -> (Rect, L, R) {
    let mut left_out = None;
    let mut right_out = None;
    let resp = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = tokens::CONTROL_GAP;
        left_out = Some(left(ui));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = tokens::CONTROL_GAP;
            right_out = Some(right(ui));
        });
    });
    (
        resp.response.rect,
        left_out.expect("left group ran"),
        right_out.expect("right group ran"),
    )
}

/// Slots inside one item card (spacing round): image area,
/// one title line, one meta line, all reserved at fixed
/// offsets from the card rect so every card is identical.
pub struct CardSlots {
    pub inner: Rect,
    pub image: Rect,
    pub title: Rect,
    pub meta: Rect,
}

/// Paint one item-card surface (elevated tone, card
/// radius; selected/hover change fill tone/glow only) and return its
/// content slots. Geometry comes from tokens: CARD_PAD
/// padding, CARD_IMAGE_H image, CARD_IMAGE_TITLE_GAP,
/// title line, CARD_TITLE_META_GAP, meta line.
pub fn item_card(
    ui: &Ui,
    pal: &Palette,
    rect: Rect,
    selected: bool,
    hovered: bool,
) -> CardSlots {
    if selected {
        paint_focus_glow(ui.painter(), rect, tokens::RADIUS_CARD, pal.accent);
    }
    let fill = if selected {
        pal.accent_bg
    } else if hovered {
        pal.hover
    } else {
        pal.elevated
    };
    ui.painter()
        .rect_filled(rect, tokens::RADIUS_CARD, fill);
    let inner = rect.shrink(tokens::CARD_PAD);
    let image = Rect::from_min_size(inner.min, egui::vec2(inner.width(), tokens::CARD_IMAGE_H));
    let title = Rect::from_min_size(
        egui::pos2(inner.left(), image.bottom() + tokens::CARD_IMAGE_TITLE_GAP),
        egui::vec2(inner.width(), tokens::TYPE_UI.line_height),
    );
    let meta = Rect::from_min_size(
        egui::pos2(inner.left(), title.bottom() + tokens::CARD_TITLE_META_GAP),
        egui::vec2(inner.width(), tokens::TYPE_CAPTION.line_height),
    );
    CardSlots {
        inner,
        image,
        title,
        meta,
    }
}

/// Fade below the last whole row of a scroll area (spacing
/// round, right To Do list): the gradient starts at
/// `last_whole_bottom` — never through a whole row's text —
/// and runs to `fade_bottom` (the viewport bottom, or a
/// little into the gap below it when the viewport ends
/// exactly on a row boundary). No fade when everything fits
/// or the end is reached.
pub fn scroll_fade_below_row(
    ui: &Ui,
    color: Color32,
    inner_rect: Rect,
    content_h: f32,
    offset_y: f32,
    last_whole_bottom: Option<f32>,
    fade_bottom: f32,
) {
    if content_h <= inner_rect.height() + 1.0
        || offset_y + inner_rect.height() >= content_h - 1.0
    {
        return;
    }
    let Some(top) = last_whole_bottom else {
        return;
    };
    let top = top.clamp(inner_rect.top(), fade_bottom);
    let h = fade_bottom - top;
    if h < 2.0 {
        return;
    }
    for i in 0..6 {
        let t = (i + 1) as f32 / 6.0;
        let y0 = top + h * i as f32 / 6.0;
        ui.painter().rect_filled(
            Rect::from_min_max(
                egui::pos2(inner_rect.left(), y0),
                egui::pos2(inner_rect.right(), y0 + h / 6.0 + 1.0),
            ),
            0.0,
            color.gamma_multiply(t * 0.95),
        );
    }
}

/// Constrain content to a comfortable reading width, centered.
pub fn canvas(ui: &mut Ui, max_w: f32, body: impl FnOnce(&mut Ui)) {
    let avail = ui.available_width();
    if avail > max_w + 32.0 {
        // Centre with frame margins, NOT a horizontal row: a
        // horizontal layout caps its children's height to the
        // row, which truncated the editor ScrollArea to the
        // first blocks whenever the centre was wider than the
        // column (QA E8, 1365px) while narrow widths worked.
        let margin = (avail - max_w) / 2.0;
        egui::Frame::none()
            .inner_margin(egui::Margin::symmetric(margin, 0.0))
            .show(ui, |ui| {
                ui.set_width(max_w);
                body(ui);
            });
    } else {
        body(ui);
    }
}

#[cfg(test)]
mod tests {
    use super::{menu_pos, HoverPopup};
    use eframe::egui::{pos2, vec2, Rect};

    #[test]
    fn menu_stays_inside_window_at_every_edge() {
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1365.0, 768.0));
        let size = vec2(192.0, 100.0);
        // Timer "..." at the bottom-right: opens upward,
        // right edge aligned, fully inside.
        let btn = Rect::from_min_size(pos2(1317.0, 630.0), vec2(32.0, 32.0));
        let pos = menu_pos(btn, size, screen);
        assert!(pos.x + size.x <= screen.right() - 8.0 + 0.01);
        assert!(pos.y + size.y <= btn.top());
        // Top-left button: below it, clamped to 8px inset.
        let btn = Rect::from_min_size(pos2(4.0, 4.0), vec2(32.0, 32.0));
        let pos = menu_pos(btn, size, screen);
        assert!(pos.x >= 8.0 && pos.y >= btn.bottom());
        // Narrow 800px window, button at the right edge.
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 768.0));
        let btn = Rect::from_min_size(pos2(752.0, 720.0), vec2(32.0, 32.0));
        let pos = menu_pos(btn, size, screen);
        assert!(pos.x >= 8.0 && pos.x + size.x <= 792.01);
        assert!(pos.y >= 8.0 && pos.y + size.y <= 760.01);
    }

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
    fn outline_open_waits_150ms_and_leaving_cancels() {
        // Polish Part 2: rest 150ms on the dashes to open;
        // brushing past (leaving early) never opens it.
        let mut p = HoverPopup::default();
        p.set_open_delay(0.150);
        assert!(p.trigger_hovered_at(10.0).is_some());
        assert!(!p.open);
        assert!(!p.tick(10.14));
        assert!(!p.open, "must not open before 150ms");
        assert!(p.tick(10.15), "tick reports the open");
        assert!(p.open && !p.pinned);
        // Close still waits ~300ms after leaving the union
        // (trigger + gap + popover).
        assert!(p.pointer_outside(11.0));
        p.tick(11.29);
        assert!(p.open);
        p.pointer_inside();
        p.tick(12.0);
        assert!(p.open, "gap/popover counts once open");
        assert!(p.pointer_outside(12.0));
        p.tick(12.30);
        assert!(!p.open);
        // Leaving the trigger before the delay cancels.
        p.trigger_left();
        assert!(p.trigger_hovered_at(13.0).is_some());
        p.trigger_left();
        assert!(!p.tick(13.50));
        assert!(!p.open);
        // No delay (vault switcher): opens at once.
        let mut v = HoverPopup::default();
        assert!(v.trigger_hovered_at(0.0).is_none());
        assert!(v.open);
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
