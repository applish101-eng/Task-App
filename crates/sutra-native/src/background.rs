//! Phase 2: custom background (Settings → Appearance → Background).
//!
//! Theme default / solid colour / image, painted once behind all
//! three panels. egui has no backdrop blur, so the image itself is
//! decoded, downscaled to about window size and blurred on a
//! background thread; the UI keeps the old texture until the new
//! one is ready and never blurs per frame. Slider changes debounce
//! ~150 ms. When idle there is no repaint work at all.
//!
//! Readability is measured, not eyeballed (skill §6): from the
//! image's dark/bright percentile colours we pick light or dark
//! text and raise the dim until body text measures ≥4.5:1 against
//! the worst-case dimmed background. The raise is reported in
//! Settings. Missing/corrupt files fall back to the theme colour
//! with a quiet message — never a crash, never a deleted original
//! (the chosen image is copied into the app data folder).

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32};

use crate::theme::{self, Appearance, Palette};
use crate::tokens::{self, color};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BgKind {
    Theme,
    Solid,
    Image,
}

impl BgKind {
    pub fn name(self) -> &'static str {
        match self {
            BgKind::Theme => "theme",
            BgKind::Solid => "solid",
            BgKind::Image => "image",
        }
    }
    pub fn from_name(s: &str) -> Option<BgKind> {
        match s {
            "theme" => Some(BgKind::Theme),
            "solid" => Some(BgKind::Solid),
            "image" => Some(BgKind::Image),
            _ => None,
        }
    }
    pub fn index(self) -> usize {
        match self {
            BgKind::Theme => 0,
            BgKind::Solid => 1,
            BgKind::Image => 2,
        }
    }
    pub fn from_index(i: usize) -> BgKind {
        match i {
            1 => BgKind::Solid,
            2 => BgKind::Image,
            _ => BgKind::Theme,
        }
    }
}

/// Warm presets offered beside the picker (skill §6 family).
pub const PRESETS: [(&str, [u8; 3]); 8] = [
    ("Canvas", [0x1f, 0x1f, 0x1e]),
    ("Deep clay", [0x5c, 0x34, 0x24]),
    ("Mineral", [0x2e, 0x3b, 0x36]),
    ("Olive", [0x3a, 0x3d, 0x2c]),
    ("Heather", [0x35, 0x32, 0x3f]),
    ("Peach", [0xeb, 0xc9, 0xb7]),
    ("Oat", [0xe3, 0xda, 0xcc]),
    ("Ivory", [0xfa, 0xf9, 0xf5]),
];

pub const BLUR_DEFAULT: f32 = 12.0;
pub const DIM_DEFAULT: f32 = 70.0;
const DEBOUNCE: Duration = Duration::from_millis(150);

/// Percentile colours of the processed image: the representative
/// dark (p10) and bright (p90) pixels text may sit on.
#[derive(Clone, Copy, Debug)]
pub struct BgStats {
    pub dark: [u8; 3],
    pub bright: [u8; 3],
}

impl BgStats {
    pub fn solid(rgb: [u8; 3]) -> BgStats {
        BgStats { dark: rgb, bright: rgb }
    }
}

/// The readability decision for a background at a user dim.
#[derive(Clone, Copy, Debug)]
pub struct Readability {
    /// True = cream text over a black dim; false = ink text over
    /// a white dim (bright backgrounds).
    pub light_text: bool,
    /// Dim actually applied (0..=0.9), ≥ the user's slider value.
    pub effective_dim: f32,
    /// True when the dim was raised above the slider for 4.5:1.
    pub raised: bool,
    /// Worst-case background colour after dimming.
    pub worst_bg: Color32,
}

fn blend(rgb: [u8; 3], toward: [u8; 3], t: f32) -> Color32 {
    let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
    Color32::from_rgb(mix(rgb[0], toward[0]), mix(rgb[1], toward[1]), mix(rgb[2], toward[2]))
}

