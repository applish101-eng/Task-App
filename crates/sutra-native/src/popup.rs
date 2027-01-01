//! Themed popup surfaces (Polish Part 3): Settings, drawers,
//! menus, search, pickers and confirmations follow the chosen
//! background instead of flat grey.
//!
//! - Picture background: frosted. The background image is
//!   already decoded, downscaled and blurred once on a
//!   background thread (`background.rs`); a popup redraws the
//!   matching crop of that same texture behind itself (a
//!   rounded-rect mesh whose UVs map the popup's screen rect
//!   through the same cover-fit the backdrop uses) and lays a
//!   theme tint over it. No live blur, no per-frame image work:
//!   one small mesh + one tint rect per popup.
//! - Plain colour / theme: a tinted surface derived from that
//!   colour (never the stock raised grey).
//! - Every popup: tonal separation + soft shadow, 12px
//!   radius, no border stroke anywhere (v0.1.12)
//!   (drawer: 12px on the free edge), dialogs dim behind
//!   (`scrim`).
//! - Text is measured, not eyeballed: the tint/surface is
//!   built so primary text clears 4.5:1 even over the worst
//!   pixel the crop could contain, and `inner_palette`
//!   lightens/darkens the secondary/muted/meta/accent/error
//!   roles until each clears 4.5:1 on every surface inside
//!   the popup (worst-case crop, controls, hover, wells).
//!
//! Layout stability: the surface paints behind content via
//! reserved shape placeholders, so opening/hovering never
//! moves layout; hover changes fill colour only.

use eframe::egui::{self, Color32, Rect, Rounding, Ui};

use crate::background::cover_uv;
use crate::theme::{Appearance, Palette};
use crate::tokens::{self, color};

/// Frosted crop source: the already-blurred background texture.
#[derive(Clone, Copy, Debug)]
pub struct Frost {
    pub texture: egui::TextureId,
    pub tex_size: [usize; 2],
    /// Theme tint laid over the crop (alpha included).
    pub tint: Color32,
    /// Card tint (v0.1.11): much lighter than the menu
    /// `tint`. Cards paint crop + the backdrop's own dim
    /// overlay + this tint, so the blurred picture shows
    /// through at close to backdrop strength instead of
    /// the heavy menu-alpha slab.
    pub card_tint: Color32,
    /// The backdrop dim overlay (black/white at the
    /// effective dim), repainted over the card crop so a
    /// card matches the dimmed picture around it.
    pub dim: Color32,
}

/// The popup surface for the current background/theme,
/// published once per frame (`publish`) and read by every
/// popup, menu and egui-native popup (via `theme::apply`).
#[derive(Clone, Copy, Debug)]
pub struct PopupTheme {
    /// Opaque representative surface colour. For frosted
    /// popups this is the tint composited over the image's
    /// representative pixel — what egui-native menus (context
    /// menus, tooltips) use, since egui paints those frames
    /// itself and offers no crop hook.
    pub surface: Color32,
    /// Worst-case colour text can sit on (frosted: tint over a
    /// pure white/black pixel; tinted: the surface itself).
    pub worst: Color32,
    pub border: Color32,
    pub shadow: egui::epaint::Shadow,
    pub dark: bool,
    pub frost: Option<Frost>,
    /// Card surface (2026-12-31 fix round): the same subtle
    /// frosted transparency as the submenu waa likes, for
    /// All-notes/Home cards and note surfaces — never an
    /// opaque black card over a picture background. With a
    /// picture this is the tint over the representative
    /// pixel (the painted card uses the real frost crop +
    /// the same tint, so this is its measured stand-in);
    /// solid/plain themes get a tinted surface of that
    /// colour, a step subtler than the popup surface.
    pub card_surface: Color32,
    /// Worst-case colour card text can sit on (frosted:
    /// card tint over the dimmed extreme pixel; tinted:
    /// the card surface itself). Secondary/muted/meta are
    /// measured against this in `background::palette`.
    pub card_worst: Color32,
}

const THEME_ID: &str = "lifeos_popup_theme";

