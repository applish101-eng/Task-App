//! Left sidebar (Round 6 chunk 2): one top icon row (Edit
//! widgets, Home / Kanban / To Do / Calendar, Search, New
//! note), plain sections — small muted label, plain icon+name
//! rows, hover fill only, warm fill when active; no raised
//! cards — and a pinned bottom vault row (vault name + status
//! dot, collapse, Settings gear) with the switcher opening
//! above it. Sync and help live inside Settings. Styled
//! through theme/components/icons.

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
    // Widgets (Part C Step 1)
    move_entry: Option<(String, String)>, // (rel, dest folder)
    pin_toggle: Option<String>,
    restore_trash: Option<(String, String)>, // (trash name, dest folder)
    reveal_folder: Option<String>,
    // Edit widgets (Part C Step 2)
    reorder_widget: Option<(String, usize, Vec<String>)>,
    add_widget_folder: Option<String>,
    reset_widgets: bool,
    // Note/folder icons (Part C Step 3)
    change_icon: Option<crate::app::IconTarget>,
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

/// One sidebar row, owned so widgets can mix tree entries,
/// pinned/recent rel paths, legacy pages and trash items.
#[derive(Clone)]
enum RowKind {
    Note { rel: String, name: String, depth: usize },
    Folder { rel: String, name: String, depth: usize, empty: bool },
    Page { id: String, title: String },
    Trash { name: String, is_folder: bool },
}

#[derive(Clone, PartialEq)]
enum DropKind {
    Folder(String), // move into this folder ("" = root)
    Pin,
    Trash,
    None,
}

struct WidgetSpec {
    id: String,
    title: String,
    icon: Icon,
    drop: DropKind,
    /// Folder a header "+" creates a note in (None = no +).
    new_note_folder: Option<String>,
    /// Folder rel for header rename/delete (folder widgets).
    folder_rel: Option<String>,
    rows: Vec<RowKind>,
    total: usize,
    contains_active: bool,
    empty_text: &'static str,
    layout: crate::widgets::WidgetLayout,
    /// User-added subfolder widget (removable in edit mode).
    extra: bool,
}

impl WidgetSpec {
    fn row_h(&self) -> f32 {
        match self.layout {
            crate::widgets::WidgetLayout::Compact => {
                crate::tokens::WIDGET_COMPACT_ROW_H
            }
            crate::widgets::WidgetLayout::Detailed => {
                crate::tokens::WIDGET_DETAILED_ROW_H
            }
            _ => crate::tokens::WIDGET_ROW_H,
        }
    }
}

fn stem_of(rel: &str) -> String {
    rel.rsplit('/')
        .next()
        .unwrap_or(rel)
        .trim_end_matches(".md")
        .to_string()
}

/// rel -> is_folder for every entry in the tree (pin/recent
/// rows need to know what they point at; stale pins hide).
fn tree_index(
    entries: &[crate::vault::VaultEntry],
    out: &mut std::collections::HashMap<String, bool>,
) {
    for e in entries {
        match e {
            crate::vault::VaultEntry::Folder { rel_path, children, .. } => {
                out.insert(rel_path.clone(), true);
                tree_index(children, out);
            }
            crate::vault::VaultEntry::Note { rel_path, .. } => {
                out.insert(rel_path.clone(), false);
            }
        }
    }
}

fn entry_row(e: &crate::vault::VaultEntry, depth: usize) -> RowKind {
    match e {
        crate::vault::VaultEntry::Folder { name, rel_path, children } => RowKind::Folder {
            rel: rel_path.clone(),
            name: name.clone(),
            depth,
            empty: !has_note_descendant(children),
        },
        crate::vault::VaultEntry::Note { name, rel_path } => RowKind::Note {
            rel: rel_path.clone(),
            name: name.clone(),
            depth,
        },
    }
}

/// Small painted icon button inside a reserved rect (header
/// + / chevron). Painted only when `visible` (hover), but the
/// hit rect always exists so nothing shifts.
fn header_icon_button(
    ui: &mut egui::Ui,
    pal: &crate::theme::Palette,
    rect: Rect,
    icon: Icon,
    visible: bool,
    tooltip: &str,
) -> egui::Response {
    let resp = ui.interact(rect, ui.id().with(("hdr_btn", rect.min.x as i32, rect.min.y as i32, tooltip)), egui::Sense::click());
    if visible {
        if resp.hovered() {
            ui.painter().rect_filled(rect, crate::tokens::RADIUS_CONTROL, pal.hover);
        }
        let ir = Rect::from_center_size(rect.center(), egui::vec2(icons::ICON_SM, icons::ICON_SM));
        icons::paint(ui.painter(), icon, ir, pal.secondary);
        resp.clone().on_hover_text(tooltip);
    }
    resp
}

