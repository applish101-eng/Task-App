//! LifeOS design system — one place for every colour and style rule.
//!
//! Restyled 2026-12-25 on the Claude desktop design language:
//! - Warm grey ladder everywhere (yellow-brown lean), zero blue-grey
//!   and zero royal blue anywhere in the UI.
//! - One action colour: clay #d97757 — primary punctuation, links,
//!   focus ring, selection, today marker, small marks. Never large
//!   fills. Primary buttons are cream on dark, ink on light (the
//!   Claude pattern), so clay stays punctuation.
//! - Dark is the home appearance: canvas #1f1f1e, raised #2c2c2a,
//!   recessed wells #171716, cream text, warm hairlines. Light is
//!   ivory/cream/parchment with ink text. Glass is warm ivory
//!   translucent over a painted warm backdrop (egui/glow has no
//!   backdrop blur, so glass is approximated natively).
//! - Sentence case everywhere; labels are quiet text, never tracked
//!   capitals. Buttons are a verb and an object.
//! - Hover answers the pointer quietly: buttons step on hover and
//!   press on click, rows lift by tone, nothing tilts.

use eframe::egui::{self, Color32, FontFamily, FontId, Rounding, Stroke, TextStyle};

/// Clay — the only action colour in the app.
pub const ACCENT: Color32 = Color32::from_rgb(0xD9, 0x77, 0x57);
pub const ACCENT_STRONG: Color32 = Color32::from_rgb(0xC6, 0x61, 0x3F);
pub const ACCENT_PRESS: Color32 = Color32::from_rgb(0xB5, 0x56, 0x3A);
/// Muted warm danger (deeper red-clay, distinct from the accent).
pub const DANGER: Color32 = Color32::from_rgb(0xC9, 0x55, 0x3E);
/// Cream — text on clay fills (never pure white).
pub const CREAM: Color32 = Color32::from_rgb(0xF8, 0xF8, 0xF6);
/// Ink — light-theme primary fill and text.
pub const INK: Color32 = Color32::from_rgb(0x14, 0x14, 0x13);

/// Radius family: controls 8, cards and panels 12.
pub const R_SM: f32 = 8.0;
pub const R_MD: f32 = 12.0;
pub const R_LG: f32 = 12.0;

/// Spacing scale — every margin, gap and padding comes from here.
pub const S1: f32 = 4.0;
pub const S2: f32 = 8.0;
pub const S3: f32 = 12.0;
pub const S4: f32 = 16.0;
pub const S5: f32 = 24.0;
pub const S6: f32 = 32.0;

/// Type scale: one size per kind of element, nothing under 11.5.
pub const T_LABEL: f32 = 12.0;
pub const T_SMALL: f32 = 11.5;
pub const T_BODY: f32 = 13.0;
pub const T_TITLE: f32 = 18.0;
pub const T_HEADING: f32 = 22.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Appearance {
    Light,
    Dark,
    Glass,
}