pub fn publish(ctx: &egui::Context, theme: PopupTheme) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(THEME_ID), theme));
}

pub fn of(ctx: &egui::Context) -> Option<PopupTheme> {
    ctx.data(|d| d.get_temp::<PopupTheme>(egui::Id::new(THEME_ID)))
}

pub fn blend(a: Color32, b: Color32, t: f32) -> Color32 {
    let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(mix(a.r(), b.r()), mix(a.g(), b.g()), mix(a.b(), b.b()))
}

/// Composite a translucent colour over an opaque one, as the
/// renderer does, so contrast measures the colour seen.
pub fn composite(fg: Color32, bg: Color32) -> Color32 {
    let a = fg.a() as f32 / 255.0;
    blend(bg, Color32::from_rgb(fg.r(), fg.g(), fg.b()), a)
}

fn shadow(dark: bool) -> egui::epaint::Shadow {
    egui::epaint::Shadow {
        offset: egui::vec2(0.0, 8.0),
        blur: 24.0,
        spread: 0.0,
        color: if dark {
            Color32::from_black_alpha(100)
        } else {
            Color32::from_rgba_unmultiplied(40, 32, 24, 55)
        },
    }
}

fn finish(
    surface: Color32,
    worst: Color32,
    dark: bool,
    frost: Option<Frost>,
    card_surface: Color32,
    card_worst: Color32,
) -> PopupTheme {
    let text = if dark { color::TEXT } else { color::INK };
    PopupTheme {
        surface,
        worst,
        card_surface,
        card_worst,
        // Soft border: the surface stepped toward the text
        // colour — visible on any crop, never a hard line.
        border: blend(surface, text, 0.20),
        shadow: shadow(dark),
        dark,
        frost,
    }
}

/// Plain theme (no custom background): a tinted surface of the
/// theme colour. Dark canvas lifts toward cream (clear of the
/// scrimmed app, still warm); ivory lifts toward white; glass
/// keeps its translucent ivory over the painted backdrop.
pub fn for_appearance(appearance: Appearance) -> PopupTheme {
    match appearance {
        Appearance::Dark => {
            let surface = blend(color::CANVAS, color::TEXT, 0.13);
            // Cards sit a step quieter than popups on plain
            // dark: a tinted lift of the canvas, not black.
            let card = blend(color::CANVAS, color::TEXT, 0.07);
            finish(surface, surface, true, None, card, card)
        }
        Appearance::Light => {
            let surface = blend(color::IVORY, Color32::WHITE, 0.70);
            finish(surface, surface, false, None, surface, surface)
        }
        Appearance::Glass => {
            // Translucent elevated ivory: the warm backdrop
            // shows through (frosted by translucency; the
            // backdrop is painted shapes, not a texture, so
            // there is no crop to reuse). Worst case is that
            // ivory over the backdrop's darkest clay field.
            let surface = Color32::from_rgba_unmultiplied(0xFF, 0xFE, 0xFA, 232);
            let worst = composite(surface, color::CLAY);
            let mut theme =
                finish(composite(surface, color::IVORY), worst, false, None, surface, worst);
            theme.surface = surface;
            theme
        }
    }
}

/// Solid custom colour: the colour tinted toward the theme
/// base (canvas for cream text, ivory for ink), blended
/// further only as far as primary text needs for 4.5:1.
pub fn for_solid(rgb: [u8; 3], light_text: bool) -> PopupTheme {
    let solid = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
    let (base, text) = if light_text {
        (color::CANVAS, color::TEXT)
    } else {
        (color::IVORY, color::INK)
    };
    let mut t = 0.38f32;
    loop {
        let surface = blend(solid, base, t);
        if tokens::contrast_ratio(text, surface) >= 4.5 || t >= 0.9 {
            return finish(surface, surface, light_text, None, surface, surface);
        }
        t += 0.04;
    }
}

