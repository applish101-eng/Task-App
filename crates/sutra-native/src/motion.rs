//! Motion (Round 3 §3): one small system for every animation,
//! built to be *seen*. The Phase-5 audit (r3s3-audit.md) found
//! the old motion hard to notice because durations were
//! 100–200ms of colour-only change, the headline moments (view
//! switch, add/delete row, Home entry, card hover) did not
//! animate at all, and the tick drew after the row had already
//! regrouped into a possibly-collapsed Completed group.
//!
//! Setting: Animations Off / Subtle / Lively, default Lively
//! (Settings → Appearance). Lively is the §3 table literally:
//! durations in tokens.rs, 8px rises, 2px card lift, 1px press,
//! tick pop/draw/strike/slide over 450ms. Subtle is opacity /
//! colour only at 0.6× the times — no travel, lift, pop or
//! height change. Off is instant, no partial animation.
//!
//! Rules that never break:
//! - Ease-out throughout; a tiny overshoot only on the tick
//!   pop and the kanban card drop settle.
//! - Nothing delays typing or clicking, and hover never moves
//!   layout — movement is visual-transform only, so hit rects
//!   and neighbours stay exactly where they were.
//! - Repaint only while something is moving; the focus timer
//!   repaints once per second (main.rs).
//! - Turning the mode back up never replays a stale transition
//!   (the wrappers snap egui's state while Off).
//!
//! QA hooks (dev only, env): SUTRA_ANIM_T=<0..1> freezes enter /
//! row / glide animations at that progress so start/mid/end
//! frames can be captured as stills; SUTRA_QA_ANIM=tick|add|
//! delete seeds that row animation on the first suitable to-do
//! at launch (no data is changed); SUTRA_ANIM_MODE=off|subtle|
//! lively forces the setting (legacy SUTRA_ANIMATIONS=0|1 still
//! works). Frozen frames do not request repaint.
//!
//! The Windows reduced-motion setting cannot be read here
//! (egui/winit 0.29 expose no such API), so this setting is the
//! switch; it defaults to Lively. If a Windows binding ever
//! lands for another reason, seed the default from it.

use std::collections::HashMap;
use std::sync::OnceLock;

use eframe::egui::{self, Color32, Id, Ui};

use crate::tokens;

const MODE_ID: &str = "lifeos_anim_mode";
const FRAME_ID: &str = "lifeos_frame_nr";

// ---------------------------------------------------------------------------
// The setting
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum AnimMode {
    Off,
    Subtle,
    #[default]
    Lively,
}

impl AnimMode {
    pub fn name(self) -> &'static str {
        match self {
            AnimMode::Off => "off",
            AnimMode::Subtle => "subtle",
            AnimMode::Lively => "lively",
        }
    }

    pub fn from_name(s: &str) -> Option<Self> {
        match s {
            "off" => Some(AnimMode::Off),
            "subtle" => Some(AnimMode::Subtle),
            "lively" => Some(AnimMode::Lively),
            _ => None,
        }
    }

    pub fn index(self) -> usize {
        match self {
            AnimMode::Off => 0,
            AnimMode::Subtle => 1,
            AnimMode::Lively => 2,
        }
    }

    pub fn from_index(i: usize) -> Self {
        match i {
            0 => AnimMode::Off,
            1 => AnimMode::Subtle,
            _ => AnimMode::Lively,
        }
    }

    /// Resolve the persisted setting. The new string
    /// (`animations_mode`) wins; the old Phase-5 boolean
    /// migrates on → Lively, off → Off; nothing saved (fresh
    /// install) defaults to Lively (§3).
    pub fn migrate(saved_mode: Option<&str>, saved_bool: Option<bool>) -> Self {
        if let Some(m) = saved_mode.and_then(Self::from_name) {
            return m;
        }
        match saved_bool {
            Some(true) => AnimMode::Lively,
            Some(false) => AnimMode::Off,
            None => AnimMode::Lively,
        }
    }

    /// QA env override, if set: SUTRA_ANIM_MODE wins over the
    /// legacy SUTRA_ANIMATIONS=0|1.
    pub fn from_env() -> Option<Self> {
        if let Ok(v) = std::env::var("SUTRA_ANIM_MODE") {
            if let Some(m) = Self::from_name(v.trim().to_lowercase().as_str()) {
                return Some(m);
            }
        }
        std::env::var("SUTRA_ANIMATIONS").ok().map(|v| {
            if v == "0" {
                AnimMode::Off
            } else {
                AnimMode::Lively
            }
        })
    }

    /// Subtle runs the same fades shorter; Off is instant.
    pub fn duration_scale(self) -> f32 {
        match self {
            AnimMode::Off => 0.0,
            AnimMode::Subtle => 0.6,
            AnimMode::Lively => 1.0,
        }
    }

    pub fn scaled(self, lively_secs: f32) -> f32 {
        lively_secs * self.duration_scale()
    }

    /// Travel/lift/pop/height movement is Lively-only; Subtle
    /// is opacity and colour only.
    pub fn movement(self) -> bool {
        self == AnimMode::Lively
    }

    pub fn enabled(self) -> bool {
        self != AnimMode::Off
    }
}

/// Called once per frame from the app update loop, before any
/// UI: publishes the Animations mode and advances the frame
/// counter the enter helpers use to spot a fresh open.
pub fn begin_frame(ctx: &egui::Context, mode: AnimMode) {
    ctx.data_mut(|d| {
        d.insert_temp(Id::new(MODE_ID), mode);
        let frame = d.get_temp::<u64>(Id::new(FRAME_ID)).unwrap_or(0) + 1;
        d.insert_temp(Id::new(FRAME_ID), frame);
    });
    // egui's own animated widgets (collapsing headers) follow
    // the same switch and the panel duration.
    let mut style = (*ctx.style()).clone();
    style.animation_time = mode.scaled(tokens::MOTION_PANEL_SECS);
    ctx.set_style(style);
}

