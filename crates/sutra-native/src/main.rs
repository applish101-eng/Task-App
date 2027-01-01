//! Sutra — native desktop shell (eframe/egui). No WebView, no browser engine:
//! the window is drawn by Rust (OpenGL via glow) and all data goes through the
//! same sutra-db SQLite layer and sutra-core calendar engine as before.
//!
//! Layout: three-panel workspace — left navigation sidebar, central tabbed
//! workspace, right daily-productivity sidebar. Both sidebars collapse
//! independently to icon rails and remember their state.
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod allnotes;
mod app;
mod background;
mod autosync;
mod board;
mod calendar;
mod calws;
mod centre;
mod components;
mod fonts;
mod graph;
mod home;
mod icons;
mod layout_debug;
mod left;
mod liveedit;
mod manage;
mod middle;
#[allow(dead_code)]
mod markdown;
mod motion;
mod note_meta;
mod noteui;
mod outline;
mod pomodoro;
mod popup;
mod protoedit;
mod contedit;
mod right;
mod schedule;
mod syncnet;
mod syncui;
mod theme;
// Token roles not yet consumed by a screen (later chunks) are not dead.
#[allow(dead_code)]
mod tokens;
mod update;
mod vault;
mod widgets;

use app::SutraApp;
use eframe::egui;

impl eframe::App for SutraApp {
    /// The GL clear colour is the warm canvas, never black:
    /// any pixel a panel does not cover mid-glide (sidebar /
    /// right column width animation, drawer slide) shows the
    /// canvas instead of a black flash (waa, 2026-12-27).
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        let c = if self.dark {
            crate::tokens::color::CANVAS
        } else {
            crate::tokens::color::IVORY
        };
        [
            c.r() as f32 / 255.0,
            c.g() as f32 / 255.0,
            c.b() as f32 / 255.0,
            1.0,
        ]
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // A typed header title/description must not be lost
        // on exit (Step 3).
        self.flush_note_title();
        if self.dirty {
            self.save_current();
        }
        // Drawer edits flush on exit too (§2.5 autosave safety).
        let _ = self.flush_card_drawer();
        if self.layout_dirty {
            self.save_layout();
        }
        self.save_widgets(true);
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Motion system: publish the Animations setting and
        // advance the frame counter (popup fresh-open detection).
        motion::begin_frame(ctx, self.anim_mode);
        // Row animations are diff-driven (add / tick / delete):
        // feed the to-do list once per frame, before panels.
        let snaps: Vec<motion::TaskSnap> = self
            .tasks
            .iter()
            .map(|t| motion::TaskSnap {
                id: t.id.clone(),
                title: t.title.clone(),
                done: t.status == "done",
                due: t.due_date.clone(),
            })
            .collect();
        motion::sync_tasks(ctx, &snaps);
        // QA idle measurement: SUTRA_FRAME_LOG=<path> writes
        // "frames elapsed_s" once a second. Repaint must happen
        // only while something moves, so idle frames stay flat
        // with animations on or off.
        self.frame_count += 1;
        if let Ok(path) = std::env::var("SUTRA_FRAME_LOG") {
            let start = *self
                .frame_log_start
                .get_or_insert_with(std::time::Instant::now);
            let elapsed = start.elapsed().as_secs_f64();
            if elapsed - self.frame_log_written >= 0.5 {
                self.frame_log_written = elapsed;
                let _ = std::fs::write(
                    &path,
                    format!("{} {:.3}\n", self.frame_count, elapsed),
                );
            }
        }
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
        // Polish Part 3: publish the popup surface for the
        // chosen background before anything draws a popup.
        let popup_theme = self.bg.popup_theme(self.appearance);
        popup::publish(ctx, popup_theme);
        theme::apply(ctx, self.appearance, self.pal(), self.bg.active(), &popup_theme);
        // Opaque canvas under everything, every frame: during
        // a collapse/open glide the panels do not always tile
        // the window exactly (width animating, drawer sliding,
        // body clipped), and the uncovered strip used to show
        // the black clear colour. Painting the canvas on the
        // background layer first means no frame can flash
        // black; custom background / glass paint over it.
        {
            let canvas = if self.dark {
                crate::tokens::color::CANVAS
            } else {
                crate::tokens::color::IVORY
            };
            ctx.layer_painter(egui::LayerId::background())
                .rect_filled(ctx.screen_rect(), 0.0, canvas);
        }
        if self.bg.active() {
            self.bg.paint(ctx);
        } else if self.appearance == theme::Appearance::Glass {
            theme::paint_glass_backdrop(ctx);
        }

