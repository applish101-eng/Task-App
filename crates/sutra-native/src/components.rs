//! Reusable visual components built on the theme tokens. Every screen uses
//! these — no screen invents its own button, row or tab styling.

use eframe::egui::{self, Align2, Color32, FontId, Rect, Response, RichText, Sense, Stroke, Ui};

use crate::icons::{self, Icon};
use crate::theme::{Palette, ACCENT};

pub fn section_label(ui: &mut Ui, pal: &Palette, text: &str) {
    ui.label(
        RichText::new(text.to_uppercase())
            .size(11.0)
            .color(pal.muted)
            .strong(),
    );
    ui.add_space(2.0);
}

fn paint_row_bg(ui: &Ui, rect: Rect, pal: &Palette, active: bool, hovered: bool) {
    let fill = if active {
        pal.accent_bg
    } else if hovered {
        pal.hover
    } else {
        Color32::TRANSPARENT
    };
    if fill != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, 6.0, fill);
    }
}

/// Full-width navigation row: icon + label, 28 px, subtle active/hover.
pub fn nav_row(ui: &mut Ui, pal: &Palette, icon: Icon, label: &str, active: bool) -> Response {
    let (rect, resp) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 28.0), Sense::click());
    paint_row_bg(ui, rect, pal, active, resp.hovered());
    let p = ui.painter();
    let icon_rect = Rect::from_min_size(rect.min + egui::vec2(7.0, 6.0), egui::vec2(16.0, 16.0));
    icons::paint(p, icon, icon_rect, if active { pal.accent } else { pal.secondary });
    let text_color = if active { pal.text } else { pal.secondary };
    p.text(
        rect.min + egui::vec2(30.0, 14.0),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.5),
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
    let icon_rect = Rect::from_min_size(rect.min + egui::vec2(7.0, 6.0), egui::vec2(16.0, 16.0));
    icons::paint(p, Icon::Plus, icon_rect, pal.secondary);
    p.text(
        rect.min + egui::vec2(30.0, 14.0),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.0),
        pal.secondary,
    );
    resp
}

/// Small square icon button with hover background.
pub fn icon_button(ui: &mut Ui, pal: &Palette, icon: Icon, tooltip: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(28.0, 28.0), Sense::click());
    paint_row_bg(ui, rect, pal, false, resp.hovered());
    let icon_rect = Rect::from_center_size(rect.center(), egui::vec2(16.0, 16.0));
    icons::paint(ui.painter(), icon, icon_rect, pal.secondary);
    resp.on_hover_text(tooltip)
}

pub fn primary_button(ui: &mut Ui, label: &str) -> Response {
    ui.add(
        egui::Button::new(RichText::new(label).color(Color32::WHITE))
            .fill(ACCENT)
            .stroke(Stroke::NONE)
            .rounding(6.0),
    )
}

pub fn secondary_button(ui: &mut Ui, pal: &Palette, label: &str) -> Response {
    ui.add(
        egui::Button::new(label)
            .fill(pal.surface)
            .stroke(Stroke::new(1.0, pal.border))
            .rounding(6.0),
    )
}

pub enum TabClick {
    None,
    Activate,
    Close,
}

