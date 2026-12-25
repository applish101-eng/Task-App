//! Kanban board — Board mode of the board workspace.
//!
//! One data set, three presentations (Board / Schedule / List, switched
//! in the header): cards are placements of tasks, so every view edits
//! the same tasks the calendar and Tasks list use.
//!
//! Board mode: columns are a small ordered workflow with pastel
//! identities, counts and menus (rename, reorder, collapse, delete).
//! Card faces are for scanning — title, priority chip, due chip, notes
//! marker. Clicking a card opens the detail editor (title, notes,
//! column, priority, start/due dates, completion).

use eframe::egui::{self, Color32, RichText};
use sutra_core::calendar::{ad_to_bs, format_bs_en, AdDate};

use crate::app::SutraApp;
use crate::components;
use crate::icons::Icon;
use crate::theme::{self, Palette};

pub const COL_W: f32 = 248.0;
pub const PRIORITIES: [&str; 5] = ["none", "low", "medium", "high", "urgent"];
pub const PRIORITY_LABELS: [&str; 5] = ["None", "Low", "Medium", "High", "Urgent"];

/// What is being dragged: a board card (by placement id) or a bare task
/// (schedule view, by task id).
#[derive(Clone, Debug)]
pub enum DragItem {
    Card(String),
    Task(String),
}

pub fn parse_ad(s: &str) -> Option<AdDate> {
    let mut parts = s.trim().split('-');
    let y: i32 = parts.next()?.parse().ok()?;
    let m: u32 = parts.next()?.parse().ok()?;
    let d: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let ad = AdDate { year: y, month: m, day: d };
    ad_to_bs(ad).ok().map(|_| ad)
}

pub fn due_label(iso: &str) -> Option<String> {
    let ad = parse_ad(iso)?;
    let bs = ad_to_bs(ad).ok()?;
    Some(format_bs_en(bs))
}

pub fn priority_dot(p: &str) -> Color32 {
    match p {
        "urgent" => Color32::from_rgb(201, 85, 62),
        "high" => Color32::from_rgb(217, 119, 87),
        "medium" => Color32::from_rgb(176, 154, 106),
        "low" => Color32::from_rgb(98, 153, 135),
        _ => Color32::from_rgb(135, 134, 127),
    }
}

pub fn priority_tint(pal: &Palette, p: &str) -> Color32 {
    match p {
        "urgent" => pal.pink,
        "high" => pal.peach,
        "medium" => pal.yellow,
        "low" => pal.sky,
        _ => pal.faint,
    }
}

/// A column's identity is a small dot, nothing more: the column
/// itself is one neutral ground for every column (colour belongs to
/// the work and to small marks, never to chrome, and never blue).
pub fn column_tint(pal: &Palette, name: &str, index: usize) -> (Color32, Color32) {
    let dot = match name {
        "Backlog" => Color32::from_rgb(169, 168, 192),
        "To Do" => Color32::from_rgb(98, 153, 135),
        "In Progress" => Color32::from_rgb(194, 161, 92),
        "In Review" => Color32::from_rgb(217, 154, 118),
        "Done" => Color32::from_rgb(120, 140, 93),
        _ => {
            let cycle = [
                Color32::from_rgb(98, 153, 135),  // mineral
                Color32::from_rgb(169, 168, 192), // heather
                Color32::from_rgb(194, 161, 92),  // tan
                Color32::from_rgb(217, 154, 118), // peach-dark
                Color32::from_rgb(120, 140, 93),  // olive
                Color32::from_rgb(217, 119, 87),  // clay
            ];
            cycle[index % cycle.len()]
        }
    };
    (dot, pal.faint)
}

/// Small pill used for priority / counts / metadata.
pub fn chip(ui: &mut egui::Ui, bg: Color32, dot: Option<Color32>, text: &str, text_color: Color32) {
    egui::Frame::none()
        .fill(bg)
        .rounding(crate::theme::R_SM)
        .inner_margin(egui::Margin::symmetric(6.0, 2.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if let Some(d) = dot {
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(7.0, 7.0), egui::Sense::hover());
                    ui.painter().circle_filled(rect.center(), 3.5, d);
                }
                ui.label(RichText::new(text).size(10.5).color(text_color));
            });
        });
}