        // Keyboard shortcuts: Ctrl+H home, Ctrl+Shift+H hide/show
        // title bar, Ctrl+K search overlay, Ctrl+B bold in the
        // editor (centre.rs intercepts it), Ctrl+Shift+B left
        // sidebar (right panel collapses from its icon button or
        // by dragging its divider), Ctrl+E cycle editor views,
        // Ctrl+N new note.
        let (
            toggle_left,
            toggle_middle,
            toggle_mode,
            new_note,
            go_home,
            toggle_search,
            toggle_outline,
            toggle_title_bar,
            toggle_layout_debug,
        ) = ctx.input(|i| {
            let b = i.key_pressed(egui::Key::B) && i.modifiers.ctrl && i.modifiers.shift;
            let e = i.key_pressed(egui::Key::E) && i.modifiers.ctrl;
            let n = i.key_pressed(egui::Key::N) && i.modifiers.ctrl && !i.modifiers.shift;
            let h = i.key_pressed(egui::Key::H) && i.modifiers.ctrl && !i.modifiers.shift;
            let k = i.key_pressed(egui::Key::K) && i.modifiers.ctrl;
            let o = i.key_pressed(egui::Key::O) && i.modifiers.ctrl && i.modifiers.shift;
            let title = i.key_pressed(egui::Key::H) && i.modifiers.ctrl && i.modifiers.shift;
            // Hidden layout debug (spacing prompt §5).
            let debug = i.key_pressed(egui::Key::D) && i.modifiers.ctrl && i.modifiers.shift;
            // Middle column (overhaul Pass 1): Ctrl+Shift+L.
            let l = i.key_pressed(egui::Key::L) && i.modifiers.ctrl && i.modifiers.shift;
            (b, l, e, n, h, k, o, title, debug)
        });
        if toggle_layout_debug {
            layout_debug::toggle(ctx);
        }
        if toggle_title_bar {
            let hide = !self.hide_title_bar;
            self.set_hide_title_bar(hide);
        }
        // Apply the title-bar choice to the OS window. The window
        // is created with the saved choice (see main), so this
        // only fires on an actual toggle.
        if self.decorations_applied != Some(!self.hide_title_bar) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(
                !self.hide_title_bar,
            ));
            self.decorations_applied = Some(!self.hide_title_bar);
        }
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
        // Part 6: Ctrl+Z undoes the last action when no text
        // field owns it (editor/drawer keep their own undo).
        if ctx.input(|i| i.key_pressed(egui::Key::Z) && i.modifiers.ctrl && !i.modifiers.shift)
            && !ctx.wants_keyboard_input()
            && !self.proto_editor
        {
            self.undo_last();
        }
        if toggle_left {
            self.left_open = !self.left_open;
            self.layout_dirty = true;
        }
        if toggle_middle {
            self.toggle_middle();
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
        if ctx.input(|i| i.viewport().close_requested()) {
            self.flush_note_title();
            if self.dirty {
                self.save_current();
            }
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            let _ = self.flush_card_drawer();
        }

        // Pomodoro runs on wall-clock time. The progress bar
        // fills once per second (§3): repaint on the next
        // whole-second boundary of the remaining time, not on
        // a 200ms poll.
        if self.pomodoro.tick() {
            let ms = self.pomodoro.remaining_now().as_millis() % 1000;
            ctx.request_repaint_after(std::time::Duration::from_millis(
                (ms as u64) + 20,
            ));
        }

        // Part B: collect update check/download progress.
        self.poll_update(ctx);
        // Step 3: note metadata + image textures (background
        // reads for sidebar/search icons and covers).
        self.poll_note_meta_images(ctx);

        // Sync: collect finished sessions and notice incoming changes.
        self.poll_sync(ctx);
        if self.sync_open {
            self.sync_window(ctx);
        }

        // Narrow windows collapse panels to rails so the centre
        // keeps its 480px minimum — right first, then left
        // (Final Phase 3). Display only: saved widths/open state
        // are untouched and return when the window widens.
        let width = ctx.screen_rect().width();
        let (left_eff, right_eff) = app::effective_panels(
            width,
            self.left_open,
            self.left_width,
            self.right_open,
            self.right_width,
        );

        // Panels glide open/closed over 240ms (§3; Subtle
        // snaps the width — opacity only):
        // the displayed width animates toward the target (saved
        // width or rail). While a divider is being dragged the
        // width follows the pointer exactly — no lag. First
        // frame snaps, so launch never animates.
        let glide = |disp: &mut Option<f32>, target: f32, dragging: bool, id: &str| -> f32 {
            match *disp {
                None => {
                    *disp = Some(target);
                    target
                }
                Some(_) if dragging => {
                    *disp = Some(target);
                    let _ = motion::glide_travel(ctx, egui::Id::new(id), target, 0.001);
                    target
                }
                Some(_) => {
                    let v = motion::glide_travel(
                        ctx,
                        egui::Id::new(id),
                        target,
                        crate::tokens::MOTION_PANEL_SECS,
                    );
                    *disp = Some(v);
                    v
                }
            }
        };
        let left_target = if left_eff { self.left_width } else { app::RAIL_W };
        let right_target = if right_eff { self.right_width } else { app::RAIL_W };
        let left_dragging = matches!(self.panel_drag_start, Some((false, _)));
        let right_dragging = matches!(self.panel_drag_start, Some((true, _)));
        let left_disp = glide(&mut self.left_disp, left_target, left_dragging, "left_panel_w");
        let right_disp = glide(&mut self.right_disp, right_target, right_dragging, "right_panel_w");
        // Full panel while open or still gliding; rail only once
        // the close has landed.
        let left_full = left_eff || left_disp > app::RAIL_W + 1.0;
        let right_full = right_eff || right_disp > app::RAIL_W + 1.0;

        if left_full {
            self.show_left(ctx, left_disp);
        } else {
            self.show_left_rail(ctx);
        }
        // Middle column (overhaul Pass 1): inline between
        // the sidebar and the centre while the centre keeps
        // its minimum; an overlay over the centre when it
        // would squeeze (800px). Closed by default.
        let middle_overlay = self.middle_open
            && middle::middle_is_overlay(
                width,
                left_disp,
                right_disp,
                app::CENTRE_MIN,
            );
        if self.middle_open && !middle_overlay {
            self.middle_overlay_closed = false;
            self.show_middle(ctx);
        }
        if right_full {
            self.show_right(ctx, right_disp);
        } else {
            self.show_right_rail(ctx);
        }
        self.show_centre(ctx);
        if middle_overlay && !self.middle_overlay_closed {
            self.show_middle_overlay(ctx, left_disp);
        }
        // Divider drag strips over the panel edges (not while a
        // modal is up — the modal owns the pointer then).
        if !self.settings_open
            && !self.search_open
            && !self.sync_open
            && self.icon_picker.is_none()
            && self.cover_picker.is_none()
        {
            if left_eff {
                self.panel_divider(ctx, false, right_disp, left_disp);
            }
            if right_eff {
                self.panel_divider(ctx, true, left_disp, right_disp);
            }
        }
        // Hidden title bar: own edge/corner resize handles (the
        // OS border is gone with the decorations).
        self.window_resize_handles(ctx);
        self.settings_window(ctx);
        self.search_overlay(ctx);
        self.icon_picker_window(ctx);
        self.cover_picker_window(ctx);
        // To-do drawer + delete confirmations: global, so
        // opening a to-do from Calendar, search, Home, Schedule or
        // the right panel shows the same editor as Kanban
        // (Final Phase 4 — it used to render only in the board tab).
        self.todo_drawer(ctx);
        self.todo_delete_dialog(ctx);
        self.part6_undo_toast(ctx);
        self.column_delete_dialog(ctx);

        if self.layout_dirty {
            self.save_layout();
        }
        self.save_widgets(true);
        // Layout debug outlines paint last, over the finished UI.
        layout_debug::paint(ctx);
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
            .with_min_inner_size([360.0, 560.0])
            // Born with the saved title-bar choice, so a hidden
            // title bar never flashes on restart (Final Phase 3).
            .with_decorations(!SutraApp::saved_hide_title_bar()),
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