/// Fade strip over the bottom of a scroll viewport when more
/// content sits below (spec: "show a fade when there is more").
fn paint_bottom_fade(ui: &egui::Ui, rect: Rect, color: egui::Color32) {
    let h = crate::tokens::WIDGET_FADE_H.min(rect.height());
    let steps = 6;
    for i in 0..steps {
        let t = (i + 1) as f32 / steps as f32;
        let y0 = rect.bottom() - h + h * i as f32 / steps as f32;
        let strip = Rect::from_min_max(
            egui::pos2(rect.left(), y0),
            egui::pos2(rect.right(), y0 + h / steps as f32 + 1.0),
        );
        ui.painter().rect_filled(
            strip,
            0.0,
            color.gamma_multiply(t * 0.9),
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn render_row(
    ui: &mut egui::Ui,
    pal: &crate::theme::Palette,
    row: &RowKind,
    active_rel: Option<&str>,
    active_page: Option<&str>,
    collapsed: &std::collections::HashSet<String>,
    pinned: &[String],
    rename_buf: &mut Option<(String, String)>,
    reveal_top_folders: bool,
    highlight_active: bool,
    layout: crate::widgets::WidgetLayout,
    details: &std::collections::HashMap<String, crate::widgets::NoteDetail>,
    detail_wanted: &mut std::collections::HashSet<String>,
    snap: &crate::noteui::IconSnapshot,
    meta_wanted: &mut std::collections::HashSet<String>,
    image_wanted: &mut std::collections::HashSet<(String, u32, u32)>,
    it: &mut Intents,
) {
    let row_h = match layout {
        crate::widgets::WidgetLayout::Compact => crate::tokens::WIDGET_COMPACT_ROW_H,
        crate::widgets::WidgetLayout::Detailed => crate::tokens::WIDGET_DETAILED_ROW_H,
        _ => crate::tokens::WIDGET_ROW_H,
    };
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), row_h),
        egui::Sense::click_and_drag(),
    );
    let (name, depth, is_folder, rel_opt) = match row {
        RowKind::Note { rel, name, depth } => (name.clone(), *depth, false, Some(rel.clone())),
        RowKind::Folder { rel, name, depth, .. } => (name.clone(), *depth, true, Some(rel.clone())),
        RowKind::Page { title, .. } => (title.clone(), 0, false, None),
        RowKind::Trash { name, is_folder } => (
            name.trim_end_matches(".md").to_string(),
            0,
            *is_folder,
            None,
        ),
    };
    let is_active = match row {
        RowKind::Note { rel, .. } => active_rel == Some(rel.as_str()),
        RowKind::Page { id, .. } => active_page == Some(id.as_str()),
        _ => false,
    };
    if is_active && highlight_active {
        ui.painter().rect_filled(rect, crate::tokens::RADIUS_CONTROL, pal.accent_bg);
    } else {
        if is_active {
            // Quiet dot elsewhere (Round 5 C): the open note
            // is highlighted in its folder block only.
            ui.painter().circle_filled(
                egui::pos2(rect.right() - crate::tokens::S2, rect.center().y),
                3.0,
                pal.accent,
            );
        }
        let t = crate::motion::hover_t(ui, resp.id, resp.hovered());
        if t > 0.0 {
            ui.painter().rect_filled(
                rect,
                crate::tokens::RADIUS_CONTROL,
                crate::motion::lerp(egui::Color32::TRANSPARENT, pal.hover, t),
            );
        }
    }
    // Drag payload: real entries move; trash rows restore.
    if resp.drag_started() {
        match row {
            RowKind::Note { rel, .. } | RowKind::Folder { rel, .. } => {
                resp.dnd_set_drag_payload(format!("entry:{rel}"));
            }
            RowKind::Trash { name, .. } => {
                resp.dnd_set_drag_payload(format!("trash:{name}"));
            }
            RowKind::Page { .. } => {}
        }
    }
    // Folder rows are drop targets too (move into the folder).
    if let RowKind::Folder { rel, .. } = row {
        let inside = ui
            .ctx()
            .pointer_latest_pos()
            .is_some_and(|pos| rect.intersect(ui.clip_rect()).contains(pos));
        if inside {
            if let Some(payload) = egui::DragAndDrop::payload::<String>(ui.ctx()) {
                if payload.strip_prefix("entry:") != Some(rel.as_str()) {
                    ui.painter().rect_stroke(
                        rect.shrink(1.0),
                        crate::tokens::RADIUS_CONTROL,
                        egui::Stroke::new(1.5_f32, pal.accent),
                    );
                }
            }
            if ui.ctx().input(|i| i.pointer.any_released()) {
                if let Some(payload) = egui::DragAndDrop::take_payload::<String>(ui.ctx()) {
                    if let Some(src) = payload.strip_prefix("entry:") {
                        it.move_entry = Some((src.to_string(), rel.clone()));
                    } else if let Some(name) = payload.strip_prefix("trash:") {
                        it.restore_trash = Some((name.to_string(), rel.clone()));
                    }
                }
            }
        }
    }
    // Layout: [indent][chevron slot 16][icon 16][8][name…]
    let indent = depth as f32 * crate::tokens::WIDGET_INDENT;
    let chev_x = rect.left() + crate::tokens::S1 + indent;
    let icon_x = chev_x + icons::ICON_MD + crate::tokens::S1;
    let text_x = icon_x + icons::ICON_MD + crate::tokens::S2;
    let folder_empty = matches!(row, RowKind::Folder { empty: true, .. });
    let is_collapsed = rel_opt
        .as_ref()
        .is_some_and(|rel| collapsed.contains(rel));
    if is_folder
        && layout == crate::widgets::WidgetLayout::Tree
        && !matches!(row, RowKind::Trash { .. })
    {
        let chev_rect = Rect::from_min_size(
            egui::pos2(chev_x, rect.center().y - icons::ICON_SM / 2.0),
            egui::vec2(icons::ICON_SM, icons::ICON_SM),
        );
        let color = if folder_empty {
            pal.muted.gamma_multiply(0.4)
        } else if resp.hovered() {
            pal.secondary
        } else {
            pal.muted
        };
        icons::chevron_rot(
            ui.painter(),
            chev_rect,
            color,
            rel_opt.as_ref().map_or(if is_collapsed { 0.0 } else { 1.0 }, |rel| {
                crate::motion::collapse_t(
                    ui.ctx(),
                    egui::Id::new(("folder_fold", rel)),
                    !is_collapsed,
                )
            }),
        );
    }
    let icon = if is_folder { Icon::Folder } else { Icon::Page };
    let detailed = layout == crate::widgets::WidgetLayout::Detailed;
    let line1_y = if detailed {
        rect.top() + crate::tokens::S2 + crate::tokens::TYPE_UI.line_height / 2.0
    } else {
        rect.center().y
    };
    // The note/folder's own icon when set (Step 3), else
    // the plain Page/Folder glyph. Visible rows only:
    // show_rows already culls the rest (C8).
    let icon_rect = Rect::from_min_size(
        egui::pos2(icon_x, line1_y - icons::ICON_MD / 2.0),
        egui::vec2(icons::ICON_MD, icons::ICON_MD),
    );
    let icon_color = if is_active { pal.text } else { pal.secondary };
    match row {
        RowKind::Note { rel, .. } => {
            meta_wanted.insert(rel.clone());
            crate::noteui::paint_icon_snapshot(
                ui,
                icon_rect,
                snap.note_icons.get(rel).map(|v| v.as_str()),
                Some(rel),
                snap,
                icon,
                icon_color,
                image_wanted,
            );
        }
        RowKind::Folder { rel, .. } => {
            crate::noteui::paint_icon_snapshot(
                ui,
                icon_rect,
                snap.folder_icons.get(rel).map(|v| v.as_str()),
                None,
                snap,
                icon,
                icon_color,
                image_wanted,
            );
        }
        _ => icons::paint(ui.painter(), icon, icon_rect, icon_color),
    }
    let is_renaming = matches!((rename_buf.as_ref(), &rel_opt),
        (Some((rid, _)), Some(rel)) if rid == rel);
    if is_renaming {
        if let Some((_, buf)) = rename_buf.as_mut() {
            let edit_rect = Rect::from_min_size(
                egui::pos2(text_x, rect.top()),
                egui::vec2((rect.right() - text_x - 2.0).max(40.0), row_h),
            );
            let resp2 = ui.put(
                edit_rect,
                egui::TextEdit::singleline(buf).desired_width(edit_rect.width()),
            );
            if resp2.lost_focus() {
                it.vault_commit_rename = true;
            }
        }
        return;
    }
    // Detailed preview/edited are resolved before the name
    // so the name truncates around the edited label instead
    // of painting under it.
    let (preview, edited) = if detailed {
        match row {
            RowKind::Note { rel, .. } => {
                detail_wanted.insert(rel.clone());
                match details.get(rel) {
                    Some(d) => (d.first_line.clone(), d.edited.clone()),
                    None => (String::new(), String::new()),
                }
            }
            RowKind::Folder { rel, .. } => {
                let parent = rel
                    .rsplit_once('/')
                    .map(|(d, _)| d.to_string())
                    .unwrap_or_else(|| "Vault root".to_string());
                (parent, "Folder".to_string())
            }
            RowKind::Page { .. } => ("Pinned page".to_string(), String::new()),
            RowKind::Trash { .. } => ("In Trash".to_string(), String::new()),
        }
    } else {
        (String::new(), String::new())
    };
    let edited_w = if edited.is_empty() {
        0.0
    } else {
        ui.fonts(|f| {
            f.layout_no_wrap(
                edited.clone(),
                crate::tokens::TYPE_CAPTION.font_id(),
                pal.muted,
            )
            .size()
            .x
        }) + crate::tokens::S2
    };
    // Name truncates with ellipsis; tooltip when cut.
    let avail = (rect.right() - text_x - crate::tokens::S2 - edited_w).max(20.0);
    let font = crate::tokens::TYPE_UI.font_id();
    let color = if is_active || resp.hovered() { pal.text } else { pal.secondary };
    let mut job = egui::text::LayoutJob::default();
    job.append(&name, 0.0, egui::TextFormat {
        font_id: font.clone(),
        line_height: Some(crate::tokens::TYPE_UI.line_height),
        color,
        ..Default::default()
    });
    job.wrap.max_width = avail;
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = false;
    let galley = ui.fonts(|f| f.layout_job(job));
    let natural_w = ui.fonts(|f| f.layout_no_wrap(name.clone(), font, color).size().x);
    ui.painter().galley(
        egui::pos2(text_x, line1_y - crate::tokens::TYPE_UI.line_height / 2.0),
        galley,
        color,
    );
    if natural_w > avail {
        resp.clone().on_hover_text(&name);
    }
    if detailed {
        let preview_avail = (rect.right() - text_x - crate::tokens::S2).max(20.0);
        let mut job = egui::text::LayoutJob::default();
        job.append(&preview, 0.0, egui::TextFormat {
            font_id: crate::tokens::TYPE_CAPTION.font_id(),
            line_height: Some(crate::tokens::TYPE_CAPTION.line_height),
            color: pal.muted,
            ..Default::default()
        });
        job.wrap.max_width = preview_avail;
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = false;
        let galley = ui.fonts(|f| f.layout_job(job));
        ui.painter().galley(
            egui::pos2(
                text_x,
                rect.bottom() - crate::tokens::S2
                    - crate::tokens::TYPE_CAPTION.line_height,
            ),
            galley,
            pal.muted,
        );
        if !edited.is_empty() {
            // Edited date rides the name line (right-aligned)
            // so the first line gets the full second line.
            ui.painter().text(
                egui::pos2(rect.right() - crate::tokens::S2, line1_y),
                Align2::RIGHT_CENTER,
                edited,
                crate::tokens::TYPE_CAPTION.font_id(),
                pal.muted,
            );
        }
    }
    if resp.clicked() {
        match row {
            RowKind::Note { rel, .. } => it.go = Some(TabView::Note(rel.clone())),
            RowKind::Page { id, .. } => it.go = Some(TabView::Page(id.clone())),
            RowKind::Folder { rel, .. } => {
                // Dead chevron on empty folders (Round 3 §2.7):
                // chevron click does nothing, name still toggles.
                let on_dead_chevron = folder_empty
                    && resp
                        .interact_pointer_pos()
                        .is_some_and(|pos| pos.x < icon_x);
                if reveal_top_folders && !rel.contains('/') {
                    // Pinned top-level folder: unfold its widget.
                    it.reveal_folder = Some(rel.clone());
                } else if !on_dead_chevron {
                    it.vault_toggle = Some(rel.clone());
                }
            }
            RowKind::Trash { .. } => {}
        }
    }
    // Right-click menu.
    let row_clone = row.clone();
    let is_pinned = rel_opt.as_ref().is_some_and(|rel| pinned.iter().any(|p| p == rel));
    resp.context_menu(|ui| match &row_clone {
        RowKind::Note { rel, .. } => {
            if ui.button("Open").clicked() {
                it.go = Some(TabView::Note(rel.clone()));
                ui.close_menu();
            }
            if ui.button("New note").clicked() {
                let folder = rel.rsplit_once('/').map(|(d, _)| d.to_string()).unwrap_or_default();
                it.vault_new_note = Some(folder);
                ui.close_menu();
            }
            if ui.button(if is_pinned { "Unpin" } else { "Pin" }).clicked() {
                it.pin_toggle = Some(rel.clone());
                ui.close_menu();
            }
            if ui.button("Rename").clicked() {
                it.vault_start_rename = Some(rel.clone());
                ui.close_menu();
            }
            if ui.button("Change icon").clicked() {
                it.change_icon =
                    Some(crate::app::IconTarget::Note(rel.clone()));
                ui.close_menu();
            }
            ui.separator();
            if ui.button("Delete (move to Trash)").clicked() {
                it.vault_delete = Some(rel.clone());
                ui.close_menu();
            }
        }
        RowKind::Folder { rel, .. } => {
            if ui.button("New note inside").clicked() {
                it.vault_new_note = Some(rel.clone());
                ui.close_menu();
            }
            if ui.button("New folder inside").clicked() {
                it.vault_new_folder = Some(rel.clone());
                ui.close_menu();
            }
            if ui.button(if is_pinned { "Unpin" } else { "Pin" }).clicked() {
                it.pin_toggle = Some(rel.clone());
                ui.close_menu();
            }
            if ui.button("Rename").clicked() {
                it.vault_start_rename = Some(rel.clone());
                ui.close_menu();
            }
            if ui.button("Change icon").clicked() {
                it.change_icon =
                    Some(crate::app::IconTarget::Folder(rel.clone()));
                ui.close_menu();
            }
            ui.separator();
            if ui.button("Delete (move to Trash)").clicked() {
                it.vault_delete = Some(rel.clone());
                ui.close_menu();
            }
        }
        RowKind::Page { id, .. } => {
            if ui.button("Open").clicked() {
                it.go = Some(TabView::Page(id.clone()));
                ui.close_menu();
            }
        }
        RowKind::Trash { name, .. } => {
            if ui.button("Restore to vault root").clicked() {
                it.restore_trash = Some((name.clone(), String::new()));
                ui.close_menu();
            }
        }
    });
}

