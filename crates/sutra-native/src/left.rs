//! Left sidebar: workspace header, navigation, favorites, the nested page
//! tree (expand/collapse, context menus, inline rename), and archived pages.
//! Collapsed state renders a 48 px icon rail instead.

use eframe::egui;

use crate::app::{SutraApp, TabView};

fn nav(ui: &mut egui::Ui, label: &str, active: bool) -> bool {
    ui.selectable_label(active, label).clicked()
}

#[derive(Default)]
struct Intents {
    go: Option<TabView>,
    create: Option<&'static str>,
    create_sub: Option<String>,
    fav_toggle: Option<String>,
    archive: Option<String>,
    restore: Option<String>,
    duplicate: Option<String>,
    start_rename: Option<String>,
    move_to: Option<(String, Option<String>)>,
    nudge: Option<(String, i32)>,
    ask_delete: Option<String>,
    toggle_collapse: Option<String>,
    commit_rename: bool,
}

impl SutraApp {
    pub fn show_left(&mut self, ctx: &egui::Context) {
        let rows = self.tree_rows();
        let favorites: Vec<String> = self
            .favorites
            .iter()
            .filter(|f| !self.is_archived(f))
            .cloned()
            .collect();
        let archived_pages: Vec<(String, String)> = self
            .archived
            .iter()
            .map(|id| (id.clone(), self.page_title(id)))
            .collect();
        let mut rename_buf: Option<(String, String)> = self.renaming.clone();

        let mut it = Intents::default();
        let mut new_w: Option<f32> = None;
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
                    it.go = Some(TabView::Home);
                }
                if nav(ui, "🔍  Search", active == TabView::Search) {
                    it.go = Some(TabView::Search);
                }
                if nav(ui, "📅  Calendar", active == TabView::Calendar) {
                    it.go = Some(TabView::Calendar);
                }
                ui.add_space(6.0);
                ui.weak("PRODUCTIVITY");
                if nav(ui, "✓  Tasks", active == TabView::Tasks) {
                    it.go = Some(TabView::Tasks);
                }
                ui.add_space(6.0);

                if !favorites.is_empty() {
                    ui.weak("FAVORITES");
                    for fid in &favorites {
                        if ui
                            .selectable_label(
                                matches!(&active, TabView::Page(p) if p == fid),
                                format!("★ {}", self.page_title(fid)),
                            )
                            .clicked()
                        {
                            it.go = Some(TabView::Page(fid.clone()));
                        }
                    }
                    ui.add_space(6.0);
                }

                ui.weak("PRIVATE");
                ui.horizontal(|ui| {
                    if ui.button("＋ New page").clicked() {
                        it.create = Some("Untitled");
                    }
                    if ui.button("＋ New note").clicked() {
                        it.create = Some("Untitled note");
                    }
                });
                ui.separator();