fn required_dim(stats: &BgStats, light_text: bool) -> f32 {
    let (worst, overlay, text) = if light_text {
        (stats.bright, [0, 0, 0], color::TEXT)
    } else {
        (stats.dark, [255, 255, 255], color::INK)
    };
    let mut d = 0.0f32;
    while d < 0.9 {
        if tokens::contrast_ratio(text, blend(worst, overlay, d)) >= 4.5 {
            return d;
        }
        d += 0.01;
    }
    0.9
}

/// Pick light/dark text (whichever needs less dim) and the dim to
/// apply: the user's value, raised only as far as 4.5:1 requires.
pub fn readability(stats: &BgStats, user_dim_pct: f32) -> Readability {
    let user = (user_dim_pct / 100.0).clamp(0.0, 0.9);
    let req_light = required_dim(stats, true);
    let req_dark = required_dim(stats, false);
    let light_text = req_light <= req_dark;
    let required = if light_text { req_light } else { req_dark };
    let effective = user.max(required);
    let worst_bg = if light_text {
        blend(stats.bright, [0, 0, 0], effective)
    } else {
        blend(stats.dark, [255, 255, 255], effective)
    };
    Readability {
        light_text,
        effective_dim: effective,
        raised: effective > user + 0.001,
        worst_bg,
    }
}

/// Blend `c` toward `toward` until it measures `min` against
/// every background in `bgs` (B12: text sits not only on the
/// dimmed background but on cards, wells and translucent hover
/// washes composited over it — adjusting against the worst
/// background alone left muted text at 3.8:1 on cards and the
/// Today button's hover wash fading into bright colours).
fn ensure_contrast(c: Color32, bgs: &[Color32], toward: Color32, min: f32) -> Color32 {
    let mut t = 0.0f32;
    loop {
        let mixed = blend([c.r(), c.g(), c.b()], [toward.r(), toward.g(), toward.b()], t);
        if bgs.iter().all(|bg| tokens::contrast_ratio(mixed, *bg) >= min) || t >= 1.0 {
            return mixed;
        }
        t += 0.02;
    }
}

/// Composite a translucent colour over an opaque background,
/// as the renderer does, so contrast can be measured on the
/// colour actually seen.
fn composite(fg: Color32, bg: Color32) -> Color32 {
    let a = fg.a() as f32 / 255.0;
    blend([bg.r(), bg.g(), bg.b()], [fg.r(), fg.g(), fg.b()], a)
}

