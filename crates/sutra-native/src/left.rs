//! Left sidebar (Sidebar Part 1): a Search field that opens
//! Ctrl+K, five icon+name destinations (Home, To Do, Kanban,
//! Calendar, All notes), then Pinned (hidden when empty) and
//! Recent (last 8 notes, pinned ones not repeated) — only
//! those two groups scroll. No boxes around sections; rows
//! are 28px with 12px between groups and one left edge for
//! icons and text. Fixed at the bottom: vault name, status
//! dot, Settings, collapse; the vault switcher opens above
//! that row. The folder widgets and the top icon row are
//! gone (folder management moves to the All notes page in
//! Part 2; note/folder data and `.lifeos/widgets.json` pin
//! state are untouched). The collapsed rail shows search
//! plus the same five destinations.

use eframe::egui::{self, Align2, FontId, Rect, RichText};

use crate::app::{paint_status_mark, SutraApp, TabView};
use crate::components;
use crate::icons::{self, Icon};
use crate::tokens;

#[derive(Default)]
struct Intents {
    go: Option<TabView>,
    open_search: bool,
    new_note: bool,
    // Vault switcher
    switch_vault: Option<String>,
    vault_open_picker: bool,
    vault_create_career: bool,
    vault_new_folder: bool,
    vault_import: bool,
    vault_refresh: bool,
    // Note rows
    pin_toggle: Option<String>,
    start_rename: Option<String>,
    commit_rename: bool,
    cancel_rename: bool,
    move_entry: Option<(String, String)>, // (rel, dest folder)
    delete_confirm: Option<String>,
    change_icon: Option<crate::app::IconTarget>,
    // Part 6
    duplicate: Option<String>,
    export: Option<String>,
    local_graph: Option<String>,
    pin_move: Option<(String, i32)>,
    remove_recent: Option<String>,
    clear_recent: bool,
}

fn stem_of(rel: &str) -> String {
    rel.rsplit('/')
        .next()
        .unwrap_or(rel)
        .trim_end_matches(".md")
        .to_string()
}

/// Every note rel in the tree, plus every folder rel (the
/// Move picker), in tree order.
fn collect_notes_folders(
    entries: &[crate::vault::VaultEntry],
    notes: &mut std::collections::HashSet<String>,
    folders: &mut Vec<String>,
) {
    for e in entries {
        match e {
            crate::vault::VaultEntry::Folder { rel_path, children, .. } => {
                folders.push(rel_path.clone());
                collect_notes_folders(children, notes, folders);
            }
            crate::vault::VaultEntry::Note { rel_path, .. } => {
                notes.insert(rel_path.clone());
            }
        }
    }
}

/// Pinned notes that still exist, in pin order. Pinned
/// folders/pages from the widget era stay in the saved state
/// but no longer list here (Part 1 is notes only).
fn pinned_notes(
    pinned: &[String],
    exists: &std::collections::HashSet<String>,
) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for rel in pinned {
        if exists.contains(rel) && !out.contains(rel) {
            out.push(rel.clone());
        }
    }
    out
}

/// Recent: the last 8 opened notes, skipping pinned ones so
/// nothing repeats, stale entries and duplicates dropped.
fn recent_notes(
    recents: &[String],
    pinned: &[String],
    exists: &std::collections::HashSet<String>,
) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for entry in recents {
        if out.len() >= 8 {
            break;
        }
        let Some(rel) = entry.strip_prefix("note:") else {
            continue;
        };
        if !exists.contains(rel)
            || pinned.iter().any(|p| p == rel)
            || out.iter().any(|r| r == rel)
        {
            continue;
        }
        out.push(rel.to_string());
    }
    out
}

/// Section label: 11px meta text on the icon edge, no box,
/// one compact row tall.
fn section_label(ui: &mut egui::Ui, pal: &crate::theme::Palette, label: &str) {
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), tokens::ROW_H),
        egui::Sense::hover(),
    );
    ui.painter().text(
        egui::pos2(rect.left() + tokens::S2, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        tokens::TYPE_CAPTION.font_id(),
        pal.muted,
    );
}

/// One 28px row: icon on the shared left edge (S2), text at
/// S8. Active = warm fill + cream text + clay bar at the
/// left edge (shape, not colour alone).
fn row_shell(
    ui: &mut egui::Ui,
    pal: &crate::theme::Palette,
    active: bool,
) -> (Rect, egui::Response) {
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), tokens::ROW_H),
        egui::Sense::click(),
    );
    if active {
        ui.painter()
            .rect_filled(rect, tokens::RADIUS_CONTROL, pal.accent_bg);
        let bar = Rect::from_min_size(
            egui::pos2(rect.left() + 2.0, rect.center().y - 8.0),
            egui::vec2(2.0, 16.0),
        );
        ui.painter().rect_filled(bar, 1.0, pal.accent);
    } else {
        // Pointer anywhere on the row, not only the text:
        // resp.hovered() loses to the ⋮/tooltip widgets
        // registered over the row (2026-12-31 fix round).
        let t = crate::motion::hover_t(
            ui,
            resp.id,
            ui.rect_contains_pointer(rect),
        );
        if t > 0.0 {
            ui.painter().rect_filled(
                rect,
                tokens::RADIUS_CONTROL,
                crate::motion::lerp(egui::Color32::TRANSPARENT, pal.hover, t),
            );
        }
    }
    if ui.rect_contains_pointer(rect) {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    (rect, resp)
}

fn row_icon_rect(rect: Rect) -> Rect {
    Rect::from_min_size(
        egui::pos2(
            rect.left() + tokens::S2,
            rect.center().y - icons::ICON_MD / 2.0,
        ),
        egui::vec2(icons::ICON_MD, icons::ICON_MD),
    )
}

