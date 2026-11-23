//! Sutra design system — one place for every color, size and style rule.
//! Notion/Linear-inspired: flat, calm, neutral, one teal accent used sparingly.

use eframe::egui::{self, Color32, Rounding, FontFamily, FontId, Stroke, TextStyle};

pub const ACCENT: Color32 = Color32::from_rgb(0x0E, 0x7C, 0x6B);
pub const ACCENT_STRONG: Color32 = Color32::from_rgb(0x0B, 0x66, 0x58);
pub const DANGER: Color32 = Color32::from_rgb(0xC6, 0x28, 0x28);

#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: Color32,
    pub sidebar: Color32,
    pub surface: Color32,
    pub elevated: Color32,
    pub text: Color32,
    pub secondary: Color32,
    pub muted: Color32,
    pub border: Color32,
    pub accent: Color32,
    pub accent_bg: Color32,
    pub hover: Color32,
    pub faint: Color32,
}

pub fn palette(dark: bool) -> Palette {
    if dark {
        Palette {
            bg: Color32::from_rgb(0x19, 0x1A, 0x19),
            sidebar: Color32::from_rgb(0x20, 0x22, 0x20),
            surface: Color32::from_rgb(0x24, 0x26, 0x24),
            elevated: Color32::from_rgb(0x29, 0x2C, 0x29),
            text: Color32::from_rgb(0xEC, 0xEE, 0xEB),
            secondary: Color32::from_rgb(0xA4, 0xA8, 0xA3),
            muted: Color32::from_rgb(0x77, 0x7D, 0x77),
            border: Color32::from_rgb(0x34, 0x38, 0x34),
            accent: ACCENT,
            accent_bg: Color32::from_rgb(0x14, 0x33, 0x2D),
            hover: Color32::from_rgb(0x2B, 0x2E, 0x2B),
            faint: Color32::from_rgb(0x2E, 0x30, 0x2E),
        }
    } else {
        Palette {
            bg: Color32::from_rgb(0xF7, 0xF7, 0xF5),
            sidebar: Color32::from_rgb(0xF3, 0xF3, 0xF1),
            surface: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            elevated: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            text: Color32::from_rgb(0x25, 0x25, 0x25),
            secondary: Color32::from_rgb(0x77, 0x77, 0x77),
            muted: Color32::from_rgb(0x99, 0x99, 0x99),
            border: Color32::from_rgb(0xE8, 0xE8, 0xE5),
            accent: ACCENT,
            accent_bg: Color32::from_rgb(0xE7, 0xF2, 0xEF),
            hover: Color32::from_rgb(0xEB, 0xEB, 0xE8),
            faint: Color32::from_rgb(0xF1, 0xF1, 0xEF),
        }
    }
}

const R: Rounding = Rounding::same(6.0);
const R_SM: Rounding = Rounding::same(4.0);

pub fn apply(ctx: &egui::Context, dark: bool) {
    let p = palette(dark);
    let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.panel_fill = p.sidebar;
    v.window_fill = p.elevated;
    v.extreme_bg_color = p.surface;
    v.faint_bg_color = p.faint;
    v.override_text_color = Some(p.text);
    v.selection.bg_fill = p.accent;
    v.selection.stroke = Stroke::new(1.0, Color32::WHITE);
    v.hyperlink_color = p.accent;
    v.window_stroke = Stroke::new(1.0, p.border);
    v.window_rounding = Rounding::same(8.0);
    v.menu_rounding = Rounding::same(8.0);

    // Inactive widgets: flat surface, hairline border.
    v.widgets.inactive.bg_fill = p.surface;
    v.widgets.inactive.weak_bg_fill = p.surface;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, p.border);
    v.widgets.inactive.rounding = R;
    v.widgets.inactive.fg_stroke = Stroke::new(1.5, p.secondary);
    // Hover: gentle lift via hover background.
    v.widgets.hovered.bg_fill = p.hover;
    v.widgets.hovered.weak_bg_fill = p.hover;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, p.border);
    v.widgets.hovered.rounding = R;
    v.widgets.hovered.fg_stroke = Stroke::new(1.5, p.text);
    // Active/pressed: accent-tinted.
    v.widgets.active.bg_fill = p.accent_bg;
    v.widgets.active.weak_bg_fill = p.accent_bg;
    v.widgets.active.bg_stroke = Stroke::new(1.0, p.accent);
    v.widgets.active.rounding = R;
    v.widgets.active.fg_stroke = Stroke::new(1.5, p.accent);
    // Open menus/popups.
    v.widgets.open.bg_fill = p.hover;
    v.widgets.open.weak_bg_fill = p.hover;
    v.widgets.open.rounding = R;
    v.widgets.noninteractive.rounding = R_SM;
    ctx.set_visuals(v);

    let mut style = (*ctx.style()).clone();
    style.text_styles = [
        (TextStyle::Heading, FontId::new(24.0, FontFamily::Proportional)),
        (TextStyle::Body, FontId::new(14.0, FontFamily::Proportional)),
        (TextStyle::Button, FontId::new(13.5, FontFamily::Proportional)),
        (TextStyle::Small, FontId::new(11.5, FontFamily::Proportional)),
        (TextStyle::Monospace, FontId::new(13.0, FontFamily::Monospace)),
    ]
    .into();
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 5.0);
    style.spacing.indent = 14.0;
    style.spacing.interact_size = egui::vec2(40.0, 28.0);
    ctx.set_style(style);
}