pub fn parse_hex(s: &str) -> Option<[u8; 3]> {
    let s = s.trim().trim_start_matches('#');
    if s.len() != 6 || !s.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let v = u32::from_str_radix(s, 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

pub fn format_hex(rgb: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
}

/// Cover-fit UV rect: crop the image centrally so it fills the
/// screen without stretching. Returns (u0, v0, u1, v1).
pub fn cover_uv(img_w: f32, img_h: f32, screen_w: f32, screen_h: f32) -> (f32, f32, f32, f32) {
    if img_w <= 0.0 || img_h <= 0.0 || screen_w <= 0.0 || screen_h <= 0.0 {
        return (0.0, 0.0, 1.0, 1.0);
    }
    let img_aspect = img_w / img_h;
    let screen_aspect = screen_w / screen_h;
    if img_aspect > screen_aspect {
        // Image wider: crop left/right.
        let visible = screen_aspect / img_aspect;
        let u0 = (1.0 - visible) / 2.0;
        (u0, 0.0, u0 + visible, 1.0)
    } else {
        let visible = img_aspect / screen_aspect;
        let v0 = (1.0 - visible) / 2.0;
        (0.0, v0, 1.0, v0 + visible)
    }
}

struct Processed {
    image: egui::ColorImage,
    stats: BgStats,
}

/// Decode → downscale to about window size → blur → stats.
/// Runs on a background thread; errors are strings, never panics.
fn process_image(path: &std::path::Path, blur: f32, max_w: u32, max_h: u32) -> Result<Processed, String> {
    let reader = image::ImageReader::open(path)
        .map_err(|e| format!("Could not open the background image: {e}"))?
        .with_guessed_format()
        .map_err(|e| format!("Could not read the background image: {e}"))?;
    let decoded = reader
        .decode()
        .map_err(|_| "That file could not be decoded as PNG or JPEG.".to_string())?;
    // Downscale first (8000px sources become window-sized), then
    // blur the small image — cheap and identical on screen.
    let small = decoded.thumbnail(max_w.max(64), max_h.max(64));
    let rgba = small.to_rgba8();
    let blurred = if blur > 0.05 {
        image::imageops::blur(&rgba, blur)
    } else {
        rgba
    };
    let (w, h) = (blurred.width(), blurred.height());
    // Percentile stats from a pixel sample (stride keeps it cheap).
    let pixels: Vec<[u8; 3]> = blurred
        .pixels()
        .step_by(7)
        .map(|p| [p[0], p[1], p[2]])
        .collect();
    let stats = percentile_stats(&pixels);
    Ok(Processed {
        image: egui::ColorImage::from_rgba_unmultiplied(
            [w as usize, h as usize],
            blurred.as_raw(),
        ),
        stats,
    })
}

fn percentile_stats(pixels: &[[u8; 3]]) -> BgStats {
    if pixels.is_empty() {
        return BgStats::solid([0x1f, 0x1f, 0x1e]);
    }
    let mut by_lum: Vec<[u8; 3]> = pixels.to_vec();
    by_lum.sort_by(|a, b| {
        tokens::relative_luminance(Color32::from_rgb(a[0], a[1], a[2]))
            .partial_cmp(&tokens::relative_luminance(Color32::from_rgb(b[0], b[1], b[2])))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let pick = |q: f32| by_lum[((by_lum.len() - 1) as f32 * q) as usize];
    BgStats { dark: pick(0.10), bright: pick(0.90) }
}

pub struct BgState {
    pub kind: BgKind,
    pub solid: [u8; 3],
    /// Copied file name inside app-data/background (image kind).
    pub image_file: Option<String>,
    /// QA hook path used directly, never copied/persisted.
    pub qa_image: Option<PathBuf>,
    pub blur: f32,
    pub dim: f32,
    pub hex_buf: String,
    pub hex_error: bool,
    /// Quiet fallback message (missing/corrupt), shown in Settings.
    pub message: Option<String>,
    texture: Option<egui::TextureHandle>,
    tex_size: [usize; 2],
    stats: Option<BgStats>,
    pending: Option<Receiver<Result<Processed, String>>>,
    /// When the debounced reprocess may start.
    process_at: Option<Instant>,
    /// (path, blur, bucket) the current texture/pending reflects.
    requested: Option<(PathBuf, i32, u32, u32)>,
}

impl Default for BgState {
    fn default() -> Self {
        let solid = PRESETS[0].1;
        BgState {
            kind: BgKind::Theme,
            solid,
            image_file: None,
            qa_image: None,
            blur: BLUR_DEFAULT,
            dim: DIM_DEFAULT,
            hex_buf: format_hex(solid),
            hex_error: false,
            message: None,
            texture: None,
            tex_size: [0, 0],
            stats: None,
            pending: None,
            process_at: None,
            requested: None,
        }
    }
}

/// App data folder (same base as sutra.db): backgrounds live in
/// `<data>/Sutra/background/`.
pub fn app_data_dir() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Sutra")
}

impl BgState {
    pub fn image_path(&self) -> Option<PathBuf> {
        if let Some(p) = &self.qa_image {
            return Some(p.clone());
        }
        self.image_file
            .as_ref()
            .map(|f| app_data_dir().join("background").join(f))
    }

    /// Custom background actually painting (image needs its texture;
    /// until then — or after a failure — the theme colour shows).
    pub fn active(&self) -> bool {
        match self.kind {
            BgKind::Theme => false,
            BgKind::Solid => true,
            BgKind::Image => self.texture.is_some(),
        }
    }

    pub fn stats(&self) -> Option<BgStats> {
        match self.kind {
            BgKind::Solid => Some(BgStats::solid(self.solid)),
            BgKind::Image => self.stats,
            BgKind::Theme => None,
        }
    }

    pub fn readability(&self) -> Option<Readability> {
        if !self.active() {
            return None;
        }
        self.stats().map(|s| readability(&s, self.dim))
    }

    /// Mark image settings changed: reprocess after the debounce.
    pub fn schedule_reprocess(&mut self) {
        self.process_at = Some(Instant::now() + DEBOUNCE);
    }

    /// Per-frame housekeeping: start due processing, collect the
    /// finished texture. Requests repaints only while work is
    /// pending, so an idle app does no background work.
    pub fn poll(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(Ok(done)) => {
                    self.tex_size = done.image.size;
                    self.stats = Some(done.stats);
                    self.texture = Some(ctx.load_texture(
                        "lifeos-background",
                        done.image,
                        egui::TextureOptions::LINEAR,
                    ));
                    self.message = None;
                    self.pending = None;
                }
                Ok(Err(e)) => {
                    // Fall back to the theme colour, quietly.
                    self.texture = None;
                    self.stats = None;
                    self.message = Some(format!("{e} Showing the theme background instead."));
                    self.pending = None;
                }
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(80));
                }
                Err(TryRecvError::Disconnected) => {
                    self.pending = None;
                }
            }
        }
        if self.kind != BgKind::Image {
            return;
        }
        let Some(path) = self.image_path() else {
            return;
        };
        let screen = ctx.screen_rect().size();
        // Bucket the target size so small resizes don't reprocess;
        // growing past the bucket reprocesses (debounced).
        let bucket = |v: f32| ((v / 256.0).ceil() * 256.0) as u32;
        let (bw, bh) = (bucket(screen.x).min(2560), bucket(screen.y).min(1600));
        let key = (path.clone(), (self.blur * 2.0).round() as i32, bw, bh);
        let stale = self.requested.as_ref() != Some(&key);
        if stale && self.pending.is_none() && self.process_at.is_none() {
            // First load / resize growth: process soon, not per frame.
            self.process_at = Some(Instant::now() + DEBOUNCE);
        }
        if let Some(at) = self.process_at {
            if Instant::now() >= at {
                self.process_at = None;
                if stale && self.pending.is_none() {
                    self.requested = Some(key);
                    let blur = self.blur;
                    let (tx, rx) = std::sync::mpsc::channel();
                    std::thread::spawn(move || {
                        let _ = tx.send(process_image(&path, blur, bw, bh));
                    });
                    self.pending = Some(rx);
                    ctx.request_repaint_after(Duration::from_millis(80));
                }
            } else {
                ctx.request_repaint_after(DEBOUNCE);
            }
        }
    }

    /// Paint behind all three panels (background layer): solid or
    /// cover-fit image, then the dim overlay.
    pub fn paint(&self, ctx: &egui::Context) {
        if !self.active() {
            return;
        }
        let Some(read) = self.readability() else { return };
        let rect = ctx.screen_rect();
        let painter = ctx.layer_painter(egui::LayerId::background());
        match self.kind {
            BgKind::Solid => {
                painter.rect_filled(
                    rect,
                    0.0,
                    Color32::from_rgb(self.solid[0], self.solid[1], self.solid[2]),
                );
            }
            BgKind::Image => {
                if let Some(tex) = &self.texture {
                    let (u0, v0, u1, v1) = cover_uv(
                        self.tex_size[0] as f32,
                        self.tex_size[1] as f32,
                        rect.width(),
                        rect.height(),
                    );
                    painter.image(
                        tex.id(),
                        rect,
                        egui::Rect::from_min_max(egui::pos2(u0, v0), egui::pos2(u1, v1)),
                        Color32::WHITE,
                    );
                }
            }
            BgKind::Theme => return,
        }
        let alpha = (read.effective_dim * 255.0).round() as u8;
        let overlay = if read.light_text {
            Color32::from_black_alpha(alpha)
        } else {
            Color32::from_white_alpha(alpha)
        };
        painter.rect_filled(rect, 0.0, overlay);
    }

    /// Paint the custom background into one rect (Home
    /// hero, overhaul Pass 1): cover-fit image or solid
    /// colour, rounded corners. Returns false when no
    /// custom background is set/ready, so the caller can
    /// paint its muted gradient instead. The hero adds
    /// its own dim for title contrast.
    pub fn paint_hero(&self, ui: &egui::Ui, rect: egui::Rect) -> bool {
        if !self.active() {
            return false;
        }
        match self.kind {
            BgKind::Solid => {
                ui.painter().rect_filled(
                    rect,
                    crate::tokens::RADIUS_CARD,
                    Color32::from_rgb(self.solid[0], self.solid[1], self.solid[2]),
                );
                true
            }
            BgKind::Image => match &self.texture {
                Some(tex) => {
                    let (u0, v0, u1, v1) = cover_uv(
                        self.tex_size[0] as f32,
                        self.tex_size[1] as f32,
                        rect.width(),
                        rect.height(),
                    );
                    // Rounded corners: egui images are square,
                    // so clip to a slightly inset rect and let
                    // the caller's border stroke finish the
                    // corner (same trick as note covers).
                    let clip = rect.shrink(1.0);
                    let prev = ui.clip_rect();
                    let painter = ui.painter().with_clip_rect(prev.intersect(clip));
                    painter.image(
                        tex.id(),
                        rect,
                        egui::Rect::from_min_max(
                            egui::pos2(u0, v0),
                            egui::pos2(u1, v1),
                        ),
                        Color32::WHITE,
                    );
                    true
                }
                None => false,
            },
            BgKind::Theme => false,
        }
    }

    /// Popup surface for the chosen background (Polish
    /// Part 3): frosted crop of the already-blurred texture
    /// for a picture, tinted surface for a solid colour, the
    /// plain theme tint otherwise. Published per frame by
    /// main; egui-native menus use its opaque surface.
    pub fn popup_theme(&self, appearance: Appearance) -> crate::popup::PopupTheme {
        if self.active() {
            if let Some(read) = self.readability() {
                match self.kind {
                    BgKind::Solid => {
                        return crate::popup::for_solid(self.solid, read.light_text);
                    }
                    BgKind::Image => {
                        if let (Some(tex), Some(stats)) = (&self.texture, self.stats) {
                            // Representative pixel: mid of the
                            // dark/bright percentiles.
                            let rep = [
                                ((stats.dark[0] as u16 + stats.bright[0] as u16) / 2) as u8,
                                ((stats.dark[1] as u16 + stats.bright[1] as u16) / 2) as u8,
                                ((stats.dark[2] as u16 + stats.bright[2] as u16) / 2) as u8,
                            ];
                            return crate::popup::for_image(
                                tex.id(),
                                self.tex_size,
                                rep,
                                read.light_text,
                                read.effective_dim,
                            );
                        }
                    }
                    BgKind::Theme => {}
                }
            }
        }
        crate::popup::for_appearance(appearance)
    }

    /// Palette over the custom background: panel fills transparent
    /// so the background shows through; cards paint the frosted
    /// crop (`popup::paint_card_surface`), and the opaque
    /// surface/elevated/well roles are tinted steps of that
    /// same frosted surface (2026-12-31 fix round — no opaque
    /// black cards/buttons/inputs over a picture); text roles
    /// measured against the worst-case dimmed background.
    pub fn palette(&self, appearance: Appearance) -> Palette {
        let base = theme::palette_for(appearance);
        let Some(read) = self.readability() else {
            return base;
        };
        // Chrome follows the text choice: cream text → dark chrome,
        // ink text → light chrome, whatever the appearance was.
        let mut pal = theme::palette_for(if read.light_text {
            Appearance::Dark
        } else {
            Appearance::Light
        });
        pal.bg = Color32::TRANSPARENT;
        pal.sidebar = Color32::TRANSPARENT;
        pal.workspace = Color32::TRANSPARENT;
        pal.dark = read.light_text;
        pal.glass = false;
        // Hover/selected/faint step away from the text colour
        // from the worst-case background (B12): translucent
        // surface washes composited over a saturated colour
        // moved the background toward the text and broke 4.5:1
        // for the primary text itself (cream on the hover wash
        // over pure red measured 4.12:1). Opaque steps toward
        // black (cream text) or white (ink text) can only
        // improve the measured ratio.
        // Tinted opaque steps of the frosted card surface, so
        // buttons, tiles and inputs match the cards/submenu
        // instead of stock black/grey. Measured below with
        // every other background text can sit on.
        {
            let popup = self.popup_theme(appearance);
            let card = popup.card_surface;
            pal.surface = card;
            pal.elevated = blend(
                [card.r(), card.g(), card.b()],
                if read.light_text { [0xf8, 0xf8, 0xf6] } else { [0x14, 0x14, 0x13] },
                0.06,
            );
            pal.well = blend(
                [card.r(), card.g(), card.b()],
                if read.light_text { [0, 0, 0] } else { [255, 255, 255] },
                0.18,
            );
            pal.border = popup.border;
        }
        let extreme = if read.light_text { [0, 0, 0] } else { [255, 255, 255] };
        let worst = [read.worst_bg.r(), read.worst_bg.g(), read.worst_bg.b()];
        pal.faint = blend(worst, extreme, 0.10);
        pal.hover = blend(worst, extreme, 0.18);
        pal.accent_bg = blend(worst, extreme, 0.28);
        // B12: every text role measures >= 4.5:1 on every
        // background it can sit on — the dimmed worst-case
        // background, opaque card/popover/well surfaces, the
        // translucent washes composited over the background
        // (Today button hover, segmented track, selected row),
        // and the category tints composited likewise. Roles
        // blend toward the primary text colour only as far as
        // needed, so hierarchy survives where it can. Polish
        // Part 3 adds the popup surface and its worst-case
        // frosted crop: menu/search/drawer text sits there.
        let popup = self.popup_theme(appearance);
        let bgs = [
            read.worst_bg,
            popup.surface,
            popup.worst,
            // v0.1.11: card text sits on the lighter card
            // tint over the dimmed crop — measure the
            // secondary/muted/meta roles against that
            // worst case too, not just the menu surface.
            popup.card_worst,
            popup.card_surface,
            pal.surface,
            pal.elevated,
            pal.well,
            composite(pal.hover, read.worst_bg),
            composite(pal.accent_bg, read.worst_bg),
            composite(pal.faint, read.worst_bg),
            composite(pal.aqua, read.worst_bg),
            composite(pal.mint, read.worst_bg),
            composite(pal.peach, read.worst_bg),
            composite(pal.yellow, read.worst_bg),
            composite(pal.pink, read.worst_bg),
            composite(pal.sky, read.worst_bg),
        ];
        let text = pal.text;
        pal.secondary = ensure_contrast(pal.secondary, &bgs, text, 4.5);
        pal.muted = ensure_contrast(pal.muted, &bgs, text, 4.5);
        pal.meta = ensure_contrast(pal.meta, &bgs, text, 4.5);
        pal.accent = ensure_contrast(pal.accent, &bgs, text, 4.5);
        pal.error = ensure_contrast(pal.error, &bgs, text, 4.5);
        pal
    }

    /// Copy a chosen image into app-data/background (original is
    /// never modified or deleted). Returns the stored file name.
    pub fn import_image(src: &std::path::Path) -> Result<String, String> {
        let ext = src
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .filter(|e| ["png", "jpg", "jpeg"].contains(&e.as_str()))
            .ok_or_else(|| "Choose a PNG or JPEG image.".to_string())?;
        let dir = app_data_dir().join("background");
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("Could not create the background folder: {e}"))?;
        let name = format!("background.{ext}");
        std::fs::copy(src, dir.join(&name))
            .map_err(|e| format!("Could not copy the image: {e}"))?;
        // Drop our own previous copy under another extension.
        for other in ["png", "jpg", "jpeg"] {
            if other != ext {
                let _ = std::fs::remove_file(dir.join(format!("background.{other}")));
            }
        }
        Ok(name)
    }

    pub fn reset(&mut self) {
        *self = BgState::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_parse_and_format() {
        assert_eq!(parse_hex("#d97757"), Some([0xd9, 0x77, 0x57]));
        assert_eq!(parse_hex("1F1F1E"), Some([0x1f, 0x1f, 0x1e]));
        assert_eq!(parse_hex(" #faf9f5 "), Some([0xfa, 0xf9, 0xf5]));
        assert_eq!(parse_hex("#fff"), None);
        assert_eq!(parse_hex("#gggggg"), None);
        assert_eq!(parse_hex(""), None);
        assert_eq!(format_hex([0xd9, 0x77, 0x57]), "#d97757");
    }

    #[test]
    fn cover_uv_crops_centre_without_stretch() {
        // Wide image on a squarer screen: crop left/right.
        let (u0, v0, u1, v1) = cover_uv(2000.0, 1000.0, 1000.0, 1000.0);
        assert!((u0 - 0.25).abs() < 0.001 && (u1 - 0.75).abs() < 0.001);
        assert_eq!((v0, v1), (0.0, 1.0));
        // Tall image: crop top/bottom.
        let (u0, v0, u1, v1) = cover_uv(1000.0, 2000.0, 1000.0, 1000.0);
        assert_eq!((u0, u1), (0.0, 1.0));
        assert!((v0 - 0.25).abs() < 0.001 && (v1 - 0.75).abs() < 0.001);
        // Same aspect: no crop. Degenerate: full frame.
        assert_eq!(cover_uv(1365.0, 768.0, 1365.0, 768.0), (0.0, 0.0, 1.0, 1.0));
        assert_eq!(cover_uv(0.0, 0.0, 100.0, 100.0), (0.0, 0.0, 1.0, 1.0));
    }

    #[test]
    fn bright_background_picks_dark_text_without_raising_dim() {
        let stats = BgStats { dark: [240, 238, 230], bright: [252, 250, 246] };
        let r = readability(&stats, 0.0);
        assert!(!r.light_text, "bright image should take ink text");
        assert!(!r.raised);
        assert!(tokens::contrast_ratio(color::INK, r.worst_bg) >= 4.5);
    }

    #[test]
    fn busy_background_raises_dim_to_4_5() {
        // Bright and dark areas at once: neither text colour works
        // at dim 0, so the dim must rise and say so.
        let stats = BgStats { dark: [30, 28, 26], bright: [245, 240, 230] };
        let r = readability(&stats, 0.0);
        assert!(r.raised, "busy image at dim 0 must raise the dim");
        assert!(r.effective_dim > 0.0 && r.effective_dim <= 0.9);
        let text = if r.light_text { color::TEXT } else { color::INK };
        assert!(tokens::contrast_ratio(text, r.worst_bg) >= 4.5);
    }

    #[test]
    fn user_dim_is_never_lowered() {
        let stats = BgStats::solid([0x1f, 0x1f, 0x1e]);
        let r = readability(&stats, 70.0);
        assert!(r.light_text);
        assert!((r.effective_dim - 0.70).abs() < 0.001);
        assert!(!r.raised);
    }

    #[test]
    fn custom_solid_colour_text_meets_4_5_across_a_sweep() {
        // B12: bright, dark and saturated colours, dim off and
        // at the default — every text role >= 4.5:1 on the
        // dimmed background, opaque surfaces and washes.
        let mut colours: Vec<[u8; 3]> = Vec::new();
        for r in [0u8, 64, 128, 192, 255] {
            for g in [0u8, 64, 128, 192, 255] {
                for b in [0u8, 64, 128, 192, 255] {
                    colours.push([r, g, b]);
                }
            }
        }
        colours.extend([
            [0xd9, 0x77, 0x57], // clay
            [0xff, 0xd4, 0x00], // saturated yellow
            [0x00, 0xc8, 0xff], // saturated cyan
            [0xff, 0x00, 0x7f], // saturated pink
            [0x7f, 0x7f, 0x7f], // mid grey (hardest)
            [0xeb, 0xc9, 0xb7], // peach preset
            [0xfa, 0xf9, 0xf5], // ivory preset
        ]);
        for rgb in colours {
            for dim in [0.0f32, 30.0, 70.0] {
                let mut bg = BgState::default();
                bg.kind = BgKind::Solid;
                bg.solid = rgb;
                bg.dim = dim;
                let read = bg.readability().unwrap();
                let pal = bg.palette(Appearance::Dark);
                let bgs = [
                    read.worst_bg,
                    pal.surface,
                    pal.elevated,
                    pal.well,
                    composite(pal.hover, read.worst_bg),
                    composite(pal.accent_bg, read.worst_bg),
                    composite(pal.faint, read.worst_bg),
                    composite(pal.aqua, read.worst_bg),
                    composite(pal.mint, read.worst_bg),
                    composite(pal.peach, read.worst_bg),
                    composite(pal.yellow, read.worst_bg),
                    composite(pal.pink, read.worst_bg),
                    composite(pal.sky, read.worst_bg),
                ];
                for (role, fg) in [
                    ("text", pal.text),
                    ("secondary", pal.secondary),
                    ("muted", pal.muted),
                    ("meta", pal.meta),
                    ("accent", pal.accent),
                    ("error", pal.error),
                ] {
                    for bgc in bgs {
                        let ratio = tokens::contrast_ratio(fg, bgc);
                        assert!(
                            ratio >= 4.5,
                            "{role} on {bgc:?} for colour {rgb:02x?} dim {dim}: {ratio:.2}:1"
                        );
                    }
                }
                // Today button: secondary button text (pal.text)
                // on its surface / hover / press fills, and the
                // primary button pair.
                for fill in [pal.surface, composite(pal.hover, read.worst_bg)] {
                    assert!(tokens::contrast_ratio(pal.text, fill) >= 4.5);
                }
                assert!(tokens::contrast_ratio(pal.on_primary, pal.primary) >= 4.5);
                assert!(tokens::contrast_ratio(pal.on_primary, pal.primary_hover) >= 4.5);
                assert!(tokens::contrast_ratio(pal.on_primary, pal.primary_press) >= 4.5);
            }
        }
    }

    #[test]
    fn corrupt_and_missing_files_error_not_panic() {
        let dir = std::env::temp_dir().join("lifeos-bg-test");
        let _ = std::fs::create_dir_all(&dir);
        let bad = dir.join("bad.png");
        std::fs::write(&bad, b"not an image").unwrap();
        assert!(process_image(&bad, 12.0, 800, 600).is_err());
        assert!(process_image(&dir.join("missing.png"), 12.0, 800, 600).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn import_rejects_non_image_extension() {
        assert!(BgState::import_image(std::path::Path::new("/tmp/x.gif")).is_err());
        assert!(BgState::import_image(std::path::Path::new("/tmp/x")).is_err());
    }
}
