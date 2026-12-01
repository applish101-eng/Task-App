//! Sutra design system — one place for every colour and style rule.
//!
//! Three appearances, one token set (see docs/ARCHITECTURE.md):
//! - Soft Light / Soft Dark: calm surfaces, royal-blue accent (#4169E1),
//!   pastel supporting tints used sparingly for status and priority.
//! - Liquid Glass: a separate appearance inspired by Apple's glass
//!   surfaces. egui/glow has no backdrop blur, so glass is approximated
//!   natively: a soft gradient backdrop is painted behind the window and
//!   the panels use translucent fills with bright edge strokes, which
//!   reads as frosted glass without any expensive rendering.

use eframe::egui::{self, Color32, Rounding, FontFamily, FontId, Stroke, TextStyle};

pub const ACCENT: Color32 = Color32::from_rgb(0x41, 0x69, 0xE1);
pub const ACCENT_STRONG: Color32 = Color32::from_rgb(0x2F, 0x55, 0xC4);
pub const DANGER: Color32 = Color32::from_rgb(0xCB, 0x44, 0x44);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Appearance {
    Light,
    Dark,
    Glass,
}

impl Appearance {
    pub fn name(&self) -> &'static str {
        match self {
            Appearance::Light => "Soft Light",
            Appearance::Dark => "Soft Dark",
            Appearance::Glass => "Liquid Glass",
        }
    }
    pub fn is_dark(&self) -> bool {
        matches!(self, Appearance::Dark)
    }
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: Color32,
    pub sidebar: Color32,
    pub workspace: Color32,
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
    // Pastel supporting tints (status / priority / column identity).
    pub lavender: Color32,
    pub mint: Color32,
    pub peach: Color32,
    pub yellow: Color32,
    pub pink: Color32,
    pub sky: Color32,
    pub glass: bool,
    pub dark: bool,
}

fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

pub fn palette_for(appearance: Appearance) -> Palette {
    match appearance {
        Appearance::Dark => Palette {
            bg: Color32::from_rgb(0x17, 0x1A, 0x23),
            sidebar: Color32::from_rgb(0x1D, 0x22, 0x30),
            workspace: Color32::from_rgb(0x20, 0x26, 0x36),
            surface: Color32::from_rgb(0x26, 0x2D, 0x3E),
            elevated: Color32::from_rgb(0x2B, 0x33, 0x45),
            text: Color32::from_rgb(0xF0, 0xF2, 0xF8),
            secondary: Color32::from_rgb(0xA6, 0xAE, 0xC0),
            muted: Color32::from_rgb(0x7D, 0x87, 0x9B),
            border: Color32::from_rgb(0x34, 0x3D, 0x51),
            accent: Color32::from_rgb(0x78, 0x95, 0xFF),
            accent_bg: Color32::from_rgb(0x29, 0x39, 0x5F),
            hover: Color32::from_rgb(0x2E, 0x38, 0x50),
            faint: Color32::from_rgb(0x22, 0x29, 0x39),
            lavender: rgba(0x8B, 0x7C, 0xE8, 24),
            mint: rgba(0x3E, 0xB5, 0x8F, 22),
            peach: rgba(0xE8, 0x9A, 0x5C, 23),
            yellow: rgba(0xE3, 0xC1, 0x4F, 21),
            pink: rgba(0xE8, 0x7C, 0x9E, 23),
            sky: rgba(0x5C, 0xA8, 0xE8, 24),
            glass: false,
            dark: true,
        },
        Appearance::Glass => Palette {
            // Translucent surfaces over the painted backdrop (see
            // paint_glass_backdrop). Text and accent match Soft Light.
            bg: Color32::TRANSPARENT,
            sidebar: rgba(0xFF, 0xFF, 0xFF, 100),
            workspace: rgba(0xFF, 0xFF, 0xFF, 52),
            surface: rgba(0xFF, 0xFF, 0xFF, 150),
            elevated: rgba(0xFF, 0xFF, 0xFF, 226),
            text: Color32::from_rgb(0x25, 0x2B, 0x3A),
            secondary: Color32::from_rgb(0x5D, 0x67, 0x7E),
            muted: Color32::from_rgb(0x84, 0x8E, 0xA3),
            border: rgba(0x8C, 0x9B, 0xBE, 105),
            accent: ACCENT,
            accent_bg: rgba(0xEA, 0xF0, 0xFF, 190),
            hover: rgba(0xFF, 0xFF, 0xFF, 110),
            faint: rgba(0xF3, 0xF5, 0xFA, 140),
            lavender: Color32::from_rgb(0xEE, 0xE9, 0xFF),
            mint: Color32::from_rgb(0xE4, 0xF5, 0xEE),
            peach: Color32::from_rgb(0xFF, 0xF0, 0xE6),
            yellow: Color32::from_rgb(0xFF, 0xF5, 0xD9),
            pink: Color32::from_rgb(0xFC, 0xEA, 0xF0),
            sky: Color32::from_rgb(0xE7, 0xF3, 0xFF),
            glass: true,
            dark: false,
        },
        Appearance::Light => Palette {
            bg: Color32::from_rgb(0xF6, 0xF7, 0xFB),
            sidebar: Color32::from_rgb(0xF0, 0xF2, 0xF8),
            workspace: Color32::from_rgb(0xFA, 0xFB, 0xFE),
            surface: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            elevated: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            text: Color32::from_rgb(0x25, 0x2B, 0x3A),
            secondary: Color32::from_rgb(0x73, 0x7C, 0x90),
            muted: Color32::from_rgb(0x9A, 0xA2, 0xB2),
            border: Color32::from_rgb(0xE6, 0xE9, 0xF1),
            accent: ACCENT,
            accent_bg: Color32::from_rgb(0xEA, 0xF0, 0xFF),
            hover: Color32::from_rgb(0xED, 0xF0, 0xF8),
            faint: Color32::from_rgb(0xF3, 0xF5, 0xFA),
            lavender: Color32::from_rgb(0xEE, 0xE9, 0xFF),
            mint: Color32::from_rgb(0xE4, 0xF5, 0xEE),
            peach: Color32::from_rgb(0xFF, 0xF0, 0xE6),
            yellow: Color32::from_rgb(0xFF, 0xF5, 0xD9),
            pink: Color32::from_rgb(0xFC, 0xEA, 0xF0),
            sky: Color32::from_rgb(0xE7, 0xF3, 0xFF),
            glass: false,
            dark: false,
        },
    }
}