fn find_folder<'a>(
    entries: &'a [crate::vault::VaultEntry],
    rel: &str,
) -> Option<&'a crate::vault::VaultEntry> {
    entries.iter().find_map(|e| match e {
        crate::vault::VaultEntry::Folder { rel_path, children, .. } => {
            if rel_path == rel {
                Some(e)
            } else {
                find_folder(children, rel)
            }
        }
        _ => None,
    })
}

/// Every folder in the tree (edit-mode "add a widget" list).
fn collect_folders(
    entries: &[crate::vault::VaultEntry],
    depth: usize,
    out: &mut Vec<(String, String, usize)>,
) {
    for e in entries {
        if let crate::vault::VaultEntry::Folder { name, rel_path, children } = e {
            out.push((rel_path.clone(), name.clone(), depth));
            collect_folders(children, depth + 1, out);
        }
    }
}

/// One folder widget (top-level automatic, or a subfolder
/// the user added). Layout decides the rows: Tree nests,
/// Compact/Detailed flatten to notes, Link is header only.
fn folder_spec(
    name: &str,
    rel: &str,
    children: &[crate::vault::VaultEntry],
    widgets: &crate::widgets::WidgetState,
    collapsed: &std::collections::HashSet<String>,
    active_rel: Option<&str>,
    extra: bool,
) -> WidgetSpec {
    let id = crate::widgets::folder_widget_id(rel);
    let layout = widgets.layout(&id);
    let cap = widgets.visible_cap(&id);
    let (rows, total) = match layout {
        crate::widgets::WidgetLayout::Tree => (
            crate::widgets::flatten_rows(children, collapsed, cap)
                .into_iter()
                .map(|(e, depth)| entry_row(e, depth))
                .collect::<Vec<_>>(),
            crate::widgets::count_visible_rows(children, collapsed),
        ),
        crate::widgets::WidgetLayout::Compact
        | crate::widgets::WidgetLayout::Detailed => {
            let (notes, total) = crate::widgets::flatten_notes(children, cap);
            (
                notes.into_iter().map(|e| entry_row(e, 0)).collect(),
                total,
            )
        }
        crate::widgets::WidgetLayout::Link => {
            let (_, total) = crate::widgets::flatten_notes(children, 0);
            (Vec::new(), total)
        }
    };
    WidgetSpec {
        contains_active: active_rel
            .is_some_and(|r| crate::widgets::tree_contains(children, r)),
        id,
        title: name.to_string(),
        icon: Icon::Folder,
        drop: DropKind::Folder(rel.to_string()),
        new_note_folder: Some(rel.to_string()),
        folder_rel: Some(rel.to_string()),
        rows,
        total,
        empty_text: "No notes yet",
        layout,
        extra,
    }
}

/// Exact-enough section height for outer-stack viewport
/// culling (C8: draw only visible sections). Mirrors
/// render_widget's layout: label row, gap, body. No card
/// padding any more (Round 6 chunk 2).
fn widget_height(spec: &WidgetSpec, widgets: &crate::widgets::WidgetState) -> f32 {
    let chrome = crate::tokens::SECTION_LABEL_H;
    if widgets.is_folded(&spec.id)
        || spec.layout == crate::widgets::WidgetLayout::Link
    {
        return chrome;
    }
    if spec.rows.is_empty() {
        let ghost = if spec.new_note_folder.is_some() {
            crate::tokens::CONTROL_H
        } else {
            0.0
        };
        return chrome + crate::tokens::S1 + crate::tokens::TYPE_CAPTION.line_height + ghost;
    }
    let show_all = widgets.show_all.contains(&spec.id);
    let capped = spec.total > spec.rows.len();
    let extra = if capped || show_all && spec.total > widgets.limit(&spec.id) {
        1
    } else {
        0
    };
    let body = ((spec.rows.len() + extra) as f32 * spec.row_h())
        .min(crate::tokens::WIDGET_MAX_BODY_H);
    chrome + crate::tokens::S1 + body
}

/// Layout + item-limit submenus, shared by the widget
/// header "..." / right-click menu and the edit-mode card.
fn layout_limit_menus(
    ui: &mut egui::Ui,
    id: &str,
    widgets: &mut crate::widgets::WidgetState,
    widgets_changed: &mut bool,
) {
    let current = widgets.layout(id);
    ui.menu_button(format!("Layout: {}", current.label()), |ui| {
        for layout in crate::widgets::WidgetLayout::ALL {
            if ui
                .selectable_label(layout == current, layout.label())
                .clicked()
            {
                widgets.set_layout(id, layout);
                *widgets_changed = true;
                ui.close_menu();
            }
        }
    });
    if id == crate::widgets::RECENT_ID {
        // Recent is "last 8 notes" by spec; the limit menu
        // does not apply.
        ui.add_enabled(false, egui::Button::new("Limit: last 8"));
    } else {
        let limit = widgets.limit(id);
        let limit_label = if limit == 0 {
            "All".to_string()
        } else {
            limit.to_string()
        };
        ui.menu_button(format!("Limit: {limit_label}"), |ui| {
            for choice in crate::widgets::LIMIT_CHOICES {
                let label = if choice == 0 {
                    "All".to_string()
                } else {
                    choice.to_string()
                };
                if ui.selectable_label(choice == limit, label).clicked() {
                    widgets.set_limit(id, choice);
                    *widgets_changed = true;
                    ui.close_menu();
                }
            }
        });
    }
}

/// Header "..." / right-click menu for one widget.
fn widget_menu(
    ui: &mut egui::Ui,
    spec: &WidgetSpec,
    widgets: &mut crate::widgets::WidgetState,
    widgets_changed: &mut bool,
    it: &mut Intents,
) {
    if let Some(folder) = &spec.new_note_folder {
        if ui.button("New note").clicked() {
            it.vault_new_note = Some(folder.clone());
            ui.close_menu();
        }
        if ui.button("New folder").clicked() {
            it.vault_new_folder = Some(folder.clone());
            ui.close_menu();
        }
    }
    if let Some(rel) = &spec.folder_rel {
        if ui.button("Change folder icon").clicked() {
            it.change_icon =
                Some(crate::app::IconTarget::Folder(rel.clone()));
            ui.close_menu();
        }
        if ui.button("Rename folder").clicked() {
            it.vault_start_rename = Some(rel.clone());
            ui.close_menu();
        }
        if ui.button("Delete folder (move to Trash)").clicked() {
            it.vault_delete = Some(rel.clone());
            ui.close_menu();
        }
    }
    ui.separator();
    layout_limit_menus(ui, &spec.id, widgets, widgets_changed);
    let hidden = widgets.hidden.contains(&spec.id);
    if ui
        .button(if hidden { "Show widget" } else { "Hide widget" })
        .clicked()
    {
        widgets.toggle_hidden(&spec.id);
        *widgets_changed = true;
        ui.close_menu();
    }
    if spec.extra && ui.button("Remove widget").clicked() {
        if let Some(rel) = &spec.folder_rel {
            widgets.remove_extra_folder(rel);
            *widgets_changed = true;
        }
        ui.close_menu();
    }
}

