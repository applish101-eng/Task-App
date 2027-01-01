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

use crate::tokens::{self, color};

/// Clay — the only action colour in the app.
pub const ACCENT: Color32 = color::CLAY;
pub const ACCENT_STRONG: Color32 = color::CLAY_STRONG;
pub const ACCENT_PRESS: Color32 = color::CLAY_PRESS;
/// Muted warm danger (deeper red-clay, distinct from the accent).
pub const DANGER: Color32 = color::DANGER;
/// Cream — primary text on dark (never pure white). Note: cream
/// text on a clay fill is 2.94:1 and must not carry text; see
/// `tokens::color::today_disc` for the measured pairings.
pub const CREAM: Color32 = color::TEXT;
/// Ink — light-theme primary fill and text.
pub const INK: Color32 = color::INK;

/// Radius family: controls 6, cards and panels 12 (tokens §4).
pub const R_SM: f32 = tokens::RADIUS_CONTROL;
pub const R_MD: f32 = tokens::RADIUS_CARD;
pub const R_LG: f32 = tokens::RADIUS_CARD;

/// Spacing scale — every margin, gap and padding comes from here.
/// (S5/S6 corrected to the skill scale 20/24 in round 12; nothing
/// outside this file read the old 24/32 values.)
pub const S1: f32 = tokens::S1;
pub const S2: f32 = tokens::S2;
pub const S3: f32 = tokens::S3;
pub const S4: f32 = tokens::S4;
pub const S5: f32 = tokens::S5;
pub const S6: f32 = tokens::S6;
pub const S8: f32 = tokens::S8;