/// Picture background: frosted crop + theme tint. The menu
/// tint alpha is set so primary text clears 4.5:1 over the
/// worst possible pixel (white under cream text, black
/// under ink); `representative` is the image's mid
/// percentile colour, used for the opaque surface native
/// menus fall back to.
///
/// Cards (v0.1.11, waa: "more transparent"): a card paints
/// the crop, then the backdrop's own dim overlay, then a
/// card tint whose alpha is the smallest value (floor
/// `CARD_TINT_MIN_ALPHA`, never above the menu alpha) that
/// still clears 4.6:1 over the dimmed extreme pixel. At
/// the default 70% dim the dim alone already guarantees
/// contrast, so cards sit at the floor alpha and the
/// blurred picture shows through near backdrop strength;
/// at a low dim the alpha rises only as far as contrast
/// needs. Menus keep the exact subtlety waa liked.
pub const CARD_TINT_MIN_ALPHA: u8 = 72;

pub fn for_image(
    texture: egui::TextureId,
    tex_size: [usize; 2],
    representative: [u8; 3],
    light_text: bool,
    dim: f32,
) -> PopupTheme {
    let (base, alpha, extreme, text) = if light_text {
        (color::CANVAS, 186u8, Color32::WHITE, color::TEXT)
    } else {
        (color::IVORY, 192u8, Color32::BLACK, color::INK)
    };
    let tint = Color32::from_rgba_unmultiplied(base.r(), base.g(), base.b(), alpha);
    let dim = dim.clamp(0.0, 0.9);
    let dim_overlay = if light_text {
        Color32::from_black_alpha((dim * 255.0).round() as u8)
    } else {
        Color32::from_white_alpha((dim * 255.0).round() as u8)
    };
    let dimmed_extreme = composite(dim_overlay, extreme);
    let mut card_alpha = alpha;
    for a in CARD_TINT_MIN_ALPHA..=alpha {
        let candidate =
            Color32::from_rgba_unmultiplied(base.r(), base.g(), base.b(), a);
        if tokens::contrast_ratio(text, composite(candidate, dimmed_extreme)) >= 4.6 {
            card_alpha = a;
            break;
        }
    }
    let card_tint =
        Color32::from_rgba_unmultiplied(base.r(), base.g(), base.b(), card_alpha);
    let rep = Color32::from_rgb(representative[0], representative[1], representative[2]);
    let surface = composite(tint, rep);
    let worst = composite(tint, extreme);
    let card_surface = composite(card_tint, composite(dim_overlay, rep));
    let card_worst = composite(card_tint, dimmed_extreme);
    finish(
        surface,
        worst,
        light_text,
        Some(Frost { texture, tex_size, tint, card_tint, dim: dim_overlay }),
        card_surface,
        card_worst,
    )
}

/// Blend `c` toward `toward` until it measures `min` against
/// every background in `bgs`.
fn ensure_contrast(c: Color32, bgs: &[Color32], toward: Color32, min: f32) -> Color32 {
    let mut t = 0.0f32;
    loop {
        let mixed = blend(c, toward, t);
        if bgs.iter().all(|bg| tokens::contrast_ratio(mixed, *bg) >= min) || t >= 1.0 {
            return mixed;
        }
        t += 0.02;
    }
}

