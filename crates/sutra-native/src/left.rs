//! Left sidebar: workspace header, navigation, page list, new page/note.
//! Collapsed state renders a 48 px icon rail instead.

use eframe::egui;

use crate::app::{SutraApp, TabView};

fn nav(ui: &mut egui::Ui, label: &str, active: bool) -> bool {
    ui.selectable_label(active, label).clicked()
}

impl SutraApp {
    pub fn show_left(&mut self, ctx: &egui::Context) {
        let mut new_w: Option<f32> = None;
        let mut go: Option<TabView> = None;
        let mut create: Option<&'static str> = None;
        let mut toggle_left = false;
        let mut toggle_theme = false;

        egui::SidePanel::left("left_panel")
            .resizable(true)
            .default_width(self.left_width)
            .width_range(200.0..=380.0)
            .show(ctx, |ui| {
                new_w = Some(ui.max_rect().width());
                ui.horizontal(|ui| {
                    ui.heading("SUTRA");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("«").on_hover_text("Collapse sidebar (Ctrl+B)").clicked() {
                            toggle_left = true;
                        }
                        if ui
                            .button(if self.dark { "☀" } else { "🌙" })
                            .on_hover_text("Toggle light/dark")
                            .clicked()
                        {
                            toggle_theme = true;
                        }
                    });
                });
                ui.weak(format!("Workspace: {}", self.workspace_name));
                ui.separator();

                ui.weak("GENERAL");
                let active = self.active_view();
                if nav(ui, "⌂  Home", active == TabView::Home) {
                    go = Some(TabView::Home);
                }
                if nav(ui, "🔍  Search", active == TabView::Search) {
                    go = Some(TabView::Search);
                }
                if nav(ui, "📅  Calendar", active == TabView::Calendar) {
                    go = Some(TabView::Calendar);
                }
                ui.add_space(6.0);
                ui.weak("PRODUCTIVITY");
                if nav(ui, "✓  Tasks", active == TabView::Tasks) {
                    go = Some(TabView::Tasks);
                }
                ui.add_space(6.0);

                ui.weak("PRIVATE");
                ui.horizontal(|ui| {
                    if ui.button("＋ New page").clicked() {
                        create = Some("Untitled");
                    }
                    if ui.button("＋ New note").clicked() {
                        create = Some("Untitled note");
                    }
                });
                ui.separator();
                let mut clicked_page: Option<String> = None;
                egui::ScrollArea::vertical()
                    .max_height(ui.available_height() - 28.0)
                    .show(ui, |ui| {
                        for (id, parent, title) in &self.pages {
                            let indent = if parent.is_some() { "    " } else { "" };
                            let label = format!(
                                "{indent}{}",
                                if title.is_empty() { "Untitled" } else { title }
                            );
                            let is_open = matches!(&active, TabView::Page(p) if p == id);
                            if ui.selectable_label(is_open, label).clicked() {
                                clicked_page = Some(id.clone());
                            }
                        }
                        if self.pages.is_empty() {
                            ui.weak("No pages yet — create one above.");
                        }
                    });
                if let Some(id) = clicked_page {
                    go = Some(TabView::Page(id));
                }
                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    ui.weak(&self.status);
                });
            });

        if let Some(w) = new_w {
            if (w - self.left_width).abs() > 2.0 {
                self.left_width = w;
                self.layout_dirty = true;
            }
        }
        if toggle_left {
            self.left_open = false;
            self.layout_dirty = true;
        }
        if toggle_theme {
            self.dark = !self.dark;
            self.layout_dirty = true;
        }
        if let Some(title) = create {
            self.create_page_and_open(title);
        }
        if let Some(view) = go {
            self.open_view(view);
        }
    }

    pub fn show_left_rail(&mut self, ctx: &egui::Context) {
        let mut go: Option<TabView> = None;
        let mut create = false;
        egui::SidePanel::left("left_rail")
            .exact_width(48.0)
            .resizable(false)
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    if ui.button("»").on_hover_text("Open sidebar (Ctrl+B)").clicked() {
                        self.left_open = true;
                        self.layout_dirty = true;
                    }
                    ui.separator();
                    if ui.button("⌂").on_hover_text("Home").clicked() {
                        go = Some(TabView::Home);
                    }
                    if ui.button("🔍").on_hover_text("Search").clicked() {
                        go = Some(TabView::Search);
                    }
                    if ui.button("📅").on_hover_text("Calendar").clicked() {
                        go = Some(TabView::Calendar);
                    }
                    if ui.button("✓").on_hover_text("Tasks").clicked() {
                        go = Some(TabView::Tasks);
                    }
                    if ui.button("＋").on_hover_text("New page").clicked() {
                        create = true;
                    }
                });
            });
        if create {
            self.create_page_and_open("Untitled");
        }
        if let Some(view) = go {
            self.open_view(view);
        }
    }
}
