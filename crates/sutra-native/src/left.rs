//! Left sidebar: workspace header, navigation, favorites, the nested page
//! tree (expand/collapse, context menus, inline rename), archived pages.
//! Styled entirely through the design system (theme/components/icons).

use eframe::egui::{self, Align2, FontId, Rect, RichText};

use crate::app::{SutraApp, TabView};
use crate::components;
use crate::icons::{self, Icon};
use crate::theme::{self, Appearance};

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
    // Vault
    vault_open_picker: bool,
    vault_create_career: bool,
    vault_new_note: Option<String>,   // folder rel path ("" = root)
    vault_new_folder: Option<String>, // parent rel path
    vault_import: bool,
    vault_refresh: bool,
    vault_toggle: Option<String>,
    vault_start_rename: Option<String>,
    vault_delete: Option<String>,
    vault_commit_rename: bool,
    new_note: bool,
    open_search: bool,
    switch_vault: Option<String>,
    toggle_help: bool,
}

/// Plain text sidebar row (Obsidian-style): no icon, 28 px, text aligned
/// with tree names. Used for Pinned pages.
fn plain_text_row(
    ui: &mut egui::Ui,
    pal: &crate::theme::Palette,
    label: &str,
    active: bool,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), 28.0),
        egui::Sense::click(),
    );
    let fill = if active {
        pal.accent_bg
    } else if resp.hovered() {
        pal.hover
    } else {
        egui::Color32::TRANSPARENT
    };
    if fill != egui::Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, 6.0, fill);
    }
    ui.painter().text(
        egui::pos2(rect.left() + 18.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.0),
        if active || resp.hovered() {
            pal.text
        } else {
            pal.secondary
        },
    );
    resp
}

/// Render vault tree entries recursively (28 px rows, indent per level).
#[allow(clippy::too_many_arguments)]
fn render_vault_entries(
    ui: &mut egui::Ui,
    pal: &crate::theme::Palette,
    entries: &[crate::vault::VaultEntry],
    depth: usize,
    active_rel: Option<&str>,
    collapsed: &std::collections::HashSet<String>,
    rename_buf: &mut Option<(String, String)>,
    it: &mut Intents,
) {
    for entry in entries {
        let rel = entry.rel_path().to_string();
        let (name, is_folder, children) = match entry {
            crate::vault::VaultEntry::Folder { name, children, .. } => {
                (name.clone(), true, Some(children))
            }
            crate::vault::VaultEntry::Note { name, .. } => (name.clone(), false, None),
        };
        let is_open = !is_folder && active_rel == Some(rel.as_str());
        let is_collapsed = collapsed.contains(&rel);
        let (rect, resp) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), 28.0),
            egui::Sense::click(),
        );
        let fill = if is_open {
            pal.accent_bg
        } else if resp.hovered() {
            pal.hover
        } else {
            egui::Color32::TRANSPARENT
        };
        if fill != egui::Color32::TRANSPARENT {
            ui.painter().rect_filled(rect, 6.0, fill);
        }
        let x0 = rect.left() + depth as f32 * 12.0;
        // Obsidian-style tree: plain text rows, no file/folder icons.
        // Folders get a small chevron in the reserved left column;
        // note names align with folder names at the same depth.
        if depth > 0 {
            let guide_x = rect.left() + (depth - 1) as f32 * 12.0 + 8.0;
            ui.painter().line_segment(
                [
                    egui::pos2(guide_x, rect.top()),
                    egui::pos2(guide_x, rect.bottom()),
                ],
                egui::Stroke::new(1.0, pal.border),
            );
        }
        if is_folder {
            let chev_rect = Rect::from_min_size(
                egui::pos2(x0 + 2.0, rect.top() + 8.0),
                egui::vec2(12.0, 12.0),
            );
            icons::chevron(
                ui.painter(),
                chev_rect,
                if resp.hovered() { pal.secondary } else { pal.muted },
                !is_collapsed,
            );
        }
        let text_x = x0 + 18.0;
        let is_renaming = matches!(rename_buf, Some((rid, _)) if rid == &rel);
        if is_renaming {
            if let Some((_, buf)) = rename_buf.as_mut() {
                let edit_rect = Rect::from_min_size(
                    egui::pos2(text_x, rect.top() + 2.0),
                    egui::vec2((rect.right() - text_x - 2.0).max(40.0), 24.0),
                );
                let resp2 = ui.put(
                    edit_rect,
                    egui::TextEdit::singleline(buf).desired_width(edit_rect.width()),
                );
                if resp2.lost_focus() {
                    it.vault_commit_rename = true;
                }
            }
        } else {
            ui.painter().text(
                egui::pos2(text_x, rect.center().y),
                Align2::LEFT_CENTER,
                &name,
                FontId::proportional(13.0),
                if is_open || resp.hovered() {
                    pal.text
                } else {
                    pal.secondary
                },
            );
            if resp.clicked() {
                if is_folder {
                    it.vault_toggle = Some(rel.clone());
                } else {
                    it.go = Some(TabView::Note(rel.clone()));
                }
            }
            let relc = rel.clone();
            resp.context_menu(|ui| {
                if is_folder {
                    if ui.button("New note inside").clicked() {
                        it.vault_new_note = Some(relc.clone());
                        ui.close_menu();
                    }
                    if ui.button("New folder inside").clicked() {
                        it.vault_new_folder = Some(relc.clone());
                        ui.close_menu();
                    }
                } else if ui.button("Open").clicked() {
                    it.go = Some(TabView::Note(relc.clone()));
                    ui.close_menu();
                }
                if ui.button("Rename").clicked() {
                    it.vault_start_rename = Some(relc.clone());
                    ui.close_menu();
                }
                ui.separator();
                if ui.button("Delete (move to .trash)").clicked() {
                    it.vault_delete = Some(relc.clone());
                    ui.close_menu();
                }
            });
        }
        if is_folder && !is_collapsed {
            if let Some(children) = children {
                render_vault_entries(
                    ui,
                    pal,
                    children,
                    depth + 1,
                    active_rel,
                    collapsed,
                    rename_buf,
                    it,
                );
            }
        }
    }
}