/// Palette for content *inside* a popup: control surfaces are
/// steps of the popup surface (so buttons, wells, hover and
/// segmented tracks carry the theme tint, not stock grey),
/// and every text role is measured to 4.5:1 on the worst
/// crop and on each of those steps.
pub fn inner_palette(pal: &Palette, theme: &PopupTheme) -> Palette {
    let mut p = *pal;
    let surface = composite(theme.surface, if theme.dark { color::CANVAS } else { color::IVORY });
    let text = p.text;
    p.bg = surface;
    p.sidebar = surface;
    p.workspace = surface;
    // Steps toward the text colour, capped so primary text
    // still clears 4.5:1 on the step itself (a mid-tone
    // solid colour leaves less headroom than the themes).
    let step = |t: f32| {
        let mut t = t;
        loop {
            let c = blend(surface, text, t);
            if tokens::contrast_ratio(text, c) >= 4.6 || t <= 0.0 {
                return c;
            }
            t -= 0.01;
        }
    };
    // No borders (v0.1.12): inner steps are a full tone
    // apart so controls/hover/selected separate by fill.
    p.elevated = step(0.06);
    p.surface = step(0.10);
    p.faint = step(0.07);
    p.hover = step(0.17);
    p.accent_bg = step(0.22);
    p.well = if theme.dark {
        blend(surface, Color32::BLACK, 0.22)
    } else {
        step(0.06)
    };
    p.border = theme.border;
    // Category tints become opaque blends over the popup
    // surface, so chip text measures on the colour seen.
    for tint in [&mut p.aqua, &mut p.mint, &mut p.peach, &mut p.yellow, &mut p.pink, &mut p.sky] {
        *tint = composite(*tint, surface);
    }
    let bgs = [
        theme.worst,
        p.elevated,
        p.surface,
        p.faint,
        p.hover,
        p.accent_bg,
        p.well,
        p.aqua,
        p.mint,
        p.peach,
        p.yellow,
        p.pink,
        p.sky,
    ];
    // Primary text is built to pass; this is the safety net.
    let extreme = if theme.dark { Color32::WHITE } else { Color32::BLACK };
    p.text = ensure_contrast(p.text, &bgs, extreme, 4.5);
    let text = p.text;
    p.secondary = ensure_contrast(p.secondary, &bgs, text, 4.5);
    p.muted = ensure_contrast(p.muted, &bgs, text, 4.5);
    p.meta = ensure_contrast(p.meta, &bgs, text, 4.5);
    p.accent = ensure_contrast(p.accent, &bgs, text, 4.5);
    p.error = ensure_contrast(p.error, &bgs, text, 4.5);
    p
}

/// Dim behind a dialog (skill §7 level 3), painted on the
/// Middle layer so it covers the whole window; the dialog
/// itself sits on Foreground. `alpha` fades with the dialog.
pub fn scrim(ctx: &egui::Context, id: &str, alpha: u8) {
    ctx.layer_painter(egui::LayerId::new(egui::Order::Middle, egui::Id::new(id)))
        .rect_filled(ctx.screen_rect(), 0.0, Color32::from_black_alpha(alpha));
}

/// Rounded-rect perimeter points (clockwise from top-left
/// corner arc), for the frosted crop mesh: egui has no
/// rounded clip for meshes, so the mesh itself is the shape.
fn rounded_perimeter(rect: Rect, rounding: Rounding) -> Vec<egui::Pos2> {
    let r = |v: f32| v.min(rect.width() / 2.0).min(rect.height() / 2.0).max(0.0);
    let corners = [
        (rect.left() + r(rounding.nw), rect.top() + r(rounding.nw), r(rounding.nw), 180.0f32),
        (rect.right() - r(rounding.ne), rect.top() + r(rounding.ne), r(rounding.ne), 270.0),
        (rect.right() - r(rounding.se), rect.bottom() - r(rounding.se), r(rounding.se), 0.0),
        (rect.left() + r(rounding.sw), rect.bottom() - r(rounding.sw), r(rounding.sw), 90.0),
    ];
    let mut pts = Vec::new();
    for (cx, cy, rad, start) in corners {
        if rad <= 0.5 {
            pts.push(egui::pos2(cx, cy));
            continue;
        }
        let steps = 6;
        for i in 0..=steps {
            let a = (start + 90.0 * i as f32 / steps as f32).to_radians();
            pts.push(egui::pos2(cx + rad * a.cos(), cy + rad * a.sin()));
        }
    }
    pts
}

