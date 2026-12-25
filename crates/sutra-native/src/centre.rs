//! Central workspace: a tab strip across the top (everything opened is
//! a tab), the active view below it on a comfortable document canvas
//! (editor width from Settings, centered) except the calendar and
//! board, which use the full width.

use eframe::egui::{self, Align2, FontId, Rect, RichText, Sense, Stroke};
use std::time::Instant;
use sutra_core::calendar::{ad_to_bs, format_bs_en, AdDate};

use crate::app::{EditorMode, SutraApp, TabView};
use crate::calendar::today_ad;
use crate::components;
use crate::icons::Icon;
use crate::theme::Palette;

fn due_label(iso: &str) -> Option<String> {
    let mut parts = iso.split('-');
    let y: i32 = parts.next()?.parse().ok()?;
    let m: u32 = parts.next()?.parse().ok()?;
    let d: u32 = parts.next()?.parse().ok()?;
    let bs = ad_to_bs(AdDate { year: y, month: m, day: d }).ok()?;
    Some(format_bs_en(bs))
}

fn stat(ui: &mut egui::Ui, pal: &Palette, value: &str, label: &str) {
    egui::Frame::none()
        .fill(pal.faint)
        .rounding(8.0)
        .inner_margin(egui::Margin::symmetric(12.0, 8.0))
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new(value).size(20.0).strong().color(pal.text));
                ui.label(RichText::new(label).size(11.5).color(pal.muted));
            });
        });
}

/// Settings slider row: label + px value + custom-painted track
/// (egui's track matches the window fill in this palette and
/// disappears). Returns the new value while dragging/clicking.
fn settings_slider(
    ui: &mut egui::Ui,
    pal: &Palette,
    label: &str,
    value: f32,
    min: f32,
    max: f32,
    step: f32,
) -> Option<f32> {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(13.0).color(pal.text));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(format!("{} px", value.round() as i32))
                    .size(12.5)
                    .color(pal.secondary),
            );
        });
    });
    let (track, resp) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), 24.0),
        Sense::click_and_drag(),
    );
    let frac = ((value - min) / (max - min)).clamp(0.0, 1.0);
    let rail = Rect::from_min_size(
        egui::pos2(track.left() + 8.0, track.center().y - 2.0),
        egui::vec2(track.width() - 16.0, 4.0),
    );
    ui.painter().rect_filled(rail, 2.0, pal.faint);
    let filled = Rect::from_min_size(rail.min, egui::vec2(rail.width() * frac, rail.height()));
    ui.painter().rect_filled(filled, 2.0, pal.accent);
    let knob = egui::pos2(rail.left() + rail.width() * frac, track.center().y);
    ui.painter().circle_filled(knob, 8.0, pal.primary);
    ui.painter()
        .circle_stroke(knob, 8.0, Stroke::new(1.0, pal.border));
    if resp.dragged() || resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let f = ((pos.x - rail.left()) / rail.width()).clamp(0.0, 1.0);
            let v = ((min + f * (max - min)) / step).round() * step;
            if (v - value).abs() > f32::EPSILON {
                return Some(v.clamp(min, max));
            }
        }
    }
    None
}