impl SutraApp {
    pub fn show_left(&mut self, ctx: &egui::Context) {
        let pal = self.pal();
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
        let mut vault_rename_buf: Option<(String, String)> = self.vault_renaming.clone();
        let vault_tree = self.vault_tree.clone();
        let vault_collapsed = self.vault_collapsed.clone();
        let vault_name = self.vault.as_ref().map(|v| v.display_name());

        let mut it = Intents::default();
        let mut new_w: Option<f32> = None;
        let mut toggle_left = false;
        let mut cycle_theme = false;
        let mut open_sync = false;
        let mut open_settings = false;
        let mut pick_appearance: Option<Appearance> = None;
        // Vault switcher popup anchor (bottom row, painted after panel).
        let mut switcher_rect: Option<Rect> = None;
        let mut switcher_clicked = false;
        let recent_vaults = self.recent_vaults.clone();
        let current_vault_root = self
            .vault
            .as_ref()
            .map(|v| v.root.display().to_string());

        egui::SidePanel::left("left_panel")
            .resizable(true)
            .default_width(self.left_width)
            .width_range(180.0..=340.0)
            .frame(
                egui::Frame::none()
                    .fill(pal.sidebar)
                    .inner_margin(egui::Margin::symmetric(8.0, 6.0)),
            )
            .show(ctx, |ui| {
                // max_rect is inside the frame margin; add it back so the
                // persisted width is the panel's full width.
                new_w = Some(ui.max_rect().width() + 16.0);
                ui.add_space(2.0);
                let active = self.active_view();
                // Top icon row only (Obsidian-style): Home / Search /
                // New note left, appearance + collapse right. Words
                // live in tooltips. Vault name is bottom-left now.
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    if components::icon_button_active(
                        ui,
                        &pal,
                        Icon::Home,
                        "Home (Ctrl+H)",
                        active == TabView::Home,
                    )
                    .clicked()
                    {
                        it.go = Some(TabView::Home);
                    }
                    if components::icon_button(ui, &pal, Icon::Search, "Search (Ctrl+K)")
                        .clicked()
                    {
                        it.open_search = true;
                    }
                    if components::icon_button(ui, &pal, Icon::Plus, "New note (Ctrl+N)")
                        .clicked()
                    {
                        it.new_note = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if components::icon_button(ui, &pal, Icon::PanelLeft, "Collapse sidebar (Ctrl+B)").clicked() {
                            toggle_left = true;
                        }
                        let theme_icon = match self.appearance {
                            Appearance::Light => Icon::Sun,
                            Appearance::Dark => Icon::Moon,
                            Appearance::Glass => Icon::Glass,
                        };
                        let theme_resp = components::icon_button(
                            ui,
                            &pal,
                            theme_icon,
                            &format!("Appearance: {} — click to switch, right-click for options", self.appearance.name()),
                        );
                        if theme_resp.clicked() {
                            cycle_theme = true;
                        }
                        theme_resp.context_menu(|ui| {
                            for a in [Appearance::Light, Appearance::Dark, Appearance::Glass] {
                                let label = if a == self.appearance {
                                    format!("✓ {}", a.name())
                                } else {
                                    format!("   {}", a.name())
                                };
                                if ui.button(label).clicked() {
                                    pick_appearance = Some(a);
                                    ui.close_menu();
                                }
                            }
                        });
                    });
                });
                ui.add_space(8.0);