/// Centre tab (Linear-style): quiet text tab; the active tab gets
/// full-strength text and a 2 px accent underline on the tab bar's edge.
pub fn tab(ui: &mut Ui, pal: &Palette, title: &str, active: bool, closable: bool) -> TabClick {
    let font = FontId::proportional(13.0);
    let text_w = ui
        .fonts(|f| f.layout_no_wrap(title.to_string(), font.clone(), pal.text))
        .size()
        .x;
    let close_w = if closable { 20.0 } else { 8.0 };
    let w = text_w + 16.0 + close_w;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 32.0), Sense::click());
    if !active && resp.hovered() {
        ui.painter().rect_filled(rect.shrink2(egui::vec2(0.0, 3.0)), 6.0, pal.hover);
    }
    if active {
        let bar = Rect::from_min_size(
            egui::pos2(rect.left() + 2.0, rect.bottom() - 2.0),
            egui::vec2(rect.width() - 4.0, 2.0),
        );
        ui.painter().rect_filled(bar, 1.0, pal.accent);
    }
    let p = ui.painter();
    p.text(
        rect.min + egui::vec2(10.0, 16.0),
        Align2::LEFT_CENTER,
        title,
        font,
        if active { pal.text } else { pal.secondary },
    );
    let mut out = TabClick::None;
    if resp.clicked() {
        out = TabClick::Activate;
    }
    if closable && (active || resp.hovered()) {
        let x_rect = Rect::from_min_size(
            rect.right_top() + egui::vec2(-19.0, 8.0),
            egui::vec2(16.0, 16.0),
        );
        icons::paint(p, Icon::X, x_rect, pal.muted);
        if resp.clicked() {
            if let Some(pos) = resp.interact_pointer_pos() {
                if x_rect.contains(pos) {
                    out = TabClick::Close;
                }
            }
        }
    }
    out
}

/// Task row: native checkbox + painted title/meta, hover background, 34 px.
pub fn task_row(
    ui: &mut Ui,
    pal: &Palette,
    title: &str,
    done: bool,
    meta: Option<&str>,
) -> Option<bool> {
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 34.0), Sense::hover());
    if ui.rect_contains_pointer(rect) {
        ui.painter().rect_filled(rect, 6.0, pal.hover);
    }
    let cb_rect = Rect::from_min_size(rect.min + egui::vec2(6.0, 7.0), egui::vec2(20.0, 20.0));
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
            font_id: FontId::proportional(13.5),
            color: title_color,
            strikethrough: if done {
                Stroke::new(1.0, pal.muted)
            } else {
                Stroke::NONE
            },
            ..Default::default()
        },
    );
    job.wrap.max_width = (rect.width() - 150.0).max(40.0);
    job.wrap.max_rows = 1;
    let galley = ui.fonts(|f| f.layout_job(job));
    ui.painter()
        .galley(rect.min + egui::vec2(30.0, 8.0), galley, title_color);
    if let Some(m) = meta {
        ui.painter().text(
            rect.right_top() + egui::vec2(-8.0, 17.0),
            Align2::RIGHT_CENTER,
            m,
            FontId::proportional(11.5),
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
    let (rect, resp) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 24.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, 6.0, pal.hover);
    }
    let chev = Rect::from_min_size(rect.min + egui::vec2(0.0, 5.0), egui::vec2(14.0, 14.0));
    icons::chevron(ui.painter(), chev, pal.muted, *open);
    ui.painter().text(
        rect.min + egui::vec2(18.0, 12.0),
        Align2::LEFT_CENTER,
        title,
        FontId::proportional(13.0),
        pal.text,
    );
    if resp.clicked() {
        *open = !*open;
    }
    if *open {
        ui.add_space(4.0);
        body(ui);
    }
    ui.add_space(10.0);
    let y = ui.cursor().top();
    let r = ui.max_rect();
    ui.painter().hline(r.left()..=r.right(), y, Stroke::new(1.0, pal.border));
    ui.add_space(10.0);
}

/// Segmented control: equal segments on a faint track; the selected segment
/// is an elevated pill. Returns the clicked index.
pub fn segmented(ui: &mut Ui, pal: &Palette, labels: &[&str], selected: usize) -> Option<usize> {
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), 28.0),
        Sense::click(),
    );
    ui.painter().rect_filled(rect, 6.0, pal.faint);
    let seg_w = rect.width() / labels.len() as f32;
    let mut clicked = None;
    for (i, label) in labels.iter().enumerate() {
        let seg = Rect::from_min_size(
            rect.min + egui::vec2(seg_w * i as f32 + 2.0, 2.0),
            egui::vec2(seg_w - 4.0, rect.height() - 4.0),
        );
        if i == selected {
            ui.painter().rect_filled(seg, 5.0, pal.elevated);
            ui.painter().rect_stroke(seg, 5.0, Stroke::new(1.0, pal.border));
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
