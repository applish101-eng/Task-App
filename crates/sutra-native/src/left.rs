//! Left sidebar: icon row, the vault .md tree (folders carry the only
//! dropdown chevrons; 32 px plain-text rows), Pinned pages, and the
//! bottom vault switcher with status dot + Settings gear. Sync and
//! help live inside Settings. Styled through theme/components/icons.

use eframe::egui::{self, Align2, FontId, Rect, RichText};

use crate::app::{paint_status_mark, SutraApp, TabView};
use crate::components;
use crate::icons::{self, Icon};
use crate::theme::Appearance;

#[derive(Default)]
struct Intents {
    go: Option<TabView>,
    restore: Option<String>,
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
}

/// Plain text sidebar row (Obsidian-style): no icon, 32 px, text aligned
/// with tree names. Used for Pinned pages.
fn plain_text_row(
    ui: &mut egui::Ui,
    pal: &crate::theme::Palette,
    label: &str,
    active: bool,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), crate::tokens::ROW_H),
        egui::Sense::click(),
    );
    if active {
        ui.painter()
            .rect_filled(rect, crate::tokens::RADIUS_CONTROL, pal.accent_bg);
    } else {
        let t = crate::motion::hover_t(ui, resp.id, resp.hovered());
        if t > 0.0 {
            ui.painter().rect_filled(
                rect,
                crate::tokens::RADIUS_CONTROL,
                crate::motion::lerp(egui::Color32::TRANSPARENT, pal.hover, t),
            );
        }
    }
    ui.painter().text(
        egui::pos2(rect.left() + crate::tokens::S8, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        crate::tokens::TYPE_UI.font_id(),
        if active || resp.hovered() {
            pal.text
        } else {
            pal.secondary
        },
    );
    resp
}

/// True when a folder contains a note anywhere below it.
fn has_note_descendant(entries: &[crate::vault::VaultEntry]) -> bool {
    entries.iter().any(|e| match e {
        crate::vault::VaultEntry::Note { .. } => true,
        crate::vault::VaultEntry::Folder { children, .. } => {
            has_note_descendant(children)
        }
    })
}