                // Reserve room for the bottom block: Sync row +
                // vault switcher row + status line.
                let list_height = if archived_pages.is_empty() {
                    (ui.available_height() - 104.0).max(80.0)
                } else {
                    (ui.available_height() - 166.0).max(80.0)
                };
                egui::ScrollArea::vertical()
                    .max_height(list_height)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        // ---- Vault: plain .md files, the record for notes ----
                        ui.horizontal(|ui| {
                            components::section_label(ui, &pal, "Vault");
                            if vault_name.is_some() {
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.spacing_mut().item_spacing.x = 2.0;
                                        if components::icon_button(
                                            ui,
                                            &pal,
                                            Icon::Sync,
                                            "Refresh vault tree",
                                        )
                                        .clicked()
                                        {
                                            it.vault_refresh = true;
                                        }
                                        if components::icon_button(
                                            ui,
                                            &pal,
                                            Icon::Import,
                                            "Import pages into vault",
                                        )
                                        .clicked()
                                        {
                                            it.vault_import = true;
                                        }
                                        if components::icon_button(
                                            ui,
                                            &pal,
                                            Icon::FolderPlus,
                                            "New folder",
                                        )
                                        .clicked()
                                        {
                                            it.vault_new_folder = Some(String::new());
                                        }
                                    },
                                );
                            }
                        });
                        match &vault_name {
                            None => {
                                ui.label(
                                    RichText::new(
                                        "Notes as plain .md files you own. Use the vault switcher below to open or create a vault.",
                                    )
                                    .size(12.0)
                                    .color(pal.muted),
                                );
                            }
                            Some(_name) => {
                                let active_rel = match &active {
                                    TabView::Note(rel) => Some(rel.as_str()),
                                    _ => None,
                                };
                                if vault_tree.is_empty() {
                                    ui.label(
                                        RichText::new("No notes in this vault yet.")
                                            .size(12.5)
                                            .color(pal.muted),
                                    );
                                }
                                render_vault_entries(
                                    ui,
                                    &pal,
                                    &vault_tree,
                                    0,
                                    active_rel,
                                    &vault_collapsed,
                                    &mut vault_rename_buf,
                                    &mut it,
                                );
                            }
                        }
                        ui.add_space(8.0);

                        if !favorites.is_empty() {
                            components::section_label(ui, &pal, "Pinned");
                            for fid in &favorites {
                                let is_active =
                                    matches!(&active, TabView::Page(p) if p == fid);
                                if plain_text_row(
                                    ui,
                                    &pal,
                                    &self.page_title(fid),
                                    is_active,
                                )
                                .clicked()
                                {
                                    it.go = Some(TabView::Page(fid.clone()));
                                }
                            }
                            ui.add_space(8.0);
                        }

                        components::section_label(ui, &pal, "Private");
                        if components::action_row(ui, &pal, "New page").clicked() {
                            it.create = Some("Untitled");
                        }
                        if components::action_row(ui, &pal, "New note").clicked() {
                            it.create = Some("Untitled note");
                        }
                        ui.add_space(4.0);

                        for (id, depth, has_children, is_collapsed) in &rows {
                            let title = self.page_title(id);
                            let is_open = matches!(&active, TabView::Page(p) if p == id);
                            let (rect, resp) = ui.allocate_exact_size(
                                egui::vec2(ui.available_width(), 28.0),
                                egui::Sense::click(),
                            );
                            let fill = if is_open {
                                pal.accent_bg
                            } else if resp.hovered() {
                                pal.hover
                            } else {
                                egui::Color32::TRANSPARENT
                            };
                            if fill != egui::Color32::TRANSPARENT {
                                ui.painter().rect_filled(rect, 6.0, fill);
                            }
                            let x0 = rect.left() + *depth as f32 * 12.0;
                            // Indent guide hairline under the parent chevron.
                            if *depth > 0 {
                                let guide_x =
                                    rect.left() + (*depth - 1) as f32 * 12.0 + 8.0;
                                ui.painter().line_segment(
                                    [
                                        egui::pos2(guide_x, rect.top()),
                                        egui::pos2(guide_x, rect.bottom()),
                                    ],
                                    egui::Stroke::new(1.0, pal.border),
                                );
                            }
                            // Hover action: quick "add subpage" plus at the
                            // row's right edge (Notion-style).
                            let plus_x = rect.right() - 22.0;
                            let plus_rect = Rect::from_min_size(
                                egui::pos2(plus_x, rect.top() + 8.0),
                                egui::vec2(12.0, 12.0),
                            );
                            let mut plus_clicked = false;
                            if resp.clicked() {
                                if let Some(pos) = resp.interact_pointer_pos() {
                                    if plus_rect.expand(4.0).contains(pos) {
                                        plus_clicked = true;
                                    }
                                }
                            }
                            if resp.hovered() {
                                icons::paint(ui.painter(), Icon::Plus, plus_rect, pal.muted);
                            }
                            // Chevron (own click zone) for parents. Plain
                            // text rows otherwise — no page icon, no star
                            // (Obsidian-style; favourite lives in the
                            // context menu and the Pinned section).
                            if *has_children {
                                let chev_rect = Rect::from_min_size(
                                    egui::pos2(x0 + 2.0, rect.top() + 8.0),
                                    egui::vec2(12.0, 12.0),
                                );
                                icons::chevron(
                                    ui.painter(),
                                    chev_rect,
                                    if resp.hovered() {
                                        pal.secondary
                                    } else {
                                        pal.muted
                                    },
                                    !is_collapsed,
                                );
                                if resp.clicked() {
                                    if let Some(pos) = resp.interact_pointer_pos() {
                                        if chev_rect.expand(2.0).contains(pos) {
                                            it.toggle_collapse = Some(id.clone());
                                        }
                                    }
                                }
                            }
                            let is_renaming =
                                matches!(&rename_buf, Some((rid, _)) if rid == id);
                            if is_renaming {
                                let buf = &mut rename_buf.as_mut().unwrap().1;
                                let edit_rect = Rect::from_min_size(
                                    egui::pos2(x0 + 18.0, rect.top() + 2.0),
                                    egui::vec2(rect.right() - (x0 + 20.0), 24.0),
                                );
                                let resp2 = ui.put(
                                    edit_rect,
                                    egui::TextEdit::singleline(buf).desired_width(edit_rect.width()),
                                );
                                if resp2.lost_focus() {
                                    it.commit_rename = true;
                                }
                            } else {
                                ui.painter().text(
                                    egui::pos2(x0 + 18.0, rect.center().y),
                                    Align2::LEFT_CENTER,
                                    &title,
                                    FontId::proportional(13.0),
                                    if is_open || resp.hovered() {
                                        pal.text
                                    } else {
                                        pal.secondary
                                    },
                                );
                                if plus_clicked {
                                    it.create_sub = Some(id.clone());
                                } else if resp.clicked()
                                    && it.toggle_collapse.as_deref() != Some(id.as_str())
                                {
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
                        }
                        if rows.is_empty() {
                            ui.label(RichText::new("No pages yet — create one above.").size(12.5).color(pal.muted));
                        }
                    });

                if !archived_pages.is_empty() {
                    ui.add_space(4.0);
                    egui::CollapsingHeader::new(
                        RichText::new("Archived").size(12.5).color(pal.muted),
                    )
                    .default_open(false)
                    .show(ui, |ui| {
                        for (id, title) in &archived_pages {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(title).size(13.0).color(pal.secondary));
                                if ui.small_button("Restore").clicked() {
                                    it.restore = Some(id.clone());
                                }
                            });
                        }
                    });
                }

                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    ui.label(RichText::new(&self.status).size(11.5).color(pal.muted));
                    // Vault switcher row (Obsidian bottom-left):
                    // [<>] Vault name ........ [?] [gear]
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        let switch_resp = components::icon_button(
                            ui,
                            &pal,
                            Icon::Switch,
                            "Switch vault",
                        );
                        switcher_rect = Some(switch_resp.rect);
                        if switch_resp.clicked() {
                            switcher_clicked = true;
                        }
                        let name = vault_name.as_deref().unwrap_or("No vault");
                        let name_resp = ui.add(
                            egui::Label::new(
                                RichText::new(name).size(13.0).color(pal.text),
                            )
                            .sense(egui::Sense::click()),
                        );
                        if name_resp.clicked() {
                            switcher_clicked = true;
                            switcher_rect = Some(name_resp.rect);
                        }
                        ui.with_layout(
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;
                                if components::icon_button(ui, &pal, Icon::Gear, "Settings")
                                    .clicked()
                                {
                                    open_settings = true;
                                }
                                if components::icon_button(
                                    ui,
                                    &pal,
                                    Icon::Help,
                                    "Shortcuts",
                                )
                                .clicked()
                                {
                                    it.toggle_help = true;
                                }
                            },
                        );
                    });
                    let sync_label = if !self.sync_conflicts.is_empty() {
                        format!("Sync · {} to resolve", self.sync_conflicts.len())
                    } else if self.sync_auto_state == crate::autosync::AutoState::Syncing {
                        "Sync · syncing…".to_string()
                    } else if self.sync_auto_pending > 0 {
                        format!("Sync · {} waiting", self.sync_auto_pending)
                    } else if self.sync_auto_state == crate::autosync::AutoState::PeerDown {
                        "Sync · peer offline".to_string()
                    } else {
                        "Sync".to_string()
                    };
                    if components::nav_row(ui, &pal, Icon::Sync, &sync_label, false).clicked() {
                        open_sync = true;
                    }
                });
            });

        // Vault switcher popup, anchored above the bottom-left row:
        // recent vaults (current marked), then open/create actions.
        if switcher_clicked {
            self.vault_menu_open = !self.vault_menu_open;
        }
        if self.vault_menu_open {
            if let Some(anchor) = switcher_rect {
                let mut close_menu = false;
                // Popup height estimate for anchoring above the row.
                let rows = recent_vaults.len().max(1) + 3;
                let est_h = rows as f32 * 40.0 + 24.0;
                let area = egui::Area::new(egui::Id::new("vault_switcher_menu"))
                    .order(egui::Order::Foreground)
                    .fixed_pos(egui::pos2(
                        anchor.left(),
                        (anchor.top() - est_h - 6.0).max(8.0),
                    ))
                    .show(ctx, |ui| {
                        egui::Frame::none()
                            .fill(pal.elevated)
                            .stroke(egui::Stroke::new(1.0, pal.border))
                            .rounding(10.0)
                            .inner_margin(egui::Margin::same(6.0))
                            .show(ui, |ui| {
                                ui.set_width(240.0);
                                if recent_vaults.is_empty() {
                                    ui.label(
                                        RichText::new("No vaults yet")
                                            .size(12.5)
                                            .color(pal.muted),
                                    );
                                }
                                for path in &recent_vaults {
                                    let name = std::path::Path::new(path)
                                        .file_name()
                                        .map(|n| n.to_string_lossy().into_owned())
                                        .unwrap_or_else(|| path.clone());
                                    let is_current =
                                        current_vault_root.as_deref() == Some(path.as_str());
                                    let (rect, resp) = ui.allocate_exact_size(
                                        egui::vec2(ui.available_width(), 38.0),
                                        egui::Sense::click(),
                                    );
                                    if is_current {
                                        ui.painter().rect_filled(rect, 6.0, pal.accent_bg);
                                    } else if resp.hovered() {
                                        ui.painter().rect_filled(rect, 6.0, pal.hover);
                                    }
                                    ui.painter().text(
                                        egui::pos2(rect.left() + 8.0, rect.top() + 5.0),
                                        Align2::LEFT_TOP,
                                        if is_current {
                                            format!("✓ {name}")
                                        } else {
                                            name
                                        },
                                        FontId::proportional(13.0),
                                        pal.text,
                                    );
                                    let short: String =
                                        path.chars().rev().take(38).collect::<String>()
                                            .chars().rev().collect();
                                    ui.painter().text(
                                        egui::pos2(rect.left() + 8.0, rect.top() + 22.0),
                                        Align2::LEFT_TOP,
                                        short,
                                        FontId::proportional(11.0),
                                        pal.muted,
                                    );
                                    if resp.clicked() && !is_current {
                                        it.switch_vault = Some(path.clone());
                                        close_menu = true;
                                    }
                                }
                                ui.separator();
                                let item = |ui: &mut egui::Ui,
                                            icon: Icon,
                                            label: &str|
                                 -> bool {
                                    components::nav_row(ui, &pal, icon, label, false)
                                        .clicked()
                                };
                                if item(ui, Icon::Search, "Open other vault…") {
                                    it.vault_open_picker = true;
                                    close_menu = true;
                                }
                                if item(ui, Icon::Home, "Create Career OS vault") {
                                    it.vault_create_career = true;
                                    close_menu = true;
                                }
                            });
                    });
                let pressed_outside = ctx.input(|i| {
                    i.pointer.any_pressed()
                        && i.pointer
                            .interact_pos()
                            .is_some_and(|pos| {
                                !area.response.rect.contains(pos)
                                    && !anchor.contains(pos)
                            })
                });
                if close_menu
                    || pressed_outside
                    || ctx.input(|i| i.key_pressed(egui::Key::Escape))
                {
                    self.vault_menu_open = false;
                }
            } else {
                self.vault_menu_open = false;
            }
        }

        // ---- apply intents ----
        if open_settings {
            self.settings_open = true;
        }
        if it.new_note {
            self.new_note();
        }
        if it.open_search {
            self.open_search();
        }
        if it.toggle_help {
            self.help_open = !self.help_open;
        }
        if let Some(path) = it.switch_vault {
            self.switch_vault(&path);
        }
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
        if cycle_theme {
            let next = match self.appearance {
                Appearance::Light => Appearance::Dark,
                Appearance::Dark => Appearance::Glass,
                Appearance::Glass => Appearance::Light,
            };
            self.set_appearance(next);
        }
        if let Some(a) = pick_appearance {
            self.set_appearance(a);
        }
        if open_sync {
            self.sync_open = true;
            self.refresh_sync_lists();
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
        // ---- vault intents ----
        if it.vault_open_picker {
            self.open_vault_picker();
        }
        if it.vault_create_career {
            self.create_career_os_vault();
        }
        if it.vault_refresh {
            self.rescan_vault();
        }
        if it.vault_import {
            self.vault_import_pages();
        }
        if let Some(folder) = it.vault_new_note {
            self.vault_new_note(&folder);
        }
        if let Some(parent) = it.vault_new_folder {
            self.vault_new_folder(&parent);
        }
        if let Some(rel) = it.vault_toggle {
            if !self.vault_collapsed.remove(&rel) {
                self.vault_collapsed.insert(rel);
            }
        }
        if let Some(rel) = it.vault_start_rename {
            let stem = rel
                .rsplit('/')
                .next()
                .unwrap_or(&rel)
                .trim_end_matches(".md")
                .to_string();
            self.vault_renaming = Some((rel, stem));
        } else if it.vault_commit_rename {
            self.vault_renaming = vault_rename_buf;
            self.vault_commit_rename();
        } else if vault_rename_buf != self.vault_renaming {
            self.vault_renaming = vault_rename_buf;
        }
        if let Some(rel) = it.vault_delete {
            self.vault_delete(&rel);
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
                        .button(RichText::new("Delete").color(theme::DANGER))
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
        let pal = self.pal();
        let mut go: Option<TabView> = None;
        let mut create = false;
        egui::SidePanel::left("left_rail")
            .exact_width(48.0)
            .resizable(false)
            .frame(egui::Frame::none().fill(pal.sidebar))
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(8.0);
                    if components::icon_button(ui, &pal, Icon::PanelLeft, "Open sidebar (Ctrl+B)").clicked() {
                        self.left_open = true;
                        self.layout_dirty = true;
                    }
                    ui.separator();
                    if components::icon_button_active(
                        ui,
                        &pal,
                        Icon::Home,
                        "Home (Ctrl+H)",
                        self.active_view() == TabView::Home,
                    )
                    .clicked()
                    {
                        go = Some(TabView::Home);
                    }
                    if components::icon_button(ui, &pal, Icon::Search, "Search (Ctrl+K)").clicked() {
                        self.open_search();
                    }
                    if components::icon_button(ui, &pal, Icon::Plus, "New note (Ctrl+N)").clicked() {
                        create = true;
                    }
                    // Today / Calendar / Tasks / Board: right panel icons.
                    if components::icon_button(ui, &pal, Icon::Sync, "Sync").clicked() {
                        self.sync_open = true;
                        self.refresh_sync_lists();
                    }
                    if components::icon_button(ui, &pal, Icon::Gear, "Settings").clicked() {
                        self.settings_open = true;
                    }
                });
            });
        if create {
            if self.vault.is_some() {
                self.vault_new_note("");
            } else {
                self.create_page_and_open("Untitled");
            }
        }
        if let Some(view) = go {
            self.open_view(view);
        }
    }
}