/// Type scale: one size per kind of element, nothing under 11.5.
/// T_LABEL/T_BODY are the caption/UI token roles; T_TITLE and
/// T_HEADING predate the token roles and stay until the screens
/// that use them move to TYPE_H2/TYPE_TITLE in a later chunk.
pub const T_LABEL: f32 = tokens::TYPE_CAPTION.size;
pub const T_SMALL: f32 = tokens::TYPE_CAPTION.size; // 11 meta
pub const T_BODY: f32 = tokens::TYPE_UI.size;
pub const T_TITLE: f32 = tokens::TYPE_TITLE.size; // 20 compact
pub const T_HEADING: f32 = tokens::TYPE_H2.size;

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
    /// Meta text on the canvas (B12: a palette role, not a fixed
    /// token, so a custom background can adjust it to 4.5:1).
    pub meta: Color32,
    /// Error message text (B12 palette role, same reason).
    pub error: Color32,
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
            // surfaces, cream text, warm hairlines. All values are
            // the skill §6 tokens.
            bg: color::CANVAS,
            // No borders (v0.1.12): the sidebar is one tone
            // darker than the canvas, cards one tone lighter.
            sidebar: color::SIDEBAR,
            workspace: color::CANVAS,
            surface: color::RAISED,
            elevated: color::RAISED,
            well: color::WELL,
            text: color::TEXT,
            secondary: color::TEXT_2,
            muted: color::TEXT_MUTED,
            meta: color::meta_on_canvas(true),
            error: color::error_text(true),
            border: color::DIVIDER, // barely-there warm grey (opaque: alpha borders render bright via glow)
            accent: color::CLAY,
            accent_bg: color::ACCENT_BG,
            hover: color::HOVER,
            faint: color::FAINT,
            primary: color::TEXT,
            primary_hover: color::PRIMARY_HOVER,
            primary_press: color::PRIMARY_PRESS,
            on_primary: color::CANVAS,
            aqua: color::rgba(0x62_99_87, 30),   // mineral
            mint: color::rgba(0x78_8C_5D, 30),   // olive
            peach: color::rgba(0xEB_C9_B7, 26),  // peach
            yellow: color::rgba(0xE3_DA_CC, 24), // oat
            pink: color::rgba(0xD9_77_57, 30),   // clay tint
            sky: color::rgba(0xCB_CA_DB, 24),    // heather
            glass: false,
            dark: true,
        },
        Appearance::Glass => Palette {
            // Warm ivory translucent surfaces over the painted warm
            // backdrop (see paint_glass_backdrop). Text matches Light.
            bg: Color32::TRANSPARENT,
            sidebar: rgba(0xEA, 0xE6, 0xD9, 170),
            workspace: rgba(0xFA, 0xF9, 0xF5, 64),
            surface: rgba(0xFF, 0xFE, 0xFA, 205),
            elevated: rgba(0xFF, 0xFE, 0xFA, 240),
            well: rgba(0xE3, 0xDF, 0xD2, 210),
            text: INK,
            secondary: color::TEXT_2_LIGHT,
            muted: color::TEXT_MUTED,
            meta: color::meta_on_canvas(false),
            error: color::error_text(false),
            border: rgba(0x3D, 0x39, 0x29, 28), // legacy tone value; never stroked
            accent: ACCENT_STRONG,
            accent_bg: rgba(0xDD, 0xD7, 0xC6, 235),
            hover: rgba(0xE6, 0xE1, 0xD3, 220),
            faint: rgba(0xED, 0xE9, 0xDD, 200),
            primary: INK,
            primary_hover: Color32::from_rgb(0x2C, 0x2C, 0x2A),
            primary_press: Color32::from_rgb(0x00, 0x00, 0x00),
            on_primary: color::IVORY,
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
            // Light tonal ladder (v0.1.12): canvas stepped
            // down so white cards, the darker sidebar and
            // recessed wells separate by tone, no borders.
            bg: color::IVORY_CANVAS,
            sidebar: color::IVORY_SIDEBAR,
            workspace: color::IVORY_CANVAS,
            surface: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            elevated: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            well: color::IVORY_WELL,
            text: INK,
            secondary: color::TEXT_2_LIGHT,
            muted: color::TEXT_MUTED,
            meta: color::meta_on_canvas(false),
            error: color::error_text(false),
            border: color::IVORY_SELECTED, // legacy tone value; never stroked
            // Deeper clay on ivory for link/accent readability.
            accent: ACCENT_STRONG,
            accent_bg: color::IVORY_SELECTED,
            hover: color::IVORY_HOVER,
            faint: color::IVORY_FAINT,
            primary: INK,
            primary_hover: Color32::from_rgb(0x2C, 0x2C, 0x2A),
            primary_press: Color32::from_rgb(0x00, 0x00, 0x00),
            on_primary: color::IVORY,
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

/// The palette most recently applied (custom-background aware).
/// Nested widgets use this so they match the panels exactly.
pub fn palette_of(ctx: &egui::Context) -> Palette {
    ctx.data(|d| d.get_temp::<Palette>(egui::Id::new("sutra_palette")))
        .unwrap_or_else(|| palette_for(appearance_of(ctx)))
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
        color::rgba(0xD9_77_57, 80), // clay
    );
    painter.circle_filled(
        egui::pos2(rect.left() + rect.width() * 0.10, rect.bottom() - rect.height() * 0.10),
        rect.width() * 0.26,
        color::rgba(0x62_99_87, 90), // mineral
    );
    painter.circle_filled(
        egui::pos2(rect.right() - rect.width() * 0.30, rect.bottom() - rect.height() * 0.04),
        rect.width() * 0.20,
        rgba(0xEB, 0xC9, 0xB7, 110), // peach
    );
}

const R: Rounding = Rounding::same(R_SM);

