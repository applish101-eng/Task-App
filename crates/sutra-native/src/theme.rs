//! Sutra design system — one place for every colour and style rule.
//!
//! Remade 2026-12-16 on the taste-skill system (Leonxlnx/taste-skill),
//! translated from its web tokens to this native app:
//! - One system: one button pair, one card recipe, one radius family,
//!   one hairline, one type scale. No screen invents its own.
//! - The interface stays 90–95% neutral. Colour belongs to the work
//!   itself (event categories, task state) and to one accent — royal
//!   blue #4169E1, Sutra's own — used for the primary action, focus,
//!   links and small marks, never as large fills.
//! - Never violet or lavender anywhere in the design's own colours.
//! - Sentence case everywhere; labels are quiet text, never tracked
//!   capitals. Buttons are a verb and an object.
//! - Hover answers the pointer quietly: buttons step on hover and
//!   press on click, rows and cards lift by shadow, nothing tilts.
//!
//! Three appearances, one token set: Soft Light, Soft Dark, and
//! Liquid Glass (translucent panels over a painted backdrop; egui/glow
//! has no backdrop blur, so glass is approximated natively).

use eframe::egui::{self, Color32, Rounding, FontFamily, FontId, Stroke, TextStyle};

pub const ACCENT: Color32 = Color32::from_rgb(0x41, 0x69, 0xE1);
pub const ACCENT_STRONG: Color32 = Color32::from_rgb(0x2F, 0x55, 0xC4);
pub const ACCENT_PRESS: Color32 = Color32::from_rgb(0x27, 0x47, 0xA8);
pub const DANGER: Color32 = Color32::from_rgb(0xCB, 0x44, 0x44);

/// Radius family ("soft" in the taste system, tuned for app density):
/// controls 8, cards and panels 12, windows and frames 16.
pub const R_SM: f32 = 8.0;
pub const R_MD: f32 = 12.0;
pub const R_LG: f32 = 16.0;

/// Spacing scale — every margin, gap and padding comes from here.
pub const S1: f32 = 4.0;
pub const S2: f32 = 8.0;
pub const S3: f32 = 12.0;
pub const S4: f32 = 16.0;
pub const S5: f32 = 24.0;
pub const S6: f32 = 32.0;

/// Type scale: one size per kind of element, nothing under 11.5.
pub const T_LABEL: f32 = 12.5;
pub const T_SMALL: f32 = 12.0;
pub const T_BODY: f32 = 14.0;
pub const T_TITLE: f32 = 20.0;
pub const T_HEADING: f32 = 24.0;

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
    // Supporting tints for the work itself (event categories, task
    // state) — never chrome, and never violet.
    pub aqua: Color32,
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
            bg: Color32::from_rgb(0x16, 0x17, 0x1B),
            sidebar: Color32::from_rgb(0x1B, 0x1C, 0x21),
            workspace: Color32::from_rgb(0x1E, 0x1F, 0x24),
            surface: Color32::from_rgb(0x25, 0x26, 0x2D),
            elevated: Color32::from_rgb(0x2A, 0x2B, 0x33),
            text: Color32::from_rgb(0xF2, 0xF2, 0xF4),
            secondary: Color32::from_rgb(0xB4, 0xB7, 0xC0),
            muted: Color32::from_rgb(0x8B, 0x8E, 0x98),
            border: Color32::from_rgb(0x33, 0x34, 0x3C),
            accent: Color32::from_rgb(0x7E, 0x9B, 0xFF),
            accent_bg: Color32::from_rgb(0x26, 0x33, 0x57),
            hover: Color32::from_rgb(0x2C, 0x2D, 0x35),
            faint: Color32::from_rgb(0x21, 0x22, 0x28),
            aqua: rgba(0x3E, 0xAA, 0xA0, 22),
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
            text: Color32::from_rgb(0x1E, 0x21, 0x28),
            secondary: Color32::from_rgb(0x52, 0x57, 0x63),
            muted: Color32::from_rgb(0x7C, 0x81, 0x8D),
            border: rgba(0x8C, 0x9B, 0xBE, 105),
            accent: ACCENT,
            accent_bg: rgba(0xEA, 0xF0, 0xFF, 190),
            hover: rgba(0xFF, 0xFF, 0xFF, 110),
            faint: rgba(0xF4, 0xF4, 0xF6, 140),
            aqua: Color32::from_rgb(0xE0, 0xF2, 0xF0),
            mint: Color32::from_rgb(0xE4, 0xF5, 0xEE),
            peach: Color32::from_rgb(0xFF, 0xF0, 0xE6),
            yellow: Color32::from_rgb(0xFF, 0xF5, 0xD9),
            pink: Color32::from_rgb(0xFC, 0xEA, 0xF0),
            sky: Color32::from_rgb(0xE7, 0xF3, 0xFF),
            glass: true,
            dark: false,
        },
        Appearance::Light => Palette {
            // Neutral grounds, one warm near-black ink, hairlines at
            // roughly 12% of the ink. Colour is the work's, not the
            // chrome's.
            bg: Color32::from_rgb(0xF7, 0xF7, 0xF8),
            sidebar: Color32::from_rgb(0xF0, 0xF0, 0xF2),
            workspace: Color32::from_rgb(0xFC, 0xFC, 0xFD),
            surface: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            elevated: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            text: Color32::from_rgb(0x1E, 0x21, 0x28),
            secondary: Color32::from_rgb(0x55, 0x5A, 0x66),
            muted: Color32::from_rgb(0x84, 0x89, 0x94),
            border: Color32::from_rgb(0xE3, 0xE4, 0xE8),
            accent: ACCENT,
            accent_bg: Color32::from_rgb(0xEA, 0xF0, 0xFF),
            hover: Color32::from_rgb(0xEB, 0xEB, 0xEE),
            faint: Color32::from_rgb(0xF3, 0xF3, 0xF5),
            aqua: Color32::from_rgb(0xE0, 0xF2, 0xF0),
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
        rgba(0x3E, 0xAA, 0xA0, 120),
    );
    painter.circle_filled(
        egui::pos2(rect.right() - rect.width() * 0.30, rect.bottom() - rect.height() * 0.04),
        rect.width() * 0.20,
        rgba(0xE8, 0x9A, 0x5C, 96),
    );
}

const R: Rounding = Rounding::same(R_SM);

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
    v.window_rounding = Rounding::same(R_LG);
    v.menu_rounding = Rounding::same(R_MD);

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
    v.widgets.noninteractive.rounding = R;
    ctx.set_visuals(v);

    let mut style = (*ctx.style()).clone();
    style.text_styles = [
        (TextStyle::Heading, FontId::new(T_HEADING, FontFamily::Proportional)),
        (TextStyle::Body, FontId::new(T_BODY, FontFamily::Proportional)),
        (TextStyle::Button, FontId::new(13.5, FontFamily::Proportional)),
        (TextStyle::Small, FontId::new(T_SMALL, FontFamily::Proportional)),
        (TextStyle::Monospace, FontId::new(13.0, FontFamily::Monospace)),
    ]
    .into();
    style.spacing.item_spacing = egui::vec2(S2, S1 + 2.0);
    style.spacing.button_padding = egui::vec2(S4, S2);
    style.spacing.indent = S4;
    style.spacing.interact_size = egui::vec2(40.0, 32.0);
    ctx.set_style(style);
}