/// Render vault tree entries recursively (32 px rows, indent per level;
/// only folders carry a dropdown chevron).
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
            egui::vec2(ui.available_width(), crate::tokens::ROW_H),
            egui::Sense::click(),
        );
        if is_open {
            ui.painter()
                .rect_filled(rect, crate::tokens::RADIUS_CONTROL, pal.accent_bg);
        } else {
            let t = crate::motion::hover_t(ui, resp.id, resp.hovered());
            if t > 0.0 {
                ui.painter().rect_filled(
                    rect,
                    crate::tokens::RADIUS_CONTROL,
                    crate::motion::lerp(egui::Color32::TRANSPARENT, pal.hover, t),
                );
            }
        }
        // Obsidian-style rows: no file/folder icons, no indent
        // guides. Folder chevron sits LEFT of the folder name
        // (> collapsed, v expanded, muted) with an 8 px gap
        // before the name; file text aligns with folder-name
        // text at the same depth.
        let text_x = rect.left() + 32.0 + depth as f32 * 16.0;
        // Empty folders (no notes below) get a dimmed,
        // non-clickable chevron (Round 3 §2.7): clicking the
        // chevron does nothing. The folder name itself still
        // toggles, so subfolders stay reachable, and the
        // context menu still offers "New note inside".
        let folder_empty =
            is_folder && children.is_some_and(|c| !has_note_descendant(c));
        let chev_hit = Rect::from_min_size(
            egui::pos2(
                text_x - icons::ICON_SM - crate::tokens::S2
                    - (crate::tokens::HIT_MIN - icons::ICON_SM) / 2.0,
                rect.top(),
            ),
            egui::vec2(crate::tokens::HIT_MIN, crate::tokens::ROW_H),
        );
        if is_folder {
            let chev_rect = Rect::from_min_size(
                egui::pos2(
                    text_x - icons::ICON_SM - 8.0,
                    rect.center().y - icons::ICON_SM / 2.0,
                ),
                egui::vec2(icons::ICON_SM, icons::ICON_SM),
            );
            let chev_color = if folder_empty {
                pal.muted.gamma_multiply(0.4)
            } else if resp.hovered() {
                pal.secondary
            } else {
                pal.muted
            };
            icons::chevron(ui.painter(), chev_rect, chev_color, !is_collapsed);
        }
        let is_renaming = matches!(rename_buf, Some((rid, _)) if rid == &rel);
        if is_renaming {
            if let Some((_, buf)) = rename_buf.as_mut() {
                let edit_rect = Rect::from_min_size(
                    egui::pos2(text_x, rect.top()),
                    egui::vec2(
                        (rect.right() - text_x - 2.0).max(40.0),
                        crate::tokens::ROW_H,
                    ),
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
                    let on_dead_chevron = folder_empty
                        && resp
                            .interact_pointer_pos()
                            .is_some_and(|pos| chev_hit.contains(pos));
                    if !on_dead_chevron {
                        it.vault_toggle = Some(rel.clone());
                    }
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
        if is_folder {
            if let Some(children) = children {
                // Folders glide open/closed (200ms); the body
                // keeps rendering, clipped, until fully shut.
                crate::motion::collapsible(
                    ui,
                    egui::Id::new(("vault_folder", &rel)),
                    !is_collapsed,
                    |ui| {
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
                    },
                );
            }
        }
    }
}


/// Part B: small clay dot on the Settings gear when a newer
/// version is known. Colour plus position (skill §6: never
/// colour alone — the tooltip names it too).
fn paint_update_dot(ui: &egui::Ui, pal: &crate::theme::Palette, gear_rect: egui::Rect) {
    let centre = egui::pos2(gear_rect.right() - 6.0, gear_rect.top() + 6.0);
    ui.painter().circle_filled(centre, 4.0, pal.accent);
    ui.painter()
        .circle_stroke(centre, 4.0, egui::Stroke::new(1.5_f32, pal.sidebar));
}

impl SutraApp {
    pub fn show_left(&mut self, ctx: &egui::Context, shown_width: f32) {
        // Whether the sidebar shows at all is decided in main.rs
        // (effective_panels: centre minimum, right collapses
        // first). Width comes from the saved preference and the
        // divider drag in app.rs — exact_width, not egui's own
        // panel resize, so drag-to-collapse and the centre cap
        // behave exactly as specified.
        let pal = self.pal();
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
        let mut vault_rename_buf: Option<(String, String)> = self.vault_renaming.clone();
        let vault_tree = self.vault_tree.clone();
        let vault_collapsed = self.vault_collapsed.clone();
        let vault_name = self.vault.as_ref().map(|v| v.display_name());
        let vault_missing = self.vault_missing.clone();

        let mut it = Intents::default();
        let mut toggle_left = false;
        let mut cycle_theme = false;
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
            .resizable(false)
            // Displayed width: glides between rail and saved
            // width on open/close (main.rs), exact otherwise.
            .exact_width(shown_width)
            .frame(
                egui::Frame::none()
                    .fill(pal.sidebar)
                    .inner_margin(egui::Margin::symmetric(12.0, 8.0)),
            )
            .show(ctx, |ui| {
                ui.add_space(4.0);
                let active = self.active_view();
                // Top icon row only (Obsidian-style): Home / Search /
                // New note left, appearance + collapse right. Words
                // live in tooltips. Vault name is bottom-left now.
                // Five 32px icon buttons need 160px + gaps; at
                // the narrowest sidebar the appearance shortcut
                // (also in Settings) steps aside instead of
                // clipping the collapse button.
                let show_appearance = ui.available_width() >= 176.0;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = crate::tokens::S1;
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
                        if components::icon_button(ui, &pal, Icon::PanelLeft, "Collapse sidebar (Ctrl+Shift+B)").clicked() {
                            toggle_left = true;
                        }
                        let theme_icon = match self.appearance {
                            Appearance::Light => Icon::Sun,
                            Appearance::Dark => Icon::Moon,
                            Appearance::Glass => Icon::Glass,
                        };
                        let theme_resp = if show_appearance {
                            Some(components::icon_button(
                                ui,
                                &pal,
                                theme_icon,
                                &format!("Appearance: {} — click to switch, right-click for options", self.appearance.name()),
                            ))
                        } else {
                            None
                        };
                        if theme_resp.as_ref().is_some_and(|r| r.clicked()) {
                            cycle_theme = true;
                        }
                        if let Some(theme_resp) = &theme_resp {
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
                        }
                    });
                });
                ui.add_space(16.0);

                // Reserve room for the bottom vault switcher row
                // (sync/help/status text live in Settings now).
                let list_height = if archived_pages.is_empty() {
                    (ui.available_height() - 52.0).max(80.0)
                } else {
                    (ui.available_height() - 86.0).max(80.0)
                };
                egui::ScrollArea::vertical()
                    .max_height(list_height)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        // Tree rhythm is exact: 32 px rows with NO
                        // item_spacing gap between folder/file rows.
                        // Section gaps below are explicit add_space.
                        ui.spacing_mut().item_spacing.y = 0.0;
                        // ---- Vault: plain .md files, the record for notes ----
                        ui.horizontal(|ui| {
                            components::section_label(ui, &pal, "Vault");
                            if vault_name.is_some() {
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.spacing_mut().item_spacing.x = 4.0;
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
                        ui.add_space(8.0);
                        match &vault_name {
                            None => {
                                if let Some(path) = &vault_missing {
                                    ui.label(
                                        RichText::new(format!(
                                            "Vault folder missing:\n{path}\nUse the vault switcher below to open or create a vault."
                                        ))
                                        .size(12.0)
                                        .color(pal.error),
                                    );
                                } else {
                                    ui.label(
                                        RichText::new(
                                            "Notes as plain .md files you own. Use the vault switcher below to open or create a vault.",
                                        )
                                        .size(12.0)
                                        .color(pal.muted),
                                    );
                                }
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
                        ui.add_space(20.0);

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
                            ui.add_space(20.0);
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
                                if components::ghost_button(ui, &pal, "Restore").clicked() {
                                    it.restore = Some(id.clone());
                                }
                            });
                        }
                    });
                }

                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    // Vault switcher row (Obsidian bottom-left):
                    // [<>] Vault name [status dot] ........ [gear]
                    // Sync + help live in Settings; status is the dot.
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        let switch_resp = components::icon_button(
                            ui,
                            &pal,
                            Icon::Switch,
                            "Switch vault",
                        );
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
                        }
                        // The trigger is icon + name as one rect,
                        // full row height: hover opens the popup,
                        // click pins it (Final Phase 2).
                        switcher_rect = Some(
                            switch_resp
                                .rect
                                .union(name_resp.rect)
                                .expand2(egui::vec2(0.0, 2.0)),
                        );
                        // Status dot: green saved/synced, orange
                        // unsynced/pending, red not connected/error.
                        let (shape, dot_color, dot_tip) = self.status_dot();
                        let (dot_rect, dot_resp) = ui.allocate_exact_size(
                            egui::vec2(16.0, 16.0),
                            egui::Sense::hover(),
                        );
                        // Shape as well as colour (skill §6):
                        // circle ok, ring pending, triangle error.
                        paint_status_mark(ui.painter(), dot_rect, shape, dot_color);
                        dot_resp.on_hover_text(dot_tip);
                        ui.with_layout(
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                let gear = components::icon_button(
                                    ui,
                                    &pal,
                                    Icon::Gear,
                                    if self.update.dot() {
                                        "Settings — update available"
                                    } else {
                                        "Settings"
                                    },
                                );
                                if self.update.dot() {
                                    paint_update_dot(ui, &pal, gear.rect);
                                }
                                if gear.clicked() {
                                    open_settings = true;
                                }
                            },
                        );
                    });
                });
            });

        // Vault switcher popup (Final Phase 2): directly above
        // the trigger, 4px gap, left edges aligned — anchored
        // by its bottom-left pivot, so its real height decides
        // where the top lands (the old height estimate floated
        // it far above the button). Trigger + gap + popover are
        // one hover area with a ~300ms close delay; clicking
        // the trigger pins it; Esc/outside click closes it.
        let now = ctx.input(|i| i.time);
        self.vault_popup.tick(now);
        if let Some(trigger) = switcher_rect {
            let pointer = ctx.pointer_latest_pos();
            if pointer.is_some_and(|pos| trigger.contains(pos)) {
                self.vault_popup.trigger_hovered();
            } else {
                self.vault_popup.trigger_left();
            }
            if switcher_clicked {
                self.vault_popup.toggle_pin();
            }
            if self.vault_popup.open {
                let mut close_menu = false;
                // Fade and small rise (150ms).
                let (fade, rise) =
                    crate::motion::popup_t(ctx, egui::Id::new("vault_switcher_menu"));
                let area = egui::Area::new(egui::Id::new("vault_switcher_menu"))
                    .order(egui::Order::Foreground)
                    .pivot(Align2::LEFT_BOTTOM)
                    .fixed_pos(egui::pos2(
                        trigger.left(),
                        trigger.top() - crate::tokens::POPUP_GAP + rise,
                    ))
                    .show(ctx, |ui| {
                        ui.set_opacity(fade);
                        egui::Frame::none()
                            .fill(pal.elevated)
                            .stroke(egui::Stroke::new(1.0, pal.border))
                            .rounding(crate::tokens::RADIUS_CARD)
                            .shadow(egui::epaint::Shadow {
                                offset: egui::vec2(0.0, 6.0),
                                blur: 18.0,
                                spread: 0.0,
                                color: egui::Color32::from_black_alpha(90),
                            })
                            .inner_margin(egui::Margin::same(crate::tokens::S2))
                            .show(ui, |ui| {
                                ui.set_width(240.0);
                                ui.spacing_mut().item_spacing.y = 0.0;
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
                                        egui::vec2(ui.available_width(), 40.0),
                                        egui::Sense::click(),
                                    );
                                    if is_current {
                                        ui.painter().rect_filled(
                                            rect,
                                            crate::tokens::RADIUS_CONTROL,
                                            pal.accent_bg,
                                        );
                                    } else {
                                        let t = crate::motion::hover_t(
                                            ui,
                                            resp.id,
                                            resp.hovered(),
                                        );
                                        if t > 0.0 {
                                            ui.painter().rect_filled(
                                                rect,
                                                crate::tokens::RADIUS_CONTROL,
                                                crate::motion::lerp(
                                                    egui::Color32::TRANSPARENT,
                                                    pal.hover,
                                                    t,
                                                ),
                                            );
                                        }
                                    }
                                    ui.painter().text(
                                        egui::pos2(rect.left() + 8.0, rect.top() + 4.0),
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
                                        egui::pos2(rect.left() + 8.0, rect.top() + 24.0),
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
                                ui.add_space(crate::tokens::S1);
                                ui.separator();
                                ui.add_space(crate::tokens::S1);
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
                // One hover area: trigger, the gap between, and
                // the popover (their bounding union).
                let zone = trigger.union(area.response.rect);
                if pointer.is_some_and(|pos| zone.contains(pos)) {
                    self.vault_popup.pointer_inside();
                } else if self.vault_popup.pointer_outside(now) {
                    ctx.request_repaint_after_secs(
                        crate::tokens::POPUP_CLOSE_DELAY_SECS as f32,
                    );
                }
                let pressed_outside = ctx.input(|i| {
                    i.pointer.any_pressed()
                        && i.pointer.interact_pos().is_some_and(|pos| {
                            !area.response.rect.contains(pos) && !trigger.contains(pos)
                        })
                });
                if close_menu
                    || pressed_outside
                    || ctx.input(|i| i.key_pressed(egui::Key::Escape))
                {
                    self.vault_popup.close();
                }
            }
        } else {
            self.vault_popup.close();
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
        if let Some(path) = it.switch_vault {
            self.switch_vault(&path);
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
        if let Some(id) = it.restore {
            self.restore_page(&id);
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
                    if components::icon_button(ui, &pal, Icon::PanelLeft, "Open sidebar (Ctrl+Shift+B)").clicked() {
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
                    // Today / Calendar / Tasks / Board: right panel
                    // icons. Sync + help live in Settings.
                    let gear = components::icon_button(
                        ui,
                        &pal,
                        Icon::Gear,
                        if self.update.dot() {
                            "Settings — update available"
                        } else {
                            "Settings"
                        },
                    );
                    if self.update.dot() {
                        paint_update_dot(ui, &pal, gear.rect);
                    }
                    if gear.clicked() {
                        self.settings_open = true;
                    }
                });
            });
        if create {
            self.new_note();
        }
        if let Some(view) = go {
            self.open_view(view);
        }
    }
}

#[cfg(test)]
mod empty_folder_tests {
    use super::has_note_descendant;
    use crate::vault::VaultEntry;

    fn folder(children: Vec<VaultEntry>) -> VaultEntry {
        VaultEntry::Folder {
            name: "F".into(),
            rel_path: "F".into(),
            children,
        }
    }
    fn note() -> VaultEntry {
        VaultEntry::Note {
            name: "N".into(),
            rel_path: "F/N.md".into(),
        }
    }

    #[test]
    fn empty_means_no_note_anywhere_below() {
        // The dimmed, non-clickable chevron set (Round 3 §2.7).
        assert!(!has_note_descendant(&[]));
        assert!(!has_note_descendant(&[folder(vec![])]));
        assert!(!has_note_descendant(&[folder(vec![folder(vec![])])]));
        assert!(has_note_descendant(&[note()]));
        assert!(has_note_descendant(&[folder(vec![folder(vec![note()])])]));
    }
}
