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

/// Task row: 32px (skill §4 row), hover fill with 8px inner
/// padding, 16px checkbox visual in a 28px hit area centred on
/// the title's first line, meta right-aligned. With a `DueState`
/// the meta renders as a due badge (tokens, 4.5:1); without one
/// it is quiet secondary text. Returns the new done state when
/// the checkbox is clicked.
pub fn task_row(
    ui: &mut Ui,
    pal: &Palette,
    title: &str,
    done: bool,
    meta: Option<&str>,
) -> Option<bool> {
    task_row_due(ui, pal, title, done, meta, None)
}

pub fn task_row_due(
    ui: &mut Ui,
    pal: &Palette,
    title: &str,
    done: bool,
    meta: Option<&str>,
    due_state: Option<DueState>,
) -> Option<bool> {
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), tokens::ROW_H),
        Sense::hover(),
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
            let badge = tokens::due_badge(state, pal.dark);
            meta_w = text_w + 2.0 * tokens::S2;
            let badge_rect = Rect::from_min_size(
                egui::pos2(
                    rect.right() - tokens::S2 - meta_w,
                    rect.center().y - tokens::CHIP_H / 2.0,
                ),
                egui::vec2(meta_w, tokens::CHIP_H),
            );
            ui.painter()
                .rect_filled(badge_rect, tokens::RADIUS_CHIP, badge.bg);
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
    if cb_resp.clicked() {
        Some(!done)
    } else {
        None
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

/// Segmented control: equal segments on a faint track; the selected segment
/// is an elevated pill. Returns the clicked index.
pub fn segmented(ui: &mut Ui, pal: &Palette, labels: &[&str], selected: usize) -> Option<usize> {
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), 28.0),
        Sense::click(),
    );
    ui.painter().rect_filled(rect, R_SM, pal.faint);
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
            FontId::proportional(12.0),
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