pub fn mode(ctx: &egui::Context) -> AnimMode {
    ctx.data(|d| d.get_temp::<AnimMode>(Id::new(MODE_ID)))
        .unwrap_or_default()
}

pub fn enabled(ctx: &egui::Context) -> bool {
    mode(ctx).enabled()
}

pub fn movement(ctx: &egui::Context) -> bool {
    mode(ctx).movement()
}

fn frame_nr(ctx: &egui::Context) -> u64 {
    ctx.data(|d| d.get_temp::<u64>(Id::new(FRAME_ID)))
        .unwrap_or(0)
}

// ---------------------------------------------------------------------------
// QA freeze hooks
// ---------------------------------------------------------------------------

/// SUTRA_ANIM_T=<0..1>: freeze enter/row/glide animations at
/// this progress for still-frame capture. None in normal use.
pub fn qa_t() -> Option<f32> {
    static QA_T: OnceLock<Option<f32>> = OnceLock::new();
    *QA_T.get_or_init(|| {
        std::env::var("SUTRA_ANIM_T")
            .ok()
            .and_then(|v| v.trim().parse::<f32>().ok())
            .map(|t| t.clamp(0.0, 1.0))
    })
}

/// SUTRA_QA_ANIM=tick|add|delete: seed that row animation at
/// launch (see sync_tasks). None in normal use.
pub fn qa_scene() -> Option<String> {
    static QA_SCENE: OnceLock<Option<String>> = OnceLock::new();
    QA_SCENE
        .get_or_init(|| std::env::var("SUTRA_QA_ANIM").ok())
        .clone()
}

// ---------------------------------------------------------------------------
// Easing and pure phase maths (unit-tested)
// ---------------------------------------------------------------------------

/// Ease-out cubic: fast start, soft landing.
pub fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// Ease in-out (smoothstep): change is spread evenly across
/// the whole duration, so a 240ms fold shows distinct
/// in-between frames at 30fps instead of jumping most of
/// the way in frame one and crawling after (v0.1.7 Part C
/// item 1 — cubic-out gave only 1-4 visible steps).
pub fn ease_in_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Ease-out with a tiny overshoot (peak ≈1.04): only the tick
/// pop and the kanban card drop settle may use this (§3).
pub fn ease_out_back(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let s = 1.2_f32;
    let u = t - 1.0;
    1.0 + (s + 1.0) * u.powi(3) + s * u.powi(2)
}

/// Progress of one staggered section: starts `index` steps in,
/// runs `dur`. Pure so the 30ms×6 / 300ms-total table is
/// testable without a clock.
pub fn stagger_progress(elapsed: f32, index: usize, step: f32, dur: f32) -> f32 {
    ((elapsed - index as f32 * step) / dur).clamp(0.0, 1.0)
}

/// Heading-flash alpha envelope: fades in fast, out over the
/// rest of its 300ms. `t` is 0..1 through the flash.
pub fn flash_alpha(t: f32) -> f32 {
    if !(0.0..=1.0).contains(&t) {
        return 0.0;
    }
    (t / 0.25).min(1.0) * (1.0 - ease_out(((t - 0.25) / 0.75).clamp(0.0, 1.0)))
}

/// Where the tick sequence (§3, 450ms total) is at raw
/// progress `t`: the box pops and the tick draws first, the
/// strike follows, then the row slides/collapses out of its
/// old group and opens in Completed with a glow. `switch` is
/// the progress at which the row changes group.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TickPhases {
    /// Checkbox scale (1.0 = rest; >1 only mid-pop, Lively).
    pub pop_scale: f32,
    /// Tick draw progress 0..1 (reversed when unticking).
    pub draw: f32,
    /// Strike-through progress 0..1.
    pub strike: f32,
    /// Row height fraction in whichever group it sits in.
    pub height_frac: f32,
    /// Row opacity (Subtle dips instead of collapsing).
    pub opacity: f32,
    /// Horizontal slide offset in px (Lively, leaving group).
    pub slide_x: f32,
    /// Arrival glow alpha 0..1 in the new group.
    pub glow: f32,
    /// True once the row belongs to its new group.
    pub switched: bool,
}

pub fn tick_phases(t: f32, to_done: bool, mode: AnimMode) -> TickPhases {
    let t = t.clamp(0.0, 1.0);
    let lively = mode.movement();
    // Draw 0–0.35, strike 0.25–0.55, brief hold, leave
    // 0.55–0.80 (row slides + gap closes), arrive 0.80–1.00.
    // Each stage spans several 30fps frames so the tick,
    // strike and move are all seen (Part C item 2). Subtle
    // switches at the midpoint with an opacity dip.
    let switch_at = if lively { 0.80 } else { 0.50 };
    let draw_fwd = ease_in_out((t / 0.35).clamp(0.0, 1.0));
    let strike_fwd = ease_in_out(((t - 0.25) / 0.30).clamp(0.0, 1.0));
    let (draw, strike) = if to_done {
        (draw_fwd, strike_fwd)
    } else {
        (1.0 - draw_fwd, 1.0 - strike_fwd)
    };
    let pop_scale = if lively && to_done {
        // One pop: swell to ~1.35 and settle with overshoot.
        let p = (t / 0.35).clamp(0.0, 1.0);
        1.0 + 0.35 * (ease_out_back(p) - p * p) * (1.0 - p).max(0.0)
            + 0.18 * (std::f32::consts::PI * p).sin()
    } else {
        1.0
    };
    let (height_frac, opacity, slide_x, glow) = if lively {
        if t < 0.55 {
            (1.0, 1.0, 0.0, 0.0)
        } else if t < switch_at {
            let p = ease_in_out((t - 0.55) / (switch_at - 0.55));
            (1.0 - p, 1.0 - 0.6 * p, 24.0 * p, 0.0)
        } else {
            let p = ease_in_out((t - switch_at) / (1.0 - switch_at));
            (p, 0.4 + 0.6 * p, 0.0, (1.0 - p) * 0.5)
        }
    } else if t < switch_at {
        (1.0, 1.0 - ease_out(t / switch_at) * 0.85, 0.0, 0.0)
    } else {
        let p = ease_out((t - switch_at) / (1.0 - switch_at));
        (1.0, 0.15 + 0.85 * p, 0.0, (1.0 - p) * 0.35)
    };
    TickPhases {
        pop_scale,
        draw,
        strike,
        height_frac,
        opacity,
        slide_x,
        glow,
        switched: t >= switch_at,
    }
}

