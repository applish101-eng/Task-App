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

/// A quiet sentence-case label above a group — never tracked capitals.
pub fn section_label(ui: &mut Ui, pal: &Palette, text: &str) {
    ui.label(
        egui::RichText::new(text)
            .size(T_LABEL)
            .color(pal.muted)
            .strong(),
    );
    ui.add_space(8.0);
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

/// Task row: native checkbox + painted title/meta, hover background, 36 px.
pub fn task_row(
    ui: &mut Ui,
    pal: &Palette,
    title: &str,
    done: bool,
    meta: Option<&str>,
) -> Option<bool> {
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 30.0), Sense::hover());
    if ui.rect_contains_pointer(rect) {
        ui.painter().rect_filled(rect, R_SM, pal.hover);
    }
    let cb_rect = Rect::from_min_size(rect.min + egui::vec2(4.0, 5.0), egui::vec2(20.0, 20.0));
    let mut checked = done;
    let resp = ui.put(cb_rect, egui::Checkbox::new(&mut checked, ""));
    let title_color = if done { pal.muted } else { pal.text };
    // Painted title: a layout job guarantees left alignment + one-line
    // truncation regardless of the parent layout's alignment.
    let mut job = egui::text::LayoutJob::default();
    job.append(
        title,
        0.0,
        egui::TextFormat {
            font_id: FontId::proportional(T_BODY),
            color: title_color,
            strikethrough: if done {
                Stroke::new(1.0, pal.muted)
            } else {
                Stroke::NONE
            },
            ..Default::default()
        },
    );
    let reserve = if meta.is_some() { 150.0 } else { 40.0 };
    job.wrap.max_width = (rect.width() - reserve).max(40.0);
    job.wrap.max_rows = 1;
    let galley = ui.fonts(|f| f.layout_job(job));
    ui.painter()
        .galley(rect.min + egui::vec2(32.0, 7.0), galley, title_color);
    if let Some(m) = meta {
        ui.painter().text(
            rect.right_top() + egui::vec2(-8.0, 15.0),
            Align2::RIGHT_CENTER,
            m,
            FontId::proportional(T_LABEL),
            pal.muted,
        );
    }
    if resp.changed() {
        Some(checked)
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

/// Small fixed-width segmented control (e.g. BS / AD / Full in the
/// right-panel calendar header). Returns the clicked index.
pub fn segmented_small(
    ui: &mut Ui,
    pal: &Palette,
    labels: &[&str],
    selected: usize,
    width: f32,
) -> Option<usize> {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, 24.0), Sense::click());
    ui.painter().rect_filled(rect, 6.0, pal.faint);
    ui.painter()
        .rect_stroke(rect, 6.0, Stroke::new(1.0, pal.border));
    let seg_w = rect.width() / labels.len() as f32;
    let mut clicked = None;
    for (i, label) in labels.iter().enumerate() {
        let seg = Rect::from_min_size(
            rect.min + egui::vec2(seg_w * i as f32 + 2.0, 2.0),
            egui::vec2(seg_w - 4.0, rect.height() - 4.0),
        );
        if i == selected {
            ui.painter().rect_filled(seg, 4.0, pal.elevated);
            ui.painter().rect_stroke(seg, 4.0, Stroke::new(1.0, pal.border));
        }
        ui.painter().text(
            seg.center(),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(11.5),
            if i == selected { pal.text } else { pal.muted },
        );
        if resp.clicked() {
            if let Some(pos) = resp.interact_pointer_pos() {
                if seg.expand(2.0).contains(pos) {
                    clicked = Some(i);
                }
            }
        }
    }
    clicked
}

/// Editor view switch, icons only: [</> code | split panes | eye].
/// Words live in the tooltips. Returns the clicked index
/// (0 Source, 1 Split, 2 Rendered). Sits top-right of the editor.
pub fn view_switch(ui: &mut Ui, pal: &Palette, selected: usize) -> Option<usize> {
    let icons = [Icon::Code, Icon::Split, Icon::Eye];
    let tips = [
        "Source — Markdown symbols visible (Ctrl+E cycles views)",
        "Split — source and rendered side by side (Ctrl+E cycles views)",
        "Rendered — clean reading view (Ctrl+E cycles views)",
    ];
    let seg_w = 32.0;
    let (rect, resp) =
        ui.allocate_exact_size(egui::vec2(seg_w * 3.0, 28.0), Sense::click());
    ui.painter().rect_filled(rect, R_SM, pal.faint);
    ui.painter()
        .rect_stroke(rect, R_SM, Stroke::new(1.0, pal.border));
    let mut clicked = None;
    for (i, icon) in icons.iter().enumerate() {
        let seg = Rect::from_min_size(
            rect.min + egui::vec2(seg_w * i as f32 + 2.0, 2.0),
            egui::vec2(seg_w - 4.0, rect.height() - 4.0),
        );
        if i == selected {
            ui.painter().rect_filled(seg, 6.0, pal.elevated);
            ui.painter()
                .rect_stroke(seg, 6.0, Stroke::new(1.0, pal.border));
        }
        let icon_rect =
            Rect::from_center_size(seg.center(), egui::vec2(ICON_MD, ICON_MD));
        icons::paint(
            ui.painter(),
            *icon,
            icon_rect,
            if i == selected { pal.text } else { pal.muted },
        );
        if resp.clicked() {
            if let Some(pos) = resp.interact_pointer_pos() {
                if seg.expand(2.0).contains(pos) {
                    clicked = Some(i);
                }
            }
        }
    }
    // Per-segment tooltip: words on hover, icons at rest.
    if let Some(pos) = resp.hover_pos() {
        let idx = (((pos.x - rect.left()) / seg_w) as usize).min(2);
        resp.clone().on_hover_text(tips[idx]);
    }
    clicked
}