/// The scanning face shared by board and schedule cards.
#[allow(clippy::too_many_arguments)]
pub fn task_card_face(
    ui: &mut egui::Ui,
    pal: &Palette,
    title: &str,
    priority: &str,
    start: Option<&str>,
    due: Option<&str>,
    has_notes: bool,
    done: bool,
    width: f32,
) {
    let shadow = if pal.dark {
        egui::epaint::Shadow {
            offset: egui::vec2(0.0, 1.0),
            blur: 5.0,
            spread: 0.0,
            color: Color32::from_rgba_unmultiplied(0, 0, 0, 70),
        }
    } else {
        egui::epaint::Shadow {
            offset: egui::vec2(0.0, 1.0),
            blur: 5.0,
            spread: 0.0,
            color: Color32::from_rgba_unmultiplied(40, 32, 24, 20),
        }
    };
    egui::Frame::none()
        .fill(pal.surface)
        .stroke(egui::Stroke::new(1.0, pal.border))
        .rounding(crate::theme::R_MD)
        .shadow(shadow)
        .inner_margin(egui::Margin::same(10.0))
        .show(ui, |ui| {
            // Every card spans the column: equal left and right edges,
            // never sized by its own content.
            ui.set_width(width);
            ui.set_min_width(width);
            // Title, at most two lines.
            let mut job = egui::text::LayoutJob::default();
            job.append(
                title,
                0.0,
                egui::TextFormat {
                    font_id: egui::FontId::proportional(13.0),
                    color: if done { pal.muted } else { pal.text },
                    strikethrough: if done {
                        egui::Stroke::new(1.0, pal.muted)
                    } else {
                        egui::Stroke::NONE
                    },
                    ..Default::default()
                },
            );
            job.wrap.max_width = width;
            job.wrap.max_rows = 2;
            let galley = ui.fonts(|f| f.layout_job(job));
            let (rect, _) = ui.allocate_exact_size(galley.size(), egui::Sense::hover());
            ui.painter().galley(rect.min, galley, pal.text);

            let has_meta = priority != "none" || due.is_some() || has_notes;
            if has_meta {
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                    if priority != "none" {
                        chip(
                            ui,
                            priority_tint(pal, priority),
                            Some(priority_dot(priority)),
                            priority,
                            pal.secondary,
                        );
                    }
                    if let Some(iso) = due {
                        if let Some(label) = due_label(iso) {
                            // Due-badge states (the Trello scheme):
                            // done = green, due today/tomorrow = amber,
                            // just overdue = solid red, long overdue =
                            // light pink, otherwise neutral.
                            let today = crate::calendar::today_ad();
                            let t_days = crate::schedule::days_from_civil(
                                today.year, today.month, today.day);
                            let d_days = parse_ad(iso).map(|d| {
                                crate::schedule::days_from_civil(d.year, d.month, d.day)
                            });
                            let (fill, fg): (Color32, Color32) = if done {
                                (pal.mint, if pal.dark {
                                    Color32::from_rgb(168, 191, 143)
                                } else {
                                    Color32::from_rgb(76, 96, 56)
                                })
                            } else {
                                match d_days {
                                    Some(d) if d < t_days && t_days - d >= 2 => {
                                        (pal.pink, theme::DANGER)
                                    }
                                    Some(d) if d < t_days => {
                                        (theme::DANGER, theme::CREAM)
                                    }
                                    Some(d) if d - t_days <= 1 => {
                                        (pal.yellow, if pal.dark {
                                            Color32::from_rgb(227, 201, 143)
                                        } else {
                                            Color32::from_rgb(138, 109, 47)
                                        })
                                    }
                                    _ => (pal.faint, pal.secondary),
                                }
                            };
                            // A range in one BS month reads short:
                            // "17 → 19 Mangsir 2083", never the month twice.
                            let text = match start {
                                Some(s) if Some(s) != due => {
                                    let short = (|| {
                                        let sad = parse_ad(s)?;
                                        let dad = parse_ad(iso)?;
                                        let sbs = ad_to_bs(sad).ok()?;
                                        let dbs = ad_to_bs(dad).ok()?;
                                        if sbs.year == dbs.year && sbs.month == dbs.month {
                                            Some(format!("{} → {label}", sbs.day))
                                        } else {
                                            None
                                        }
                                    })();
                                    match short.or_else(|| {
                                        due_label(s).map(|sl| format!("{sl} → {label}"))
                                    }) {
                                        Some(t) => t,
                                        None => label.clone(),
                                    }
                                }
                                _ => label,
                            };
                            chip(ui, fill, None, &text, fg);
                        }
                    }
                    if has_notes {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            let (rect, _) = ui.allocate_exact_size(
                                egui::vec2(crate::icons::ICON_SM, crate::icons::ICON_SM),
                                egui::Sense::hover(),
                            );
                            crate::icons::paint(ui.painter(), Icon::Page, rect, pal.muted);
                            ui.label(RichText::new("Notes").size(10.5).color(pal.muted));
                        });
                    }
                });
            }
        });
}