impl Appearance {
    pub fn name(&self) -> &'static str {
        match self {
            Appearance::Light => "Light",
            Appearance::Dark => "Dark",
            Appearance::Glass => "Glass",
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
    /// Recessed well (code blocks, inset areas).
    pub well: Color32,
    pub text: Color32,
    pub secondary: Color32,
    pub muted: Color32,
    pub border: Color32,
    pub accent: Color32,
    /// Selected-row fill: raised warm tone, never a colour tint.
    pub accent_bg: Color32,
    pub hover: Color32,
    pub faint: Color32,
    /// Primary button: cream on dark, ink on light (Claude pattern).
    pub primary: Color32,
    pub primary_hover: Color32,
    pub primary_press: Color32,
    pub on_primary: Color32,
    // Supporting tints for the work itself (event categories, task
    // state) — warm muted set, never chrome, never blue.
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
            // Claude dark: warm near-black canvas, raised warm grey
            // surfaces, cream text, warm hairlines.
            bg: Color32::from_rgb(0x1F, 0x1F, 0x1E),
            sidebar: Color32::from_rgb(0x1F, 0x1F, 0x1E),
            workspace: Color32::from_rgb(0x1F, 0x1F, 0x1E),
            surface: Color32::from_rgb(0x2C, 0x2C, 0x2A),
            elevated: Color32::from_rgb(0x2C, 0x2C, 0x2A),
            well: Color32::from_rgb(0x17, 0x17, 0x16),
            text: CREAM,
            secondary: Color32::from_rgb(0xB0, 0xAE, 0xA5),
            muted: Color32::from_rgb(0x87, 0x86, 0x7F),
            border: Color32::from_rgb(0x3B, 0x3B, 0x38), // barely-there warm grey (opaque: alpha borders render bright via glow)
            accent: ACCENT,
            accent_bg: Color32::from_rgb(0x30, 0x30, 0x2E),
            hover: Color32::from_rgb(0x29, 0x29, 0x27),
            faint: Color32::from_rgb(0x24, 0x24, 0x23),
            primary: CREAM,
            primary_hover: Color32::from_rgb(0xE8, 0xE6, 0xDC),
            primary_press: Color32::from_rgb(0xD8, 0xD5, 0xC8),
            on_primary: Color32::from_rgb(0x1F, 0x1F, 0x1E),
            aqua: rgba(0x62, 0x99, 0x87, 30),   // mineral
            mint: rgba(0x78, 0x8C, 0x5D, 30),   // olive
            peach: rgba(0xEB, 0xC9, 0xB7, 26),  // peach
            yellow: rgba(0xE3, 0xDA, 0xCC, 24), // oat
            pink: rgba(0xD9, 0x77, 0x57, 30),   // clay tint
            sky: rgba(0xCB, 0xCA, 0xDB, 24),    // heather
            glass: false,
            dark: true,
        },
        Appearance::Glass => Palette {
            // Warm ivory translucent surfaces over the painted warm
            // backdrop (see paint_glass_backdrop). Text matches Light.
            bg: Color32::TRANSPARENT,
            sidebar: rgba(0xF5, 0xF4, 0xED, 120),
            workspace: rgba(0xFA, 0xF9, 0xF5, 64),
            surface: rgba(0xFF, 0xFE, 0xFA, 160),
            elevated: rgba(0xFF, 0xFE, 0xFA, 232),
            well: rgba(0xF0, 0xEE, 0xE6, 170),
            text: INK,
            secondary: Color32::from_rgb(0x5E, 0x5D, 0x59),
            muted: Color32::from_rgb(0x87, 0x86, 0x7F),
            border: rgba(0x3D, 0x39, 0x29, 28),
            accent: ACCENT_STRONG,
            accent_bg: rgba(0xE8, 0xE6, 0xDC, 210),
            hover: rgba(0xFF, 0xFE, 0xFA, 120),
            faint: rgba(0xF0, 0xEE, 0xE6, 150),
            primary: INK,
            primary_hover: Color32::from_rgb(0x2C, 0x2C, 0x2A),
            primary_press: Color32::from_rgb(0x00, 0x00, 0x00),
            on_primary: Color32::from_rgb(0xFA, 0xF9, 0xF5),
            aqua: Color32::from_rgb(0xE2, 0xEC, 0xE7),
            mint: Color32::from_rgb(0xE9, 0xED, 0xDD),
            peach: Color32::from_rgb(0xF7, 0xE8, 0xDD),
            yellow: Color32::from_rgb(0xF3, 0xEC, 0xDD),
            pink: Color32::from_rgb(0xF9, 0xE6, 0xDC),
            sky: Color32::from_rgb(0xE9, 0xE8, 0xF0),
            glass: true,
            dark: false,
        },
        Appearance::Light => Palette {
            // Claude light: ivory canvas, cream sidebar, parchment
            // wells, ink text, clay punctuation.
            bg: Color32::from_rgb(0xFA, 0xF9, 0xF5),
            sidebar: Color32::from_rgb(0xF5, 0xF4, 0xED),
            workspace: Color32::from_rgb(0xFA, 0xF9, 0xF5),
            surface: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            elevated: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            well: Color32::from_rgb(0xF0, 0xEE, 0xE6),
            text: INK,
            secondary: Color32::from_rgb(0x5E, 0x5D, 0x59),
            muted: Color32::from_rgb(0x87, 0x86, 0x7F),
            border: Color32::from_rgb(0xE4, 0xE2, 0xD9),
            // Deeper clay on ivory for link/accent readability.
            accent: ACCENT_STRONG,
            accent_bg: Color32::from_rgb(0xE8, 0xE6, 0xDC),
            hover: Color32::from_rgb(0xF0, 0xEE, 0xE6),
            faint: Color32::from_rgb(0xF0, 0xEE, 0xE6),
            primary: INK,
            primary_hover: Color32::from_rgb(0x2C, 0x2C, 0x2A),
            primary_press: Color32::from_rgb(0x00, 0x00, 0x00),
            on_primary: Color32::from_rgb(0xFA, 0xF9, 0xF5),
            aqua: Color32::from_rgb(0xE2, 0xEC, 0xE7),   // cactus tint
            mint: Color32::from_rgb(0xE9, 0xED, 0xDD),   // olive tint
            peach: Color32::from_rgb(0xF7, 0xE8, 0xDD),  // peach tint
            yellow: Color32::from_rgb(0xF3, 0xEC, 0xDD), // oat tint
            pink: Color32::from_rgb(0xF9, 0xE6, 0xDC),   // clay tint
            sky: Color32::from_rgb(0xE9, 0xE8, 0xF0),    // heather tint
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
            .unwrap_or(Appearance::Dark)
    })
}

