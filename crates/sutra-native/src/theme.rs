//! Sutra design system: one accent, calm neutrals, real light/dark themes.

use eframe::egui::{self, Color32};

pub const ACCENT: Color32 = Color32::from_rgb(0x0E, 0x7C, 0x6B);
pub const ACCENT_DIM: Color32 = Color32::from_rgb(0x0A, 0x5C, 0x50);

pub fn apply(ctx: &egui::Context, dark: bool) {
    let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    if dark {
        v.panel_fill = Color32::from_rgb(0x19, 0x19, 0x19);
        v.window_fill = Color32::from_rgb(0x20, 0x20, 0x20);
        v.extreme_bg_color = Color32::from_rgb(0x14, 0x14, 0x14);
        v.faint_bg_color = Color32::from_rgb(0x24, 0x24, 0x24);
        v.override_text_color = Some(Color32::from_rgb(0xEC, 0xEC, 0xEC));
    } else {
        v.panel_fill = Color32::from_rgb(0xF7, 0xF7, 0xF5);
        v.window_fill = Color32::from_rgb(0xFF, 0xFF, 0xFF);
        v.extreme_bg_color = Color32::from_rgb(0xFF, 0xFF, 0xFF);
        v.faint_bg_color = Color32::from_rgb(0xEF, 0xEF, 0xED);
        v.override_text_color = Some(Color32::from_rgb(0x1F, 0x1F, 0x1F));
    }
    v.selection.bg_fill = ACCENT;
    v.selection.stroke.color = Color32::WHITE;
    v.hyperlink_color = ACCENT;
    v.widgets.active.bg_fill = ACCENT;
    v.widgets.hovered.bg_fill = if dark {
        Color32::from_rgb(0x2C, 0x2C, 0x2C)
    } else {
        Color32::from_rgb(0xEA, 0xEA, 0xE7)
    };
    ctx.set_visuals(v);
}