/// `custom_bg`: a custom background paints behind the panels, so
/// panel/scroll fills go transparent and it shows through. Cards
/// and inputs keep opaque surface/elevated/well fills; popups
/// follow the chosen background (Polish Part 3, `popup.rs`).
/// egui-native popups (context menus, tooltips) are painted by
/// egui itself from these visuals, so they take the popup
/// theme's opaque tinted surface, soft border/shadow and 12px
/// radius; own popups draw the frosted crop instead.
pub fn apply(
    ctx: &egui::Context,
    appearance: Appearance,
    p: Palette,
    custom_bg: bool,
    popup: &crate::popup::PopupTheme,
) {
    ctx.data_mut(|d| {
        d.insert_temp(egui::Id::new("sutra_appearance"), appearance);
        d.insert_temp(egui::Id::new("sutra_palette"), p);
    });
    let dark = p.dark;
    let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.panel_fill = if p.glass || custom_bg { Color32::TRANSPARENT } else { p.bg };
    v.window_fill = popup.surface;
    // egui's ScrollArea paints extreme_bg_color behind its content: in
    // glass mode that must stay translucent or every scroll region
    // turns opaque white; over a custom background it is clear.
    v.extreme_bg_color = if custom_bg {
        Color32::TRANSPARENT
    } else if p.glass {
        rgba(0xFA, 0xF9, 0xF5, 110)
    } else {
        p.surface
    };
    v.faint_bg_color = p.faint;
    v.override_text_color = Some(p.text);
    // Text selection: warm clay wash, cream/ink text stays readable.
    v.selection.bg_fill = if dark {
        color::rgba(0xD9_77_57, 76)
    } else {
        color::rgba(0xD9_77_57, 64)
    };
    // No borders (v0.1.12): egui-native frames separate by
    // tone + soft shadow only. Selection is a fill wash.
    v.selection.stroke = Stroke::NONE;
    v.hyperlink_color = p.accent;
    v.window_stroke = Stroke::NONE;
    v.window_rounding = Rounding::same(R_LG);
    v.menu_rounding = Rounding::same(R_MD);
    v.popup_shadow = popup.shadow;
    v.window_shadow = popup.shadow;

    // Inactive widgets: tonal surface, no border stroke.
    v.widgets.inactive.bg_fill = p.surface;
    v.widgets.inactive.weak_bg_fill = p.surface;
    v.widgets.inactive.bg_stroke = Stroke::NONE;
    v.widgets.inactive.rounding = R;
    v.widgets.inactive.fg_stroke = Stroke::new(1.5, p.secondary);
    // Hover: gentle lift via hover background.
    v.widgets.hovered.bg_fill = p.hover;
    v.widgets.hovered.weak_bg_fill = p.hover;
    v.widgets.hovered.bg_stroke = Stroke::NONE;
    v.widgets.hovered.rounding = R;
    v.widgets.hovered.fg_stroke = Stroke::new(1.5, p.text);
    // Active/pressed/focused: a full tone step of fill
    // (egui has no glow hook; own components paint the
    // accent glow — see components::paint_focus_glow).
    v.widgets.active.bg_fill = p.accent_bg;
    v.widgets.active.weak_bg_fill = p.accent_bg;
    v.widgets.active.bg_stroke = Stroke::NONE;
    v.widgets.active.rounding = R;
    v.widgets.active.fg_stroke = Stroke::new(1.5, p.accent);
    // Open menus/popups.
    v.widgets.open.bg_fill = p.hover;
    v.widgets.open.weak_bg_fill = p.hover;
    v.widgets.open.bg_stroke = Stroke::NONE;
    v.widgets.open.rounding = R;
    v.widgets.noninteractive.bg_stroke = Stroke::NONE;
    v.widgets.noninteractive.rounding = R;
    // Scrollbar thumb paints from the widget fills above
    // (tonal, stroke-free since bg_stroke is NONE).
    ctx.set_visuals(v);

    let mut style = (*ctx.style()).clone();
    style.text_styles = [
        (TextStyle::Heading, FontId::new(T_HEADING, FontFamily::Proportional)),
        (TextStyle::Body, FontId::new(T_BODY, FontFamily::Proportional)),
        (TextStyle::Button, tokens::TYPE_C_CONTROL.font_id()),
        (TextStyle::Small, FontId::new(T_SMALL, FontFamily::Proportional)),
        (TextStyle::Monospace, FontId::new(13.0, FontFamily::Monospace)),
    ]
    .into();
    style.spacing.item_spacing = egui::vec2(tokens::CONTROL_GAP, S1);
    // One button system (Final Phase 5): egui's own widgets
    // (menus, dropdowns, selectable labels) get the same
    // metrics as components.rs — CONTROL_H high, CONTROL_PAD_X
    // side padding, TYPE_UI text (Button style above).
    style.spacing.button_padding = egui::vec2(
        tokens::CONTROL_PAD_X,
        (tokens::CONTROL_H - tokens::TYPE_UI.line_height) / 2.0,
    );
    style.spacing.indent = S4;
    style.spacing.interact_size = egui::vec2(40.0, tokens::CONTROL_H);
    // Grouped menus (Polish Part 3): a menu is as wide as its
    // longest icon+label row (components::menu_item measures),
    // never egui's 400px default; 4px frame margin so the
    // hover fill sits inside the 12px radius.
    style.spacing.menu_width = 200.0;
    style.spacing.menu_margin = egui::Margin::same(tokens::S1);
    ctx.set_style(style);
}