impl SutraApp {
    fn card_matches(&self, title: &str, priority: &str) -> bool {
        let q = self.board_search.trim().to_lowercase();
        if !q.is_empty() && !title.to_lowercase().contains(&q) {
            return false;
        }
        if let Some(p) = &self.board_priority_filter {
            if priority != p {
                return false;
            }
        }
        true
    }

    pub fn board_view(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal();

        // QA affordance: open a card's detail directly (screenshot checks).
        if !self.card_env_done {
            self.card_env_done = true;
            if let Ok(task_id) = std::env::var("SUTRA_OPEN_CARD") {
                if !task_id.is_empty() {
                    self.open_card_detail(&task_id);
                }
            }
        }

        ui.add_space(16.0);
        // ---- header ----
        // At narrow widths the counts subtitle is dropped so the search
        // field keeps a usable width (the header stays on one row).
        let narrow = ui.available_width() < 640.0;
        let mut create_new = false;
        ui.horizontal(|ui| {
            egui::Frame::none()
                .fill(pal.accent_bg)
                .rounding(crate::theme::R_MD)
                .inner_margin(egui::Margin::same(8.0))
                .show(ui, |ui| {
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(crate::icons::ICON_MD, crate::icons::ICON_MD), egui::Sense::hover());
                    crate::icons::paint(ui.painter(), Icon::Board, rect, pal.accent);
                });
            ui.vertical(|ui| {
                ui.label(RichText::new("Board").size(crate::theme::T_TITLE).strong().color(pal.text));
                if !narrow {
                    ui.label(
                        RichText::new(format!(
                            "{} cards · {} columns",
                            self.board_cards.len(),
                            self.board_columns.len()
                        ))
                        .size(12.0)
                        .color(pal.muted),
                    );
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if components::primary_button(ui, &pal, "New card").clicked() {
                    create_new = true;
                }
                // Priority filter: cycles All → Urgent → High → … → None.
                let filter_label = match &self.board_priority_filter {
                    None => "Priority: All".to_string(),
                    Some(p) => format!("Priority: {p}"),
                };
                if components::secondary_button(ui, &pal, &filter_label).clicked() {
                    self.board_priority_filter = match &self.board_priority_filter {
                        None => Some("urgent".to_string()),
                        Some(p) if p == "urgent" => Some("high".to_string()),
                        Some(p) if p == "high" => Some("medium".to_string()),
                        Some(p) if p == "medium" => Some("low".to_string()),
                        Some(p) if p == "low" => Some("none".to_string()),
                        _ => None,
                    };
                }
                ui.add(
                    egui::TextEdit::singleline(&mut self.board_search)
                        .hint_text("Search cards")
                        .desired_width(160.0),
                );
            });
        });
        if create_new {
            if let Some(first) = self.board_columns.first() {
                let col = first.id.clone();
                self.open_card_create(&col);
            }
        }
        ui.add_space(12.0);

        // ---- view selector + column tools ----
        // The new-column input stays collapsed behind its button (it
        // squeezed the header at narrow widths); clicking "Add column"
        // expands it in place, Enter/Add commits, Cancel/Esc closes it.
        let mut add_column = false;
        let mut cancel_add_column = false;
        ui.horizontal(|ui| {
            ui.allocate_ui_with_layout(
                egui::vec2(300.0, 28.0),
                egui::Layout::left_to_right(egui::Align::TOP),
                |ui| {
                    if let Some(idx) = components::segmented(
                        ui,
                        &pal,
                        &["Board", "Schedule", "List"],
                        self.board_mode as usize,
                    ) {
                        if idx as u8 != self.board_mode {
                            self.board_mode = idx as u8;
                            self.layout_dirty = true;
                        }
                    }
                },
            );
            if self.board_mode == 0 {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if self.adding_column {
                        if components::secondary_button(ui, &pal, "Cancel").clicked() {
                            cancel_add_column = true;
                        }
                        if components::secondary_button(ui, &pal, "Add").clicked() {
                            add_column = true;
                        }
                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut self.new_column_text)
                                .hint_text("Column name")
                                .desired_width(170.0),
                        );
                        if self.adding_column_focus {
                            resp.request_focus();
                            self.adding_column_focus = false;
                        }
                        if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            add_column = true;
                        }
                        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                            cancel_add_column = true;
                        }
                    } else if components::secondary_button(ui, &pal, "Add column").clicked() {
                        self.adding_column = true;
                        self.adding_column_focus = true;
                    }
                });
            }
        });
        if cancel_add_column {
            self.adding_column = false;
            self.new_column_text.clear();
        }
        if add_column {
            let name = self.new_column_text.trim().to_string();
            if !name.is_empty() {
                if let (Some(db), Some(board)) = (&self.db, &self.board_id) {
                    let _ = db.add_board_column(board, &name);
                }
                self.new_column_text.clear();
                self.reload_board();
            }
            self.adding_column = false;
        }
        ui.add_space(12.0);

        match self.board_mode {
            1 => self.schedule_view(ui),
            2 => self.list_view(ui),
            _ => self.board_columns_view(ui),
        }

        self.card_detail_window(ui.ctx());
    }
}