impl SutraApp {
    pub fn show_centre(&mut self, ctx: &egui::Context) {
        let pal = self.pal();
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(pal.workspace))
            .show(ctx, |ui| {
                if let Some(err) = &self.db_error {
                    ui.add_space(16.0);
                    ui.heading("Database problem");
                    ui.label(err.clone());
                    ui.label("Your data has not been touched. Fix the problem and restart LifeOS.");
                    return;
                }

                // Tab strip: full-bleed edge to edge, no negative
                // space. Content below gets comfortable left/right
                // negative space instead.
                self.tab_strip(ui);

                // ---- active view ----
                // Centre margin (Settings slider, default 44 px);
                // the tab strip above stays full-bleed.
                egui::Frame::none()
                    .inner_margin(egui::Margin::symmetric(self.centre_margin, 0.0))
                    .show(ui, |ui| match self.active_view() {
                        TabView::Home => self.home_view(ui),
                        TabView::Page(_) => self.page_view(ui),
                        TabView::Note(_) => self.note_view(ui),
                        TabView::Tasks => self.tasks_view(ui),
                        TabView::Board => self.board_view(ui),
                        TabView::Calendar => {
                            self.calendar_view(ui);
                        }
                    });
            });
    }

    fn tab_label_icon(&self, tab: &TabView) -> (Icon, String) {
        match tab {
            TabView::Home => (Icon::Home, "Home".to_string()),
            TabView::Calendar => (Icon::Calendar, "Calendar".to_string()),
            TabView::Tasks => (Icon::Tasks, "Tasks".to_string()),
            TabView::Board => (Icon::Board, "Board".to_string()),
            TabView::Page(id) => (Icon::Page, self.page_title(id)),
            TabView::Note(rel) => (
                Icon::Page,
                rel.rsplit('/')
                    .next()
                    .unwrap_or(rel)
                    .trim_end_matches(".md")
                    .to_string(),
            ),
        }
    }

    /// Tab strip across the top of the centre: icon + short label per
    /// open tab, kept simple — the active tab gets a bottom border
    /// only, inactive tabs have no style at all (muted text, hover
    /// brightens). Small × to close (Home stays). Opening something
    /// already open focuses its tab — that logic lives in app.rs.
    fn tab_strip(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal();
        let mut activate: Option<usize> = None;
        let mut close: Option<usize> = None;
        ui.add_space(8.0);
        egui::ScrollArea::horizontal()
            .id_salt("tab_strip")
            .max_height(36.0)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 18.0;
                    ui.add_space(16.0);
                    for (i, tab) in self.tabs.clone().iter().enumerate() {
                        let (icon, label) = self.tab_label_icon(tab);
                        let active = i == self.active_tab;
                        let closable = *tab != TabView::Home;
                        let font = FontId::proportional(12.5);
                        let text_w = ui
                            .fonts(|f| {
                                f.layout_no_wrap(label.clone(), font.clone(), pal.text)
                                    .size()
                                    .x
                            })
                            .min(130.0);
                        let tab_w = 22.0 + text_w + if closable { 24.0 } else { 0.0 };
                        let (rect, resp) =
                            ui.allocate_exact_size(egui::vec2(tab_w, 32.0), Sense::click());
                        // Simple tabs: no fill, no neumorphism.
                        // Active = 2 px cream bottom border only;
                        // inactive = plain muted text/icon.
                        if active {
                            ui.painter().hline(
                                rect.left()..=rect.right(),
                                rect.bottom() - 1.0,
                                Stroke::new(2.0, pal.text),
                            );
                        }
                        let color = if active || resp.hovered() { pal.text } else { pal.muted };
                        let icon_rect = Rect::from_min_size(
                            rect.min + egui::vec2(0.0, 9.0),
                            egui::vec2(crate::icons::ICON_SM, crate::icons::ICON_SM),
                        );
                        crate::icons::paint(ui.painter(), icon, icon_rect, color);
                        // Truncated label (layout job, one row).
                        let mut job = egui::text::LayoutJob::default();
                        job.append(
                            &label,
                            0.0,
                            egui::TextFormat {
                                font_id: font,
                                color,
                                ..Default::default()
                            },
                        );
                        job.wrap.max_width = text_w;
                        job.wrap.max_rows = 1;
                        let galley = ui.fonts(|f| f.layout_job(job));
                        ui.painter()
                            .galley(rect.min + egui::vec2(22.0, 9.0), galley, color);
                        let close_rect = Rect::from_min_size(
                            egui::pos2(rect.right() - 20.0, rect.top() + 6.0),
                            egui::vec2(20.0, 20.0),
                        );
                        if closable && (active || resp.hovered()) {
                            crate::icons::paint(
                                ui.painter(),
                                Icon::X,
                                Rect::from_center_size(
                                    close_rect.center(),
                                    egui::vec2(crate::icons::ICON_SM, crate::icons::ICON_SM),
                                ),
                                pal.muted,
                            );
                        }
                        if resp.clicked() {
                            let on_close = closable
                                && resp
                                    .interact_pointer_pos()
                                    .is_some_and(|pos| close_rect.expand(2.0).contains(pos));
                            if on_close {
                                close = Some(i);
                            } else if !active {
                                activate = Some(i);
                            }
                        }
                        resp.on_hover_text(&label);
                    }
                });
            });
        ui.add_space(8.0);
        if let Some(i) = close {
            self.close_tab(i);
        } else if let Some(i) = activate {
            self.activate_tab(i);
            self.layout_dirty = true;
        }
    }

    /// Editor body in the chosen view. Source and Split edit the same
    /// buffer; Split shows rendered live on the right. Column width
    /// comes from Settings (editor_width).
    fn editor_body(&mut self, ui: &mut egui::Ui, mode: EditorMode) {
        let pal = self.pal();
        let avail_h = ui.available_height();
        match mode {
            EditorMode::Rendered => {
                egui::ScrollArea::vertical()
                    .id_salt("editor_scroll")
                    .show(ui, |ui| {
                        let text = self.body_buf.clone();
                        crate::markdown::render(ui, &pal, &text);
                        ui.add_space(32.0);
                    });
            }
            EditorMode::Source => {
                egui::ScrollArea::vertical()
                    .id_salt("editor_scroll")
                    .show(ui, |ui| {
                        self.source_edit(ui);
                    });
            }
            EditorMode::Split => {
                let total_w = ui.available_width();
                let pane_w = ((total_w - 25.0) / 2.0).max(120.0);
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.allocate_ui_with_layout(
                        egui::vec2(pane_w, avail_h),
                        egui::Layout::top_down(egui::Align::LEFT),
                        |ui| {
                            egui::ScrollArea::vertical()
                                .id_salt("editor_scroll_src")
                                .show(ui, |ui| {
                                    self.source_edit(ui);
                                });
                        },
                    );
                    // Hairline divider between the panes.
                    let (div, _) =
                        ui.allocate_exact_size(egui::vec2(25.0, avail_h), Sense::hover());
                    ui.painter().vline(
                        div.center().x,
                        div.top()..=div.bottom(),
                        Stroke::new(1.0, pal.border),
                    );
                    ui.allocate_ui_with_layout(
                        egui::vec2(pane_w, avail_h),
                        egui::Layout::top_down(egui::Align::LEFT),
                        |ui| {
                            egui::ScrollArea::vertical()
                                .id_salt("editor_scroll_rnd")
                                .show(ui, |ui| {
                                    let text = self.body_buf.clone();
                                    crate::markdown::render(ui, &pal, &text);
                                    ui.add_space(32.0);
                                });
                        },
                    );
                });
            }
        }
    }

    fn source_edit(&mut self, ui: &mut egui::Ui) {
        let resp = ui.add(
            egui::TextEdit::multiline(&mut self.body_buf)
                .font(egui::FontId::monospace(13.5))
                .frame(false)
                .hint_text("Start writing…")
                .desired_width(f32::INFINITY)
                .desired_rows(28),
        );
        if resp.changed() {
            self.dirty = true;
            self.last_edit = Some(Instant::now());
        }
    }

    /// Canvas width for the editor: the Settings column width, doubled
    /// (plus divider) in Split so each pane keeps the reading width
    /// when the window allows.
    fn editor_canvas_w(&self, mode: EditorMode) -> f32 {
        match mode {
            EditorMode::Split => self.editor_width * 2.0 + 25.0,
            _ => self.editor_width,
        }
    }

    /// Settings window: editor width, appearance, Sync (status,
    /// automatic sync, pairing/conflicts via the Sync window) and
    /// Help (shortcuts). Opened from the gear by the vault switcher.
    pub fn settings_window(&mut self, ctx: &egui::Context) {
        if !self.settings_open {
            return;
        }
        let pal = self.pal();
        let mut open = true;
        egui::Window::new("Settings")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .fixed_size(egui::vec2(404.0, 700.0))
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_width(368.0);
                egui::ScrollArea::vertical()
                    .max_height(648.0)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                components::section_label(ui, &pal, "Editor");
                if let Some(w) = settings_slider(
                    ui, &pal, "Editor width", self.editor_width, 560.0, 1000.0, 10.0,
                ) {
                    self.editor_width = w;
                    self.layout_dirty = true;
                }
                ui.label(
                    RichText::new("Max width of the note column.")
                        .size(12.0)
                        .color(pal.muted),
                );
                ui.add_space(12.0);
                if let Some(m) = settings_slider(
                    ui, &pal, "Centre margin", self.centre_margin, 0.0, 96.0, 2.0,
                ) {
                    self.centre_margin = m;
                    self.layout_dirty = true;
                }
                ui.label(
                    RichText::new("Space on the left and right of the centre content. Tabs stay full width.")
                        .size(12.0)
                        .color(pal.muted),
                );
                ui.add_space(16.0);
                components::section_label(ui, &pal, "Default editor view");
                ui.horizontal(|ui| {
                    for (label, mode) in [
                        ("Source", EditorMode::Source),
                        ("Split", EditorMode::Split),
                        ("Rendered", EditorMode::Rendered),
                    ] {
                        if ui.radio(self.editor_default_mode == mode, label).clicked()
                            && self.editor_default_mode != mode
                        {
                            self.editor_default_mode = mode;
                            self.layout_dirty = true;
                        }
                    }
                });
                ui.label(
                    RichText::new("How notes and pages open. Rendered hides the Markdown symbols. The top-right icons and Ctrl+E still switch per note.")
                        .size(12.0)
                        .color(pal.muted),
                );
                ui.add_space(16.0);
                components::section_label(ui, &pal, "Calendar dates");
                ui.horizontal(|ui| {
                    for (label, value) in [("BS", 0u8), ("AD", 1u8), ("Full", 2u8)] {
                        if ui.radio(self.cal_display == value, label).clicked()
                            && self.cal_display != value
                        {
                            // Same persisted value as the Calendar
                            // panel's BS/AD/Full segmented control —
                            // changing either place updates both.
                            self.cal_display = value;
                            self.layout_dirty = true;
                        }
                    }
                });
                ui.label(
                    RichText::new("Dates in the right Calendar panel: Bikram Sambat, Gregorian, or both.")
                        .size(12.0)
                        .color(pal.muted),
                );
                ui.add_space(16.0);
                components::section_label(ui, &pal, "Appearance");
                let mut choice: Option<Option<crate::theme::Appearance>> = None;
                // None = System, Some(a) = explicit appearance.
                let current: Option<crate::theme::Appearance> = if self.follow_system {
                    None
                } else {
                    Some(self.appearance)
                };
                ui.horizontal(|ui| {
                    for (label, value) in [
                        ("System", None),
                        ("Dark", Some(crate::theme::Appearance::Dark)),
                        ("Light", Some(crate::theme::Appearance::Light)),
                        ("Glass", Some(crate::theme::Appearance::Glass)),
                    ] {
                        if ui.radio(current == value, label).clicked() {
                            choice = Some(value);
                        }
                    }
                });
                if let Some(value) = choice {
                    match value {
                        None => {
                            self.follow_system = true;
                            self.layout_dirty = true;
                        }
                        Some(a) => self.set_appearance(a),
                    }
                }
                ui.add_space(16.0);

                // ---- Fonts: one picker per role, system families ----
                components::section_label(ui, &pal, "Fonts");
                ui.label(
                    RichText::new("Inter everywhere by default. Pick any font installed on this system per role; Newsreader (serif) is bundled.")
                        .size(12.0)
                        .color(pal.muted),
                );
                ui.add_space(8.0);
                let families = crate::fonts::family_names();
                let mut font_changed = false;
                for (label, slot, allow_default) in [
                    ("Title", &mut self.font_choices.title, false),
                    ("Paragraph", &mut self.font_choices.paragraph, false),
                    ("Interface", &mut self.font_choices.interface, false),
                    ("Code", &mut self.font_choices.code, true),
                ] {
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            egui::vec2(84.0, 24.0),
                            egui::Label::new(
                                RichText::new(label).size(13.0).color(pal.secondary),
                            ),
                        );
                        let shown = if slot.is_empty() {
                            "Default mono".to_string()
                        } else {
                            slot.clone()
                        };
                        egui::ComboBox::from_id_salt(("font_role", label))
                            .selected_text(shown)
                            .width(240.0)
                            .height(320.0)
                            .show_ui(ui, |ui| {
                                if allow_default
                                    && ui
                                        .selectable_label(slot.is_empty(), "Default mono")
                                        .clicked()
                                {
                                    slot.clear();
                                    font_changed = true;
                                }
                                for name in families.iter() {
                                    if ui
                                        .selectable_label(slot == name, name)
                                        .clicked()
                                    {
                                        *slot = name.clone();
                                        font_changed = true;
                                    }
                                }
                            });
                    });
                    ui.add_space(4.0);
                }
                if font_changed {
                    self.fonts_dirty = true;
                    self.layout_dirty = true;
                }
                ui.add_space(12.0);

                // ---- Sync (moved here from the sidebar) ----
                components::section_label(ui, &pal, "Sync");
                let (dot_color, dot_tip) = self.status_dot();
                ui.horizontal(|ui| {
                    let (dot_rect, _) =
                        ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
                    ui.painter().circle_filled(dot_rect.center(), 4.0, dot_color);
                    ui.label(RichText::new(&dot_tip).size(12.5).color(pal.secondary));
                });
                if !self.status.is_empty() {
                    ui.label(RichText::new(&self.status).size(12.0).color(pal.muted));
                }
                let mut auto_on = self.sync_auto_enabled;
                if ui
                    .checkbox(&mut auto_on, "Sync automatically in the background")
                    .changed()
                {
                    self.set_auto_sync(auto_on);
                }
                let peers: Vec<String> = self
                    .sync_peers
                    .iter()
                    .filter(|p| !p.revoked)
                    .map(|p| p.display_name.clone())
                    .collect();
                ui.label(
                    RichText::new(if peers.is_empty() {
                        "No devices paired yet.".to_string()
                    } else {
                        format!("Paired: {}", peers.join(", "))
                    })
                    .size(12.0)
                    .color(pal.secondary),
                );
                if !self.sync_conflicts.is_empty() {
                    ui.label(
                        RichText::new(format!(
                            "{} conflict(s) to resolve in Sync & pairing.",
                            self.sync_conflicts.len()
                        ))
                        .size(12.0)
                        .color(crate::theme::DANGER),
                    );
                }
                ui.add_space(8.0);
                if components::secondary_button(ui, &pal, "Open sync & pairing").clicked() {
                    self.sync_open = true;
                    self.refresh_sync_lists();
                }
                ui.add_space(16.0);

                // ---- Help (moved here from the sidebar "?") ----
                components::section_label(ui, &pal, "Help");
                let rows = [
                    ("Ctrl+H", "Home / dashboard"),
                    ("Ctrl+K", "Search notes, pages, tasks"),
                    ("Ctrl+N", "New note in the open note's folder"),
                    ("Ctrl+E", "Cycle Source / Split / Rendered"),
                    ("Ctrl+B", "Toggle left sidebar"),
                    ("Ctrl+Shift+B", "Toggle right panel"),
                    ("↑ / ↓ + Enter", "Move and open in search"),
                    ("Esc", "Close search / popups"),
                ];
                for (keys, what) in rows {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(keys)
                                .size(12.5)
                                .family(egui::FontFamily::Monospace)
                                .color(pal.text),
                        );
                        ui.with_layout(
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                ui.label(
                                    RichText::new(what).size(12.5).color(pal.secondary),
                                );
                            },
                        );
                    });
                    ui.add_space(4.0);
                }
                ui.add_space(8.0);
                    });
            });
        if !open {
            self.settings_open = false;
        }
    }

    fn home_view(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal();
        egui::ScrollArea::vertical().show(ui, |ui| {
            components::canvas(ui, 860.0, |ui| {
                ui.add_space(12.0);
                ui.label(RichText::new("My Workspace").size(crate::theme::T_HEADING).strong().color(pal.text));
                ui.label(
                    RichText::new("Your pages, projects and work")
                        .size(13.5)
                        .color(pal.secondary),
                );
                ui.add_space(16.0);
                let today = today_ad();
                let bs = ad_to_bs(today).ok();
                ui.label(
                    RichText::new(format!(
                        "Today · {} · AD {}-{:02}-{:02}",
                        bs.map(format_bs_en).unwrap_or_default(),
                        today.year,
                        today.month,
                        today.day
                    ))
                    .size(13.0)
                    .color(pal.secondary),
                );
                ui.add_space(12.0);
                let open_tasks = self.tasks.iter().filter(|t| t.status != "done").count();
                ui.horizontal(|ui| {
                    stat(ui, &pal, &self.pages.len().to_string(), "Pages");
                    stat(ui, &pal, &open_tasks.to_string(), "Open tasks");
                    stat(ui, &pal, &self.events.len().to_string(), "Events");
                });
                ui.add_space(16.0);
                components::section_label(ui, &pal, "Today");
                let today_iso = format!("{}-{:02}-{:02}", today.year, today.month, today.day);
                let due_today: Vec<(String, String, bool)> = self
                    .tasks
                    .iter()
                    .filter(|t| t.due_date.as_deref() == Some(today_iso.as_str()))
                    .map(|t| (t.id.clone(), t.title.clone(), t.status == "done"))
                    .collect();
                let events_today: Vec<String> = self
                    .events
                    .iter()
                    .filter(|e| e.start_date == today_iso)
                    .map(|e| e.title.clone())
                    .collect();
                let mut toggles: Vec<(String, bool)> = Vec::new();
                for (id, title, done) in &due_today {
                    if let Some(new_done) =
                        components::task_row(ui, &pal, title, *done, None)
                    {
                        toggles.push((id.clone(), new_done));
                    }
                }
                for title in &events_today {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("•").color(pal.accent));
                        ui.label(RichText::new(title).size(13.5).color(pal.text));
                    });
                }
                if due_today.is_empty() && events_today.is_empty() {
                    ui.label(
                        RichText::new("Nothing scheduled for today.")
                            .size(13.0)
                            .color(pal.muted),
                    );
                }
                for (id, done) in toggles {
                    self.toggle_task(&id, done);
                }
                ui.add_space(16.0);
                components::section_label(ui, &pal, "Recently opened");
                let mut open: Option<String> = None;
                if self.recents.is_empty() {
                    ui.label(
                        RichText::new("Pages you open will appear here.")
                            .size(13.0)
                            .color(pal.muted),
                    );
                }
                for id in self.recents.clone() {
                    if components::nav_row(ui, &pal, Icon::Page, &self.page_title(&id), false)
                        .clicked()
                    {
                        open = Some(id);
                    }
                }
                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    if components::primary_button(ui, &pal, "New page").clicked() {
                        self.create_page_and_open("Untitled");
                    }
                    if components::secondary_button(ui, &pal, "Open tasks").clicked() {
                        self.open_view(TabView::Tasks);
                    }
                });
                if let Some(id) = open {
                    self.open_view(TabView::Page(id));
                }
            });
        });
    }

    fn page_view(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal();
        let Some(page_id) = self.open_page_id.clone() else {
            ui.label("This page is no longer available.");
            return;
        };
        if self.active_view() != TabView::Page(page_id.clone()) {
            return;
        }
        let mode_key = format!("page:{page_id}");
        let mode = self.editor_mode(&mode_key);
        let mut pick_mode: Option<usize> = None;
        let canvas_w = self.editor_canvas_w(mode);
        components::canvas(ui, canvas_w, |ui| {
            ui.add_space(12.0);
            // Header row: only the icon view switch, top-right.
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    pick_mode = components::view_switch(ui, &pal, mode.index());
                });
            });
            ui.add_space(8.0);
            let title_resp = ui.add(
                egui::TextEdit::singleline(&mut self.title_buf)
                    .font(egui::FontId::new(28.0, egui::FontFamily::Name("Title-Bold".into())))
                    .text_color(pal.text)
                    .frame(false)
                    .hint_text("Untitled")
                    .desired_width(f32::INFINITY),
            );
            if title_resp.changed() {
                self.dirty = true;
                self.last_edit = Some(Instant::now());
            }
            ui.add_space(8.0);
            self.editor_body(ui, mode);
        });
        if let Some(i) = pick_mode {
            self.set_editor_mode(&mode_key, EditorMode::from_index(i));
        }
    }

    fn note_view(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal();
        let Some(rel) = self.open_note.clone() else {
            ui.label("This note is no longer available.");
            return;
        };
        if self.active_view() != TabView::Note(rel.clone()) {
            return;
        }
        let file_name = rel.rsplit('/').next().unwrap_or(&rel).to_string();
        let stem = file_name.trim_end_matches(".md").to_string();
        let mode_key = format!("note:{rel}");
        let mode = self.editor_mode(&mode_key);
        let mut reload = false;
        let mut pick_mode: Option<usize> = None;
        let canvas_w = self.editor_canvas_w(mode);
        components::canvas(ui, canvas_w, |ui| {
            ui.add_space(12.0);
            // Header row: icon view switch top-right. No path, no save
            // text — only a real conflict speaks up, with Reload.
            ui.horizontal(|ui| {
                if self.note_conflict {
                    ui.label(
                        RichText::new("Changed on disk — reload to see the other version")
                            .size(12.0)
                            .color(crate::theme::DANGER),
                    );
                    if components::secondary_button(ui, &pal, "Reload").clicked() {
                        reload = true;
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    pick_mode = components::view_switch(ui, &pal, mode.index());
                });
            });
            ui.add_space(8.0);
            ui.label(
                RichText::new(&stem)
                    .size(28.0)
                    .family(egui::FontFamily::Name("Title-Bold".into()))
                    .color(pal.text),
            );
            ui.add_space(8.0);
            self.editor_body(ui, mode);
        });
        if let Some(i) = pick_mode {
            self.set_editor_mode(&mode_key, EditorMode::from_index(i));
        }
        if reload {
            self.load_note(&rel);
        }
    }

    fn tasks_view(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal();
        egui::ScrollArea::vertical().show(ui, |ui| {
            components::canvas(ui, 860.0, |ui| {
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Tasks").size(crate::theme::T_TITLE).strong().color(pal.text));
                    let open_n = self.tasks.iter().filter(|t| t.status != "done").count();
                    ui.label(
                        RichText::new(format!("{open_n} open · {} total", self.tasks.len()))
                            .size(12.5)
                            .color(pal.muted),
                    );
                });
                ui.add_space(8.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(280.0, 28.0),
                    egui::Layout::left_to_right(egui::Align::TOP),
                    |ui| {
                        if let Some(idx) = components::segmented(
                            ui,
                            &pal,
                            &["All", "Active", "Completed"],
                            self.task_filter as usize,
                        ) {
                            self.task_filter = idx as u8;
                        }
                    },
                );
                ui.add_space(12.0);
                let mut add = false;
                ui.horizontal(|ui| {
                    let w = (ui.available_width() - 108.0).max(120.0);
                    let resp = ui.add_sized(
                        [w, 32.0],
                        egui::TextEdit::singleline(&mut self.new_task)
                            .hint_text("Add a task and press Enter…"),
                    );
                    if components::primary_button(ui, &pal, "Add task").clicked() {
                        add = true;
                    }
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        add = true;
                    }
                });
                if add && !self.new_task.trim().is_empty() {
                    let title = self.new_task.trim().to_string();
                    let created = match &self.db {
                        Some(db) => db.create_task(&self.workspace_id, &title).ok(),
                        None => None,
                    };
                    if created.is_some() {
                        self.new_task.clear();
                        self.reload_tasks();
                    }
                }
                ui.add_space(16.0);

                let rows: Vec<(String, String, bool, Option<String>)> = self
                    .tasks
                    .iter()
                    .map(|t| {
                        (
                            t.id.clone(),
                            t.title.clone(),
                            t.status == "done",
                            t.due_date.clone(),
                        )
                    })
                    .collect();
                let mut toggles: Vec<(String, bool)> = Vec::new();
                let render_group = |ui: &mut egui::Ui,
                                    label: &str,
                                    want_done: bool,
                                    toggles: &mut Vec<(String, bool)>| {
                    let group: Vec<_> = rows.iter().filter(|r| r.2 == want_done).collect();
                    if group.is_empty() {
                        return;
                    }
                    components::section_label(ui, &pal, label);
                    for (id, title, done, due) in group {
                        let meta = due.as_deref().and_then(due_label);
                        if let Some(new_done) = components::task_row(
                            ui,
                            &pal,
                            title,
                            *done,
                            meta.as_deref(),
                        ) {
                            toggles.push((id.clone(), new_done));
                        }
                    }
                    ui.add_space(12.0);
                };
                if self.task_filter != 2 {
                    render_group(ui, "To do", false, &mut toggles);
                }
                if self.task_filter != 1 {
                    render_group(ui, "Completed", true, &mut toggles);
                }
                if rows.is_empty() {
                    ui.label(
                        RichText::new("No tasks yet — add your first one above.")
                            .size(13.0)
                            .color(pal.muted),
                    );
                }
                for (id, done) in toggles {
                    self.toggle_task(&id, done);
                }
            });
        });
    }

    /// Ctrl+K search palette: centred overlay, never a tab. Vault
    /// notes (with snippets) + pages + tasks from the existing search
    /// logic; arrows + Enter, Esc closes, click opens.
    pub fn search_overlay(&mut self, ctx: &egui::Context) {
        if !self.search_open {
            return;
        }
        if self.search_query.trim() != self.search_ran_for {
            self.run_search();
        }
        let pal = self.pal();

        // Flatten results: (kind, id/rel, title, detail).
        #[derive(Clone)]
        struct Hit {
            kind: &'static str,
            id: String,
            title: String,
            detail: String,
        }
        let mut hits: Vec<Hit> = Vec::new();
        for (rel, snippet) in &self.search_vault_results {
            let stem = rel
                .rsplit('/')
                .next()
                .unwrap_or(rel)
                .trim_end_matches(".md")
                .to_string();
            hits.push(Hit {
                kind: "Note",
                id: rel.clone(),
                title: stem,
                detail: if snippet.is_empty() {
                    rel.clone()
                } else {
                    snippet.clone()
                },
            });
        }
        for (etype, eid, title) in &self.search_results {
            hits.push(Hit {
                kind: if etype == "page" { "Page" } else { "Task" },
                id: eid.clone(),
                title: title.clone(),
                detail: String::new(),
            });
        }
        if self.search_selected >= hits.len() && !hits.is_empty() {
            self.search_selected = hits.len() - 1;
        }

        // Keys first (consume so the editor behind never sees them).
        let (down, up, enter, esc) = ctx.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
                i.consume_key(egui::Modifiers::NONE, egui::Key::Enter),
                i.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
            )
        });
        if esc {
            self.search_open = false;
            return;
        }
        if down && !hits.is_empty() {
            self.search_selected = (self.search_selected + 1).min(hits.len() - 1);
        }
        if up {
            self.search_selected = self.search_selected.saturating_sub(1);
        }
        let mut open_hit: Option<Hit> = None;
        if enter {
            open_hit = hits.get(self.search_selected).cloned();
        }

        let screen = ctx.screen_rect();
        let width = 560.0_f32.min(screen.width() - 32.0);
        let pos = egui::pos2(
            screen.center().x - width / 2.0,
            screen.top() + 84.0,
        );
        let area = egui::Area::new(egui::Id::new("search_overlay"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                egui::Frame::none()
                    .fill(pal.elevated)
                    .stroke(Stroke::new(1.0, pal.border))
                    .rounding(12.0)
                    .inner_margin(egui::Margin::same(8.0))
                    .shadow(egui::epaint::Shadow {
                        offset: egui::vec2(0.0, 12.0),
                        blur: 32.0,
                        spread: 0.0,
                        color: egui::Color32::from_black_alpha(110),
                    })
                    .show(ui, |ui| {
                        ui.set_width(width - 16.0);
                        ui.horizontal(|ui| {
                            let (icon_rect, _) = ui.allocate_exact_size(
                                egui::vec2(16.0, 28.0),
                                Sense::hover(),
                            );
                            crate::icons::paint(
                                ui.painter(),
                                Icon::Search,
                                egui::Rect::from_center_size(
                                    icon_rect.center(),
                                    egui::vec2(crate::icons::ICON_MD, crate::icons::ICON_MD),
                                ),
                                pal.muted,
                            );
                            let resp = ui.add_sized(
                                [ui.available_width(), 28.0],
                                egui::TextEdit::singleline(&mut self.search_query)
                                    .frame(false)
                                    .hint_text("Search notes, pages, tasks…")
                                    .font(FontId::proportional(15.0)),
                            );
                            if self.search_focus {
                                resp.request_focus();
                                self.search_focus = false;
                            }
                        });
                        ui.separator();
                        if self.search_query.trim().is_empty() {
                            ui.label(
                                RichText::new(
                                    "Type to search the vault, pages and tasks. ↑↓ to move, Enter to open, Esc to close.",
                                )
                                .size(12.5)
                                .color(pal.muted),
                            );
                        } else if hits.is_empty() {
                            ui.label(
                                RichText::new("No results.")
                                    .size(13.0)
                                    .color(pal.muted),
                            );
                        } else {
                            egui::ScrollArea::vertical()
                                .max_height(380.0)
                                .show(ui, |ui| {
                                    for (i, hit) in hits.iter().enumerate() {
                                        let selected = i == self.search_selected;
                                        let h = if hit.detail.is_empty() {
                                            32.0
                                        } else {
                                            48.0
                                        };
                                        let (rect, resp) = ui.allocate_exact_size(
                                            egui::vec2(ui.available_width(), h),
                                            Sense::click(),
                                        );
                                        if selected {
                                            ui.painter()
                                                .rect_filled(rect, 8.0, pal.accent_bg);
                                        } else if resp.hovered() {
                                            ui.painter()
                                                .rect_filled(rect, 8.0, pal.hover);
                                        }
                                        ui.painter().text(
                                            egui::pos2(rect.left() + 10.0, rect.top() + 8.0),
                                            Align2::LEFT_TOP,
                                            &hit.title,
                                            FontId::proportional(13.5),
                                            pal.text,
                                        );
                                        if !hit.detail.is_empty() {
                                            let detail: String =
                                                hit.detail.chars().take(90).collect();
                                            ui.painter().text(
                                                egui::pos2(
                                                    rect.left() + 10.0,
                                                    rect.top() + 27.0,
                                                ),
                                                Align2::LEFT_TOP,
                                                detail,
                                                FontId::proportional(12.0),
                                                pal.muted,
                                            );
                                        }
                                        ui.painter().text(
                                            egui::pos2(rect.right() - 10.0, rect.top() + 9.0),
                                            Align2::RIGHT_TOP,
                                            hit.kind,
                                            FontId::proportional(11.5),
                                            pal.muted,
                                        );
                                        if resp.hovered() {
                                            self.search_selected = i;
                                        }
                                        if resp.clicked() {
                                            open_hit = Some(hit.clone());
                                        }
                                    }
                                });
                        }
                    });
            });

        let pressed_outside = ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| !area.response.rect.contains(p))
        });
        if pressed_outside {
            self.search_open = false;
        }
        if let Some(hit) = open_hit {
            self.search_open = false;
            match hit.kind {
                "Note" => self.open_view(TabView::Note(hit.id)),
                "Page" => self.open_view(TabView::Page(hit.id)),
                _ => {
                    self.open_view(TabView::Tasks);
                    self.open_card_detail(&hit.id);
                }
            }
        }
    }

}
