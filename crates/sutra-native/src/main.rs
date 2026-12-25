//! Sutra — native desktop shell (eframe/egui). No WebView, no browser engine:
//! the window is drawn by Rust (OpenGL via glow) and all data goes through the
//! same sutra-db SQLite layer and sutra-core calendar engine as before.
//!
//! Layout: three-panel workspace — left navigation sidebar, central tabbed
//! workspace, right daily-productivity sidebar. Both sidebars collapse
//! independently to icon rails and remember their state.
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod app;
mod autosync;
mod board;
mod calendar;
mod calws;
mod centre;
mod components;
mod icons;
mod left;
mod markdown;
mod pomodoro;
mod right;
mod schedule;
mod syncnet;
mod syncui;
mod theme;
mod vault;

use app::SutraApp;
use eframe::egui;

impl eframe::App for SutraApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        theme::apply(ctx, self.appearance);
        if self.appearance == theme::Appearance::Glass {
            theme::paint_glass_backdrop(ctx);
        }

        // Keyboard shortcuts: Ctrl+B left sidebar, Ctrl+Shift+B right
        // sidebar, Ctrl+E editor Source/Rendered toggle.
        let (toggle_left, toggle_right, toggle_mode) = ctx.input(|i| {
            let b = i.key_pressed(egui::Key::B) && i.modifiers.ctrl;
            let e = i.key_pressed(egui::Key::E) && i.modifiers.ctrl;
            (b && !i.modifiers.shift, b && i.modifiers.shift, e)
        });
        if toggle_mode {
            self.toggle_editor_mode();
        }
        if toggle_left {
            self.left_open = !self.left_open;
            self.layout_dirty = true;
        }
        if toggle_right {
            self.right_open = !self.right_open;
            self.layout_dirty = true;
        }

        // Debounced autosave for the page editor (claims "saved" only after
        // the database write actually succeeds, inside save_current).
        if self.dirty {
            if let Some(t) = self.last_edit {
                if t.elapsed() > std::time::Duration::from_millis(1200) {
                    self.save_current();
                }
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(300));
        }

        // Pomodoro runs on wall-clock time; just keep the UI fresh.
        if self.pomodoro.tick() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }

        // Sync: collect finished sessions and notice incoming changes.
        self.poll_sync(ctx);
        if self.sync_open {
            self.sync_window(ctx);
        }

        // Narrow windows force rails so the centre always stays usable;
        // the stored preferences are untouched and return when widened.
        let width = ctx.screen_rect().width();
        let left_eff = self.left_open && width >= 620.0;
        let right_eff = self.right_open && width >= 940.0;

        if left_eff {
            self.show_left(ctx);
        } else {
            self.show_left_rail(ctx);
        }
        if right_eff {
            self.show_right(ctx);
        } else {
            self.show_right_rail(ctx);
        }
        self.show_centre(ctx);

        if self.layout_dirty {
            self.save_layout();
        }
    }
}

fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "Inter".to_string(),
        egui::FontData::from_static(include_bytes!("../assets/Inter.ttf")),
    );
    fonts.font_data.insert(
        "Inter-Bold".to_string(),
        egui::FontData::from_static(include_bytes!("../assets/Inter-Bold.ttf")),
    );
    // egui's RichText::strong only changes colour, never weight — real
    // bold (Markdown headings, **bold**) uses this family explicitly.
    fonts.families.insert(
        egui::FontFamily::Name("Inter-Bold".into()),
        vec!["Inter-Bold".to_string(), "Inter".to_string(), "noto_devanagari".to_string()],
    );
    fonts.font_data.insert(
        "noto_devanagari".to_string(),
        egui::FontData::from_static(include_bytes!("../assets/NotoSansDevanagari-Regular.ttf")),
    );
    // Inter first for Latin UI text, Devanagari right behind it for Nepali,
    // then egui's bundled fonts (incl. emoji) as further fallback.
    if let Some(family) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
        family.insert(0, "noto_devanagari".to_string());
        family.insert(0, "Inter".to_string());
    }
    if let Some(family) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
        family.push("noto_devanagari".to_string());
    }
    ctx.set_fonts(fonts);
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("LifeOS")
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([360.0, 560.0]),
        ..Default::default()
    };
    eframe::run_native(
        "LifeOS",
        options,
        Box::new(|cc| {
            setup_fonts(&cc.egui_ctx);
            Ok(Box::new(SutraApp::new()))
        }),
    )
}