/// Paint the Glass backdrop: a soft warm vertical gradient with a few
/// large translucent warm fields. Drawn on the background layer, so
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
    let top = Color32::from_rgb(0xE8, 0xE6, 0xDC); // oat
    let mid = Color32::from_rgb(0xF5, 0xF4, 0xED); // cream
    let bottom = Color32::from_rgb(0xEB, 0xC9, 0xB7); // peach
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
    // Soft warm fields the "glass" refracts.
    painter.circle_filled(
        egui::pos2(rect.right() - rect.width() * 0.16, rect.top() + rect.height() * 0.12),
        rect.width() * 0.30,
        rgba(0xD9, 0x77, 0x57, 80), // clay
    );
    painter.circle_filled(
        egui::pos2(rect.left() + rect.width() * 0.10, rect.bottom() - rect.height() * 0.10),
        rect.width() * 0.26,
        rgba(0x62, 0x99, 0x87, 90), // mineral
    );
    painter.circle_filled(
        egui::pos2(rect.right() - rect.width() * 0.30, rect.bottom() - rect.height() * 0.04),
        rect.width() * 0.20,
        rgba(0xEB, 0xC9, 0xB7, 110), // peach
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
        rgba(0xFA, 0xF9, 0xF5, 110)
    } else {
        p.surface
    };
    v.faint_bg_color = p.faint;
    v.override_text_color = Some(p.text);
    // Text selection: warm clay wash, cream/ink text stays readable.
    v.selection.bg_fill = if dark {
        rgba(0xD9, 0x77, 0x57, 76)
    } else {
        rgba(0xD9, 0x77, 0x57, 64)
    };
    v.selection.stroke = Stroke::new(1.0, p.accent);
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
    // Active/pressed: raised warm fill, clay focus stroke.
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
        (TextStyle::Button, FontId::new(13.0, FontFamily::Proportional)),
        (TextStyle::Small, FontId::new(T_SMALL, FontFamily::Proportional)),
        (TextStyle::Monospace, FontId::new(13.0, FontFamily::Monospace)),
    ]
    .into();
    style.spacing.item_spacing = egui::vec2(6.0, S1);
    style.spacing.button_padding = egui::vec2(S3, 5.0);
    style.spacing.indent = S4;
    style.spacing.interact_size = egui::vec2(36.0, 28.0);
    ctx.set_style(style);
}