/// Row text at the shared text edge, truncated with a
/// tooltip when cut.
fn row_text(
    ui: &mut egui::Ui,
    pal: &crate::theme::Palette,
    rect: Rect,
    resp: &egui::Response,
    text: &str,
    active: bool,
) {
    let text_x = rect.left() + tokens::S8;
    let avail = (rect.right() - text_x - tokens::COMPACT_ICON_BTN - tokens::S1).max(20.0); // ⋮ slot reserved
    let color = if active || ui.rect_contains_pointer(rect) {
        pal.text
    } else {
        pal.secondary
    };
    let mut job = egui::text::LayoutJob::default();
    job.append(
        text,
        0.0,
        egui::TextFormat {
            font_id: tokens::TYPE_UI.font_id(),
            line_height: Some(tokens::TYPE_UI.line_height),
            color,
            ..Default::default()
        },
    );
    job.wrap.max_width = avail;
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = false;
    job.wrap.overflow_character = Some('…');
    let galley = ui.fonts(|f| f.layout_job(job));
    let natural_w = ui
        .fonts(|f| f.layout_no_wrap(text.to_string(), tokens::TYPE_UI.font_id(), color))
        .size()
        .x;
    ui.painter().galley(
        egui::pos2(text_x, rect.center().y - tokens::TYPE_UI.line_height / 2.0),
        galley,
        color,
    );
    if natural_w > avail {
        resp.clone().on_hover_text(text);
    }
}

#[allow(clippy::too_many_arguments)]
fn note_row(
    ui: &mut egui::Ui,
    pal: &crate::theme::Palette,
    rel: &str,
    active: bool,
    is_pinned: bool,
    folders: &[String],
    rename_buf: &mut Option<(String, String)>,
    rename_focus: &mut bool,
    snap: &crate::noteui::IconSnapshot,
    meta_wanted: &mut std::collections::HashSet<String>,
    image_wanted: &mut std::collections::HashSet<(String, u32, u32)>,
    it: &mut Intents,
) {
    let (rect, resp) = row_shell(ui, pal, active);
    meta_wanted.insert(rel.to_string());
    crate::noteui::paint_icon_snapshot(
        ui,
        row_icon_rect(rect),
        snap.note_icons.get(rel).map(|v| v.as_str()),
        Some(rel),
        snap,
        Icon::Page,
        if active { pal.text } else { pal.secondary },
        image_wanted,
    );
    let renaming = matches!(rename_buf.as_ref(), Some((rid, _)) if rid == rel);
    if renaming {
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            it.cancel_rename = true;
            return;
        }
        if let Some((_, buf)) = rename_buf.as_mut() {
            let edit_rect = Rect::from_min_max(
                egui::pos2(rect.left() + tokens::S8 - tokens::S1, rect.top() + 2.0),
                egui::pos2(rect.right() - tokens::S1, rect.bottom() - 2.0),
            );
            let edit = ui.put(
                edit_rect,
                egui::TextEdit::singleline(buf).desired_width(edit_rect.width()),
            );
            if *rename_focus {
                edit.request_focus();
                *rename_focus = false;
            }
            if edit.lost_focus() {
                it.commit_rename = true;
            }
        }
        return;
    }
    row_text(ui, pal, rect, &resp, &stem_of(rel), active);
    if resp.clicked()
        && !resp
            .interact_pointer_pos()
            .is_some_and(|pos| pos.x >= rect.right() - tokens::COMPACT_ICON_BTN)
    {
        it.go = Some(TabView::Note(rel.to_string()));
    }
    let rel_owned = rel.to_string();
    let folders_owned: Vec<String> = folders.to_vec();
    resp.context_menu(|ui| {
        note_menu_items(ui, pal, &rel_owned, is_pinned, &folders_owned, it);
    });
    // Row ⋮ (Pass 2): reserved slot, glyph on hover
    // anywhere on the row area / active. QA hook
    // SUTRA_QA_ROW_HOVER=1 forces the glyph for screenshots.
    let menu_rect = Rect::from_min_size(
        egui::pos2(rect.right() - tokens::COMPACT_ICON_BTN, rect.top()),
        egui::vec2(tokens::COMPACT_ICON_BTN, tokens::COMPACT_ICON_BTN),
    );
    components::more_menu_button_at(
        ui,
        pal,
        menu_rect,
        ("sidebar_note", rel),
        "Note actions",
        active
            || ui.rect_contains_pointer(rect)
            || std::env::var("SUTRA_QA_ROW_HOVER").as_deref() == Ok("1"),
        |ui, pal| note_menu_items(ui, pal, &rel_owned, is_pinned, &folders_owned, it),
    );
}