/// Backwards-compatible helper (older call sites): light/dark only.
pub fn palette(dark: bool) -> Palette {
    palette_for(if dark { Appearance::Dark } else { Appearance::Light })
}

/// The appearance most recently applied to this context (set by
/// `apply`). Lets deeply-nested widgets (e.g. the calendar) pick the
/// right palette without threading state through every signature.
pub fn appearance_of(ctx: &egui::Context) -> Appearance {
    ctx.data(|d| {
        d.get_temp::<Appearance>(egui::Id::new("sutra_appearance"))
            .unwrap_or(Appearance::Light)
    })
}

/// Paint the Liquid Glass backdrop: a soft vertical gradient with a few
/// large translucent colour fields. Drawn on the background layer, so
/// the translucent panels above it read as frosted glass. A handful of
/// shapes per frame — no measurable cost.
fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let mix = |x: u8, y: u8| -> u8 { (x as f32 + (y as f32 - x as f32) * t).round() as u8 };
    Color32::from_rgb(mix(a.r(), b.r()), mix(a.g(), b.g()), mix(a.b(), b.b()))
}

pub fn paint_glass_backdrop(ctx: &egui::Context) {
    let rect = ctx.screen_rect();
    let painter = ctx.layer_painter(egui::LayerId::background());
    // Vertical gradient as horizontal bands of solid colour (plain
    // shapes render identically everywhere; a textured mesh does not).
    let top = Color32::from_rgb(0x93, 0xBC, 0xFF);
    let mid = Color32::from_rgb(0xD8, 0xE4, 0xF8);
    let bottom = Color32::from_rgb(0xA3, 0xDA, 0xBC);
    let bands = 48;
    for i in 0..bands {
        let t0 = i as f32 / bands as f32;
        let t1 = (i + 1) as f32 / bands as f32;
        let color = if t0 < 0.5 {
            lerp_color(top, mid, t0 * 2.0)
        } else {
            lerp_color(mid, bottom, (t0 - 0.5) * 2.0)
        };
        let band = egui::Rect::from_min_max(
            egui::pos2(rect.left(), rect.top() + rect.height() * t0),
            egui::pos2(rect.right(), rect.top() + rect.height() * t1 + 1.0),
        );
        painter.rect_filled(band, 0.0, color);
    }
    // Soft colour fields the "glass" refracts.
    painter.circle_filled(
        egui::pos2(rect.right() - rect.width() * 0.16, rect.top() + rect.height() * 0.12),
        rect.width() * 0.30,
        rgba(0x41, 0x69, 0xE1, 110),
    );
    painter.circle_filled(
        egui::pos2(rect.left() + rect.width() * 0.10, rect.bottom() - rect.height() * 0.10),
        rect.width() * 0.26,
        rgba(0x8B, 0x7C, 0xE8, 120),
    );
    painter.circle_filled(
        egui::pos2(rect.right() - rect.width() * 0.30, rect.bottom() - rect.height() * 0.04),
        rect.width() * 0.20,
        rgba(0xE8, 0x9A, 0x5C, 96),
    );
}

const R: Rounding = Rounding::same(6.0);
const R_SM: Rounding = Rounding::same(4.0);

pub fn apply(ctx: &egui::Context, appearance: Appearance) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("sutra_appearance"), appearance));
    let p = palette_for(appearance);
    let dark = appearance.is_dark();
    let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.panel_fill = if p.glass { Color32::TRANSPARENT } else { p.bg };
    v.window_fill = p.elevated;
    // egui's ScrollArea paints extreme_bg_color behind its content: in
    // glass mode that must stay translucent or every scroll region
    // turns opaque white.
    v.extreme_bg_color = if p.glass {
        rgba(0xFF, 0xFF, 0xFF, 110)
    } else {
        p.surface
    };
    v.faint_bg_color = p.faint;
    v.override_text_color = Some(p.text);
    v.selection.bg_fill = p.accent;
    v.selection.stroke = Stroke::new(1.0, Color32::WHITE);
    v.hyperlink_color = p.accent;
    v.window_stroke = Stroke::new(1.0, p.border);
    v.window_rounding = Rounding::same(10.0);
    v.menu_rounding = Rounding::same(10.0);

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
