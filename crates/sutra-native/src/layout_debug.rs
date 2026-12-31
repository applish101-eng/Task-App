//! Hidden layout debug view (spacing prompt §5): Ctrl+Shift+D
//! outlines the boxes the Folders screen and the right column
//! record while they draw, with their padding/gaps in pixels.
//! Off by default, never persisted; SUTRA_LAYOUT_DEBUG=1 starts
//! it on for screenshot QA. Recording is a no-op while off, so
//! the normal frame pays one temp-data lookup per box.
//!
//! Screens call `record(ctx, label, rect)` (label carries the
//! measured spacing, e.g. "card 140h pad 12 gap 12") or
//! `outline(ctx, rect)` for repeated boxes that need no label.
//! `paint` runs once at the end of the frame, on the foreground
//! layer, so outlines sit over the finished UI.

use eframe::egui::{self, Color32, Rect, Stroke};

use crate::tokens;

#[derive(Clone)]
struct DebugBox {
    label: String,
    rect: Rect,
}

fn enabled_id() -> egui::Id {
    egui::Id::new("lifeos_layout_debug_on")
}

fn boxes_id() -> egui::Id {
    egui::Id::new("lifeos_layout_debug_boxes")
}

pub fn enabled(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(enabled_id()))
        .unwrap_or_else(|| std::env::var("SUTRA_LAYOUT_DEBUG").as_deref() == Ok("1"))
}

pub fn toggle(ctx: &egui::Context) {
    let on = !enabled(ctx);
    ctx.data_mut(|d| d.insert_temp(enabled_id(), on));
    ctx.request_repaint();
}

/// Record one labelled box for this frame.
pub fn record(ctx: &egui::Context, label: impl Into<String>, rect: Rect) {
    if !enabled(ctx) || !rect.is_finite() {
        return;
    }
    ctx.data_mut(|d| {
        let boxes = d.get_temp_mut_or_default::<Vec<DebugBox>>(boxes_id());
        boxes.push(DebugBox {
            label: label.into(),
            rect,
        });
    });
}

/// Record an unlabelled outline (repeated cards/rows/cells).
pub fn outline(ctx: &egui::Context, rect: Rect) {
    record(ctx, String::new(), rect);
}

/// Paint every recorded box and clear the list for next frame.
/// Colours cycle through warm marks only (no blue — waa's eyes);
/// labels sit on a dark chip at the box's top-left, clamped
/// inside the screen.
pub fn paint(ctx: &egui::Context) {
    if !enabled(ctx) {
        return;
    }
    let boxes: Vec<DebugBox> = ctx.data_mut(|d| {
        let boxes = d.get_temp_mut_or_default::<Vec<DebugBox>>(boxes_id());
        std::mem::take(boxes)
    });
    if boxes.is_empty() {
        return;
    }
    let palette = [
        tokens::color::CLAY,
        tokens::color::WARM_GOLD,
        tokens::color::WARM_SAGE,
        tokens::color::WARM_ROSE,
    ];
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::new("lifeos_layout_debug_paint"),
    ));
    let screen = ctx.screen_rect();
    for (i, b) in boxes.iter().enumerate() {
        let color = palette[i % palette.len()];
        painter.rect_stroke(b.rect, 0.0, Stroke::new(1.0, color));
        if b.label.is_empty() {
            continue;
        }
        let font = egui::FontId::monospace(10.0);
        let galley = ctx.fonts(|f| f.layout_no_wrap(b.label.clone(), font, Color32::WHITE));
        let size = galley.size() + egui::vec2(6.0, 4.0);
        let mut pos = egui::pos2(b.rect.left(), b.rect.top() - size.y);
        if pos.y < screen.top() {
            pos.y = b.rect.top() + 1.0;
        }
        pos.x = pos.x.clamp(screen.left(), (screen.right() - size.x).max(screen.left()));
        let chip = Rect::from_min_size(pos, size);
        painter.rect_filled(chip, 2.0, Color32::from_rgba_unmultiplied(20, 20, 19, 225));
        painter.rect_stroke(chip, 2.0, Stroke::new(1.0, color));
        painter.galley(chip.min + egui::vec2(3.0, 2.0), galley, Color32::WHITE);
    }
    // Keep painting while on: boxes are recorded every frame,
    // and a static screen would otherwise stop repainting.
    ctx.request_repaint();
}