/// Sidebar note menu items, shared by right-click and the
/// row ⋮ (Pass 2): grouped, destructive last.
#[allow(clippy::too_many_arguments)]
fn note_menu_items(
    ui: &mut egui::Ui,
    pal: &crate::theme::Palette,
    rel_owned: &str,
    is_pinned: bool,
    folders_owned: &[String],
    it: &mut Intents,
) {

// Grouped (Polish Part 3): open/pin; edit/move/
// duplicate; destructive last in warning colour.
if components::menu_item(ui, pal, Icon::Page, "Open").clicked() {
    it.go = Some(TabView::Note(rel_owned.to_string()));
    ui.close_menu();
}
if components::menu_item(
    ui,
    pal,
    Icon::Pin,
    if is_pinned { "Unpin" } else { "Pin" },
)
.clicked()
{
    it.pin_toggle = Some(rel_owned.to_string());
    ui.close_menu();
}
components::menu_divider(ui, pal);
if components::menu_item(ui, pal, Icon::Pencil, "Rename").clicked() {
    it.start_rename = Some(rel_owned.to_string());
    ui.close_menu();
}
// Move = folder picker. vault_move refuses a name
// clash, so a move never overwrites.
let current_folder = rel_owned
    .rsplit_once('/')
    .map(|(d, _)| d.to_string())
    .unwrap_or_default();
components::submenu_item(ui, pal, Icon::Folder, "Move to…", |ui, pal| {
    egui::ScrollArea::vertical()
        .id_salt(("move_picker", &rel_owned))
        .max_height(320.0)
        .show(ui, |ui| {
            ui.with_layout(
                egui::Layout::top_down_justified(egui::Align::LEFT),
                |ui| {
                    let mut dests: Vec<(String, String)> =
                        vec![(String::new(), "Vault root".to_string())];
                    for f in folders_owned {
                        dests.push((f.clone(), f.clone()));
                    }
                    for (dest, label) in dests {
                        let here = dest == current_folder;
                        if components::check_menu_button(
                            ui,
                            pal,
                            Icon::Folder,
                            here,
                            &label,
                            !here,
                        )
                        .clicked()
                        {
                            it.move_entry =
                                Some((rel_owned.to_string(), dest));
                            ui.close_menu();
                        }
                    }
                },
            );
        });
});
if components::menu_item(ui, pal, Icon::CopyPlus, "Duplicate").clicked() {
    it.duplicate = Some(rel_owned.to_string());
    ui.close_menu();
}
if components::menu_item(ui, pal, Icon::Download, "Export a copy as .md")
    .clicked()
{
    it.export = Some(rel_owned.to_string());
    ui.close_menu();
}
if components::menu_item(ui, pal, Icon::Share, "Local graph").clicked() {
    it.local_graph = Some(rel_owned.to_string());
    ui.close_menu();
}
if components::menu_item(ui, pal, Icon::Sparkles, "Change icon").clicked() {
    it.change_icon =
        Some(crate::app::IconTarget::Note(rel_owned.to_string()));
    ui.close_menu();
}
if is_pinned {
    if components::menu_item(ui, pal, Icon::ArrowUp, "Move pin up").clicked() {
        it.pin_move = Some((rel_owned.to_string(), -1));
        ui.close_menu();
    }
    if components::menu_item(ui, pal, Icon::ArrowDown, "Move pin down")
        .clicked()
    {
        it.pin_move = Some((rel_owned.to_string(), 1));
        ui.close_menu();
    }
} else {
    if components::menu_item(ui, pal, Icon::EyeOff, "Remove from Recent")
        .clicked()
    {
        it.remove_recent = Some(rel_owned.to_string());
        ui.close_menu();
    }
    if components::menu_item(ui, pal, Icon::List, "Clear Recent").clicked() {
        it.clear_recent = true;
        ui.close_menu();
    }
}
components::menu_divider(ui, pal);
if components::menu_item_danger(ui, pal, Icon::Trash, "Delete…").clicked() {
    it.delete_confirm = Some(rel_owned.to_string());
    ui.close_menu();
}
}

fn paint_update_dot(ui: &egui::Ui, pal: &crate::theme::Palette, gear_rect: egui::Rect) {
    let centre = egui::pos2(gear_rect.right() - 6.0, gear_rect.top() + 6.0);
    // Halo disc in the sidebar tone behind the accent dot
    // (fill separation, no ring stroke).
    ui.painter().circle_filled(centre, 5.5, pal.sidebar);
    ui.painter().circle_filled(centre, 4.0, pal.accent);
}

/// The five destinations, in sidebar order.
const DESTINATIONS: [(Icon, &str, &str); 6] = [
    (Icon::Home, "Home", "Home (Ctrl+H)"),
    (Icon::Tasks, "To Do", "To Do"),
    (Icon::Board, "Kanban", "Kanban"),
    (Icon::Calendar, "Calendar", "Calendar"),
    (Icon::ListChecks, "All notes", "All notes"),
    (Icon::Share, "Graph", "Graph"),
];

fn destination_view(index: usize) -> TabView {
    match index {
        0 => TabView::Home,
        1 => TabView::Tasks,
        2 => TabView::Board,
        3 => TabView::Calendar,
        4 => TabView::AllNotes,
        _ => TabView::Graph,
    }
}