/// Add-row (§3, 250ms): height opens from zero and glows once
/// (Lively); Subtle fades in at full height.
pub fn add_phases(t: f32, mode: AnimMode) -> (f32, f32, f32) {
    let t = t.clamp(0.0, 1.0);
    let e = ease_out(t);
    if mode.movement() {
        (e, 0.25 + 0.75 * e, (std::f32::consts::PI * t).sin().max(0.0) * 0.45)
    } else {
        (1.0, e, 0.0)
    }
}

/// Delete-row (§3, 200ms): fades while the gap closes
/// (Lively); Subtle fades, then the gap closes at the end.
pub fn delete_phases(t: f32, mode: AnimMode) -> (f32, f32) {
    let t = t.clamp(0.0, 1.0);
    let e = ease_out(t);
    if mode.movement() {
        (1.0 - e, 1.0 - e)
    } else {
        (1.0, 1.0 - e)
    }
}

// ---------------------------------------------------------------------------
// Animated values
// ---------------------------------------------------------------------------

/// 0..1 progress toward `target` over `secs` (Lively time;
/// scaled by mode), ease-out. First sight snaps, so things
/// never animate in merely for appearing. Off = instant.
pub fn bool_t(ctx: &egui::Context, id: Id, target: bool, secs: f32) -> f32 {
    bool_t_eased(ctx, id, target, secs, egui::emath::easing::cubic_out)
}

/// Fold progress: ease in-out so every in-between frame at
/// 30fps is visibly different (Part C item 1).
pub fn bool_t_fold(ctx: &egui::Context, id: Id, target: bool, secs: f32) -> f32 {
    bool_t_eased(ctx, id, target, secs, egui::emath::easing::cubic_in_out)
}

fn bool_t_eased(
    ctx: &egui::Context,
    id: Id,
    target: bool,
    secs: f32,
    easing: fn(f32) -> f32,
) -> f32 {
    let m = mode(ctx);
    if !m.enabled() {
        // Keep egui's state in step (tiny time = snap) so
        // turning animations back up does not replay stale.
        let _ = ctx.animate_bool_with_time_and_easing(id, target, 0.001, easing);
        return if target { 1.0 } else { 0.0 };
    }
    let v = ctx.animate_bool_with_time_and_easing(id, target, m.scaled(secs), easing);
    // Frame pacing: while a fold/hover is mid-flight, keep
    // repainting every frame so the recording/display never
    // skips the in-between steps.
    if v > 0.001 && v < 0.999 {
        ctx.request_repaint();
    }
    v
}

#[derive(Clone, Copy)]
struct Glide {
    from: f32,
    to: f32,
    start: f64,
}

impl Glide {
    fn at(&self, now: f64, secs: f32, overshoot: bool) -> f32 {
        self.at_eased(now, secs, overshoot, false)
    }

    fn at_eased(&self, now: f64, secs: f32, overshoot: bool, in_out: bool) -> f32 {
        let ease = |t: f32| {
            if overshoot {
                ease_out_back(t)
            } else if in_out {
                ease_in_out(t)
            } else {
                ease_out(t)
            }
        };
        if let Some(q) = qa_t() {
            return self.from + (self.to - self.from) * ease(q);
        }
        let t = ((now - self.start) as f32 / secs).clamp(0.0, 1.0);
        self.from + (self.to - self.from) * ease(t)
    }
}

/// A value gliding to `target` over `secs` with ease-out
/// (egui's animate_value_with_time is linear, which read as
/// mechanical). Retargeting mid-flight starts from the value
/// on screen. First sight snaps. Off = instant. `overshoot`
/// is only for the kanban card drop settle.
pub fn glide(ctx: &egui::Context, id: Id, target: f32, secs: f32, overshoot: bool) -> f32 {
    glide_inner(ctx, id, target, secs, overshoot, false)
}

/// Glide for travel (underline, segmented highlight, panel
/// widths, drag gap): Subtle is opacity-only, so travel snaps
/// there instead of sliding shorter.
pub fn glide_travel(ctx: &egui::Context, id: Id, target: f32, secs: f32) -> f32 {
    glide_inner(ctx, id, target, secs, false, true)
}

fn glide_inner(
    ctx: &egui::Context,
    id: Id,
    target: f32,
    secs: f32,
    overshoot: bool,
    travel: bool,
) -> f32 {
    let m = mode(ctx);
    let m = if travel && m == AnimMode::Subtle {
        AnimMode::Off
    } else {
        m
    };
    let now = ctx.input(|i| i.time);
    let scaled = m.scaled(secs).max(0.001);
    let state = ctx.data_mut(|d| {
        let mut st = d.get_temp::<Glide>(id).unwrap_or(Glide {
            from: target,
            to: target,
            start: now,
        });
        if !m.enabled() {
            st = Glide {
                from: target,
                to: target,
                start: now,
            };
        } else if (st.to - target).abs() > f32::EPSILON {
            st = Glide {
                from: st.at_eased(now, scaled, overshoot, travel),
                to: target,
                start: now,
            };
        }
        d.insert_temp(id, st);
        st
    });
    if !m.enabled() {
        return target;
    }
    let v = state.at_eased(now, scaled, overshoot, travel);
    if qa_t().is_none() && (v - target).abs() > 0.01 {
        ctx.request_repaint();
    }
    v
}

