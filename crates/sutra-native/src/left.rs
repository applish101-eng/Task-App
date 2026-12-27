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
    // Widgets (Part C Step 1)
    move_entry: Option<(String, String)>, // (rel, dest folder)
    pin_toggle: Option<String>,
    restore_trash: Option<(String, String)>, // (trash name, dest folder)
    reveal_folder: Option<String>,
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
    it: &mut Intents,
) {
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), crate::tokens::ROW_H),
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
    if is_active {
        ui.painter().rect_filled(rect, crate::tokens::RADIUS_CONTROL, pal.accent_bg);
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
    if is_folder && !matches!(row, RowKind::Trash { .. }) {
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
        icons::chevron(ui.painter(), chev_rect, color, !is_collapsed);
    }
    let icon = if is_folder { Icon::Folder } else { Icon::Page };
    icons::paint(
        ui.painter(),
        icon,
        Rect::from_min_size(
            egui::pos2(icon_x, rect.center().y - icons::ICON_MD / 2.0),
            egui::vec2(icons::ICON_MD, icons::ICON_MD),
        ),
        if is_active { pal.text } else { pal.secondary },
    );
    let is_renaming = matches!((rename_buf.as_ref(), &rel_opt),
        (Some((rid, _)), Some(rel)) if rid == rel);
    if is_renaming {
        if let Some((_, buf)) = rename_buf.as_mut() {
            let edit_rect = Rect::from_min_size(
                egui::pos2(text_x, rect.top()),
                egui::vec2((rect.right() - text_x - 2.0).max(40.0), crate::tokens::ROW_H),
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
    // Name truncates with ellipsis; tooltip when cut.
    let avail = (rect.right() - text_x - crate::tokens::S2).max(20.0);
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
        egui::pos2(text_x, rect.center().y - crate::tokens::TYPE_UI.line_height / 2.0),
        galley,
        color,
    );
    if natural_w > avail {
        resp.clone().on_hover_text(&name);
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

/// Exact-enough block height for outer-stack viewport
/// culling (C8: draw only visible blocks). Mirrors
/// render_widget's layout: padding, header, gap, body.
fn widget_height(spec: &WidgetSpec, widgets: &crate::widgets::WidgetState) -> f32 {
    let chrome = crate::tokens::WIDGET_PAD * 2.0 + crate::tokens::ROW_H;
    if widgets.is_folded(&spec.id) {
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
    let body = ((spec.rows.len() + extra) as f32 * crate::tokens::ROW_H)
        .min(crate::tokens::WIDGET_MAX_BODY_H);
    chrome + crate::tokens::S1 + body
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
    it: &mut Intents,
) {
    let folded = widgets.is_folded(&spec.id);
    let (zone, hover, released) = components::drop_zone::<String, _>(ui, |ui| {
        egui::Frame::none()
            .fill(pal.surface)
            .rounding(crate::tokens::RADIUS_CARD)
            .inner_margin(egui::Margin::same(crate::tokens::WIDGET_PAD))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                // ---- header ----
                let header_rect = Rect::from_min_size(
                    ui.cursor().min,
                    egui::vec2(ui.available_width(), crate::tokens::ROW_H),
                );
                let header_hovered = ui.rect_contains_pointer(header_rect);
                let btn = crate::tokens::HIT_MIN;
                let chev_rect = Rect::from_min_size(
                    egui::pos2(header_rect.right() - btn, header_rect.top() + 2.0),
                    egui::vec2(btn, btn),
                );
                let more_rect = Rect::from_min_size(
                    egui::pos2(chev_rect.left() - btn, header_rect.top() + 2.0),
                    egui::vec2(btn, btn),
                );
                let plus_rect = Rect::from_min_size(
                    egui::pos2(more_rect.left() - btn, header_rect.top() + 2.0),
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
                icons::paint(
                    ui.painter(),
                    spec.icon,
                    Rect::from_min_size(
                        egui::pos2(header_rect.left(), header_rect.center().y - icons::ICON_MD / 2.0),
                        egui::vec2(icons::ICON_MD, icons::ICON_MD),
                    ),
                    pal.secondary,
                );
                let title_x = header_rect.left() + icons::ICON_MD + crate::tokens::S2;
                ui.painter().text(
                    egui::pos2(title_x, header_rect.center().y),
                    Align2::LEFT_CENTER,
                    &spec.title,
                    FontId::proportional(crate::tokens::TYPE_UI.size),
                    pal.text,
                );
                // Clay dot: folded block holding the active note.
                if folded && spec.contains_active {
                    let title_w = ui.fonts(|f| {
                        f.layout_no_wrap(
                            spec.title.clone(),
                            FontId::proportional(crate::tokens::TYPE_UI.size),
                            pal.text,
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
                // "..." menu (also the header right-click menu).
                let menu = |ui: &mut egui::Ui, it: &mut Intents| {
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
                        if ui.button("Rename folder").clicked() {
                            it.vault_start_rename = Some(rel.clone());
                            ui.close_menu();
                        }
                        if ui.button("Delete folder (move to Trash)").clicked() {
                            it.vault_delete = Some(rel.clone());
                            ui.close_menu();
                        }
                    }
                    // Layout + item limit arrive in Step 2.
                    ui.add_enabled(false, egui::Button::new("Layout (next step)"));
                    ui.add_enabled(false, egui::Button::new("Item limit (next step)"));
                };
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
                        |ui| menu(ui, it),
                    );
                    if inner.response.clicked() {
                        header_action = true;
                    }
                    inner.response.on_hover_text("Widget options");
                });
                let chev = header_icon_button(
                    ui,
                    pal,
                    chev_rect,
                    if folded { Icon::ChevronRight } else { Icon::ChevronDown },
                    true,
                    if folded { "Expand" } else { "Fold" },
                );
                if chev.clicked() || (name_resp.clicked() && !header_action) {
                    widgets.folded.insert(spec.id.clone(), !folded);
                    *widgets_changed = true;
                }
                name_resp.context_menu(|ui| menu(ui, it));
                // The "..." allocate_new_ui already advanced
                // the cursor by its 28px; top up to ROW_H.
                ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), crate::tokens::S1),
                    egui::Sense::hover(),
                );
                if folded {
                    return;
                }
                ui.add_space(crate::tokens::S1);
                // ---- body: rows, capped height, inner scroll ----
                if spec.rows.is_empty() {
                    ui.label(
                        RichText::new(spec.empty_text)
                            .size(crate::tokens::TYPE_CAPTION.size)
                            .color(pal.muted),
                    );
                    if let Some(folder) = &spec.new_note_folder {
                        if components::ghost_button(ui, pal, "+ New note").clicked() {
                            it.vault_new_note = Some(folder.clone());
                        }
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
                let body_h = ((spec.rows.len() + extra) as f32 * crate::tokens::ROW_H)
                    .min(crate::tokens::WIDGET_MAX_BODY_H);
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
                    crate::tokens::ROW_H,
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
                                    egui::vec2(ui.available_width(), crate::tokens::ROW_H),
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
                    paint_bottom_fade(ui, out.inner_rect, pal.surface);
                }
            });
    });
    // Drop highlight + commit for the whole block.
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
                    crate::tokens::RADIUS_CARD,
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

        let mut it = Intents::default();
        let mut toggle_left = false;
        let mut cycle_theme = false;
        let mut open_settings = false;
        let mut pick_appearance: Option<Appearance> = None;
        // Vault switcher popup anchor (vault card, painted after panel).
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
                ui.add_space(crate::tokens::S3);

                // ---- Vault card (fixed): icon, name, status
                // dot, gear. Click/hover opens the switcher
                // directly below it (Part C Step 1; replaces the
                // old bottom switcher row).
                let card_frame = egui::Frame::none()
                    .fill(pal.surface)
                    .rounding(crate::tokens::RADIUS_CARD)
                    .inner_margin(egui::Margin::same(crate::tokens::WIDGET_PAD))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = crate::tokens::S2;
                            let (icon_rect, _) = ui.allocate_exact_size(
                                egui::vec2(icons::ICON_MD, crate::tokens::ROW_H),
                                egui::Sense::hover(),
                            );
                            icons::paint(
                                ui.painter(),
                                Icon::Folder,
                                Rect::from_center_size(
                                    icon_rect.center(),
                                    egui::vec2(icons::ICON_MD, icons::ICON_MD),
                                ),
                                pal.secondary,
                            );
                            let name = vault_name.as_deref().unwrap_or("No vault");
                            let name_resp = ui.add(
                                egui::Label::new(
                                    RichText::new(name)
                                        .size(crate::tokens::TYPE_UI.size)
                                        .strong()
                                        .color(pal.text),
                                )
                                .sense(egui::Sense::click()),
                            );
                            if name_resp.clicked() {
                                switcher_clicked = true;
                            }
                            let (shape, dot_color, dot_tip) = self.status_dot();
                            let (dot_rect, dot_resp) = ui.allocate_exact_size(
                                egui::vec2(icons::ICON_MD, crate::tokens::ROW_H),
                                egui::Sense::hover(),
                            );
                            paint_status_mark(
                                ui.painter(),
                                Rect::from_center_size(
                                    dot_rect.center(),
                                    egui::vec2(icons::ICON_MD, icons::ICON_MD),
                                ),
                                shape,
                                dot_color,
                            );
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
                switcher_rect = Some(card_frame.response.rect);
                if card_frame.response.hovered() && ctx.input(|i| i.pointer.primary_clicked()) {
                    // Click anywhere on the card (gear handles
                    // itself above) pins the switcher open.
                    let pos = ctx.pointer_latest_pos();
                    if pos.is_some_and(|p| {
                        card_frame.response.rect.contains(p)
                            && p.x < card_frame.response.rect.right() - 44.0
                    }) {
                        switcher_clicked = true;
                    }
                }
                ui.add_space(crate::tokens::WIDGET_GAP);

                // ---- Widget stack (scrolls) ----
                // Reserve the Edit widgets button at the bottom.
                let stack_height = (ui.available_height() - 44.0).max(80.0);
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
                    });
                    // Recent: last 8 opened vault notes.
                    let mut rows: Vec<RowKind> = Vec::new();
                    for entry in &recents {
                        if rows.len() >= 8 {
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
                    });
                    // One widget per top-level folder.
                    for entry in &vault_tree {
                        if let crate::vault::VaultEntry::Folder { name, rel_path, children } = entry {
                            let id = crate::widgets::folder_widget_id(rel_path);
                            let cap = widgets.visible_cap(&id);
                            let rows: Vec<RowKind> =
                                crate::widgets::flatten_rows(children, &vault_collapsed, cap)
                                    .into_iter()
                                    .map(|(e, depth)| entry_row(e, depth))
                                    .collect();
                            specs.push(WidgetSpec {
                                total: crate::widgets::count_visible_rows(
                                    children,
                                    &vault_collapsed,
                                ),
                                contains_active: active_rel
                                    .as_ref()
                                    .is_some_and(|r| crate::widgets::tree_contains(children, r)),
                                id,
                                title: name.clone(),
                                icon: Icon::Folder,
                                drop: DropKind::Folder(rel_path.clone()),
                                new_note_folder: Some(rel_path.clone()),
                                folder_rel: Some(rel_path.clone()),
                                rows,
                                empty_text: "No notes yet",
                            });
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
                    });
                }
                let mut stack_area = egui::ScrollArea::vertical()
                    .id_salt("widget_stack")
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
                                    "Vault folder missing:\n{path}\nUse the vault card above to open or create a vault."
                                ))
                                .size(crate::tokens::TYPE_CAPTION.size)
                                .color(pal.error),
                            );
                        } else {
                            ui.label(
                                RichText::new(
                                    "Notes as plain .md files you own. Use the vault card above to open or create a vault.",
                                )
                                .size(crate::tokens::TYPE_CAPTION.size)
                                .color(pal.muted),
                            );
                        }
                    }
                    // C8: only blocks near the stack viewport
                    // are drawn; the rest reserve their height.
                    let mut block_y = ui.cursor().min.y - ui.max_rect().min.y;
                    for (i, spec) in specs.iter().enumerate() {
                        if i > 0 {
                            ui.add_space(crate::tokens::WIDGET_GAP);
                            block_y += crate::tokens::WIDGET_GAP;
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
                            &mut it,
                        );
                    }
                    if !archived_pages.is_empty() {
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
                ui.add_space(crate::tokens::WIDGET_GAP);
                // Edit widgets: Step 2 wires this up. Honestly
                // disabled until then (skill §8: tooltip says why).
                let edit_btn = ui.add_enabled(
                    false,
                    egui::Button::new(
                        RichText::new("Edit widgets")
                            .size(crate::tokens::TYPE_UI.size)
                            .color(pal.secondary),
                    )
                    .min_size(egui::vec2(ui.available_width(), crate::tokens::CONTROL_H)),
                );
                edit_btn.on_disabled_hover_text(
                    "Reorder, hide and layouts arrive in the next step",
                );
            });

        // Vault switcher popup: directly BELOW the vault card
        // (Part C Step 1), 4px gap, left edges aligned.
        // Trigger + gap + popover are one hover area with a
        // ~300ms close delay; clicking the card pins it;
        // Esc/outside click closes it.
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
                    .pivot(Align2::LEFT_TOP)
                    .fixed_pos(egui::pos2(
                        trigger.left(),
                        trigger.bottom() + crate::tokens::POPUP_GAP - rise,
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
        if widgets_changed {
            self.widgets = widgets;
            self.widgets_dirty = true;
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