impl SutraApp {
    pub fn show_left(&mut self, ctx: &egui::Context, shown_width: f32) {
        // Width/collapse are decided in main.rs (smooth glide,
        // centre minimum); this only paints inside shown_width.
        let pal = self.pal();
        let vault_tree = self.vault_tree.clone();
        let vault_name = self.vault.as_ref().map(|v| {
            self.manage
                .vault_names
                .get(&v.root.display().to_string())
                .cloned()
                .unwrap_or_else(|| v.display_name())
        });
        let vault_missing = self.vault_missing.clone();
        let recents = self.recents.clone();
        let pinned_saved = self.widgets.pinned.clone();
        let mut rename_buf: Option<(String, String)> = self.vault_renaming.clone();
        let mut rename_focus = self.vault_rename_focus;
        let snap = self.icon_snapshot(ctx);
        let mut meta_wanted: std::collections::HashSet<String> =
            std::collections::HashSet::new();
        let mut image_wanted: std::collections::HashSet<(String, u32, u32)> =
            std::collections::HashSet::new();
        let mut it = Intents::default();
        let mut toggle_left = false;
        let mut toggle_middle = false;
        let mut open_settings = false;
        let mut switcher_rect: Option<Rect> = None;
        let mut switcher_clicked = false;
        let recent_vaults = self.recent_vaults.clone();
        let current_vault_root = self
            .vault
            .as_ref()
            .map(|v| v.root.display().to_string());

        let mut note_set = std::collections::HashSet::new();
        let mut folders: Vec<String> = Vec::new();
        collect_notes_folders(&vault_tree, &mut note_set, &mut folders);
        folders.sort_by_key(|f| f.to_lowercase());
        let pinned = pinned_notes(&pinned_saved, &note_set);
        let recent = recent_notes(&recents, &pinned_saved, &note_set);

        egui::SidePanel::left("left_panel")
            .resizable(false)
            .exact_width(shown_width)
            .frame(
                egui::Frame::none()
                    .fill(pal.sidebar)
                    // 8px bottom margin = the vault bar's
                    // bottom padding (Polish Part 4).
                    .inner_margin(egui::Margin::symmetric(tokens::S3, tokens::S2)),
            )
            .show(ctx, |ui| {
                // Mid-glide the content keeps its full saved
                // width and is clipped by the panel edge, so
                // titles are never squeezed/cut midway through
                // a fold (Part C item 1).
                let avail = ui.available_width();
                let layout_w = (self.left_width - 24.0).max(avail);
                if layout_w > avail + 0.5 {
                    let clip = ui.clip_rect();
                    ui.set_width(layout_w);
                    ui.set_clip_rect(clip);
                }
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.add_space(tokens::S1);
                let active = self.active_view();

                // ---- Search field (fixed) ----
                // Clicking or focusing it opens the Ctrl+K
                // search; it never takes typed text itself.
                // Search field + middle-column toggle
                // (overhaul Pass 1): the toggle slot is
                // always reserved, so opening the column
                // never shifts the sidebar.
                let search_row_w = ui.available_width();
                let (srect, sresp) = ui.allocate_exact_size(
                    egui::vec2(
                        search_row_w - tokens::ICON_BTN - tokens::S2,
                        tokens::CONTROL_H,
                    ),
                    egui::Sense::click(),
                );
                let middle_btn_rect = Rect::from_min_size(
                    egui::pos2(
                        srect.right() + tokens::S2,
                        srect.top(),
                    ),
                    egui::vec2(tokens::ICON_BTN, tokens::ICON_BTN),
                );
                if sresp.has_focus() {
                    crate::components::paint_focus_glow(
                        ui.painter(),
                        srect,
                        tokens::RADIUS_CONTROL,
                        pal.accent,
                    );
                }
                ui.painter().rect_filled(
                    srect,
                    tokens::RADIUS_CONTROL,
                    if sresp.hovered() || sresp.has_focus() {
                        pal.hover
                    } else {
                        pal.well
                    },
                );
                icons::paint(
                    ui.painter(),
                    Icon::Search,
                    row_icon_rect(srect),
                    pal.muted,
                );
                ui.painter().text(
                    egui::pos2(srect.left() + tokens::S8, srect.center().y),
                    Align2::LEFT_CENTER,
                    "Search",
                    tokens::TYPE_UI.font_id(),
                    pal.muted,
                );
                ui.painter().text(
                    egui::pos2(srect.right() - tokens::S3, srect.center().y),
                    Align2::RIGHT_CENTER,
                    "Ctrl+K",
                    tokens::TYPE_CAPTION.font_id(),
                    pal.muted,
                );
                if sresp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                sresp.clone().on_hover_text("Search (Ctrl+K)");
                if sresp.clicked() || sresp.gained_focus() {
                    it.open_search = true;
                }
                ui.allocate_new_ui(
                    egui::UiBuilder::new().max_rect(middle_btn_rect),
                    |ui| {
                        if components::icon_button_active(
                            ui,
                            &pal,
                            Icon::List,
                            if self.middle_open {
                                "Close notes list (Ctrl+Shift+L)"
                            } else {
                                "Open notes list (Ctrl+Shift+L)"
                            },
                            self.middle_open,
                        )
                        .clicked()
                        {
                            toggle_middle = true;
                        }
                    },
                );

                // ---- Destinations (Part 6: order/hide/rename
                // in Settings → Manage; Home via Ctrl+H always) ----
                ui.add_space(tokens::S3);
                for nav_id in self.manage.nav_order_or_default() {
                    if self.manage.nav_hidden.contains(&nav_id) {
                        continue;
                    }
                    let i = crate::manage::NAV_IDS.iter().position(|n| n == &nav_id).unwrap_or(0);
                    let (icon, _label, tip) = &DESTINATIONS[i];
                    let label_owned = self.manage.nav_label(&nav_id);
                    let label = &label_owned;
                    let view = destination_view(i);
                    let is_active = active == view;
                    let (rect, resp) = row_shell(ui, &pal, is_active);
                    icons::paint(
                        ui.painter(),
                        *icon,
                        row_icon_rect(rect),
                        if is_active { pal.text } else { pal.secondary },
                    );
                    row_text(ui, &pal, rect, &resp, label, is_active);
                    resp.clone().on_hover_text(format!("{label} — {tip}"));
                    if resp.clicked() {
                        it.go = Some(view);
                    }
                }

                // ---- Pinned + Recent (the only scroll) ----
                ui.add_space(tokens::S3);
                // Reserve exactly the vault bar below: the
                // 1px gap slot + one 40px row (Polish Part 4).
                // The frame's 8px bottom margin pads under it.
                let scroll_height = (ui.available_height()
                    - tokens::VAULT_ROW_H
                    - 1.0)
                    .max(64.0);
                let active_rel = match &active {
                    TabView::Note(rel) => Some(rel.clone()),
                    _ => None,
                };
                let scroll_out = egui::ScrollArea::vertical()
                    .id_salt("sidebar_pinned_recent")
                    .max_height(scroll_height)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        if vault_name.is_none() {
                            let msg = if let Some(path) = &vault_missing {
                                format!(
                                    "Vault folder missing:\n{path}\nUse the vault row below to open or create a vault."
                                )
                            } else {
                                "Notes as plain .md files you own. Use the vault row below to open or create a vault."
                                    .to_string()
                            };
                            ui.add(
                                egui::Label::new(
                                    RichText::new(msg)
                                        .size(tokens::TYPE_CAPTION.size)
                                        .color(if vault_missing.is_some() {
                                            pal.error
                                        } else {
                                            pal.muted
                                        }),
                                )
                                .wrap(),
                            );
                        }
                        if !pinned.is_empty() {
                            section_label(ui, &pal, "Pinned");
                            for rel in &pinned {
                                note_row(
                                    ui,
                                    &pal,
                                    rel,
                                    active_rel.as_deref() == Some(rel.as_str()),
                                    true,
                                    &folders,
                                    &mut rename_buf,
                                    &mut rename_focus,
                                    &snap,
                                    &mut meta_wanted,
                                    &mut image_wanted,
                                    &mut it,
                                );
                            }
                            ui.add_space(tokens::S3);
                        }
                        section_label(ui, &pal, "Recent");
                        if recent.is_empty() {
                            let (rect, _) = ui.allocate_exact_size(
                                egui::vec2(ui.available_width(), tokens::ROW_H),
                                egui::Sense::hover(),
                            );
                            ui.painter().text(
                                egui::pos2(
                                    rect.left() + tokens::S8,
                                    rect.center().y,
                                ),
                                Align2::LEFT_CENTER,
                                "Notes you open will show here.",
                                tokens::TYPE_CAPTION.font_id(),
                                pal.muted,
                            );
                        }
                        for rel in &recent {
                            note_row(
                                ui,
                                &pal,
                                rel,
                                active_rel.as_deref() == Some(rel.as_str()),
                                false,
                                &folders,
                                &mut rename_buf,
                                &mut rename_focus,
                                &snap,
                                &mut meta_wanted,
                                &mut image_wanted,
                                &mut it,
                            );
                        }
                        ui.add_space(tokens::S3);
                    });
                crate::components::scroll_fade_bottom(
                    ui,
                    pal.sidebar,
                    scroll_out.inner_rect,
                    scroll_out.content_size.y,
                    scroll_out.state.offset.y,
                );

                // ---- Fixed bottom vault bar (Polish Part 4):
                // a 1px reserved gap slot (was the hairline;
                // no line is painted now), then ONE row with
                // 8px padding and 28px icon buttons. ----
                // Reserved 1px slot where the hairline was:
                // geometry unchanged, nothing painted. The
                // vault row separates by its own tonal fill
                // below.
                let _ = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), 1.0),
                    egui::Sense::hover(),
                );
                let row_rect = Rect::from_min_size(
                    ui.cursor().min,
                    egui::vec2(ui.available_width(), tokens::VAULT_ROW_H),
                );
                let btn = tokens::SIDEBAR_ICON_BTN;
                // Settings, then collapse at the far right,
                // 8px padding inside the row on the right
                // (was flush) and a 4px gap between buttons.
                // Fixed rects: hover changes fill only.
                let collapse_rect = Rect::from_min_size(
                    egui::pos2(
                        row_rect.right() - tokens::VAULT_ROW_PAD - btn,
                        row_rect.center().y - btn / 2.0,
                    ),
                    egui::vec2(btn, btn),
                );
                let gear_rect = Rect::from_min_size(
                    egui::pos2(
                        collapse_rect.left() - tokens::S1 - btn,
                        collapse_rect.top(),
                    ),
                    egui::vec2(btn, btn),
                );
                let trigger_rect = Rect::from_min_max(
                    row_rect.min,
                    egui::pos2(gear_rect.left() - tokens::S1, row_rect.bottom()),
                );
                // Vault bar separates by a tonal fill one
                // step above the sidebar (no hairline).
                ui.painter().rect_filled(
                    row_rect,
                    tokens::RADIUS_CONTROL,
                    pal.faint,
                );
                let trigger_resp = ui.interact(
                    trigger_rect,
                    ui.id().with("vault_row_trigger"),
                    egui::Sense::click(),
                );
                let t = crate::motion::hover_t(
                    ui,
                    trigger_resp.id,
                    trigger_resp.hovered(),
                );
                if t > 0.0 {
                    ui.painter().rect_filled(
                        trigger_rect,
                        tokens::RADIUS_CONTROL,
                        crate::motion::lerp(
                            egui::Color32::TRANSPARENT,
                            pal.hover,
                            t,
                        ),
                    );
                }
                if trigger_resp.clicked() {
                    switcher_clicked = true;
                }
                switcher_rect = Some(trigger_rect);
                // 8px padding inside the row on the left too.
                let icon_cx = row_rect.left()
                    + tokens::VAULT_ROW_PAD
                    + icons::ICON_MD / 2.0;
                icons::paint(
                    ui.painter(),
                    Icon::Folder,
                    Rect::from_center_size(
                        egui::pos2(icon_cx, row_rect.center().y),
                        egui::vec2(icons::ICON_MD, icons::ICON_MD),
                    ),
                    pal.secondary,
                );
                let (shape, dot_color, dot_tip) = self.status_dot();
                let dot_cx =
                    trigger_rect.right() - tokens::S1 - icons::ICON_MD / 2.0;
                let name_x = row_rect.left()
                    + tokens::VAULT_ROW_PAD
                    + icons::ICON_MD
                    + tokens::S2;
                let name_avail =
                    (dot_cx - icons::ICON_MD / 2.0 - tokens::S1 - name_x)
                        .max(24.0);
                let name = vault_name.as_deref().unwrap_or("No vault");
                let mut job = egui::text::LayoutJob::default();
                job.append(
                    name,
                    0.0,
                    egui::TextFormat {
                        font_id: FontId::proportional(tokens::TYPE_UI.size),
                        line_height: Some(tokens::TYPE_UI.line_height),
                        color: pal.text,
                        ..Default::default()
                    },
                );
                job.wrap.max_width = name_avail;
                job.wrap.max_rows = 1;
                job.wrap.break_anywhere = false;
                let galley = ui.fonts(|f| f.layout_job(job));
                ui.painter().galley(
                    egui::pos2(
                        name_x,
                        row_rect.center().y - tokens::TYPE_UI.line_height / 2.0,
                    ),
                    galley,
                    pal.text,
                );
                let dot_rect = Rect::from_center_size(
                    egui::pos2(dot_cx, row_rect.center().y),
                    egui::vec2(icons::ICON_MD, icons::ICON_MD),
                );
                paint_status_mark(ui.painter(), dot_rect, shape, dot_color);
                ui.interact(
                    dot_rect,
                    ui.id().with("vault_status_dot"),
                    egui::Sense::hover(),
                )
                .on_hover_text(dot_tip);
                ui.allocate_new_ui(
                    egui::UiBuilder::new().max_rect(gear_rect),
                    |ui| {
                        let gear = components::icon_button_compact(
                            ui,
                            &pal,
                            Icon::Gear,
                            if self.update.dot() {
                                "Settings — update available"
                            } else {
                                "Settings"
                            },
                            false,
                        );
                        if self.update.dot() {
                            paint_update_dot(ui, &pal, gear.rect);
                        }
                        if gear.clicked() {
                            open_settings = true;
                        }
                    },
                );
                ui.allocate_new_ui(
                    egui::UiBuilder::new().max_rect(collapse_rect),
                    |ui| {
                        if components::icon_button_compact(
                            ui,
                            &pal,
                            Icon::PanelLeft,
                            "Collapse sidebar (Ctrl+Shift+B)",
                            false,
                        )
                        .clicked()
                        {
                            toggle_left = true;
                        }
                    },
                );
                ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), tokens::VAULT_ROW_H),
                    egui::Sense::hover(),
                );
            });

        // Vault switcher: directly ABOVE the bottom row, 4px
        // gap, left edges aligned; trigger + gap + popover
        // are one hover area (~300ms close), click pins it,
        // Esc / outside click closes.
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
                let (fade, rise) =
                    crate::motion::popup_t(ctx, egui::Id::new("vault_switcher_menu"));
                let area = egui::Area::new(egui::Id::new("vault_switcher_menu"))
                    .order(egui::Order::Foreground)
                    .pivot(Align2::LEFT_BOTTOM)
                    .fixed_pos(egui::pos2(
                        trigger.left(),
                        trigger.top() - tokens::POPUP_GAP + rise,
                    ))
                    .show(ctx, |ui| {
                        ui.set_opacity(fade);
                        crate::popup::popup_frame(ui, &pal, egui::Margin::same(tokens::S2), |ui, pal| {
                                ui.set_width(240.0);
                                ui.spacing_mut().item_spacing.y = 0.0;
                                if recent_vaults.is_empty() {
                                    ui.label(
                                        RichText::new("No vaults yet")
                                            .size(tokens::TYPE_CAPTION.size)
                                            .color(pal.muted),
                                    );
                                }
                                for path in &recent_vaults {
                                    let name = std::path::Path::new(path)
                                        .file_name()
                                        .map(|n| {
                                            n.to_string_lossy().into_owned()
                                        })
                                        .unwrap_or_else(|| path.clone());
                                    let is_current = current_vault_root
                                        .as_deref()
                                        == Some(path.as_str());
                                    let (rect, resp) = ui
                                        .allocate_exact_size(
                                            egui::vec2(
                                                ui.available_width(),
                                                40.0,
                                            ),
                                            egui::Sense::click(),
                                        );
                                    if is_current {
                                        ui.painter().rect_filled(
                                            rect,
                                            tokens::RADIUS_CONTROL,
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
                                                tokens::RADIUS_CONTROL,
                                                crate::motion::lerp(
                                                    egui::Color32::TRANSPARENT,
                                                    pal.hover,
                                                    t,
                                                ),
                                            );
                                        }
                                    }
                                    {
                                        icons::paint(
                                            ui.painter(),
                                            if is_current {
                                                Icon::Check
                                            } else {
                                                Icon::Folder
                                            },
                                            egui::Rect::from_min_size(
                                                egui::pos2(
                                                    rect.left() + tokens::S2,
                                                    rect.top() + tokens::S1 + 2.0,
                                                ),
                                                egui::vec2(
                                                    icons::ICON_SM,
                                                    icons::ICON_SM,
                                                ),
                                            ),
                                            if is_current {
                                                pal.accent
                                            } else {
                                                pal.secondary
                                            },
                                        );
                                    }
                                    ui.painter().text(
                                        egui::pos2(
                                            rect.left()
                                                + tokens::S2
                                                + icons::ICON_SM
                                                + tokens::S1,
                                            rect.top() + tokens::S1,
                                        ),
                                        Align2::LEFT_TOP,
                                        name,
                                        tokens::TYPE_UI.font_id(),
                                        pal.text,
                                    );
                                    let short: String = path
                                        .chars()
                                        .rev()
                                        .take(38)
                                        .collect::<String>()
                                        .chars()
                                        .rev()
                                        .collect();
                                    ui.painter().text(
                                        egui::pos2(
                                            rect.left()
                                                + tokens::S2
                                                + icons::ICON_SM
                                                + tokens::S1,
                                            rect.top() + tokens::S6,
                                        ),
                                        Align2::LEFT_TOP,
                                        short,
                                        FontId::proportional(11.0),
                                        pal.secondary,
                                    );
                                    if resp.clicked() && !is_current {
                                        it.switch_vault = Some(path.clone());
                                        close_menu = true;
                                    }
                                }
                                components::menu_divider(ui, pal);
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
                                if vault_name.is_some() {
                                    components::menu_divider(ui, pal);
                                    if item(ui, Icon::Plus, "New note") {
                                        it.new_note = true;
                                        close_menu = true;
                                    }
                                    if item(ui, Icon::FolderPlus, "New folder") {
                                        it.vault_new_folder = true;
                                        close_menu = true;
                                    }
                                    if item(ui, Icon::Import, "Import pages into vault") {
                                        it.vault_import = true;
                                        close_menu = true;
                                    }
                                    if item(ui, Icon::Sync, "Refresh vault tree") {
                                        it.vault_refresh = true;
                                        close_menu = true;
                                    }
                                }
                            });
                    });
                let zone = trigger.union(area.response.rect);
                if pointer.is_some_and(|pos| zone.contains(pos)) {
                    self.vault_popup.pointer_inside();
                } else if self.vault_popup.pointer_outside(now) {
                    ctx.request_repaint_after_secs(
                        tokens::POPUP_CLOSE_DELAY_SECS as f32,
                    );
                }
                let pressed_outside = ctx.input(|i| {
                    i.pointer.any_pressed()
                        && i.pointer.interact_pos().is_some_and(|pos| {
                            !area.response.rect.contains(pos)
                                && !trigger.contains(pos)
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

        // ---- delete confirmation (trash, never permanent) ----
        if let Some(rel) = self.sidebar_delete_confirm.clone() {
            let mut do_delete = false;
            let mut do_cancel =
                ctx.input(|i| i.key_pressed(egui::Key::Escape));
            let mut open = true;
            let (fade, rise) =
                crate::motion::popup_t(ctx, egui::Id::new("note_delete_confirm"));
            crate::popup::scrim(ctx, "note_delete_scrim", (115.0 * fade) as u8);
            egui::Window::new("")
                .id(egui::Id::new("note_delete_confirm"))
                .order(egui::Order::Foreground)
                .title_bar(false)
                .collapsible(false)
                .resizable(false)
                .anchor(Align2::CENTER_CENTER, egui::vec2(0.0, rise))
                .fixed_size(egui::vec2(420.0, 0.0))
                .frame(egui::Frame::none())
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.set_opacity(fade);
                    crate::popup::popup_frame(ui, &pal, egui::Margin::same(tokens::S6), |ui, pal| {
                    ui.label(
                        RichText::new("Delete this note?")
                            .size(tokens::TYPE_H3.size)
                            .strong()
                            .color(pal.text),
                    );
                    ui.add_space(tokens::S2);
                    ui.label(
                        RichText::new(format!(
                            "“{}” moves to the vault Trash (.trash/). \
                             Nothing is deleted for good.",
                            stem_of(&rel)
                        ))
                        .size(tokens::TYPE_UI.size)
                        .color(pal.secondary),
                    );
                    ui.add_space(tokens::S3);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = tokens::S2;
                        if components::secondary_button(ui, &pal, "Keep")
                            .clicked()
                        {
                            do_cancel = true;
                        }
                        ui.with_layout(
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                if components::danger_button(
                                    ui,
                                    &pal,
                                    "Move to Trash",
                                )
                                .clicked()
                                {
                                    do_delete = true;
                                }
                            },
                        );
                    });
                    });
                });
            if do_delete {
                self.sidebar_delete_confirm = None;
                self.vault_delete(&rel);
            } else if do_cancel || !open {
                self.sidebar_delete_confirm = None;
            }
        }

        // ---- apply intents ----
        self.vault_rename_focus = rename_focus;
        if open_settings {
            self.settings_open = true;
        }
        if it.open_search {
            self.open_search();
        }
        if it.new_note {
            self.new_note();
        }
        if let Some(path) = it.switch_vault {
            self.switch_vault(&path);
        }
        if toggle_left {
            self.left_open = false;
            self.layout_dirty = true;
        }
        if toggle_middle {
            self.toggle_middle();
        }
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
        if it.vault_new_folder {
            self.vault_new_folder("");
        }
        if let Some(rel) = it.start_rename {
            self.vault_renaming = Some((rel.clone(), stem_of(&rel)));
            self.vault_rename_focus = true;
        } else if it.cancel_rename {
            self.vault_renaming = None;
            self.vault_rename_focus = false;
        } else if it.commit_rename {
            self.vault_renaming = rename_buf;
            self.vault_commit_rename();
        } else if rename_buf != self.vault_renaming {
            self.vault_renaming = rename_buf;
        }
        if let Some((rel, dest)) = it.move_entry {
            self.vault_move(&rel, &dest);
        }
        if let Some(rel) = it.pin_toggle {
            self.toggle_pin_note(&rel);
        }
        if let Some(rel) = it.delete_confirm {
            self.sidebar_delete_confirm = Some(rel);
        }
        if let Some(rel) = it.duplicate {
            if let Some(vault) = &self.vault {
                match vault.duplicate_entry(&rel) {
                    Ok(copy) => {
                        self.rescan_vault();
                        self.status = format!("Duplicated to {copy}");
                        self.push_undo(crate::manage::UndoAction::TrashDuplicate {
                            rel: copy,
                            label: format!("Duplicated note “{rel}”"),
                        });
                    }
                    Err(e) => self.status = e,
                }
            }
        }
        if let Some(rel) = it.export {
            self.export_note_copy(&rel);
        }
        if let Some(rel) = it.local_graph {
            self.open_local_graph(&rel);
        }
        if let Some((rel, dir)) = it.pin_move {
            if let Some(pos) = self.widgets.pinned.iter().position(|p| p == &rel) {
                let target = pos as i32 + dir;
                if target >= 0 && (target as usize) < self.widgets.pinned.len() {
                    let before = self.widgets.pinned.clone();
                    self.widgets.pinned.swap(pos, target as usize);
                    self.widgets_dirty = true;
                    self.push_undo(crate::manage::UndoAction::RestorePinned {
                        pinned: before,
                        label: "Reordered pinned".into(),
                    });
                }
            }
        }
        if let Some(rel) = it.remove_recent {
            let before = self.recents.clone();
            self.recents.retain(|r| r != &format!("note:{rel}"));
            self.layout_dirty = true;
            self.push_undo(crate::manage::UndoAction::RestoreRecents {
                recents: before,
                label: "Removed from Recent".into(),
            });
        }
        if it.clear_recent {
            let before = self.recents.clone();
            self.recents.retain(|r| !r.starts_with("note:"));
            self.layout_dirty = true;
            self.push_undo(crate::manage::UndoAction::RestoreRecents {
                recents: before,
                label: "Cleared Recent".into(),
            });
        }
        self.note_meta_wanted.extend(meta_wanted);
        self.image_wanted.extend(image_wanted);
        if let Some(target) = it.change_icon {
            self.open_icon_picker(target);
        }
        self.save_widgets(false);
        if let Some(view) = it.go {
            self.open_view(view);
        }
    }

    pub fn show_left_rail(&mut self, ctx: &egui::Context) {
        let pal = self.pal();
        let mut go: Option<TabView> = None;
        let mut open_search = false;
        let mut open_settings = false;
        let mut expand = false;
        let mut toggle_middle = false;
        egui::SidePanel::left("left_rail")
            .exact_width(48.0)
            .resizable(false)
            .frame(egui::Frame::none().fill(pal.sidebar))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = tokens::S1;
                ui.vertical_centered(|ui| {
                    ui.add_space(tokens::S2);
                    if components::icon_button(
                        ui,
                        &pal,
                        Icon::PanelLeft,
                        "Open sidebar (Ctrl+Shift+B)",
                    )
                    .clicked()
                    {
                        expand = true;
                    }
                    ui.add_space(tokens::S2); // group gap, no rule
                    if components::icon_button(
                        ui,
                        &pal,
                        Icon::Search,
                        "Search (Ctrl+K)",
                    )
                    .clicked()
                    {
                        open_search = true;
                    }
                    if components::icon_button_active(
                        ui,
                        &pal,
                        Icon::List,
                        if self.middle_open {
                            "Close notes list (Ctrl+Shift+L)"
                        } else {
                            "Open notes list (Ctrl+Shift+L)"
                        },
                        self.middle_open,
                    )
                    .clicked()
                    {
                        toggle_middle = true;
                    }
                    // Same five destinations as the open
                    // sidebar, active state included.
                    for nav_id in self.manage.nav_order_or_default() {
                        if self.manage.nav_hidden.contains(&nav_id) {
                            continue;
                        }
                        let i = crate::manage::NAV_IDS.iter().position(|n| n == &nav_id).unwrap_or(0);
                        let (icon, _label, tip) = &DESTINATIONS[i];
                        let view = destination_view(i);
                        if components::icon_button_active(
                            ui,
                            &pal,
                            *icon,
                            tip,
                            self.active_view() == view,
                        )
                        .clicked()
                        {
                            go = Some(view);
                        }
                    }
                    // Settings pinned to the bottom.
                    let spacer = (ui.available_height()
                        - tokens::ICON_BTN
                        - tokens::S3)
                        .max(tokens::S2);
                    ui.add_space(spacer);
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
                });
            });
        if expand {
            self.left_open = true;
            self.layout_dirty = true;
        }
        if toggle_middle {
            self.toggle_middle();
        }
        if open_search {
            self.open_search();
        }
        if open_settings {
            self.settings_open = true;
        }
        if let Some(view) = go {
            self.open_view(view);
        }
    }
}

