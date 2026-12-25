//! Sutra — native desktop shell (eframe/egui). No WebView, no browser engine:
//! the window is drawn by Rust (OpenGL via glow) and all data goes through the
//! same sutra-db SQLite layer and sutra-core calendar engine as before.
//!
//! Layout: three-panel workspace — left navigation sidebar, central tabbed
//! workspace, right daily-productivity sidebar. Both sidebars collapse
//! independently to icon rails and remember their state.
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod app;
mod background;
mod autosync;
mod board;
mod calendar;
mod calws;
mod centre;
mod components;
mod fonts;
mod icons;
mod left;
mod liveedit;
mod markdown;
mod outline;
mod pomodoro;
mod right;
mod schedule;
mod syncnet;
mod syncui;
mod theme;
// Token roles not yet consumed by a screen (later chunks) are not dead.
#[allow(dead_code)]
mod tokens;
mod vault;

use app::SutraApp;
use eframe::egui;

impl eframe::App for SutraApp {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if self.dirty {
            self.save_current();
        }
        if self.layout_dirty {
            self.save_layout();
        }
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Settings → System: appearance follows the OS theme live,
        // resolving to Dark when the OS reports nothing.
        if self.follow_system {
            let resolved = match ctx.system_theme() {
                Some(egui::Theme::Light) => theme::Appearance::Light,
                _ => theme::Appearance::Dark,
            };
            if resolved != self.appearance {
                self.appearance = resolved;
                self.dark = resolved.is_dark();
            }
        }
        if self.fonts_dirty {
            ctx.set_fonts(fonts::build_definitions(&self.font_choices));
            self.fonts_dirty = false;
        }
        self.bg.poll(ctx);
        theme::apply(ctx, self.appearance, self.pal(), self.bg.active());
        if self.bg.active() {
            self.bg.paint(ctx);
        } else if self.appearance == theme::Appearance::Glass {
            theme::paint_glass_backdrop(ctx);
        }

        // Keyboard shortcuts: Ctrl+H home, Ctrl+K search overlay,
        // Ctrl+B bold in the editor (centre.rs intercepts it),
        // Ctrl+Shift+B left sidebar (right panel collapses from
        // its icon button), Ctrl+E cycle editor views, Ctrl+N
        // new note.
        let (toggle_left, toggle_mode, new_note, go_home, toggle_search, toggle_outline) =
            ctx.input(|i| {
                let b = i.key_pressed(egui::Key::B) && i.modifiers.ctrl && i.modifiers.shift;
                let e = i.key_pressed(egui::Key::E) && i.modifiers.ctrl;
                let n = i.key_pressed(egui::Key::N) && i.modifiers.ctrl && !i.modifiers.shift;
                let h = i.key_pressed(egui::Key::H) && i.modifiers.ctrl;
                let k = i.key_pressed(egui::Key::K) && i.modifiers.ctrl;
                let o = i.key_pressed(egui::Key::O) && i.modifiers.ctrl && i.modifiers.shift;
                (b, e, n, h, k, o)
            });
        if go_home {
            self.open_view(app::TabView::Home);
        }
        if toggle_search {
            if self.search_open {
                self.search_open = false;
            } else {
                self.open_search();
            }
        }
        if new_note {
            self.new_note();
        }
        if toggle_mode {
            self.toggle_editor_mode();
        }
        if toggle_outline {
            centre::toggle_outline(ctx);
        }
        if toggle_left {
            self.left_open = !self.left_open;
            self.layout_dirty = true;
        }

        // Debounced autosave, ~600ms after typing stops (claims
        // "saved" only after the write actually succeeds, inside
        // save_current / save_note with its changed-on-disk guard).
        if self.dirty {
            if let Some(t) = self.last_edit {
                if t.elapsed() > std::time::Duration::from_millis(600) {
                    self.save_current();
                }
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        // Closing mid-typing must not lose text: flush now.
        if self.dirty && ctx.input(|i| i.viewport().close_requested()) {
            self.save_current();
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
        self.settings_window(ctx);
        self.search_overlay(ctx);

        if self.layout_dirty {
            self.save_layout();
        }
    }
}

fn setup_fonts(ctx: &egui::Context) {
    // Default: Inter everywhere (Code keeps egui's bundled mono).
    // Persisted Settings choices apply on the first frame via
    // `fonts_dirty` in update().
    ctx.set_fonts(fonts::build_definitions(&fonts::FontChoices::default()));
}

fn main() -> eframe::Result<()> {
    // QA hook: SUTRA_WINDOW=1365x768 opens at an exact size so
    // screenshot captures match the window (no empty-root strip).
    let inner = std::env::var("SUTRA_WINDOW")
        .ok()
        .and_then(|v| {
            let (w, h) = v.split_once('x')?;
            Some([w.parse::<f32>().ok()?, h.parse::<f32>().ok()?])
        })
        .unwrap_or([1280.0, 800.0]);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("LifeOS")
            .with_inner_size(inner)
            .with_min_inner_size([360.0, 560.0]),
        ..Default::default()
    };
    eframe::run_native(
        "LifeOS",
        options,
        Box::new(|cc| {
            setup_fonts(&cc.egui_ctx);
            // Fresh state follows the OS theme (dark when unknown);
            // a persisted appearance choice overrides this in-app.
            let system_dark = cc
                .egui_ctx
                .system_theme()
                .map(|t| t == egui::Theme::Dark);
            Ok(Box::new(SutraApp::new(system_dark)))
        }),
    )
}