// ---------------------------------------------------------------------------
// Board mode: status columns
// ---------------------------------------------------------------------------

struct ColIntents {
    open_task: Option<String>,
    drop_move: Option<(String, String, usize)>,
    menu_move: Option<(String, String)>,
    rename_start: Option<String>,
    rename_commit: Option<(String, String)>,
    add_card_to: Option<String>,
    create_in: Option<String>,
    delete_col: Option<String>,
    move_col: Option<(String, i32)>,
    toggle_collapse: Option<String>,
}

impl Default for ColIntents {
    fn default() -> Self {
        Self {
            open_task: None,
            drop_move: None,
            menu_move: None,
            rename_start: None,
            rename_commit: None,
            add_card_to: None,
            create_in: None,
            delete_col: None,
            move_col: None,
            toggle_collapse: None,
        }
    }
}

impl SutraApp {
    fn board_columns_view(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal();
        let avail_h = ui.available_height();
        let columns = self.board_columns.clone();
        let mut it = ColIntents::default();

        egui::ScrollArea::horizontal()
            .id_salt("board_hscroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    for (idx, col) in columns.iter().enumerate() {
                        if self.collapsed_columns.contains(&col.id) {
                            self.collapsed_column(ui, &pal, col, avail_h, &mut it);
                        } else {
                            self.board_column(ui, &pal, col, idx, avail_h, &mut it);
                        }
                    }
                });
            });

        if let Some(task_id) = it.open_task {
            self.open_card_detail(&task_id);
        }
        if let Some(col_id) = it.create_in {
            self.open_card_create(&col_id);
        }
        if let Some((card_id, column_id, index)) = it.drop_move {
            if let Some(db) = &self.db {
                let _ = db.move_card(&card_id, &column_id, index);
            }
            self.reload_board();
        }
        if let Some((card_id, column_id)) = it.menu_move {
            if let Some(db) = &self.db {
                let _ = db.move_card(&card_id, &column_id, usize::MAX);
            }
            self.reload_board();
        }
        if let Some(col_id) = it.rename_start {
            let name = columns
                .iter()
                .find(|c| c.id == col_id)
                .map(|c| c.name.clone())
                .unwrap_or_default();
            self.renaming_column = Some((col_id, name));
        }
        if let Some((col_id, name)) = it.rename_commit {
            if let Some(db) = &self.db {
                let _ = db.rename_board_column(&col_id, &name);
            }
            self.renaming_column = None;
            self.reload_board();
        }
        if let Some(col_id) = it.add_card_to {
            let title = self
                .new_card_text
                .get(&col_id)
                .map(|s| s.trim().to_string())
                .unwrap_or_default();
            if !title.is_empty() {
                if let (Some(db), Some(board)) = (&self.db, &self.board_id) {
                    let _ = db.add_card(board, &col_id, &self.workspace_id, &title);
                }
                self.new_card_text.remove(&col_id);
                self.reload_board();
                self.reload_tasks();
            }
        }
        if let Some(col_id) = it.toggle_collapse {
            if !self.collapsed_columns.remove(&col_id) {
                self.collapsed_columns.insert(col_id);
            }
        }
        if let Some((col_id, dir)) = it.move_col {
            if let Some(db) = &self.db {
                let _ = db.move_board_column(&col_id, dir);
            }
            self.reload_board();
        }
        if let Some(col_id) = it.delete_col {
            if let Some(db) = &self.db {
                let _ = db.delete_board_column(&col_id);
            }
            self.reload_board();
        }
    }

    fn collapsed_column(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        col: &sutra_db::BoardColumn,
        avail_h: f32,
        it: &mut ColIntents,
    ) {
        let count = self.board_cards.iter().filter(|c| c.column_id == col.id).count();
        let idx = self.board_columns.iter().position(|c| c.id == col.id).unwrap_or(0);
        let (_dot, bg) = column_tint(pal, &col.name, idx);
        ui.allocate_ui_with_layout(
            egui::vec2(46.0, avail_h),
            egui::Layout::top_down(egui::Align::Center),
            |ui| {
                let resp = egui::Frame::none()
                    .fill(bg)
                    .rounding(crate::theme::R_MD)
                    .inner_margin(egui::Margin::symmetric(6.0, 10.0))
                    .show(ui, |ui| {
                        ui.set_width(34.0);
                        ui.set_height((avail_h - 20.0).max(60.0));
                        if components::icon_button(ui, pal, Icon::PanelLeft, "Expand column").clicked() {
                            it.toggle_collapse = Some(col.id.clone());
                        }
                        ui.add_space(8.0);
                        ui.label(RichText::new(format!("{count}")).size(11.5).strong().color(pal.secondary));
                        ui.add_space(8.0);
                        let stacked: String = col
                            .name
                            .chars()
                            .take(14)
                            .map(|c| c.to_string())
                            .collect::<Vec<_>>()
                            .join("\n");
                        ui.label(RichText::new(stacked).size(11.0).color(pal.secondary));
                    })
                    .response;
                if resp.clicked() {
                    it.toggle_collapse = Some(col.id.clone());
                }
            },
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn board_column(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        col: &sutra_db::BoardColumn,
        col_index: usize,
        avail_h: f32,
        it: &mut ColIntents,
    ) {
        let all_cards: Vec<sutra_db::BoardCard> = self
            .board_cards
            .iter()
            .filter(|c| c.column_id == col.id)
            .cloned()
            .collect();
        let cards: Vec<sutra_db::BoardCard> = all_cards
            .iter()
            .filter(|c| self.card_matches(&c.title, &c.priority))
            .cloned()
            .collect();
        let other_columns: Vec<(String, String)> = self
            .board_columns
            .iter()
            .filter(|c| c.id != col.id)
            .map(|c| (c.id.clone(), c.name.clone()))
            .collect();
        let (dot, bg) = column_tint(pal, &col.name, col_index);
        let filtering = !self.board_search.trim().is_empty() || self.board_priority_filter.is_some();

        ui.allocate_ui_with_layout(
            egui::vec2(COL_W, avail_h),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                egui::Frame::none()
                    .fill(bg)
                    .rounding(crate::theme::R_MD)
                    .inner_margin(egui::Margin::same(8.0))
                    .show(ui, |ui| {
                        ui.set_width(COL_W - 16.0);
                        // ---- header ----
                        let renaming_here =
                            matches!(&self.renaming_column, Some((id, _)) if id == &col.id);
                        if renaming_here {
                            let mut commit_name: Option<String> = None;
                            let mut cancel = false;
                            if let Some((_, buf)) = &mut self.renaming_column {
                                let resp = ui.add(
                                    egui::TextEdit::singleline(buf).desired_width(COL_W - 40.0),
                                );
                                resp.request_focus();
                                if resp.lost_focus() {
                                    if ui.input(|i| i.key_pressed(egui::Key::Enter))
                                        && !buf.trim().is_empty()
                                    {
                                        commit_name = Some(buf.trim().to_string());
                                    } else {
                                        cancel = true;
                                    }
                                }
                            }
                            if let Some(name) = commit_name {
                                it.rename_commit = Some((col.id.clone(), name));
                            } else if cancel {
                                self.renaming_column = None;
                            }
                        } else {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                let (drect, _) = ui.allocate_exact_size(
                                    egui::vec2(8.0, 8.0),
                                    egui::Sense::hover(),
                                );
                                ui.painter().circle_filled(drect.center(), 4.0, dot);
                                let resp = ui.label(
                                    RichText::new(&col.name).size(13.0).strong().color(pal.text),
                                );
                                chip(ui, pal.surface, None, &format!("{}", all_cards.len()), pal.muted);
                                if resp.double_clicked() {
                                    it.rename_start = Some(col.id.clone());
                                }
                                resp.context_menu(|ui| {
                                    if ui.button("Rename").clicked() {
                                        it.rename_start = Some(col.id.clone());
                                        ui.close_menu();
                                    }
                                    if ui.button("Move left").clicked() {
                                        it.move_col = Some((col.id.clone(), -1));
                                        ui.close_menu();
                                    }
                                    if ui.button("Move right").clicked() {
                                        it.move_col = Some((col.id.clone(), 1));
                                        ui.close_menu();
                                    }
                                    if ui.button("Collapse").clicked() {
                                        it.toggle_collapse = Some(col.id.clone());
                                        ui.close_menu();
                                    }
                                    ui.separator();
                                    if ui.button("Delete column (cards move to the first column)").clicked() {
                                        it.delete_col = Some(col.id.clone());
                                        ui.close_menu();
                                    }
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if components::icon_button(ui, pal, Icon::Plus, "New card in this column").clicked() {
                                            it.create_in = Some(col.id.clone());
                                        }
                                    },
                                );
                            });
                        }
                        ui.add_space(8.0);

                        // ---- cards in this column's drop zone ----
                        let mut card_rects: Vec<(String, egui::Rect)> = Vec::new();
                        let (zone, hover) = ui.dnd_drop_zone::<DragItem, _>(
                            egui::Frame::none(),
                            |ui| {
                                egui::ScrollArea::vertical()
                                    .id_salt(format!("col_scroll_{}", col.id))
                                    .max_height((avail_h - 150.0).max(80.0))
                                    .auto_shrink([false, true])
                                    .show(ui, |ui| {
                                        ui.set_width(COL_W - 16.0);
                                        if cards.is_empty() {
                                            ui.label(
                                                RichText::new(if filtering {
                                                    "No cards match the filter."
                                                } else {
                                                    "No cards yet. Add one below, or drop a card here."
                                                })
                                                .size(12.0)
                                                .color(pal.muted),
                                            );
                                            ui.add_space(4.0);
                                        }
                                        for card in &cards {
                                            let inner = ui.dnd_drag_source(
                                                egui::Id::new(("card", &card.card_id)),
                                                DragItem::Card(card.card_id.clone()),
                                                |ui| {
                                                    task_card_face(
                                                        ui,
                                                        pal,
                                                        &card.title,
                                                        &card.priority,
                                                        card.start_date.as_deref(),
                                                        card.due_date.as_deref(),
                                                        !card.description.trim().is_empty(),
                                                        card.status == "done",
                                                        COL_W - 36.0,
                                                    );
                                                },
                                            );
                                            card_rects.push((card.card_id.clone(), inner.response.rect));
                                            if inner.response.clicked() {
                                                it.open_task = Some(card.task_id.clone());
                                            }
                                            inner.response.context_menu(|ui| {
                                                ui.label(RichText::new("Move to").size(11.5).color(pal.muted));
                                                for (cid, cname) in &other_columns {
                                                    if ui.button(cname).clicked() {
                                                        it.menu_move = Some((card.card_id.clone(), cid.clone()));
                                                        ui.close_menu();
                                                    }
                                                }
                                            });
                                            ui.add_space(8.0);
                                        }
                                    });
                            },
                        );
                        if hover.is_some() {
                            ui.painter().rect_stroke(
                                zone.response.rect,
                                crate::theme::R_MD,
                                egui::Stroke::new(1.5, pal.accent),
                            );
                        }
                        if let Some(payload) = zone.response.dnd_release_payload::<DragItem>() {
                            if let DragItem::Card(card_id) = &*payload {
                                let pos = ui.ctx().pointer_latest_pos().unwrap_or_default();
                                let others: Vec<&egui::Rect> = card_rects
                                    .iter()
                                    .filter(|(cid, _)| cid != card_id)
                                    .map(|(_, rect)| rect)
                                    .collect();
                                let index = others
                                    .iter()
                                    .position(|rect| pos.y < rect.center().y)
                                    .unwrap_or(others.len());
                                it.drop_move = Some((card_id.clone(), col.id.clone(), index));
                            }
                        }

                        ui.add_space(8.0);
                        // ---- quick add ----
                        let text = self.new_card_text.entry(col.id.clone()).or_default();
                        let resp = ui.add(
                            egui::TextEdit::singleline(text)
                                .hint_text("Add a card…")
                                .desired_width(COL_W - 16.0),
                        );
                        if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            it.add_card_to = Some(col.id.clone());
                        }
                    });
            },
        );
    }
}