#[cfg(test)]
mod sidebar_list_tests {
    use super::{pinned_notes, recent_notes};
    use std::collections::HashSet;

    fn exists(rels: &[&str]) -> HashSet<String> {
        rels.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn pinned_hides_stale_and_duplicates() {
        let pinned = vec![
            "A.md".to_string(),
            "Gone.md".to_string(),
            "Folder".to_string(),
            "A.md".to_string(),
        ];
        assert_eq!(
            pinned_notes(&pinned, &exists(&["A.md"])),
            vec!["A.md".to_string()]
        );
        assert!(pinned_notes(&[], &exists(&["A.md"])).is_empty());
    }

    #[test]
    fn recent_is_last_8_without_pinned_repeats() {
        let mut recents: Vec<String> = vec![
            "note:Pinned.md".into(),
            "page-legacy".into(),
            "note:Gone.md".into(),
        ];
        for i in 0..10 {
            recents.push(format!("note:N{i}.md"));
        }
        recents.push("note:N0.md".into());
        let mut all: Vec<&str> = vec!["Pinned.md"];
        let names: Vec<String> = (0..10).map(|i| format!("N{i}.md")).collect();
        all.extend(names.iter().map(|s| s.as_str()));
        let out = recent_notes(&recents, &["Pinned.md".to_string()], &exists(&all));
        assert_eq!(out.len(), 8);
        assert_eq!(out[0], "N0.md");
        assert_eq!(out[7], "N7.md");
        assert!(!out.iter().any(|r| r == "Pinned.md"));
    }
}