/// Frosted crop mesh: the blurred background texture mapped
/// so the popup shows exactly the area behind it, through
/// the same cover-fit UVs the backdrop paint uses.
fn frost_mesh(frost: &Frost, rect: Rect, rounding: Rounding, screen: Rect) -> egui::Mesh {
    let (u0, v0, u1, v1) = cover_uv(
        frost.tex_size[0] as f32,
        frost.tex_size[1] as f32,
        screen.width(),
        screen.height(),
    );
    let uv_of = |p: egui::Pos2| {
        egui::pos2(
            u0 + (p.x - screen.left()) / screen.width().max(1.0) * (u1 - u0),
            v0 + (p.y - screen.top()) / screen.height().max(1.0) * (v1 - v0),
        )
    };
    let perimeter = rounded_perimeter(rect, rounding);
    let mut mesh = egui::Mesh::with_texture(frost.texture);
    let centre = rect.center();
    mesh.vertices.push(egui::epaint::Vertex {
        pos: centre,
        uv: uv_of(centre),
        color: Color32::WHITE,
    });
    for p in &perimeter {
        mesh.vertices.push(egui::epaint::Vertex {
            pos: *p,
            uv: uv_of(*p),
            color: Color32::WHITE,
        });
    }
    let n = perimeter.len() as u32;
    for i in 0..n {
        mesh.indices
            .extend_from_slice(&[0, 1 + i, 1 + (i + 1) % n]);
    }
    mesh
}

/// Card interaction state for `paint_card_surface`:
/// hover/selected change fill tone (and the selected
/// glow) only — geometry never moves, no border stroke.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CardState {
    Rest,
    Hover,
    Selected,
}

/// Paint a card/note surface, more transparent than the
/// submenu (v0.1.11; the submenu's subtle style is the
/// reference, menus themselves unchanged): with a picture
/// background, the matching crop of the already-blurred
/// texture + the backdrop's own dim overlay + the light
/// card tint (see `for_image`); solid/plain themes get
/// the tinted `card_surface`. No live blur. Separation
/// is tonal + a soft shadow (v0.1.12 no-borders): hover
/// lays a light tonal wash over the card, selected a
/// stronger accent wash plus the soft accent glow.
/// Text contrast: primary text clears 4.6:1 over
/// `card_worst`; the washes step away from the text
/// colour's opposite (toward text at low alpha on dark
/// is capped so secondary still clears 4.5:1 — measured
/// in `background::palette` against `card_worst` plus
/// the wash in the tests below).
pub fn paint_card_surface(
    ui: &Ui,
    pal: &Palette,
    rect: Rect,
    rounding: Rounding,
    state: CardState,
) {
    let theme = of(ui.ctx()).unwrap_or_else(|| {
        for_appearance(if pal.dark { Appearance::Dark } else { Appearance::Light })
    });
    let painter = ui.painter();
    // Soft shadow: the card lifts off the backdrop by
    // tone, never by an outline.
    painter.add(
        egui::epaint::Shadow {
            offset: egui::vec2(0.0, 2.0),
            blur: 10.0,
            spread: 0.0,
            color: if pal.dark {
                Color32::from_black_alpha(72)
            } else {
                Color32::from_rgba_unmultiplied(40, 32, 24, 34)
            },
        }
        .as_shape(rect, rounding),
    );
    match &theme.frost {
        Some(frost) => {
            let mesh = frost_mesh(frost, rect, rounding, ui.ctx().screen_rect());
            painter.add(egui::Shape::Mesh(mesh));
            painter.rect_filled(rect, rounding, frost.dim);
            painter.rect_filled(rect, rounding, frost.card_tint);
        }
        None => {
            painter.rect_filled(rect, rounding, theme.card_surface);
        }
    }
    match state {
        CardState::Rest => {}
        CardState::Hover => {
            // One tone up: text-colour wash at low alpha.
            let wash = Color32::from_rgba_unmultiplied(
                pal.text.r(),
                pal.text.g(),
                pal.text.b(),
                if pal.dark { 22 } else { 18 },
            );
            painter.rect_filled(rect, rounding, wash);
        }
        CardState::Selected => {
            crate::components::paint_focus_glow(painter, rect, rounding, pal.accent);
            let wash = Color32::from_rgba_unmultiplied(
                pal.accent.r(),
                pal.accent.g(),
                pal.accent.b(),
                44,
            );
            painter.rect_filled(rect, rounding, wash);
        }
    }
}

