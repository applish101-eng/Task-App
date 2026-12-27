//! Motion (Final Phase 5): one small system for every animation.
//!
//! Durations come from tokens (skill §10): hover/press 100ms,
//! tab/segmented slides and popups 150ms, panels/folders and
//! checkbox 200ms, kanban make-room 150ms, outline scroll
//! ≤250ms. Ease-out throughout: quick to answer, gentle to land.
//!
//! Rules that never break:
//! - Settings → Appearance → Animations off means every change
//!   is instant (the wrappers return the target value at once).
//! - Nothing here delays typing or clicking, and hover never
//!   moves layout — only fills and colours fade.
//! - Repaint only while something is moving: egui's animation
//!   manager requests a repaint only mid-animation, and the
//!   popup/collapse helpers do the same. Idle CPU is unchanged.
//!
//! The Windows reduced-motion setting cannot be read here:
//! egui/winit 0.29 expose no such API, and the `windows` crate
//! (SystemParametersInfo SPI_GETCLIENTAREAANIMATION) is not a
//! dependency of this app. Rather than add a heavy dependency
//! for one boolean, the in-app Animations toggle is the switch;
//! it defaults on. If a Windows binding ever lands for another
//! reason, seed the toggle's default from it.

use eframe::egui::{self, Color32, Id, Ui};

use crate::tokens;

const ENABLED_ID: &str = "lifeos_animations_enabled";
const FRAME_ID: &str = "lifeos_frame_nr";

/// Called once per frame from the app update loop, before any
/// UI: publishes the Animations setting and advances the frame
/// counter the popup helper uses to spot a fresh open.
pub fn begin_frame(ctx: &egui::Context, animations_on: bool) {
    ctx.data_mut(|d| {
        d.insert_temp(Id::new(ENABLED_ID), animations_on);
        let frame = d.get_temp::<u64>(Id::new(FRAME_ID)).unwrap_or(0) + 1;
        d.insert_temp(Id::new(FRAME_ID), frame);
    });
    // egui's own animated widgets (collapsing headers) follow
    // the same switch and the panel duration.
    let mut style = (*ctx.style()).clone();
    style.animation_time = if animations_on {
        tokens::MOTION_PANEL_SECS
    } else {
        0.0
    };
    ctx.set_style(style);
}

pub fn enabled(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(Id::new(ENABLED_ID)))
        .unwrap_or(true)
}

fn frame_nr(ctx: &egui::Context) -> u64 {
    ctx.data(|d| d.get_temp::<u64>(Id::new(FRAME_ID)))
        .unwrap_or(0)
}

/// Ease-out cubic: fast start, soft landing.
pub fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// 0..1 progress toward `target` over `secs`, ease-out. The
/// first time an id is seen it snaps to the target, so things
/// never animate in merely for appearing. Off = instant.
pub fn bool_t(ctx: &egui::Context, id: Id, target: bool, secs: f32) -> f32 {
    if !enabled(ctx) {
        // Keep egui's state in step (tiny time = snap) so turning
        // animations back on does not replay a stale transition.
        let _ = ctx.animate_bool_with_time_and_easing(id, target, 0.001, egui::emath::easing::cubic_out);
        return if target { 1.0 } else { 0.0 };
    }
    ctx.animate_bool_with_time_and_easing(id, target, secs, egui::emath::easing::cubic_out)
}

/// A value gliding to `target` over `secs` (linear in egui;
/// callers that want easing animate a 0..1 and map it). First
/// sight snaps. Off = instant.
pub fn value(ctx: &egui::Context, id: Id, target: f32, secs: f32) -> f32 {
    if !enabled(ctx) {
        let _ = ctx.animate_value_with_time(id, target, 0.001);
        return target;
    }
    ctx.animate_value_with_time(id, target, secs)
}

/// Hover progress for one widget (100ms fade).
pub fn hover_t(ui: &Ui, id: Id, hovered: bool) -> f32 {
    bool_t(ui.ctx(), id.with("hover"), hovered, tokens::MOTION_HOVER_SECS)
}

/// Press progress for one widget (100ms shade).
pub fn press_t(ui: &Ui, id: Id, pressed: bool) -> f32 {
    bool_t(ui.ctx(), id.with("press"), pressed, tokens::MOTION_HOVER_SECS)
}

/// Blend two colours (alpha included, premultiplied space —
/// exactly how the painter composites them).
pub fn lerp(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}

/// The one hover/press fill recipe: `base` fades to `hover`
/// while hovered, then shades toward `press` while held.
/// Layout never moves; only the fill answers.
pub fn state_fill(
    ui: &Ui,
    id: Id,
    base: Color32,
    hover: Color32,
    press: Color32,
    hovered: bool,
    pressed: bool,
) -> Color32 {
    let h = hover_t(ui, id, hovered);
    let p = press_t(ui, id, pressed);
    lerp(lerp(base, hover, h), press, p)
}

#[derive(Clone, Copy)]
struct PopupAnim {
    start: f64,
    last_frame: u64,
}