/// Plain ease-out glide (see `glide`).
pub fn value(ctx: &egui::Context, id: Id, target: f32, secs: f32) -> f32 {
    glide(ctx, id, target, secs, false)
}

/// Hover progress for one widget (120ms fill fade).
pub fn hover_t(ui: &Ui, id: Id, hovered: bool) -> f32 {
    bool_t(ui.ctx(), id.with("hover"), hovered, tokens::MOTION_HOVER_SECS)
}

/// Press progress for one widget (80ms darken + 1px down).
pub fn press_t(ui: &Ui, id: Id, pressed: bool) -> f32 {
    bool_t(ui.ctx(), id.with("press"), pressed, tokens::MOTION_PRESS_SECS)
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
/// Returns the fill and the press progress (for the 1px
/// travel). Layout never moves; only the fill answers.
pub fn state_fill_press(
    ui: &Ui,
    id: Id,
    base: Color32,
    hover: Color32,
    press: Color32,
    hovered: bool,
    pressed: bool,
) -> (Color32, f32) {
    let h = hover_t(ui, id, hovered);
    let p = press_t(ui, id, pressed);
    (lerp(lerp(base, hover, h), press, p), p)
}

pub fn state_fill(
    ui: &Ui,
    id: Id,
    base: Color32,
    hover: Color32,
    press: Color32,
    hovered: bool,
    pressed: bool,
) -> Color32 {
    state_fill_press(ui, id, base, hover, press, hovered, pressed).0
}

/// Visual-only translation for press/lift/rise: painting moves,
/// hit rects and layout do not, so neighbours never shift and
/// clicks are never blocked or offset.
pub fn translate(ui: &mut Ui, delta: egui::Vec2, body: impl FnOnce(&mut Ui)) {
    if delta == egui::Vec2::ZERO {
        body(ui);
    } else {
        ui.with_visual_transform(
            egui::emath::TSTransform::from_translation(delta),
            body,
        );
    }
}

// ---------------------------------------------------------------------------
// Enter animations (popups, drawer, views, Home)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct EnterAnim {
    start: f64,
    last_frame: u64,
}

/// Eased enter progress for something shown every frame while
/// open: a gap of more than one frame since the last call
/// means it was closed, so the next open animates again.
/// Off = 1 instantly; QA freeze pins the progress.
pub fn enter_t(ctx: &egui::Context, id: Id, secs: f32) -> f32 {
    let m = mode(ctx);
    if !m.enabled() {
        return 1.0;
    }
    if qa_scene().is_none() {
        if let Some(q) = qa_t() {
            return ease_out(q);
        }
    }
    let now = ctx.input(|i| i.time);
    let frame = frame_nr(ctx);
    let state = ctx.data_mut(|d| {
        let key = id.with("enter");
        let mut st = d.get_temp::<EnterAnim>(key).unwrap_or(EnterAnim {
            start: now,
            last_frame: frame,
        });
        if frame > st.last_frame + 1 {
            st.start = now;
        }
        st.last_frame = frame;
        d.insert_temp(key, st);
        st
    });
    let t = ((now - state.start) as f32 / m.scaled(secs).max(0.001)).clamp(0.0, 1.0);
    if t < 1.0 {
        ctx.request_repaint();
    }
    ease_out(t)
}

/// Fade-and-rise for a popup/search/modal (§3: 160ms, rise
/// 8px). Returns (opacity, rise offset in px to add to y).
/// Subtle fades only; Off is instant.
pub fn popup_t(ctx: &egui::Context, id: Id) -> (f32, f32) {
    let e = enter_t(ctx, id, tokens::MOTION_POPUP_SECS);
    let rise = if movement(ctx) {
        (1.0 - e) * tokens::POPUP_RISE
    } else {
        0.0
    };
    (e, rise)
}

/// Slide-in for the to-do drawer (§3: 240ms). Returns
/// (slide progress, opacity): Lively slides at full opacity,
/// Subtle fades in place, Off is instant.
pub fn drawer_t(ctx: &egui::Context, id: Id) -> (f32, f32) {
    let e = enter_t(ctx, id, tokens::MOTION_PANEL_SECS);
    if movement(ctx) {
        (e, 1.0)
    } else {
        (1.0, e)
    }
}

#[derive(Clone)]
struct ViewAnim {
    key: String,
    start: f64,
}

/// Tab/view switch (§3: content fades in and rises 8px over
/// 220ms). A new key restarts; the first key ever seen snaps
/// (launch is Home's stagger, not a fade). Returns
/// (opacity, rise px). Subtle fades only; Off is instant.
pub fn view_t(ctx: &egui::Context, key: &str) -> (f32, f32) {
    let m = mode(ctx);
    if !m.enabled() {
        return (1.0, 0.0);
    }
    let now = ctx.input(|i| i.time);
    let id = Id::new("lifeos_view_anim");
    let state = ctx.data_mut(|d| {
        let mut st = d.get_temp::<ViewAnim>(id).unwrap_or(ViewAnim {
            key: key.to_string(),
            start: now - 10.0,
        });
        if st.key != key {
            st = ViewAnim {
                key: key.to_string(),
                start: now,
            };
        }
        d.insert_temp(id, st.clone());
        st
    });
    let e = if qa_scene().is_none() {
        if let Some(q) = qa_t() {
            ease_out(q)
        } else {
            let t = ((now - state.start) as f32 / m.scaled(tokens::MOTION_VIEW_SECS))
                .clamp(0.0, 1.0);
            if t < 1.0 {
                ctx.request_repaint();
            }
            ease_out(t)
        }
    } else {
        let t = ((now - state.start) as f32 / m.scaled(tokens::MOTION_VIEW_SECS)).clamp(0.0, 1.0);
        if t < 1.0 {
            ctx.request_repaint();
        }
        ease_out(t)
    };
    let rise = if m.movement() {
        (1.0 - e) * tokens::POPUP_RISE
    } else {
        0.0
    };
    (e, rise)
}