// ---------------------------------------------------------------------------
// Card / task detail editor (shared by Board, Schedule, List and Calendar)
// ---------------------------------------------------------------------------

impl SutraApp {
    /// Detail editor for the open card/task: title, column, priority,
    /// start + due dates, completion and — the point — the work's notes.
    /// Also serves create mode (a new card in a chosen column).
    pub fn card_detail_window(&mut self, ctx: &egui::Context) {
        let creating = self.creating_card.is_some();
        if !creating && self.open_card.is_none() {
            return;
        }
        let pal = self.pal();
        // If the task vanished (deleted elsewhere), close quietly.
        if !creating {
            let tid = self.open_card.clone().unwrap_or_default();
            let exists = self.card_of(&tid).is_some()
                || self.tasks.iter().any(|t| t.id == tid);
            if !exists {
                self.open_card = None;
                return;
            }
        }
        let mut open = true;
        let mut do_save = false;
        let mut do_delete = false;
        let mut do_close = false;
        egui::Window::new("")
            .id(egui::Id::new("card_detail"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .fixed_size(egui::vec2(540.0, 600.0))
            .frame(
                egui::Frame::none()
                    .fill(pal.elevated)
                    .stroke(egui::Stroke::new(1.0, pal.border))
                    .rounding(crate::theme::R_LG)
                    .inner_margin(egui::Margin::same(18.0)),
            )
            .open(&mut open)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(if creating { "New card" } else { "Card" })
                            .size(12.0)
                            .strong()
                            .color(pal.muted),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if components::icon_button(ui, &pal, Icon::X, "Close").clicked() {
                            do_close = true;
                        }
                    });
                });
                ui.add_space(4.0);
                ui.add(
                    egui::TextEdit::singleline(&mut self.card_title_buf)
                        .font(egui::TextStyle::Heading)
                        .frame(false)
                        .hint_text("Card title")
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(8.0);
                ui.checkbox(&mut self.card_done, "Mark complete");
                ui.add_space(8.0);

                // Column (board placement).
                components::section_label(ui, &pal, "Column");
                ui.horizontal_wrapped(|ui| {
                    for col in self.board_columns.clone() {
                        let selected = self.card_column_id == col.id;
                        if ui.selectable_label(selected, &col.name).clicked() {
                            self.card_column_id = col.id.clone();
                        }
                    }
                });
                ui.add_space(12.0);

                // Priority.
                components::section_label(ui, &pal, "Priority");
                let cur = PRIORITIES
                    .iter()
                    .position(|p| *p == self.card_priority)
                    .unwrap_or(0);
                ui.allocate_ui_with_layout(
                    egui::vec2(340.0, 28.0),
                    egui::Layout::left_to_right(egui::Align::TOP),
                    |ui| {
                        if let Some(idx) = components::segmented(ui, &pal, &PRIORITY_LABELS, cur) {
                            self.card_priority = PRIORITIES[idx].to_string();
                        }
                    },
                );
                ui.add_space(12.0);

                // Start + due dates (AD), each with its BS reading.
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        components::section_label(ui, &pal, "Start date");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.card_start_buf)
                                .hint_text("YYYY-MM-DD")
                                .desired_width(120.0),
                        );
                        if let Some(label) = due_label(&self.card_start_buf) {
                            ui.label(RichText::new(label).size(12.0).color(pal.secondary));
                        }
                    });
                    ui.add_space(20.0);
                    ui.vertical(|ui| {
                        components::section_label(ui, &pal, "Due date");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.card_due_buf)
                                .hint_text("YYYY-MM-DD")
                                .desired_width(120.0),
                        );
                        if let Some(label) = due_label(&self.card_due_buf) {
                            ui.label(RichText::new(label).size(12.0).color(pal.secondary));
                        } else if !self.card_due_buf.trim().is_empty() {
                            ui.label(
                                RichText::new("Use YYYY-MM-DD")
                                    .size(12.0)
                                    .color(theme::DANGER),
                            );
                        }
                    });
                });
                ui.add_space(12.0);

                // Notes — the work's context.
                components::section_label(ui, &pal, "Notes");
                ui.add(
                    egui::TextEdit::multiline(&mut self.card_notes_buf)
                        .hint_text("Write notes about this work — what it is, what done looks like, links, next steps…")
                        .desired_width(f32::INFINITY)
                        .desired_rows(8),
                );
                if let Some(err) = &self.card_err {
                    ui.add_space(8.0);
                    ui.label(RichText::new(err).size(12.0).color(theme::DANGER));
                }
                ui.add_space(16.0);

                ui.horizontal(|ui| {
                    if !creating {
                        if self.card_delete_armed {
                            if ui
                                .add(egui::Button::new(
                                    RichText::new("Delete this card for good?")
                                        .color(theme::DANGER),
                                ))
                                .clicked()
                            {
                                do_delete = true;
                            }
                            if ui.button("Keep").clicked() {
                                self.card_delete_armed = false;
                            }
                        } else if ui.button("Delete card").clicked() {
                            self.card_delete_armed = true;
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if components::primary_button(ui, &pal, "Save").clicked() {
                            do_save = true;
                        }
                        if components::secondary_button(ui, &pal, "Cancel").clicked() {
                            do_close = true;
                        }
                    });
                });
            });

        if !open {
            do_close = true;
        }
        if do_close {
            self.open_card = None;
            self.creating_card = None;
            self.card_err = None;
            return;
        }
        if do_delete {
            if let (Some(db), Some(tid)) = (&self.db, &self.open_card) {
                let _ = db.delete_task(tid);
            }
            self.open_card = None;
            self.reload_board();
            self.reload_tasks();
            return;
        }
        if do_save {
            let title = self.card_title_buf.trim().to_string();
            if title.is_empty() {
                self.card_err = Some("The card needs a title.".to_string());
                return;
            }
            let parse_field = |buf: &str| -> Option<Option<String>> {
                let t = buf.trim();
                if t.is_empty() {
                    Some(None)
                } else if parse_ad(t).is_some() {
                    Some(Some(t.to_string()))
                } else {
                    None
                }
            };
            let (Some(start), Some(due)) = (
                parse_field(&self.card_start_buf),
                parse_field(&self.card_due_buf),
            ) else {
                self.card_err =
                    Some("Dates must be valid and written as YYYY-MM-DD.".to_string());
                return;
            };
            let Some(db) = &self.db else { return };
            if creating {
                let Some(board) = self.board_id.clone() else { return };
                let column = if self.card_column_id.is_empty() {
                    self.board_columns.first().map(|c| c.id.clone())
                } else {
                    Some(self.card_column_id.clone())
                };
                let Some(column) = column else { return };
                if let Ok(task_id) = db.add_card(&board, &column, &self.workspace_id, &title) {
                    let _ = db.update_task_details(
                        &task_id,
                        &title,
                        &self.card_notes_buf,
                        &self.card_priority,
                        start.as_deref(),
                        due.as_deref(),
                    );
                    if self.card_done {
                        let _ = db.set_task_status(&task_id, "done");
                    }
                }
            } else if let Some(task_id) = self.open_card.clone() {
                let _ = db.update_task_details(
                    &task_id,
                    &title,
                    &self.card_notes_buf,
                    &self.card_priority,
                    start.as_deref(),
                    due.as_deref(),
                );
                let current_done = self
                    .tasks
                    .iter()
                    .find(|t| t.id == task_id)
                    .map(|t| t.status == "done")
                    .unwrap_or(false);
                if self.card_done != current_done {
                    let _ = db.set_task_status(
                        &task_id,
                        if self.card_done { "done" } else { "todo" },
                    );
                }
                // Placement: move an existing card, or place an unplaced task.
                if !self.card_column_id.is_empty() {
                    match self.card_of(&task_id) {
                        Some(card) if card.column_id != self.card_column_id => {
                            let _ = db.move_card(&card.card_id, &self.card_column_id, usize::MAX);
                        }
                        None => {
                            if let Some(board) = &self.board_id {
                                let _ = db.place_task_on_board(
                                    board,
                                    &task_id,
                                    &self.card_column_id,
                                );
                            }
                        }
                        _ => {}
                    }
                }
            }
            self.open_card = None;
            self.creating_card = None;
            self.card_err = None;
            self.reload_board();
            self.reload_tasks();
        }
    }
}