#[allow(clippy::too_many_arguments)]
fn render_widget(
    ui: &mut egui::Ui,
    pal: &crate::theme::Palette,
    spec: &WidgetSpec,
    widgets: &mut crate::widgets::WidgetState,
    widgets_changed: &mut bool,
    scroll_applied: &mut std::collections::HashSet<String>,
    active_rel: Option<&str>,
    active_page: Option<&str>,
    collapsed: &std::collections::HashSet<String>,
    rename_buf: &mut Option<(String, String)>,
    details: &std::collections::HashMap<String, crate::widgets::NoteDetail>,
    detail_wanted: &mut std::collections::HashSet<String>,
    snap: &crate::noteui::IconSnapshot,
    meta_wanted: &mut std::collections::HashSet<String>,
    image_wanted: &mut std::collections::HashSet<(String, u32, u32)>,
    it: &mut Intents,
) {
    let folded = widgets.is_folded(&spec.id)
        || spec.layout == crate::widgets::WidgetLayout::Link;
    let (zone, hover, released) = components::drop_zone::<String, _>(ui, |ui| {
        // Plain section (Round 6 chunk 2): no raised card, no
        // fill, no padding — a small muted label over plain
        // rows, grouped by space alone.
        egui::Frame::none().show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                // ---- section label ----
                let header_rect = Rect::from_min_size(
                    ui.cursor().min,
                    egui::vec2(ui.available_width(), crate::tokens::SECTION_LABEL_H),
                );
                let header_hovered = ui.rect_contains_pointer(header_rect);
                let btn = crate::tokens::HIT_MIN;
                let more_rect = Rect::from_min_size(
                    egui::pos2(header_rect.right() - btn, header_rect.top()),
                    egui::vec2(btn, btn),
                );
                let plus_rect = Rect::from_min_size(
                    egui::pos2(more_rect.left() - btn, header_rect.top()),
                    egui::vec2(btn, btn),
                );
                let name_rect = Rect::from_min_max(
                    header_rect.min,
                    egui::pos2(plus_rect.left(), header_rect.bottom()),
                );
                let name_resp = ui.interact(
                    name_rect,
                    ui.id().with(("widget_header", &spec.id)),
                    egui::Sense::click(),
                );
                // Fold chevron in its own slot at the label's
                // left, aligned with the rows' chevron slot:
                // always there, subtle until hover. Clicking
                // the label folds too.
                let chev_rect = Rect::from_min_size(
                    header_rect.min,
                    egui::vec2(crate::tokens::S1 + icons::ICON_MD, crate::tokens::SECTION_LABEL_H),
                );
                let chev = {
                    let resp = ui.interact(
                        chev_rect,
                        ui.id().with(("widget_fold_chev", &spec.id)),
                        egui::Sense::click(),
                    );
                    let ir = Rect::from_center_size(
                        egui::pos2(
                            header_rect.left() + crate::tokens::S1 + icons::ICON_SM / 2.0,
                            header_rect.center().y,
                        ),
                        egui::vec2(icons::ICON_SM, icons::ICON_SM),
                    );
                    icons::chevron_rot(
                        ui.painter(),
                        ir,
                        if header_hovered { pal.secondary } else { pal.muted },
                        crate::motion::collapse_t(
                            ui.ctx(),
                            egui::Id::new(("widget_fold", &spec.id)),
                            !folded,
                        ),
                    );
                    resp.clone().on_hover_text(if folded { "Expand" } else { "Fold" });
                    resp
                };
                // Folder sections show the folder's own icon
                // when set (Step 3), small and muted like the
                // label, aligned with the rows' icons.
                let header_icon_rect = Rect::from_center_size(
                    egui::pos2(
                        header_rect.left() + crate::tokens::S1 + icons::ICON_MD
                            + crate::tokens::S1 + icons::ICON_MD / 2.0,
                        header_rect.center().y,
                    ),
                    egui::vec2(icons::ICON_SM, icons::ICON_SM),
                );
                match &spec.folder_rel {
                    Some(rel) => {
                        crate::noteui::paint_icon_snapshot(
                            ui,
                            header_icon_rect,
                            snap.folder_icons.get(rel).map(|v| v.as_str()),
                            None,
                            snap,
                            spec.icon,
                            pal.muted,
                            image_wanted,
                        );
                    }
                    None => icons::paint(
                        ui.painter(),
                        spec.icon,
                        header_icon_rect,
                        pal.muted,
                    ),
                }
                // Label aligned with the rows' names.
                let title_x = header_rect.left() + crate::tokens::S1 + icons::ICON_MD
                    + crate::tokens::S1 + icons::ICON_MD + crate::tokens::S2;
                let label_color = if header_hovered { pal.secondary } else { pal.muted };
                ui.painter().text(
                    egui::pos2(title_x, header_rect.center().y),
                    Align2::LEFT_CENTER,
                    &spec.title,
                    FontId::proportional(crate::tokens::TYPE_CAPTION.size),
                    label_color,
                );
                // Clay dot: folded section holding the active note.
                if folded && spec.contains_active {
                    let title_w = ui.fonts(|f| {
                        f.layout_no_wrap(
                            spec.title.clone(),
                            FontId::proportional(crate::tokens::TYPE_CAPTION.size),
                            label_color,
                        )
                        .size()
                        .x
                    });
                    ui.painter().circle_filled(
                        egui::pos2(title_x + title_w + crate::tokens::S2, header_rect.center().y),
                        3.5,
                        pal.accent,
                    );
                }
                let mut header_action = false;
                if spec.new_note_folder.is_some() {
                    let plus = header_icon_button(ui, pal, plus_rect, Icon::Plus, header_hovered, "New note");
                    if plus.clicked() {
                        it.vault_new_note = spec.new_note_folder.clone();
                        header_action = true;
                    }
                }
                ui.allocate_new_ui(egui::UiBuilder::new().max_rect(more_rect), |ui| {
                    if !header_hovered {
                        ui.set_opacity(0.0);
                    }
                    let inner = egui::menu::menu_custom_button(
                        ui,
                        egui::Button::new(
                            RichText::new("…")
                                .size(crate::tokens::TYPE_H3.size)
                                .color(pal.secondary),
                        )
                        .min_size(egui::vec2(btn, btn))
                        .frame(false),
                        |ui| widget_menu(ui, spec, widgets, widgets_changed, it),
                    );
                    if inner.response.clicked() {
                        header_action = true;
                    }
                    inner.response.on_hover_text("Section options");
                });
                if chev.clicked() || (name_resp.clicked() && !header_action) {
                    widgets.folded.insert(spec.id.clone(), !folded);
                    *widgets_changed = true;
                }
                name_resp.context_menu(|ui| {
                    widget_menu(ui, spec, widgets, widgets_changed, it)
                });
                // The "..." allocate_new_ui advanced the cursor
                // to the label row's bottom edge.
                // Body glides open/closed (240ms) instead of
                // snapping in one frame beside the animated
                // panels; clip only, canvas shows through any
                // gap, never black.
                crate::motion::collapsible(
                    ui,
                    egui::Id::new(("widget_fold", &spec.id)),
                    !folded,
                    |ui| {
                ui.add_space(crate::tokens::S1);
                // ---- body: rows, capped height, inner scroll ----
                if spec.rows.is_empty() {
                    // Plain empty state, aligned with the
                    // section label / row names.
                    let indent = crate::tokens::S1 + icons::ICON_MD
                        + crate::tokens::S1 + icons::ICON_MD + crate::tokens::S2;
                    ui.horizontal(|ui| {
                        ui.add_space(indent);
                        ui.label(
                            RichText::new(spec.empty_text)
                                .size(crate::tokens::TYPE_CAPTION.size)
                                .color(pal.muted),
                        );
                    });
                    if let Some(folder) = &spec.new_note_folder {
                        ui.horizontal(|ui| {
                            ui.add_space(indent);
                            if components::ghost_button(ui, pal, "+ New note").clicked() {
                                it.vault_new_note = Some(folder.clone());
                            }
                        });
                    }
                    return;
                }
                let show_all = widgets.show_all.contains(&spec.id);
                let capped = spec.total > spec.rows.len();
                let extra = if capped || show_all && spec.total > widgets.limit(&spec.id) {
                    1
                } else {
                    0
                };
                let body_h_target = ((spec.rows.len() + extra) as f32 * spec.row_h())
                    .min(crate::tokens::WIDGET_MAX_BODY_H);
                // Folder fold / show-all: the body height
                // glides (~200ms ease-out) and the scroll area
                // clips, so rows and blocks below slide with
                // it instead of jumping (Round 5 Part A).
                // Subtle/Off snap (fade handled by fold).
                let body_h = crate::motion::glide_travel(
                    ui.ctx(),
                    egui::Id::new(("widget_body_h", &spec.id)),
                    body_h_target,
                    crate::tokens::MOTION_PANEL_SECS,
                );
                // min_scrolled_height pins the viewport to
                // body_h: inside the outer stack ScrollArea,
                // available_height is only the rest of the
                // stack viewport, which would shrink a block
                // near the bottom instead of scrolling it.
                let mut area = egui::ScrollArea::vertical()
                    .id_salt(("widget_body", &spec.id))
                    .max_height(body_h)
                    .min_scrolled_height(body_h)
                    .auto_shrink([false, true]);
                if !scroll_applied.contains(&spec.id) {
                    if let Some(off) = widgets.inner_scroll.get(&spec.id) {
                        area = area.vertical_scroll_offset(*off);
                    }
                    scroll_applied.insert(spec.id.clone());
                }
                let pinned = widgets.pinned.clone();
                let out = area.show_rows(
                    ui,
                    spec.row_h(),
                    spec.rows.len() + extra,
                    |ui, range| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        for i in range {
                            if i < spec.rows.len() {
                                render_row(
                                    ui,
                                    pal,
                                    &spec.rows[i],
                                    active_rel,
                                    active_page,
                                    collapsed,
                                    &pinned,
                                    rename_buf,
                                    spec.id == crate::widgets::PINNED_ID,
                                    spec.folder_rel.is_some(),
                                    spec.layout,
                                    details,
                                    detail_wanted,
                                    snap,
                                    meta_wanted,
                                    image_wanted,
                                    it,
                                );
                            } else {
                                // Show all / Show fewer row.
                                let label = if capped {
                                    format!("Show all ({})", spec.total)
                                } else {
                                    "Show fewer".to_string()
                                };
                                let (rect, resp) = ui.allocate_exact_size(
                                    egui::vec2(ui.available_width(), spec.row_h()),
                                    egui::Sense::click(),
                                );
                                if resp.hovered() {
                                    ui.painter().rect_filled(
                                        rect,
                                        crate::tokens::RADIUS_CONTROL,
                                        pal.hover,
                                    );
                                }
                                ui.painter().text(
                                    egui::pos2(
                                        rect.left() + crate::tokens::S1 + icons::ICON_MD
                                            + crate::tokens::S1 + icons::ICON_MD
                                            + crate::tokens::S2,
                                        rect.center().y,
                                    ),
                                    Align2::LEFT_CENTER,
                                    label,
                                    crate::tokens::TYPE_UI.font_id(),
                                    pal.secondary,
                                );
                                if resp.clicked() {
                                    if capped {
                                        widgets.show_all.insert(spec.id.clone());
                                    } else {
                                        widgets.show_all.remove(&spec.id);
                                    }
                                    *widgets_changed = true;
                                }
                            }
                        }
                    },
                );
                let off = out.state.offset.y;
                let prev = widgets.inner_scroll.get(&spec.id).copied().unwrap_or(0.0);
                if (off - prev).abs() > 0.5 {
                    widgets.inner_scroll.insert(spec.id.clone(), off);
                    *widgets_changed = true;
                }
                if out.content_size.y > out.inner_rect.height() + 1.0
                    && off + out.inner_rect.height() < out.content_size.y - 1.0
                {
                    paint_bottom_fade(ui, out.inner_rect, pal.sidebar);
                }
                    },
                );
            });
    });
    // Drop highlight + commit for the whole section.
    if spec.drop != DropKind::None {
        if let Some(payload) = &hover {
            let valid = match &spec.drop {
                DropKind::Folder(dest) => payload
                    .strip_prefix("entry:")
                    .is_some_and(|src| src != dest && !dest.starts_with(&format!("{src}/")))
                    || payload.starts_with("trash:"),
                DropKind::Pin => payload.starts_with("entry:"),
                DropKind::Trash => payload.starts_with("entry:"),
                DropKind::None => false,
            };
            if valid {
                ui.painter().rect_stroke(
                    zone.response.rect.shrink(1.0),
                    crate::tokens::RADIUS_CONTROL,
                    egui::Stroke::new(1.5_f32, pal.accent),
                );
            }
        }
        if let Some(payload) = released {
            match (&spec.drop, payload.strip_prefix("entry:"), payload.strip_prefix("trash:")) {
                (DropKind::Folder(dest), Some(src), _) => {
                    it.move_entry = Some((src.to_string(), dest.clone()));
                }
                (DropKind::Folder(dest), None, Some(name)) => {
                    it.restore_trash = Some((name.to_string(), dest.clone()));
                }
                (DropKind::Pin, Some(src), _) => {
                    if !widgets.is_pinned(src) {
                        it.pin_toggle = Some(src.to_string());
                    }
                }
                (DropKind::Trash, Some(src), _) => {
                    it.vault_delete = Some(src.to_string());
                }
                _ => {}
            }
        }
    }
}