/// Fade-and-rise progress for a popup/search/modal (150ms).
/// Call every frame the popup is shown; a gap of more than one
/// frame since the last call means it was closed, so the next
/// open rises again. Returns (opacity, rise offset in px to
/// add to the popup's y). Off = (1, 0) instantly.
pub fn popup_t(ctx: &egui::Context, id: Id) -> (f32, f32) {
    if !enabled(ctx) {
        return (1.0, 0.0);
    }
    let now = ctx.input(|i| i.time);
    let frame = frame_nr(ctx);
    let state = ctx.data_mut(|d| {
        let mut st = d
            .get_temp::<PopupAnim>(id.with("popup"))
            .unwrap_or(PopupAnim {
                start: now,
                last_frame: frame,
            });
        if frame > st.last_frame + 1 {
            st.start = now;
        }
        st.last_frame = frame;
        d.insert_temp(id.with("popup"), st);
        st
    });
    let t = ((now - state.start) as f32 / tokens::MOTION_POPUP_SECS).clamp(0.0, 1.0);
    if t < 1.0 {
        ctx.request_repaint();
    }
    let e = ease_out(t);
    (e, (1.0 - e) * tokens::POPUP_RISE)
}

/// Slide-in progress (0..1, ease-out) for the to-do drawer
/// (Round 3 §2.5), over the panel duration. Same fresh-open
/// detection as `popup_t`: a gap of more than one frame since
/// the last call means it was closed, so the next open slides
/// again; switching to-dos while open does not re-slide.
/// Off = 1 instantly.
pub fn drawer_t(ctx: &egui::Context, id: Id) -> f32 {
    if !enabled(ctx) {
        return 1.0;
    }
    let now = ctx.input(|i| i.time);
    let frame = frame_nr(ctx);
    let state = ctx.data_mut(|d| {
        let mut st = d
            .get_temp::<PopupAnim>(id.with("drawer"))
            .unwrap_or(PopupAnim {
                start: now,
                last_frame: frame,
            });
        if frame > st.last_frame + 1 {
            st.start = now;
        }
        st.last_frame = frame;
        d.insert_temp(id.with("drawer"), st);
        st
    });
    let t = ((now - state.start) as f32 / tokens::MOTION_PANEL_SECS).clamp(0.0, 1.0);
    if t < 1.0 {
        ctx.request_repaint();
    }
    ease_out(t)
}

#[derive(Clone, Copy, Default)]
struct CollapseAnim {
    /// Last measured full height of the body.
    full_h: f32,
}

/// Smooth open/close for a folder/section/panel body (200ms):
/// the body is clipped to an animated fraction of its measured
/// height, so following content glides instead of jumping.
/// `open` is the target state; while closing the caller keeps
/// rendering the body until this returns false (fully shut).
/// Returns true while any part is visible.
pub fn collapsible(
    ui: &mut Ui,
    id: Id,
    open: bool,
    body: impl FnOnce(&mut Ui),
) -> bool {
    let t = bool_t(ui.ctx(), id.with("collapse"), open, tokens::MOTION_PANEL_SECS);
    if t <= 0.0 {
        return false;
    }
    let known_h = ui
        .ctx()
        .data(|d| d.get_temp::<CollapseAnim>(id.with("collapse_h")))
        .map(|s| s.full_h)
        .unwrap_or(0.0);
    if t >= 1.0 {
        // Fully open: natural layout, measure for next close.
        let out = ui.scope(body);
        let h = out.response.rect.height();
        ui.ctx().data_mut(|d| {
            d.insert_temp(id.with("collapse_h"), CollapseAnim { full_h: h });
        });
        return true;
    }
    // Mid-animation (or first open before any measure): clip to
    // the animated height. With no measure yet (first ever open
    // of something that starts closed), render once at natural
    // height to learn it — one frame, then it glides.
    let full_h = if known_h > 0.0 { known_h } else { 0.0 };
    if full_h <= 0.0 {
        // Measure invisibly (zero-height clip) so the first
        // visible frame already glides from shut instead of
        // flashing full height for one frame.
        let width = ui.available_width();
        let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 0.0), egui::Sense::hover());
        let mut child = ui.child_ui(rect, *ui.layout(), None);
        child.set_clip_rect(rect);
        child.set_opacity(0.0);
        let out = child.scope(body);
        let h = out.response.rect.height();
        ui.ctx().data_mut(|d| {
            d.insert_temp(id.with("collapse_h"), CollapseAnim { full_h: h });
        });
        ui.ctx().request_repaint();
        return true;
    }
    let height = full_h * t;
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    let mut child = ui.child_ui(rect, *ui.layout(), None);
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    child.set_opacity(t);
    let out = child.scope(body);
    let h = out.response.rect.height();
    if h > 0.0 {
        ui.ctx().data_mut(|d| {
            d.insert_temp(id.with("collapse_h"), CollapseAnim { full_h: h });
        });
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ease_out_endpoints_and_shape() {
        assert_eq!(ease_out(0.0), 0.0);
        assert_eq!(ease_out(1.0), 1.0);
        // Fast start: past halfway by a third of the time.
        assert!(ease_out(1.0 / 3.0) > 0.65);
        assert_eq!(ease_out(-1.0), 0.0);
        assert_eq!(ease_out(2.0), 1.0);
    }

    #[test]
    fn lerp_endpoints() {
        let a = Color32::from_rgb(0, 0, 0);
        let b = Color32::from_rgb(200, 100, 50);
        assert_eq!(lerp(a, b, 0.0), a);
        assert_eq!(lerp(a, b, 1.0), b);
        let mid = lerp(a, b, 0.5);
        assert_eq!((mid.r(), mid.g(), mid.b()), (100, 50, 25));
    }
}