/// Home section stagger (§3: 30ms apart, at most 6, 300ms
/// total). Returns (opacity, rise px) for section `index`.
/// Restarts when Home is re-entered (frame-gap detection).
pub fn stagger_t(ctx: &egui::Context, index: usize) -> (f32, f32) {
    let m = mode(ctx);
    if !m.enabled() {
        return (1.0, 0.0);
    }
    let index = index.min(5);
    let scale = m.duration_scale();
    let elapsed = if let Some(q) = qa_t() {
        // Freeze across the whole 300ms sequence.
        q * (tokens::MOTION_STAGGER_STEP_SECS * 5.0 + tokens::MOTION_STAGGER_SECS) * scale
    } else {
        let now = ctx.input(|i| i.time);
        let frame = frame_nr(ctx);
        let id = Id::new("lifeos_home_stagger");
        let state = ctx.data_mut(|d| {
            let mut st = d.get_temp::<EnterAnim>(id).unwrap_or(EnterAnim {
                start: now,
                last_frame: frame,
            });
            if frame > st.last_frame + 1 {
                st.start = now;
            }
            st.last_frame = frame;
            d.insert_temp(id, st);
            st
        });
        (now - state.start) as f32
    };
    let t = stagger_progress(
        elapsed,
        index,
        tokens::MOTION_STAGGER_STEP_SECS * scale,
        tokens::MOTION_STAGGER_SECS * scale,
    );
    if qa_t().is_none() && t < 1.0 {
        ctx.request_repaint();
    }
    let e = ease_out(t);
    let rise = if m.movement() {
        (1.0 - e) * tokens::POPUP_RISE
    } else {
        0.0
    };
    (e, rise)
}

/// Wrap one Home section in its stagger fade/rise.
pub fn stagger_section(ui: &mut Ui, index: usize, body: impl FnOnce(&mut Ui)) {
    let (opacity, rise) = stagger_t(ui.ctx(), index);
    translate(ui, egui::vec2(0.0, rise), |ui| {
        ui.scope(|ui| {
            ui.set_opacity(opacity);
            body(ui);
        });
    });
}

// ---------------------------------------------------------------------------
// Collapsible bodies (folders, panels, Completed group)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Default)]
struct CollapseAnim {
    /// Last measured full height of the body.
    full_h: f32,
}

/// Smooth open/close for a folder/section/panel body (§3:
/// unfold 240ms): the body is clipped to an animated fraction
/// of its measured height, so following content glides
/// instead of jumping. Subtle fades the body in at full
/// height and closes instantly (opacity only). `open` is the
/// target state; while closing the caller keeps rendering
/// until this returns false. Returns true while visible.
/// Fold progress 0 (shut) .. 1 (open) sharing the exact
/// animation state `collapsible` uses for the same base id,
/// so a chevron rotates in step with the height glide.
/// Lively only: Subtle fades without sliding (chevron snaps),
/// Off is instant. Mid-click reversal is inherent: egui's
/// animate_bool retargets from the current value.
pub fn collapse_t(ctx: &egui::Context, id: Id, open: bool) -> f32 {
    if !movement(ctx) {
        // Keep state in step so switching to Lively later
        // does not replay a stale fold.
        let _ = bool_t_fold(ctx, id.with("collapse"), open, tokens::MOTION_PANEL_SECS);
        return if open { 1.0 } else { 0.0 };
    }
    bool_t_fold(ctx, id.with("collapse"), open, tokens::MOTION_PANEL_SECS)
}