/// The one popup frame: shadow, frosted crop or tinted
/// surface, theme tint, no border — 12px radius unless the
/// caller passes drawer rounding. Content receives the
/// inner palette; egui widgets inside (dropdowns, text
/// fields, selectable rows) get matching visuals. The
/// surface paints through shape placeholders reserved before
/// content, so it always sits behind and layout never moves.
pub fn themed_frame<R>(
    ui: &mut Ui,
    pal: &Palette,
    margin: egui::Margin,
    rounding: Rounding,
    body: impl FnOnce(&mut Ui, &Palette) -> R,
) -> egui::InnerResponse<R> {
    let theme = of(ui.ctx()).unwrap_or_else(|| {
        for_appearance(if pal.dark { Appearance::Dark } else { Appearance::Light })
    });
    let inner_pal = inner_palette(pal, &theme);
    let painter = ui.painter().clone();
    let slots: Vec<_> =
        (0..4).map(|_| painter.add(egui::Shape::Noop)).collect();
    let inner = egui::Frame::none().inner_margin(margin).show(ui, |ui| {
        // egui-native widgets inside the popup match it too.
        let v = &mut ui.style_mut().visuals;
        v.window_fill = theme.surface;
        v.window_stroke = egui::Stroke::NONE;
        v.window_rounding = Rounding::same(tokens::RADIUS_CARD);
        v.menu_rounding = Rounding::same(tokens::RADIUS_CARD);
        v.popup_shadow = theme.shadow;
        v.window_shadow = theme.shadow;
        v.extreme_bg_color = Color32::TRANSPARENT;
        v.faint_bg_color = inner_pal.faint;
        v.override_text_color = Some(inner_pal.text);
        v.widgets.inactive.bg_fill = inner_pal.surface;
        v.widgets.inactive.weak_bg_fill = inner_pal.surface;
        v.widgets.inactive.bg_stroke = egui::Stroke::NONE;
        v.widgets.hovered.bg_fill = inner_pal.hover;
        v.widgets.hovered.weak_bg_fill = inner_pal.hover;
        v.widgets.hovered.bg_stroke = egui::Stroke::NONE;
        v.widgets.active.bg_fill = inner_pal.accent_bg;
        v.widgets.active.weak_bg_fill = inner_pal.accent_bg;
        v.widgets.active.bg_stroke = egui::Stroke::NONE;
        v.widgets.open.bg_fill = inner_pal.hover;
        v.widgets.open.weak_bg_fill = inner_pal.hover;
        v.widgets.open.bg_stroke = egui::Stroke::NONE;
        v.widgets.noninteractive.bg_stroke = egui::Stroke::NONE;
        v.selection.stroke = egui::Stroke::NONE;
        body(ui, &inner_pal)
    });
    let rect = inner.response.rect;
    // Paint the reserved slots behind the content, at the
    // opacity the content ended with (fade/rise animations).
    let mut paint = ui.ctx().layer_painter(painter.layer_id());
    paint.set_opacity(ui.opacity());
    paint.set(slots[0], theme.shadow.as_shape(rect, rounding));
    match &theme.frost {
        Some(frost) => {
            let mesh = frost_mesh(frost, rect, rounding, ui.ctx().screen_rect());
            paint.set(slots[1], egui::Shape::Mesh(mesh));
            paint.set(
                slots[2],
                egui::epaint::RectShape::filled(rect, rounding, frost.tint),
            );
        }
        None => {
            paint.set(
                slots[1],
                egui::epaint::RectShape::filled(rect, rounding, theme.surface),
            );
            paint.set(slots[2], egui::Shape::Noop);
        }
    }
    // No border stroke (v0.1.12): tone + shadow separate
    // the popup; slot 3 stays empty.
    paint.set(slots[3], egui::Shape::Noop);
    inner
}