/// One edit-mode row (plain, no card — Round 6 chunk 2):
/// grip to drag-reorder, eye to show/hide, layout + limit
/// menus, remove for added subfolder widgets. The row is
/// the drop target; the insertion line shows where the
/// dragged widget lands.
#[allow(clippy::too_many_arguments)]
#[allow(clippy::too_many_arguments)]
fn render_edit_card(
    ui: &mut egui::Ui,
    pal: &crate::theme::Palette,
    spec: &WidgetSpec,
    index: usize,
    defaults: &[String],
    widgets: &mut crate::widgets::WidgetState,
    widgets_changed: &mut bool,
    snap: &crate::noteui::IconSnapshot,
    image_wanted: &mut std::collections::HashSet<(String, u32, u32)>,
    it: &mut Intents,
) {
    let hidden = widgets.hidden.contains(&spec.id);
    let (zone, hover, released) = components::drop_zone::<String, _>(ui, |ui| {
        egui::Frame::none().show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = crate::tokens::S2;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = crate::tokens::S1;
                    // Grip: the drag handle (whole row is the
                    // drop target, grip starts the drag).
                    let (grip_rect, grip) = ui.allocate_exact_size(
                        egui::vec2(crate::tokens::HIT_MIN, crate::tokens::ROW_H),
                        egui::Sense::drag(),
                    );
                    icons::paint(
                        ui.painter(),
                        Icon::Grip,
                        Rect::from_center_size(
                            grip_rect.center(),
                            egui::vec2(icons::ICON_MD, icons::ICON_MD),
                        ),
                        if grip.hovered() { pal.text } else { pal.muted },
                    );
                    grip.clone().on_hover_text("Drag to reorder");
                    if grip.drag_started() {
                        grip.dnd_set_drag_payload(format!("widget:{}", spec.id));
                    }
                    let (icon_rect, _) = ui.allocate_exact_size(
                        egui::vec2(icons::ICON_MD, crate::tokens::ROW_H),
                        egui::Sense::hover(),
                    );
                    let edit_icon_rect = Rect::from_center_size(
                        icon_rect.center(),
                        egui::vec2(icons::ICON_MD, icons::ICON_MD),
                    );
                    let edit_icon_color =
                        if hidden { pal.muted } else { pal.secondary };
                    match &spec.folder_rel {
                        Some(rel) => {
                            crate::noteui::paint_icon_snapshot(
                                ui,
                                edit_icon_rect,
                                snap.folder_icons
                                    .get(rel)
                                    .map(|v| v.as_str()),
                                None,
                                snap,
                                spec.icon,
                                edit_icon_color,
                                image_wanted,
                            );
                        }
                        None => icons::paint(
                            ui.painter(),
                            spec.icon,
                            edit_icon_rect,
                            edit_icon_color,
                        ),
                    }
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        if !hidden {
                            ui.add_space(
                                (crate::tokens::ROW_H
                                    - crate::tokens::TYPE_UI.line_height)
                                    / 2.0,
                            );
                        }
                        ui.label(
                            RichText::new(&spec.title)
                                .size(crate::tokens::TYPE_UI.size)
                                .color(if hidden { pal.muted } else { pal.text }),
                        );
                        if hidden {
                            ui.label(
                                RichText::new("Hidden")
                                    .size(crate::tokens::TYPE_CAPTION.size)
                                    .color(pal.muted),
                            );
                        }
                    });
                    ui.with_layout(
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            ui.spacing_mut().item_spacing.x = crate::tokens::S1;
                            if spec.extra {
                                let (r, resp) = ui.allocate_exact_size(
                                    egui::vec2(
                                        crate::tokens::HIT_MIN,
                                        crate::tokens::HIT_MIN,
                                    ),
                                    egui::Sense::click(),
                                );
                                let x = header_icon_button(
                                    ui, pal, r, Icon::X, true,
                                    "Remove widget (folder stays)",
                                );
                                let _ = resp;
                                if x.clicked() {
                                    if let Some(rel) = &spec.folder_rel {
                                        widgets.remove_extra_folder(rel);
                                        *widgets_changed = true;
                                    }
                                }
                            }
                            let (r, _) = ui.allocate_exact_size(
                                egui::vec2(crate::tokens::HIT_MIN, crate::tokens::HIT_MIN),
                                egui::Sense::hover(),
                            );
                            let eye = header_icon_button(
                                ui,
                                pal,
                                r,
                                if hidden { Icon::EyeOff } else { Icon::Eye },
                                true,
                                if hidden { "Show widget" } else { "Hide widget" },
                            );
                            if eye.clicked() {
                                widgets.toggle_hidden(&spec.id);
                                *widgets_changed = true;
                            }
                        },
                    );
                });
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = crate::tokens::S2;
                    layout_limit_menus(ui, &spec.id, widgets, widgets_changed);
                });
            });
    });
    // Insertion line + drop commit for widget drags.
    let is_widget_drag = hover
        .as_ref()
        .is_some_and(|p| p.starts_with("widget:"));
    if is_widget_drag {
        if let Some(pos) = ui.ctx().pointer_latest_pos() {
            let rect = zone.response.rect;
            let y = if pos.y < rect.center().y {
                rect.top() - crate::tokens::S1
            } else {
                rect.bottom() + crate::tokens::S1
            };
            ui.painter().line_segment(
                [
                    egui::pos2(rect.left(), y),
                    egui::pos2(rect.right(), y),
                ],
                egui::Stroke::new(2.0_f32, pal.accent),
            );
        }
    }
    if let Some(payload) = released {
        if let Some(src) = payload.strip_prefix("widget:") {
            if src != spec.id {
                let pos = ui.ctx().pointer_latest_pos();
                let after = pos.is_some_and(|p| p.y >= zone.response.rect.center().y);
                let insertion = if after { index + 1 } else { index };
                it.reorder_widget =
                    Some((src.to_string(), insertion, defaults.to_vec()));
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
        let mut widgets = self.widgets.clone();
        let mut widgets_changed = false;
        let mut scroll_applied = self.widgets_scroll_applied.clone();
        let trash_entries = self.trash_entries.clone();
        let recents = self.recents.clone();
        let detail_cache = self.widget_detail_cache.clone();
        let mut detail_wanted: std::collections::HashSet<String> =
            std::collections::HashSet::new();
        // Note/folder icons (Step 3): snapshot for the free
        // render functions; rows register what they need.
        let snap = self.icon_snapshot(ctx);
        let mut meta_wanted: std::collections::HashSet<String> =
            std::collections::HashSet::new();
        let mut image_wanted: std::collections::HashSet<(String, u32, u32)> =
            std::collections::HashSet::new();

        let mut it = Intents::default();
        let mut toggle_editing = false;
        let mut add_filter = self.widgets_add_filter.clone();
        let mut reset_confirm = self.widgets_reset_confirm;
        let stack_generation = self.widgets_stack_generation;
        let mut toggle_left = false;
        let mut cycle_theme = false;
        let mut open_settings = false;
        let mut pick_appearance: Option<Appearance> = None;
        // Vault switcher popup anchor (bottom vault row, painted after panel).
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
                // One top icon row (no tab strip; Round 6
                // chunk 2): Edit widgets at the top-left, then
                // Home / Kanban / To Do / Calendar (active view
                // in warm fill + clay bar), Search and New note
                // at the right end. Words live in tooltips.
                // Seven compact 28px buttons share the row at
                // the default 232px width; below ~220px Search /
                // New note wrap to a second left-aligned row
                // instead of clipping (skill section 4). The
                // wrap decision uses the saved width, not the
                // gliding one, so collapse stays smooth.
                // Collapse lives in the bottom vault row.
                let nav = [
                    (Icon::Home, "Home (Ctrl+H)", TabView::Home),
                    (Icon::Board, "Kanban", TabView::Board),
                    (Icon::Tasks, "To Do", TabView::Tasks),
                    (Icon::Calendar, "Calendar", TabView::Calendar),
                ];
                let editing_now = self.widgets_editing;
                let one_row = shown_width
                    >= 7.0 * crate::tokens::SIDEBAR_ICON_BTN + 24.0;
                let mut top_row = |ui: &mut egui::Ui,
                                   it: &mut Intents,
                                   toggle_editing: &mut bool| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    let edit_tip = if vault_name.is_none() {
                        "Edit widgets (open a vault first)"
                    } else if editing_now {
                        "Done editing widgets"
                    } else {
                        "Edit widgets"
                    };
                    if components::icon_button_compact(
                        ui,
                        &pal,
                        Icon::Sliders,
                        edit_tip,
                        editing_now,
                    )
                    .clicked()
                        && vault_name.is_some()
                    {
                        *toggle_editing = true;
                    }
                    for (icon, tip, view) in &nav {
                        if components::icon_button_compact(
                            ui,
                            &pal,
                            *icon,
                            tip,
                            active == *view,
                        )
                        .clicked()
                        {
                            it.go = Some(view.clone());
                        }
                    }
                    if one_row {
                        ui.with_layout(
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                ui.spacing_mut().item_spacing.x = 0.0;
                                if components::icon_button_compact(
                                    ui,
                                    &pal,
                                    Icon::Plus,
                                    "New note (Ctrl+N)",
                                    false,
                                )
                                .clicked()
                                {
                                    it.new_note = true;
                                }
                                if components::icon_button_compact(
                                    ui,
                                    &pal,
                                    Icon::Search,
                                    "Search (Ctrl+K)",
                                    false,
                                )
                                .clicked()
                                {
                                    it.open_search = true;
                                }
                            },
                        );
                    }
                };
                ui.horizontal(|ui| top_row(ui, &mut it, &mut toggle_editing));
                if !one_row {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        if components::icon_button_compact(
                            ui,
                            &pal,
                            Icon::Search,
                            "Search (Ctrl+K)",
                            false,
                        )
                        .clicked()
                        {
                            it.open_search = true;
                        }
                        if components::icon_button_compact(
                            ui,
                            &pal,
                            Icon::Plus,
                            "New note (Ctrl+N)",
                            false,
                        )
                        .clicked()
                        {
                            it.new_note = true;
                        }
                    });
                }
                ui.add_space(crate::tokens::S3);

                // ---- Section stack (scrolls) ----
                // Reserve the pinned bottom vault row
                // (divider + VAULT_ROW_H).
                let stack_height = (ui.available_height()
                    - crate::tokens::VAULT_ROW_H
                    - crate::tokens::S2)
                    .max(80.0);
                let active_rel = match &active {
                    TabView::Note(rel) => Some(rel.clone()),
                    _ => None,
                };
                let active_page = match &active {
                    TabView::Page(id) => Some(id.clone()),
                    _ => None,
                };
                // Build widget specs from the cloned tree.
                let mut index = std::collections::HashMap::new();
                tree_index(&vault_tree, &mut index);
                let mut specs: Vec<WidgetSpec> = Vec::new();
                if vault_name.is_some() {
                    // Pinned: pinned vault entries + legacy
                    // favourite pages.
                    let mut rows: Vec<RowKind> = Vec::new();
                    for rel in &widgets.pinned {
                        match index.get(rel) {
                            Some(true) => rows.push(RowKind::Folder {
                                rel: rel.clone(),
                                name: stem_of(rel),
                                depth: 0,
                                empty: false,
                            }),
                            Some(false) => rows.push(RowKind::Note {
                                rel: rel.clone(),
                                name: stem_of(rel),
                                depth: 0,
                            }),
                            None => {} // stale pin hides
                        }
                    }
                    for fid in &favorites {
                        rows.push(RowKind::Page {
                            id: fid.clone(),
                            title: self.page_title(fid),
                        });
                    }
                    let total = rows.len();
                    rows.truncate(widgets.visible_cap(crate::widgets::PINNED_ID));
                    if total > 0 {
                    specs.push(WidgetSpec {
                        id: crate::widgets::PINNED_ID.to_string(),
                        title: "Pinned".to_string(),
                        icon: Icon::Pin,
                        drop: DropKind::Pin,
                        new_note_folder: Some(String::new()),
                        folder_rel: None,
                        contains_active: active_rel
                            .as_ref()
                            .is_some_and(|r| widgets.pinned.iter().any(|p| p == r)),
                        rows,
                        total,
                        empty_text: "No pinned notes yet. Right-click a note and choose Pin.",
                        layout: widgets.layout(crate::widgets::PINNED_ID),
                        extra: false,
                    });
                    }
                    // Recent: last 5 opened vault notes (Round 5 C).
                    let mut rows: Vec<RowKind> = Vec::new();
                    for entry in &recents {
                        if rows.len() >= 5 {
                            break;
                        }
                        if let Some(rel) = entry.strip_prefix("note:") {
                            if index.get(rel) == Some(&false) {
                                rows.push(RowKind::Note {
                                    rel: rel.to_string(),
                                    name: stem_of(rel),
                                    depth: 0,
                                });
                            }
                        }
                    }
                    let total = rows.len();
                    specs.push(WidgetSpec {
                        id: crate::widgets::RECENT_ID.to_string(),
                        title: "Recent".to_string(),
                        icon: Icon::Clock,
                        drop: DropKind::None,
                        new_note_folder: Some(String::new()),
                        folder_rel: None,
                        contains_active: active_rel.as_ref().is_some_and(|r| {
                            rows.iter().any(|row| matches!(row, RowKind::Note { rel, .. } if rel == r))
                        }),
                        rows,
                        total,
                        empty_text: "Notes you open will show here.",
                        layout: widgets.layout(crate::widgets::RECENT_ID),
                        extra: false,
                    });
                    // One widget per top-level folder (a new
                    // folder gets one automatically), plus any
                    // subfolder widgets the user added.
                    for entry in &vault_tree {
                        if let crate::vault::VaultEntry::Folder { name, rel_path, children } = entry {
                            specs.push(folder_spec(
                                name,
                                rel_path,
                                children,
                                &widgets,
                                &vault_collapsed,
                                active_rel.as_deref(),
                                false,
                            ));
                        }
                    }
                    for rel in &widgets.extra_folders {
                        // Skip stale (folder deleted outside the
                        // app) and duplicates of top-level widgets.
                        if !rel.contains('/') {
                            continue;
                        }
                        if let Some(crate::vault::VaultEntry::Folder {
                            name,
                            children,
                            ..
                        }) = find_folder(&vault_tree, rel)
                        {
                            specs.push(folder_spec(
                                name,
                                rel,
                                children,
                                &widgets,
                                &vault_collapsed,
                                active_rel.as_deref(),
                                true,
                            ));
                        }
                    }
                    // Notes: files in the vault root.
                    let mut rows: Vec<RowKind> = Vec::new();
                    for entry in &vault_tree {
                        if let crate::vault::VaultEntry::Note { .. } = entry {
                            rows.push(entry_row(entry, 0));
                        }
                    }
                    let total = rows.len();
                    rows.truncate(widgets.visible_cap(crate::widgets::NOTES_ID));
                    specs.push(WidgetSpec {
                        id: crate::widgets::NOTES_ID.to_string(),
                        title: "Notes".to_string(),
                        icon: Icon::Page,
                        drop: DropKind::Folder(String::new()),
                        new_note_folder: Some(String::new()),
                        folder_rel: None,
                        contains_active: active_rel
                            .as_ref()
                            .is_some_and(|r| !r.contains('/')),
                        rows,
                        total,
                        empty_text: "No notes yet",
                        layout: widgets.layout(crate::widgets::NOTES_ID),
                        extra: false,
                    });
                    // Trash: .trash top level; drop = delete,
                    // drag out / right-click = restore.
                    let mut rows: Vec<RowKind> = trash_entries
                        .iter()
                        .map(|(name, is_folder)| RowKind::Trash {
                            name: name.clone(),
                            is_folder: *is_folder,
                        })
                        .collect();
                    let total = rows.len();
                    rows.truncate(widgets.visible_cap(crate::widgets::TRASH_ID));
                    specs.push(WidgetSpec {
                        id: crate::widgets::TRASH_ID.to_string(),
                        title: "Trash".to_string(),
                        icon: Icon::Trash,
                        drop: DropKind::Trash,
                        new_note_folder: None,
                        folder_rel: None,
                        contains_active: false,
                        rows,
                        total,
                        empty_text: "Trash is empty.",
                        layout: widgets.layout(crate::widgets::TRASH_ID),
                        extra: false,
                    });
                }
                // Saved order wins; hidden widgets leave the
                // stack (edit mode still lists them).
                let default_ids: Vec<String> =
                    specs.iter().map(|sp| sp.id.clone()).collect();
                let ordered = widgets.ordered_ids(&default_ids);
                specs.sort_by_key(|sp| {
                    ordered.iter().position(|id| id == &sp.id).unwrap_or(usize::MAX)
                });
                let editing = self.widgets_editing;
                if !editing {
                    specs.retain(|sp| !widgets.hidden.contains(&sp.id));
                }
                let mut stack_area = egui::ScrollArea::vertical()
                    .id_salt(("widget_stack", stack_generation))
                    .max_height(stack_height)
                    .auto_shrink([false, false]);
                if !scroll_applied.contains("stack") {
                    stack_area = stack_area.vertical_scroll_offset(widgets.stack_scroll);
                    scroll_applied.insert("stack".to_string());
                }
                let stack_out = stack_area.show_viewport(ui, |ui, viewport| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    if vault_name.is_none() {
                        if let Some(path) = &vault_missing {
                            ui.label(
                                RichText::new(format!(
                                    "Vault folder missing:\n{path}\nUse the vault row below to open or create a vault."
                                ))
                                .size(crate::tokens::TYPE_CAPTION.size)
                                .color(pal.error),
                            );
                        } else {
                            ui.label(
                                RichText::new(
                                    "Notes as plain .md files you own. Use the vault row below to open or create a vault.",
                                )
                                .size(crate::tokens::TYPE_CAPTION.size)
                                .color(pal.muted),
                            );
                        }
                    }
                    if editing && vault_name.is_some() {
                        ui.label(
                            RichText::new("Edit widgets")
                                .size(crate::tokens::TYPE_UI.size)
                                .strong()
                                .color(pal.text),
                        );
                        ui.label(
                            RichText::new(
                                "Drag the grip to reorder. Eye hides a widget.",
                            )
                            .size(crate::tokens::TYPE_CAPTION.size)
                            .color(pal.muted),
                        );
                        ui.add_space(crate::tokens::S2);
                        for (i, spec) in specs.iter().enumerate() {
                            if i > 0 {
                                ui.add_space(crate::tokens::SECTION_GAP);
                            }
                            render_edit_card(
                                ui,
                                &pal,
                                spec,
                                i,
                                &default_ids,
                                &mut widgets,
                                &mut widgets_changed,
                                &snap,
                                &mut image_wanted,
                                &mut it,
                            );
                        }
                        // Add a widget for any subfolder.
                        ui.add_space(crate::tokens::S4);
                        ui.label(
                            RichText::new("Add a widget")
                                .size(crate::tokens::TYPE_UI.size)
                                .strong()
                                .color(pal.text),
                        );
                        ui.label(
                            RichText::new("Any subfolder can be a widget.")
                                .size(crate::tokens::TYPE_CAPTION.size)
                                .color(pal.muted),
                        );
                        ui.add_space(crate::tokens::S2);
                        components::text_input(
                            ui,
                            &pal,
                            &mut add_filter,
                            "Filter folders",
                            f32::INFINITY,
                        );
                        ui.add_space(crate::tokens::S2);
                        let mut all_folders = Vec::new();
                        collect_folders(&vault_tree, 0, &mut all_folders);
                        let needle = add_filter.to_lowercase();
                        let candidates: Vec<(String, String, usize)> = all_folders
                            .into_iter()
                            .filter(|(rel, _, depth)| {
                                *depth > 0
                                    && !widgets.extra_folders.contains(rel)
                                    && (needle.is_empty()
                                        || rel.to_lowercase().contains(&needle))
                            })
                            .collect();
                        if candidates.is_empty() {
                            ui.label(
                                RichText::new("No subfolders to add.")
                                    .size(crate::tokens::TYPE_CAPTION.size)
                                    .color(pal.muted),
                            );
                        } else {
                            let list_h = (candidates.len().min(8) as f32)
                                * crate::tokens::ROW_H;
                            egui::ScrollArea::vertical()
                                .id_salt("widget_add_list")
                                .max_height(list_h)
                                .min_scrolled_height(list_h)
                                .auto_shrink([false, true])
                                .show_rows(
                                    ui,
                                    crate::tokens::ROW_H,
                                    candidates.len(),
                                    |ui, range| {
                                        ui.spacing_mut().item_spacing.y = 0.0;
                                        for i in range {
                                            let (rel, name, depth) =
                                                &candidates[i];
                                            let (rect, resp) = ui
                                                .allocate_exact_size(
                                                    egui::vec2(
                                                        ui.available_width(),
                                                        crate::tokens::ROW_H,
                                                    ),
                                                    egui::Sense::click(),
                                                );
                                            if resp.hovered() {
                                                ui.painter().rect_filled(
                                                    rect,
                                                    crate::tokens::RADIUS_CONTROL,
                                                    pal.hover,
                                                );
                                            }
                                            let indent = ((*depth - 1) as f32
                                                * crate::tokens::WIDGET_INDENT)
                                                .min(crate::tokens::S8);
                                            crate::noteui::paint_icon_snapshot(
                                                ui,
                                                Rect::from_min_size(
                                                    egui::pos2(
                                                        rect.left()
                                                            + crate::tokens::S2
                                                            + indent,
                                                        rect.center().y
                                                            - icons::ICON_MD / 2.0,
                                                    ),
                                                    egui::vec2(
                                                        icons::ICON_MD,
                                                        icons::ICON_MD,
                                                    ),
                                                ),
                                                snap.folder_icons
                                                    .get(rel)
                                                    .map(|v| v.as_str()),
                                                None,
                                                &snap,
                                                Icon::Folder,
                                                pal.secondary,
                                                &mut image_wanted,
                                            );
                                            let text_x = rect.left()
                                                + crate::tokens::S2
                                                + indent
                                                + icons::ICON_MD
                                                + crate::tokens::S2;
                                            ui.painter().text(
                                                egui::pos2(text_x, rect.center().y),
                                                Align2::LEFT_CENTER,
                                                name,
                                                crate::tokens::TYPE_UI.font_id(),
                                                pal.secondary,
                                            );
                                            icons::paint(
                                                ui.painter(),
                                                Icon::Plus,
                                                Rect::from_min_size(
                                                    egui::pos2(
                                                        rect.right()
                                                            - crate::tokens::S2
                                                            - icons::ICON_MD,
                                                        rect.center().y
                                                            - icons::ICON_MD / 2.0,
                                                    ),
                                                    egui::vec2(
                                                        icons::ICON_MD,
                                                        icons::ICON_MD,
                                                    ),
                                                ),
                                                pal.secondary,
                                            );
                                            resp.clone().on_hover_text(format!(
                                                "Add widget for {rel}"
                                            ));
                                            if resp.clicked() {
                                                it.add_widget_folder =
                                                    Some(rel.clone());
                                            }
                                        }
                                    },
                                );
                        }
                        // Reset to default arrangement.
                        ui.add_space(crate::tokens::S4);
                        if reset_confirm {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(
                                        "Reset order, hidden, layouts and limits?",
                                    )
                                    .size(crate::tokens::TYPE_CAPTION.size)
                                    .color(pal.secondary),
                                )
                                .wrap(),
                            );
                            ui.add_space(crate::tokens::S2);
                            ui.horizontal(|ui| {
                                if components::ghost_button(ui, &pal, "Reset")
                                    .clicked()
                                {
                                    it.reset_widgets = true;
                                    reset_confirm = false;
                                }
                                if components::ghost_button(ui, &pal, "Cancel")
                                    .clicked()
                                {
                                    reset_confirm = false;
                                }
                            });
                        } else if components::ghost_button(
                            ui,
                            &pal,
                            "Reset to default",
                        )
                        .clicked()
                        {
                            reset_confirm = true;
                        }
                    } else {
                    // C8: only blocks near the stack viewport
                    // are drawn; the rest reserve their height.
                    let mut block_y = ui.cursor().min.y - ui.max_rect().min.y;
                    for (i, spec) in specs.iter().enumerate() {
                        if i > 0 {
                            ui.add_space(crate::tokens::SECTION_GAP);
                            block_y += crate::tokens::SECTION_GAP;
                        }
                        let h = widget_height(spec, &widgets);
                        let visible = block_y + h >= viewport.top() - 200.0
                            && block_y <= viewport.bottom() + 200.0;
                        block_y += h;
                        if !visible {
                            ui.allocate_exact_size(
                                egui::vec2(ui.available_width(), h),
                                egui::Sense::hover(),
                            );
                            continue;
                        }
                        render_widget(
                            ui,
                            &pal,
                            spec,
                            &mut widgets,
                            &mut widgets_changed,
                            &mut scroll_applied,
                            active_rel.as_deref(),
                            active_page.as_deref(),
                            &vault_collapsed,
                            &mut vault_rename_buf,
                            &detail_cache,
                            &mut detail_wanted,
                            &snap,
                            &mut meta_wanted,
                            &mut image_wanted,
                            &mut it,
                        );
                    }
                    }
                    if !editing && !archived_pages.is_empty() {
                        ui.add_space(crate::tokens::S3);
                        egui::CollapsingHeader::new(
                            RichText::new("Archived")
                                .size(crate::tokens::TYPE_CAPTION.size)
                                .color(pal.muted),
                        )
                        .default_open(false)
                        .show(ui, |ui| {
                            for (id, title) in &archived_pages {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(title)
                                            .size(crate::tokens::TYPE_UI.size)
                                            .color(pal.secondary),
                                    );
                                    if components::ghost_button(ui, &pal, "Restore").clicked() {
                                        it.restore = Some(id.clone());
                                    }
                                });
                            }
                        });
                    }
                    ui.add_space(crate::tokens::S3);
                });
                let stack_off = stack_out.state.offset.y;
                if (stack_off - widgets.stack_scroll).abs() > 0.5 {
                    widgets.stack_scroll = stack_off;
                    widgets_changed = true;
                }
                if stack_out.content_size.y > stack_out.inner_rect.height() + 1.0
                    && stack_off + stack_out.inner_rect.height()
                        < stack_out.content_size.y - 1.0
                {
                    paint_bottom_fade(ui, stack_out.inner_rect, pal.sidebar);
                }
                // ---- Pinned bottom vault row (Round 6
                // chunk 2): vault name + status dot left,
                // collapse + Settings gear right. Hover/click
                // on the name opens the switcher directly
                // ABOVE the row. No card fill; a hairline
                // separates it from the scrolling sections.
                ui.add_space(crate::tokens::S1);
                let (line_rect, _) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), 1.0),
                    egui::Sense::hover(),
                );
                ui.painter().rect_filled(line_rect, 0.0, pal.border);
                let row_rect = Rect::from_min_size(
                    ui.cursor().min,
                    egui::vec2(ui.available_width(), crate::tokens::VAULT_ROW_H),
                );
                let btn = crate::tokens::SIDEBAR_ICON_BTN;
                let gear_rect = Rect::from_min_size(
                    egui::pos2(
                        row_rect.right() - btn,
                        row_rect.center().y - btn / 2.0,
                    ),
                    egui::vec2(btn, btn),
                );
                let collapse_rect = Rect::from_min_size(
                    egui::pos2(gear_rect.left() - btn, gear_rect.top()),
                    egui::vec2(btn, btn),
                );
                let trigger_rect = Rect::from_min_max(
                    row_rect.min,
                    egui::pos2(collapse_rect.left() - crate::tokens::S1, row_rect.bottom()),
                );
                let trigger_resp = ui.interact(
                    trigger_rect,
                    ui.id().with("vault_row_trigger"),
                    egui::Sense::click(),
                );
                let t = crate::motion::hover_t(ui, trigger_resp.id, trigger_resp.hovered());
                if t > 0.0 {
                    ui.painter().rect_filled(
                        trigger_rect,
                        crate::tokens::RADIUS_CONTROL,
                        crate::motion::lerp(egui::Color32::TRANSPARENT, pal.hover, t),
                    );
                }
                if trigger_resp.clicked() {
                    switcher_clicked = true;
                }
                switcher_rect = Some(trigger_rect);
                let icon_cx = row_rect.left() + crate::tokens::S1 + icons::ICON_MD / 2.0;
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
                let dot_cx = trigger_rect.right() - crate::tokens::S1 - icons::ICON_MD / 2.0;
                let name_x = icon_cx + icons::ICON_MD / 2.0 + crate::tokens::S2;
                let name_avail = (dot_cx - icons::ICON_MD / 2.0 - crate::tokens::S1 - name_x)
                    .max(24.0);
                let name = vault_name.as_deref().unwrap_or("No vault");
                let mut job = egui::text::LayoutJob::default();
                job.append(name, 0.0, egui::TextFormat {
                    font_id: FontId::proportional(crate::tokens::TYPE_UI.size),
                    line_height: Some(crate::tokens::TYPE_UI.line_height),
                    color: pal.text,
                    ..Default::default()
                });
                job.wrap.max_width = name_avail;
                job.wrap.max_rows = 1;
                job.wrap.break_anywhere = false;
                let galley = ui.fonts(|f| f.layout_job(job));
                ui.painter().galley(
                    egui::pos2(name_x, row_rect.center().y - crate::tokens::TYPE_UI.line_height / 2.0),
                    galley,
                    pal.text,
                );
                let dot_rect = Rect::from_center_size(
                    egui::pos2(dot_cx, row_rect.center().y),
                    egui::vec2(icons::ICON_MD, icons::ICON_MD),
                );
                paint_status_mark(ui.painter(), dot_rect, shape, dot_color);
                ui.interact(dot_rect, ui.id().with("vault_status_dot"), egui::Sense::hover())
                    .on_hover_text(dot_tip);
                ui.allocate_new_ui(egui::UiBuilder::new().max_rect(collapse_rect), |ui| {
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
                });
                ui.allocate_new_ui(egui::UiBuilder::new().max_rect(gear_rect), |ui| {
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
                });
                ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), crate::tokens::VAULT_ROW_H),
                    egui::Sense::hover(),
                );
            });

        // Vault switcher popup: directly ABOVE the bottom
        // vault row (Round 6 chunk 2), 4px gap, left edges
        // aligned. Trigger + gap + popover are one hover area
        // with a ~300ms close delay; clicking the row pins
        // it; Esc/outside click closes it.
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
                                if vault_name.is_some() {
                                    if item(ui, Icon::FolderPlus, "New folder") {
                                        it.vault_new_folder = Some(String::new());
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
        self.widgets_scroll_applied = scroll_applied;
        self.widgets_add_filter = add_filter;
        self.widgets_reset_confirm = reset_confirm;
        if toggle_editing {
            self.widgets_editing = !self.widgets_editing;
            self.widgets_reset_confirm = false;
        }
        // Detailed previews: collect finished reads, then ask
        // a background thread for visible rows that are
        // missing or stale (checked at most every 2s; the
        // sidebar never reads note bodies itself).
        if let Some(rx) = &self.widget_detail_rx {
            while let Ok(batch) = rx.try_recv() {
                for (rel, detail) in batch {
                    self.widget_detail_pending.remove(&rel);
                    self.widget_detail_cache.insert(rel, detail);
                }
            }
        }
        let detail_due = self
            .widget_detail_checked
            .is_none_or(|t| t.elapsed() >= std::time::Duration::from_secs(2));
        if detail_due && !detail_wanted.is_empty() {
            if let Some(vault) = &self.vault {
                let mut want: Vec<String> = Vec::new();
                for rel in &detail_wanted {
                    if self.widget_detail_pending.contains(rel) {
                        continue;
                    }
                    let mut path = vault.root.clone();
                    for part in rel.split('/').filter(|p| !p.is_empty()) {
                        path.push(part);
                    }
                    let fresh = self
                        .widget_detail_cache
                        .get(rel)
                        .is_some_and(|d| {
                            crate::widgets::detail_stamp(&path) == Some(d.stamp)
                        });
                    if !fresh {
                        want.push(rel.clone());
                    }
                }
                if !want.is_empty() {
                    for rel in &want {
                        self.widget_detail_pending.insert(rel.clone());
                    }
                    let root = vault.root.clone();
                    let (tx, rx) = std::sync::mpsc::channel();
                    self.widget_detail_rx = Some(rx);
                    std::thread::spawn(move || {
                        let batch: Vec<_> = want
                            .iter()
                            .filter_map(|rel| {
                                crate::widgets::read_note_detail(&root, rel)
                                    .map(|d| (rel.clone(), d))
                            })
                            .collect();
                        let _ = tx.send(batch);
                    });
                    ctx.request_repaint_after(std::time::Duration::from_millis(120));
                }
            }
            self.widget_detail_checked = Some(std::time::Instant::now());
        }
        if widgets_changed {
            self.widgets = widgets;
            self.widgets_dirty = true;
        }
        if let Some((id, insertion, defaults)) = it.reorder_widget {
            // Insertion index is in the pre-drag order; moving
            // down past itself shifts the landing slot by one.
            let ordered = self.widgets.ordered_ids(&defaults);
            let from = ordered.iter().position(|x| x == &id).unwrap_or(0);
            let to = if from < insertion {
                insertion.saturating_sub(1)
            } else {
                insertion
            };
            self.widgets.move_in_order(&defaults, &id, to);
            self.widgets_dirty = true;
        }
        if let Some(rel) = it.add_widget_folder {
            if self.widgets.add_extra_folder(&rel) {
                self.widgets_dirty = true;
                self.status = format!("Widget added for {rel}");
            }
        }
        if it.reset_widgets {
            self.widgets.reset_to_default();
            self.widgets_dirty = true;
            self.widgets_stack_generation += 1;
            self.widgets_scroll_applied.remove("stack");
            self.status = "Widgets reset to default".to_string();
        }
        self.save_widgets(false);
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
            self.widgets_dirty = true;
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
        if let Some((rel, dest)) = it.move_entry {
            self.vault_move(&rel, &dest);
        }
        if let Some(rel) = it.pin_toggle {
            self.toggle_pin_note(&rel);
        }
        if let Some((name, dest)) = it.restore_trash {
            self.vault_restore_trash(&name, &dest);
        }
        if let Some(rel) = it.reveal_folder {
            let id = crate::widgets::folder_widget_id(&rel);
            self.widgets.folded.insert(id, false);
            self.widgets_dirty = true;
        }
        self.note_meta_wanted.extend(meta_wanted);
        self.image_wanted.extend(image_wanted);
        if let Some(target) = it.change_icon {
            self.open_icon_picker(target);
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
                    // Same navigation as the open sidebar:
                    // with no tab strip the rail must still
                    // reach every centre view.
                    for (icon, tip, view) in [
                        (Icon::Home, "Home (Ctrl+H)", TabView::Home),
                        (Icon::Board, "Kanban", TabView::Board),
                        (Icon::Tasks, "To Do", TabView::Tasks),
                        (Icon::Calendar, "Calendar", TabView::Calendar),
                    ] {
                        if components::icon_button_active(
                            ui,
                            &pal,
                            icon,
                            tip,
                            self.active_view() == view,
                        )
                        .clicked()
                        {
                            go = Some(view);
                        }
                    }
                    if components::icon_button(ui, &pal, Icon::Search, "Search (Ctrl+K)").clicked() {
                        self.open_search();
                    }
                    if components::icon_button(ui, &pal, Icon::Plus, "New note (Ctrl+N)").clicked() {
                        create = true;
                    }
                    // Sync + help live in Settings.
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