pub fn collapsible(ui: &mut Ui, id: Id, open: bool, body: impl FnOnce(&mut Ui)) -> bool {
    let m = mode(ui.ctx());
    if m == AnimMode::Subtle {
        if !open {
            // Keep bool state in step for a later Lively.
            let _ = bool_t_fold(ui.ctx(), id.with("collapse"), false, tokens::MOTION_PANEL_SECS);
            return false;
        }
        let e = enter_t(ui.ctx(), id.with("collapse_fade"), tokens::MOTION_PANEL_SECS);
        ui.scope(|ui| {
            ui.set_opacity(e);
            body(ui);
        });
        return true;
    }
    let t = bool_t_fold(ui.ctx(), id.with("collapse"), open, tokens::MOTION_PANEL_SECS);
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
    if known_h <= 0.0 {
        // First ever open: measure invisibly (zero-height clip)
        // so the first visible frame already glides from shut
        // instead of flashing full height for one frame.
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
    // Cap at the visible height: a tall body inside a
    // ScrollArea (right To Do list) measured 600px+ while
    // only ~220px shows, so known_h * t stayed above the
    // viewport until the last frames and the fold looked
    // instant (measured 2026-12-30, Part C item 1).
    let height = known_h.min(ui.available_height().max(0.0)) * t;
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    let mut child = ui.child_ui(rect, *ui.layout(), None);
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    // No opacity fade during the glide: fading the body's
    // opaque fills (scroll surface, cards) over the panel
    // read as a dark/black wash popping in while collapsing
    // or opening (waa, 2026-12-27). Clip alone is the motion;
    // the canvas underlay in main.rs covers any gap.
    let _out = child.scope(body);
    // Do NOT re-measure full_h here: the scope rect is the
    // clipped animated height, so storing it would shrink
    // known_h every frame and the fold would collapse
    // exponentially (near-instant, then a pop) instead of
    // gliding over MOTION_PANEL_SECS. full_h is measured
    // only fully open / on first open, above.
    true
}

// ---------------------------------------------------------------------------
// To-do row animations (add / tick / delete), diff-driven
// ---------------------------------------------------------------------------

/// The slice of a to-do the row animations need. The app feeds
/// the whole list to `sync_tasks` every frame; new ids animate
/// in, done-flips tick in place then slide to their new group,
/// vanished ids leave a fading ghost. Diffing (instead of
/// hooking every create/toggle/delete site) means every view
/// and every creation route inherits the same motion, and the
/// database write itself is never delayed.
#[derive(Clone, Debug, PartialEq)]
pub struct TaskSnap {
    pub id: String,
    pub title: String,
    pub done: bool,
    pub due: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RowAnimKind {
    Add,
    Tick { to_done: bool },
    Delete,
}

impl RowAnimKind {
    pub fn secs(self) -> f32 {
        match self {
            RowAnimKind::Add => tokens::MOTION_ADD_SECS,
            RowAnimKind::Tick { .. } => tokens::MOTION_CHECK_SECS,
            RowAnimKind::Delete => tokens::MOTION_DELETE_SECS,
        }
    }
}

#[derive(Clone)]
struct RowAnim {
    snap: TaskSnap,
    kind: RowAnimKind,
    start: f64,
}

#[derive(Clone, Default)]
struct RowRegistry {
    prev: HashMap<String, TaskSnap>,
    anims: Vec<RowAnim>,
    seeded: bool,
}

const REGISTRY_ID: &str = "lifeos_row_anims";
/// Bulk changes (sync arrival, workspace switch) do not
/// animate a dozen rows at once.
const MAX_DIFF_ANIMS: usize = 6;

/// The registry lives behind an Arc<Mutex<..>> so per-row
/// lookups clone a pointer, not the whole task map (egui temp
/// data clones on read).
type SharedRegistry = std::sync::Arc<std::sync::Mutex<RowRegistry>>;

fn with_registry<R>(ctx: &egui::Context, f: impl FnOnce(&mut RowRegistry) -> R) -> R {
    let shared: SharedRegistry = ctx.data_mut(|d| {
        d.get_temp_mut_or_insert_with(Id::new(REGISTRY_ID), || {
            std::sync::Arc::new(std::sync::Mutex::new(RowRegistry::default()))
        })
        .clone()
    });
    let mut reg = shared.lock().unwrap_or_else(|e| e.into_inner());
    f(&mut reg)
}

/// Feed the current to-dos once per frame (main.rs, before
/// panels render). Starts/prunes row animations.
pub fn sync_tasks(ctx: &egui::Context, tasks: &[TaskSnap]) {
    let m = mode(ctx);
    let now = ctx.input(|i| i.time);
    let current: HashMap<String, TaskSnap> =
        tasks.iter().map(|t| (t.id.clone(), t.clone())).collect();
    let active = with_registry(ctx, |reg| {
        if !reg.seeded {
            reg.seeded = true;
            reg.prev = current;
            // QA: seed one row animation for frame capture. No
            // data changes; the row paints the frozen progress.
            if let Some(scene) = qa_scene() {
                let pick = tasks.iter().find(|t| !t.done).or_else(|| tasks.first());
                if let Some(snap) = pick {
                    let kind = match scene.as_str() {
                        "tick" => Some(RowAnimKind::Tick { to_done: true }),
                        "add" => Some(RowAnimKind::Add),
                        "delete" => Some(RowAnimKind::Delete),
                        _ => None,
                    };
                    if let Some(kind) = kind {
                        reg.anims.push(RowAnim {
                            snap: snap.clone(),
                            kind,
                            start: now,
                        });
                    }
                }
            }
            return false;
        }
        if !m.enabled() {
            reg.anims.clear();
            reg.prev = current;
            return false;
        }
        // Prune finished (QA-frozen animations never finish).
        if qa_t().is_none() {
            reg.anims
                .retain(|a| (now - a.start) as f32 <= m.scaled(a.kind.secs()));
        }
        let mut fresh: Vec<RowAnim> = Vec::new();
        for t in tasks {
            match reg.prev.get(&t.id) {
                None => fresh.push(RowAnim {
                    snap: t.clone(),
                    kind: RowAnimKind::Add,
                    start: now,
                }),
                Some(old) if old.done != t.done => fresh.push(RowAnim {
                    snap: t.clone(),
                    kind: RowAnimKind::Tick { to_done: t.done },
                    start: now,
                }),
                _ => {}
            }
        }
        for (id, old) in &reg.prev {
            if !current.contains_key(id) {
                fresh.push(RowAnim {
                    snap: old.clone(),
                    kind: RowAnimKind::Delete,
                    start: now,
                });
            }
        }
        if fresh.len() <= MAX_DIFF_ANIMS {
            for a in fresh {
                // One animation per row; the newest wins (tick
                // a row that is still opening and it ticks).
                reg.anims.retain(|x| x.snap.id != a.snap.id);
                reg.anims.push(a);
            }
        }
        reg.prev = current;
        !reg.anims.is_empty()
    });
    if active && qa_t().is_none() {
        ctx.request_repaint();
    }
}

/// The row animation for one to-do, as (kind, raw progress
/// 0..1). Progress is mode-scaled; QA freeze pins it.
pub fn row_anim(ctx: &egui::Context, task_id: &str) -> Option<(RowAnimKind, f32)> {
    let m = mode(ctx);
    if !m.enabled() {
        return None;
    }
    let found = with_registry(ctx, |reg| {
        reg.anims
            .iter()
            .find(|a| a.snap.id == task_id)
            .map(|a| (a.kind, a.start))
    })?;
    let (kind, start) = found;
    if let Some(q) = qa_t() {
        return Some((kind, q));
    }
    let now = ctx.input(|i| i.time);
    let t = ((now - start) as f32 / m.scaled(kind.secs())).clamp(0.0, 1.0);
    if t < 1.0 {
        ctx.request_repaint();
    }
    Some((kind, t))
}

/// Deleted rows still fading/closing, with raw progress, so
/// list views can keep painting the ghost in its old place.
pub fn delete_ghosts(ctx: &egui::Context) -> Vec<(TaskSnap, f32)> {
    let m = mode(ctx);
    if !m.enabled() {
        return Vec::new();
    }
    let now = ctx.input(|i| i.time);
    with_registry(ctx, |reg| {
        reg.anims
            .iter()
            .filter(|a| a.kind == RowAnimKind::Delete)
            .map(|a| {
                let t = qa_t().unwrap_or_else(|| {
                    ((now - a.start) as f32 / m.scaled(a.kind.secs())).clamp(0.0, 1.0)
                });
                (a.snap.clone(), t)
            })
            .collect()
    })
}

/// True while a ticking row still belongs to its old group
/// (it has not reached the switch point of the sequence).
pub fn tick_holding(ctx: &egui::Context, task_id: &str) -> bool {
    tick_holding_from(ctx, task_id).is_some()
}

/// While a ticking row holds its old group, the `done` value
/// that group is computed from (false when ticking to done,
/// true when unticking). Derived from the animation, not the
/// record, so the QA-seeded tick (no data change) also holds.
/// The `done` value a ticking row's group is computed from
/// for the whole sequence: old group before the switch point,
/// new group after. (In real use the record already flipped;
/// this also makes the QA-seeded tick group correctly.)
pub fn tick_group_done(ctx: &egui::Context, task_id: &str) -> Option<bool> {
    match row_anim(ctx, task_id) {
        Some((RowAnimKind::Tick { to_done }, t)) => Some(
            if tick_phases(t, to_done, mode(ctx)).switched {
                to_done
            } else {
                !to_done
            },
        ),
        _ => None,
    }
}

pub fn tick_holding_from(ctx: &egui::Context, task_id: &str) -> Option<bool> {
    match row_anim(ctx, task_id) {
        Some((RowAnimKind::Tick { to_done }, t))
            if !tick_phases(t, to_done, mode(ctx)).switched =>
        {
            Some(!to_done)
        }
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// One-shot glow (kanban card drop settle, tick landing)
// ---------------------------------------------------------------------------

/// Start a 300ms glow on `id` (e.g. a card that just landed).
pub fn start_glow(ctx: &egui::Context, id: Id) {
    if !enabled(ctx) {
        return;
    }
    let now = ctx.input(|i| i.time);
    ctx.data_mut(|d| d.insert_temp(id.with("glow"), now));
}

/// Glow alpha 0..1 for `id`; 0 when no glow is running.
pub fn glow_alpha(ctx: &egui::Context, id: Id) -> f32 {
    let m = mode(ctx);
    if !m.enabled() {
        return 0.0;
    }
    let Some(start) = ctx.data(|d| d.get_temp::<f64>(id.with("glow"))) else {
        return 0.0;
    };
    if let Some(q) = qa_t() {
        return flash_alpha(q) * 0.6;
    }
    let now = ctx.input(|i| i.time);
    let t = ((now - start) as f32 / m.scaled(0.300)).clamp(0.0, 1.0);
    if t < 1.0 {
        ctx.request_repaint();
    }
    flash_alpha(t) * 0.6
}

/// Kanban card drop settle (§3: 180ms, tiny overshoot): the
/// card lands from 6px above its slot. Shares the glow start
/// (`start_glow` with the same id). Lively only; 0 at rest.
pub fn settle_dy(ctx: &egui::Context, id: Id) -> f32 {
    let m = mode(ctx);
    if !m.movement() {
        return 0.0;
    }
    let Some(start) = ctx.data(|d| d.get_temp::<f64>(id.with("glow"))) else {
        return 0.0;
    };
    let t = if let Some(q) = qa_t() {
        q
    } else {
        let now = ctx.input(|i| i.time);
        let t = ((now - start) as f32 / tokens::MOTION_DRAG_SECS).clamp(0.0, 1.0);
        if t < 1.0 {
            ctx.request_repaint();
        }
        t
    };
    -6.0 * (1.0 - ease_out_back(t))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ease_out_endpoints_and_shape() {
        assert_eq!(ease_out(0.0), 0.0);
        assert_eq!(ease_out(1.0), 1.0);
        assert!(ease_out(1.0 / 3.0) > 0.65);
        assert_eq!(ease_out(-1.0), 0.0);
        assert_eq!(ease_out(2.0), 1.0);
    }

    #[test]
    fn fold_easing_spreads_change_across_frames() {
        // At 30fps a 240ms fold samples t = 0, 1/7.2, ...
        // Every step must move visibly (>2% of the travel),
        // unlike cubic-out whose last steps are <1%.
        let steps: Vec<f32> = (0..=7).map(|i| ease_in_out(i as f32 / 7.0)).collect();
        assert!(steps.windows(2).all(|w| w[1] - w[0] > 0.02), "{steps:?}");
        assert_eq!(ease_in_out(0.0), 0.0);
        assert_eq!(ease_in_out(1.0), 1.0);
        assert!((ease_in_out(0.5) - 0.5).abs() < 0.001);
    }

    #[test]
    fn tick_stages_each_span_frames() {
        // 450ms at 30fps ≈ 13 frames: draw, strike and the
        // leaving slide must each change across several.
        let at = |t: f32| tick_phases(t, true, AnimMode::Lively);
        assert!(at(0.1).draw > 0.0 && at(0.1).draw < 1.0);
        assert!(at(0.35).draw >= 0.99);
        assert!(at(0.4).strike > 0.0 && at(0.4).strike < 1.0);
        assert!(at(0.55).strike >= 0.99);
        assert!(!at(0.6).switched && at(0.6).height_frac < 1.0);
        assert!(at(0.6).slide_x > 0.0);
        assert!(at(0.85).switched && at(0.85).height_frac > 0.0);
    }

    #[test]
    fn overshoot_is_tiny_and_only_midway() {
        assert_eq!(ease_out_back(0.0), 0.0);
        assert_eq!(ease_out_back(1.0), 1.0);
        let peak = (0..=100)
            .map(|i| ease_out_back(i as f32 / 100.0))
            .fold(0.0_f32, f32::max);
        assert!(peak > 1.01 && peak < 1.06, "peak {peak}");
    }

    #[test]
    fn mode_migration() {
        // New string wins.
        assert_eq!(
            AnimMode::migrate(Some("subtle"), Some(false)),
            AnimMode::Subtle
        );
        assert_eq!(AnimMode::migrate(Some("off"), Some(true)), AnimMode::Off);
        // Old boolean migrates on→Lively, off→Off.
        assert_eq!(AnimMode::migrate(None, Some(true)), AnimMode::Lively);
        assert_eq!(AnimMode::migrate(None, Some(false)), AnimMode::Off);
        // Fresh install and garbage both default to Lively.
        assert_eq!(AnimMode::migrate(None, None), AnimMode::Lively);
        assert_eq!(
            AnimMode::migrate(Some("banana"), None),
            AnimMode::Lively
        );
        // Round-trip through the persisted name and index.
        for m in [AnimMode::Off, AnimMode::Subtle, AnimMode::Lively] {
            assert_eq!(AnimMode::from_name(m.name()), Some(m));
            assert_eq!(AnimMode::from_index(m.index()), m);
        }
    }

    #[test]
    fn subtle_is_shorter_and_still() {
        assert_eq!(AnimMode::Lively.scaled(0.450), 0.450);
        assert!(AnimMode::Subtle.scaled(0.450) < 0.450);
        assert_eq!(AnimMode::Off.scaled(0.450), 0.0);
        assert!(AnimMode::Lively.movement());
        assert!(!AnimMode::Subtle.movement());
        assert!(!AnimMode::Off.enabled());
    }

    #[test]
    fn stagger_table_30ms_apart_max_6_300_total() {
        let step = tokens::MOTION_STAGGER_STEP_SECS;
        let dur = tokens::MOTION_STAGGER_SECS;
        // Section 0 starts at once; section 5 at 150ms.
        assert_eq!(stagger_progress(0.0, 0, step, dur), 0.0);
        assert_eq!(stagger_progress(0.149, 5, step, dur), 0.0);
        assert!(stagger_progress(0.151, 5, step, dur) > 0.0);
        // Everything is done at 300ms, not before.
        assert!(stagger_progress(0.299, 5, step, dur) < 1.0);
        assert_eq!(stagger_progress(0.300, 5, step, dur), 1.0);
        assert_eq!(step * 5.0 + dur, 0.300);
    }

    #[test]
    fn tick_sequence_phases() {
        let m = AnimMode::Lively;
        let start = tick_phases(0.0, true, m);
        assert_eq!(start.draw, 0.0);
        assert_eq!(start.strike, 0.0);
        assert_eq!(start.height_frac, 1.0);
        assert!(!start.switched);
        // Tick draws before the strike completes.
        let mid = tick_phases(0.45, true, m);
        assert_eq!(mid.draw, 1.0);
        assert!(mid.strike > 0.0 && mid.strike < 1.0);
        // Pop swells the box mid-sequence, rests at both ends.
        assert!(tick_phases(0.18, true, m).pop_scale > 1.1);
        assert_eq!(tick_phases(1.0, true, m).pop_scale, 1.0);
        // Leaves the old group, then opens in Completed.
        let leaving = tick_phases(0.72, true, m);
        assert!(leaving.height_frac < 1.0 && leaving.slide_x > 0.0);
        assert!(!leaving.switched);
        let landed = tick_phases(1.0, true, m);
        assert!(landed.switched);
        assert_eq!(landed.height_frac, 1.0);
        assert_eq!(landed.opacity, 1.0);
        // Unticking reverses draw and strike, no pop.
        let un = tick_phases(0.0, false, m);
        assert_eq!(un.draw, 1.0);
        assert_eq!(un.strike, 1.0);
        assert_eq!(tick_phases(0.5, false, m).pop_scale, 1.0);
        // Subtle: no pop, no slide, no height change ever.
        for i in 0..=10 {
            let p = tick_phases(i as f32 / 10.0, true, AnimMode::Subtle);
            assert_eq!(p.pop_scale, 1.0);
            assert_eq!(p.slide_x, 0.0);
            assert_eq!(p.height_frac, 1.0);
        }
    }

    #[test]
    fn add_and_delete_phases() {
        assert_eq!(add_phases(0.0, AnimMode::Lively).0, 0.0);
        assert_eq!(add_phases(1.0, AnimMode::Lively).0, 1.0);
        // Glow peaks mid-way, gone at both ends.
        assert!(add_phases(0.5, AnimMode::Lively).2 > 0.3);
        assert_eq!(add_phases(1.0, AnimMode::Lively).2, 0.0);
        // Subtle add: full height, fade only.
        assert_eq!(add_phases(0.0, AnimMode::Subtle).0, 1.0);
        assert_eq!(add_phases(0.0, AnimMode::Subtle).1, 0.0);
        // Delete closes the gap in Lively, fades in Subtle.
        assert_eq!(delete_phases(1.0, AnimMode::Lively), (0.0, 0.0));
        assert_eq!(delete_phases(0.5, AnimMode::Subtle).0, 1.0);
        assert!(delete_phases(0.5, AnimMode::Subtle).1 < 1.0);
    }

    #[test]
    fn flash_envelope() {
        assert_eq!(flash_alpha(0.0), 0.0);
        assert!(flash_alpha(0.25) > 0.9);
        assert_eq!(flash_alpha(1.0), 0.0);
        assert_eq!(flash_alpha(-0.5), 0.0);
        assert_eq!(flash_alpha(1.5), 0.0);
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