/// `themed_frame` with the standard 12px popup radius.
pub fn popup_frame<R>(
    ui: &mut Ui,
    pal: &Palette,
    margin: egui::Margin,
    body: impl FnOnce(&mut Ui, &Palette) -> R,
) -> egui::InnerResponse<R> {
    themed_frame(ui, pal, margin, Rounding::same(tokens::RADIUS_CARD), body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::palette_for;

    fn assert_inner_text_passes(pal: &Palette, theme: &PopupTheme, label: &str) {
        let p = inner_palette(pal, theme);
        let bgs = [
            theme.worst, p.elevated, p.surface, p.faint, p.hover, p.accent_bg, p.well, p.aqua,
            p.mint, p.peach, p.yellow, p.pink, p.sky,
        ];
        for (role, fg) in [
            ("text", p.text),
            ("secondary", p.secondary),
            ("muted", p.muted),
            ("meta", p.meta),
            ("accent", p.accent),
            ("error", p.error),
        ] {
            for bg in bgs {
                let ratio = tokens::contrast_ratio(fg, bg);
                assert!(ratio >= 4.5, "{label} {role} on {bg:?}: {ratio:.2}:1");
            }
        }
        assert!(tokens::contrast_ratio(p.on_primary, p.primary) >= 4.5, "{label} primary");
    }

    #[test]
    fn plain_themes_are_tinted_and_text_passes() {
        for appearance in [Appearance::Dark, Appearance::Light, Appearance::Glass] {
            let theme = for_appearance(appearance);
            assert!(theme.frost.is_none());
            assert_inner_text_passes(&palette_for(appearance), &theme, appearance.name());
        }
        // Dark popup is a tinted lift of the canvas, not the
        // stock raised grey, and stands clear of the scrim.
        let dark = for_appearance(Appearance::Dark);
        assert_ne!(dark.surface, color::RAISED);
        let scrimmed = Color32::from_rgb(0x10, 0x0F, 0x0F);
        assert!(tokens::contrast_ratio(dark.surface, scrimmed) >= 1.5);
    }

    #[test]
    fn card_surface_text_passes_and_stays_subtle() {
        // Plain themes: card is a tinted lift, text roles pass.
        for appearance in [Appearance::Dark, Appearance::Light, Appearance::Glass] {
            let theme = for_appearance(appearance);
            let pal = palette_for(appearance);
            let card = composite(
                theme.card_surface,
                if theme.dark { color::CANVAS } else { color::IVORY },
            );
            for fg in [pal.text, pal.secondary] {
                assert!(
                    tokens::contrast_ratio(fg, card) >= 4.5,
                    "{} card text {fg:?} on {card:?}",
                    appearance.name()
                );
            }
        }
        // Picture (v0.1.11): cards are more transparent
        // than the submenu — crop + backdrop dim + a light
        // card tint. At the default 70% dim the card alpha
        // sits at the floor, far under the menu alpha, and
        // primary text still clears 4.6:1 over the dimmed
        // extreme pixel (card_worst). At lower dims the
        // alpha rises only as far as contrast needs, never
        // above the menu alpha; menus are unchanged.
        for light_text in [true, false] {
            let text = if light_text { color::TEXT } else { color::INK };
            let menu_alpha = if light_text { 186 } else { 192 };
            let mut prev_alpha = u8::MAX;
            for dim in [0.0f32, 0.3, 0.5, 0.7, 0.9] {
                let theme = for_image(
                    egui::TextureId::default(),
                    [1365, 768],
                    [160, 32, 32],
                    light_text,
                    dim,
                );
                let frost = theme.frost.expect("frosted");
                assert_eq!(frost.tint.a(), menu_alpha, "menu tint unchanged");
                assert!(frost.card_tint.a() <= menu_alpha);
                assert!(
                    frost.card_tint.a() <= prev_alpha,
                    "card alpha must not rise as dim rises"
                );
                prev_alpha = frost.card_tint.a();
                assert!(
                    tokens::contrast_ratio(text, theme.card_worst) >= 4.6,
                    "dim {dim} card worst {:?}: {:.2}:1",
                    theme.card_worst,
                    tokens::contrast_ratio(text, theme.card_worst)
                );
                assert!(tokens::contrast_ratio(text, theme.worst) >= 4.5);
                if dim >= 0.7 {
                    assert_eq!(
                        frost.card_tint.a(),
                        CARD_TINT_MIN_ALPHA,
                        "default dim: card alpha at the floor"
                    );
                }
            }
            // Representative card surface at default dim:
            // the dimmed picture, lightly tinted — text
            // passes with room to spare.
            let theme = for_image(
                egui::TextureId::default(),
                [1365, 768],
                [160, 32, 32],
                light_text,
                0.7,
            );
            assert!(tokens::contrast_ratio(text, theme.card_surface) >= 4.5);
        }
        // Solid red (waa's background family): tinted, not black.
        let theme = for_solid([0x8a, 0x10, 0x10], true);
        assert!(theme.card_surface.r() > theme.card_surface.b() + 8);
        assert!(tokens::contrast_ratio(color::TEXT, theme.card_surface) >= 4.5);
    }

    #[test]
    fn solid_colours_sweep_tinted_surface_text_passes() {
        let mut colours = Vec::new();
        for r in [0u8, 64, 128, 192, 255] {
            for g in [0u8, 64, 128, 192, 255] {
                for b in [0u8, 64, 128, 192, 255] {
                    colours.push([r, g, b]);
                }
            }
        }
        colours.extend([[0x5c, 0x34, 0x24], [0xeb, 0xc9, 0xb7], [0x7f, 0x7f, 0x7f]]);
        for rgb in colours {
            for light_text in [true, false] {
                let theme = for_solid(rgb, light_text);
                let pal = palette_for(if light_text {
                    Appearance::Dark
                } else {
                    Appearance::Light
                });
                assert_inner_text_passes(&pal, &theme, &format!("solid {rgb:02x?}"));
            }
        }
    }

    #[test]
    fn frosted_worst_pixel_text_passes() {
        for light_text in [true, false] {
            let theme = for_image(
                egui::TextureId::default(),
                [1365, 768],
                [128, 96, 80],
                light_text,
                0.7,
            );
            assert!(theme.frost.is_some());
            let pal = palette_for(if light_text {
                Appearance::Dark
            } else {
                Appearance::Light
            });
            // Worst = tint over pure white (cream text) or
            // pure black (ink text): the guarantee holds for
            // every pixel the crop could contain.
            assert_inner_text_passes(&pal, &theme, "frosted");
            let text = if light_text { color::TEXT } else { color::INK };
            assert!(tokens::contrast_ratio(text, theme.worst) >= 4.5);
        }
    }

    #[test]
    fn frost_mesh_maps_screen_rect_to_cover_uv() {
        let frost = Frost {
            texture: egui::TextureId::default(),
            tex_size: [2000, 1000],
            tint: Color32::TRANSPARENT,
            card_tint: Color32::TRANSPARENT,
            dim: Color32::TRANSPARENT,
        };
        let screen = Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1000.0, 1000.0));
        // Popup covering the whole screen: UVs span the
        // cover-cropped centre (u 0.25..0.75 for this image).
        let mesh = frost_mesh(&frost, screen, Rounding::same(12.0), screen);
        let us: Vec<f32> = mesh.vertices.iter().map(|v| v.uv.x).collect();
        let min_u = us.iter().cloned().fold(f32::MAX, f32::min);
        let max_u = us.iter().cloned().fold(f32::MIN, f32::max);
        assert!((min_u - 0.25).abs() < 0.02, "min_u {min_u}");
        assert!((max_u - 0.75).abs() < 0.02, "max_u {max_u}");
        // A popup at the left edge samples the left of the
        // visible crop, not the image centre: matching area.
        let left = Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(200.0, 200.0));
        let mesh = frost_mesh(&frost, left, Rounding::same(12.0), screen);
        let max_u = mesh.vertices.iter().map(|v| v.uv.x).fold(f32::MIN, f32::max);
        assert!(max_u < 0.36, "left popup max_u {max_u}");
        // Rounded corners: no vertex sits in the corner cut.
        assert!(mesh
            .vertices
            .iter()
            .all(|v| !(v.pos.x < 2.0 && v.pos.y < 2.0)));
    }
}