                let list_height = if archived_pages.is_empty() {
                    ui.available_height() - 28.0
                } else {
                    (ui.available_height() - 90.0).max(80.0)
                };
                egui::ScrollArea::vertical()
                    .max_height(list_height)
                    .show(ui, |ui| {
                        for (id, depth, has_children, is_collapsed) in &rows {
                            let title = self.page_title(id);
                            let is_open = matches!(&active, TabView::Page(p) if p == id);
                            ui.horizontal(|ui| {
                                ui.add_space(*depth as f32 * 14.0);
                                if *has_children {
                                    let arrow = if *is_collapsed { "▶" } else { "▼" };
                                    if ui.small_button(arrow).clicked() {
                                        it.toggle_collapse = Some(id.clone());
                                    }
                                } else {
                                    ui.add_space(20.0);
                                }
                                // Inline rename replaces the label for this row.
                                let is_renaming =
                                    matches!(&rename_buf, Some((rid, _)) if rid == id);
                                if is_renaming {
                                    let buf = &mut rename_buf.as_mut().unwrap().1;
                                    let resp = ui.add(
                                        egui::TextEdit::singleline(buf)
                                            .desired_width(140.0),
                                    );
                                    if resp.lost_focus()
                                        && ui.input(|i| i.key_pressed(egui::Key::Enter))
                                    {
                                        it.commit_rename = true;
                                    } else if resp.lost_focus() {
                                        it.commit_rename = true;
                                    }
                                } else {
                                    let star = if self.is_favorite(id) { "★ " } else { "" };
                                    let resp = ui.selectable_label(
                                        is_open,
                                        format!("{star}{title}"),
                                    );
                                    if resp.clicked() {
                                        it.go = Some(TabView::Page(id.clone()));
                                    }
                                    let idc = id.clone();
                                    resp.context_menu(|ui| {
                                        if ui.button("Open").clicked() {
                                            it.go = Some(TabView::Page(idc.clone()));
                                            ui.close_menu();
                                        }
                                        if ui.button("Rename").clicked() {
                                            it.start_rename = Some(idc.clone());
                                            ui.close_menu();
                                        }
                                        if ui.button("Add subpage").clicked() {
                                            it.create_sub = Some(idc.clone());
                                            ui.close_menu();
                                        }
                                        if ui.button("Duplicate").clicked() {
                                            it.duplicate = Some(idc.clone());
                                            ui.close_menu();
                                        }
                                        ui.separator();
                                        if ui.button("Move up").clicked() {
                                            it.nudge = Some((idc.clone(), -1));
                                            ui.close_menu();
                                        }
                                        if ui.button("Move down").clicked() {
                                            it.nudge = Some((idc.clone(), 1));
                                            ui.close_menu();
                                        }
                                        ui.menu_button("Move to", |ui| {
                                            if ui.button("Top level").clicked() {
                                                it.move_to = Some((idc.clone(), None));
                                                ui.close_menu();
                                            }
                                            ui.separator();
                                            let desc = self.descendants(&idc);
                                            for p in &self.pages {
                                                if p.id == idc
                                                    || desc.contains(&p.id)
                                                    || self.is_archived(&p.id)
                                                {
                                                    continue;
                                                }
                                                let label = if p.title.is_empty() {
                                                    "Untitled".to_string()
                                                } else {
                                                    p.title.clone()
                                                };
                                                if ui.button(label).clicked() {
                                                    it.move_to =
                                                        Some((idc.clone(), Some(p.id.clone())));
                                                    ui.close_menu();
                                                }
                                            }
                                        });
                                        ui.separator();
                                        let fav_label = if self.is_favorite(&idc) {
                                            "Remove from favorites"
                                        } else {
                                            "Add to favorites"
                                        };
                                        if ui.button(fav_label).clicked() {
                                            it.fav_toggle = Some(idc.clone());
                                            ui.close_menu();
                                        }
                                        if ui.button("Archive").clicked() {
                                            it.archive = Some(idc.clone());
                                            ui.close_menu();
                                        }
                                        if ui.button("Delete").clicked() {
                                            it.ask_delete = Some(idc.clone());
                                            ui.close_menu();
                                        }
                                    });
                                }
                            });
                        }
                        if rows.is_empty() {
                            ui.weak("No pages yet — create one above.");
                        }
                    });

                if !archived_pages.is_empty() {
                    egui::CollapsingHeader::new("Archived")
                        .default_open(false)
                        .show(ui, |ui| {
                            for (id, title) in &archived_pages {
                                ui.horizontal(|ui| {
                                    ui.weak(title);
                                    if ui.small_button("Restore").clicked() {
                                        it.restore = Some(id.clone());
                                    }
                                });
                            }
                        });
                }

                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    ui.weak(&self.status);
                });
            });

        // ---- apply intents ----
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
        if let Some(id) = it.toggle_collapse {
            if !self.collapsed.remove(&id) {
                self.collapsed.insert(id);
            }
            self.layout_dirty = true;
        }
        if let Some(id) = it.start_rename {
            self.renaming = Some((id.clone(), self.page_title(&id)));
        } else if it.commit_rename {
            self.renaming = rename_buf;
            self.commit_rename();
        } else if rename_buf != self.renaming {
            self.renaming = rename_buf;
        }
        if let Some(title) = it.create {
            self.create_page_and_open(title);
        }
        if let Some(parent) = it.create_sub {
            self.create_subpage(&parent);
        }
        if let Some(id) = it.duplicate {
            self.duplicate_page(&id);
        }
        if let Some((id, dir)) = it.nudge {
            self.nudge_page(&id, dir);
        }
        if let Some((id, parent)) = it.move_to {
            self.move_page_to(&id, parent);
        }
        if let Some(id) = it.fav_toggle {
            self.toggle_favorite(&id);
        }
        if let Some(id) = it.archive {
            self.archive_page(&id);
        }
        if let Some(id) = it.restore {
            self.restore_page(&id);
        }
        if let Some(id) = it.ask_delete {
            self.pending_delete = Some(id);
        }
        if let Some(view) = it.go {
            self.open_view(view);
        }

        self.delete_modal(ctx);
    }

    fn delete_modal(&mut self, ctx: &egui::Context) {
        let Some(id) = self.pending_delete.clone() else {
            return;
        };
        let title = self.page_title(&id);
        let kids = self.descendants(&id).len();
        let mut confirm = false;
        let mut cancel = false;
        egui::Window::new("Delete page?")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label(format!("Delete “{title}”?"));
                if kids > 0 {
                    ui.label(format!(
                        "It has {kids} subpage(s) — they will move to the top level."
                    ));
                }
                ui.label("The page leaves your workspace. (It is tombstoned in the database, not wiped.)");
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                    if ui
                        .button(egui::RichText::new("Delete").color(egui::Color32::from_rgb(0xC6, 0x28, 0x28)))
                        .clicked()
                    {
                        confirm = true;
                    }
                });
            });
        if cancel {
            self.pending_delete = None;
        }
        if confirm {
            self.delete_page_now(&id);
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
