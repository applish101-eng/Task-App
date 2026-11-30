//! Kanban board view.
//!
//! Design (from standard Kanban practice): columns are a small, ordered
//! set of workflow states with a card count in each header; a card face
//! is for scanning — title first, then only high-signal metadata
//! (priority, due date, a notes marker). Everything else lives in the
//! card detail editor, which opens on click and holds the task's notes.
//!
//! Cards are placements of tasks (sutra-db `boards` module), so edits
//! here are the same data the Tasks list and search see. Cards move by
//! drag-and-drop, by the column picker in the detail editor, or by the
//! card's right-click menu.

use eframe::egui::{self, Color32, RichText};
use sutra_core::calendar::{ad_to_bs, format_bs_en, AdDate};
use sutra_db::BoardCard;

use crate::app::SutraApp;
use crate::components;
use crate::icons::Icon;
use crate::theme::{self, Palette};

const COL_W: f32 = 274.0;
const PRIORITIES: [&str; 5] = ["none", "low", "medium", "high", "urgent"];
const PRIORITY_LABELS: [&str; 5] = ["None", "Low", "Medium", "High", "Urgent"];

fn priority_color(p: &str) -> Color32 {
    match p {
        "urgent" => Color32::from_rgb(198, 40, 40),
        "high" => Color32::from_rgb(217, 119, 6),
        "medium" => Color32::from_rgb(161, 130, 10),
        _ => Color32::from_rgb(128, 128, 128),
    }
}

fn parse_ad(s: &str) -> Option<AdDate> {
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

fn due_label(iso: &str) -> Option<String> {
    let ad = parse_ad(iso)?;
    let bs = ad_to_bs(ad).ok()?;
    Some(format_bs_en(bs))
}

impl SutraApp {
    pub fn board_view(&mut self, ui: &mut egui::Ui) {
        let pal = theme::palette(self.dark);

        // QA affordance: open a card's detail directly (used for
        // screenshot checks, like SUTRA_DARK).
        if !self.card_env_done {
            self.card_env_done = true;
            if let Ok(task_id) = std::env::var("SUTRA_OPEN_CARD") {
                if !task_id.is_empty() {
                    self.open_card_detail(&task_id);
                }
            }
        }

        ui.add_space(18.0);
        // ---- header ----
        let mut add_column = false;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Board").size(24.0).strong().color(pal.text));
            ui.label(
                RichText::new(format!("{} cards · {} columns", self.board_cards.len(), self.board_columns.len()))
                    .size(12.5)
                    .color(pal.muted),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if components::secondary_button(ui, &pal, "Add column").clicked() {
                    add_column = true;
                }
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut self.new_column_text)
                        .hint_text("New column name")
                        .desired_width(150.0),
                );
                if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    add_column = true;
                }
            });
        });
        if add_column {
            let name = self.new_column_text.trim().to_string();
            if !name.is_empty() {
                if let (Some(db), Some(board)) = (&self.db, &self.board_id) {
                    let _ = db.add_board_column(board, &name);
                }
                self.new_column_text.clear();
                self.reload_board();
            }
        }
        ui.add_space(12.0);

        // ---- columns ----
        let avail_h = ui.available_height();
        let columns = self.board_columns.clone();
        let mut open_task: Option<String> = None;
        let mut drop_move: Option<(String, String, usize)> = None; // card_id, column_id, index
        let mut menu_move: Option<(String, String)> = None; // card_id, column_id
        let mut rename_start: Option<String> = None;
        let mut rename_commit: Option<(String, String)> = None;
        let mut add_card_to: Option<String> = None;

        egui::ScrollArea::horizontal()
            .id_salt("board_hscroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    for col in &columns {
                        self.board_column(
                            ui,
                            &pal,
                            col,
                            avail_h,
                            &mut open_task,
                            &mut drop_move,
                            &mut menu_move,
                            &mut rename_start,
                            &mut rename_commit,
                            &mut add_card_to,
                        );
                    }
                });
            });

        if let Some(task_id) = open_task {
            self.open_card_detail(&task_id);
        }
        if let Some((card_id, column_id, index)) = drop_move {
            if let Some(db) = &self.db {
                let _ = db.move_card(&card_id, &column_id, index);
            }
            self.reload_board();
        }
        if let Some((card_id, column_id)) = menu_move {
            if let Some(db) = &self.db {
                let _ = db.move_card(&card_id, &column_id, usize::MAX);
            }
            self.reload_board();
        }
        if let Some(col_id) = rename_start {
            let name = columns
                .iter()
                .find(|c| c.id == col_id)
                .map(|c| c.name.clone())
                .unwrap_or_default();
            self.renaming_column = Some((col_id, name));
        }
        if let Some((col_id, name)) = rename_commit {
            if let Some(db) = &self.db {
                let _ = db.rename_board_column(&col_id, &name);
            }
            self.renaming_column = None;
            self.reload_board();
        }
        if let Some(col_id) = add_card_to {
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

        self.card_detail_window(ui.ctx());
    }

    #[allow(clippy::too_many_arguments)]
    fn board_column(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        col: &sutra_db::BoardColumn,
        avail_h: f32,
        open_task: &mut Option<String>,
        drop_move: &mut Option<(String, String, usize)>,
        menu_move: &mut Option<(String, String)>,
        rename_start: &mut Option<String>,
        rename_commit: &mut Option<(String, String)>,
        add_card_to: &mut Option<String>,
    ) {
        let cards: Vec<BoardCard> = self
            .board_cards
            .iter()
            .filter(|c| c.column_id == col.id)
            .cloned()
            .collect();
        let other_columns: Vec<(String, String)> = self
            .board_columns
            .iter()
            .filter(|c| c.id != col.id)
            .map(|c| (c.id.clone(), c.name.clone()))
            .collect();

        ui.allocate_ui_with_layout(
            egui::vec2(COL_W, avail_h),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                egui::Frame::none()
                    .fill(pal.faint)
                    .rounding(10.0)
                    .inner_margin(egui::Margin::same(10.0))
                    .show(ui, |ui| {
                        ui.set_width(COL_W - 20.0);
                        // Header: name (double-click to rename) + count.
                        let renaming_here = matches!(&self.renaming_column, Some((id, _)) if id == &col.id);
                        if renaming_here {
                            let mut commit_name: Option<String> = None;
                            let mut cancel = false;
                            if let Some((_, buf)) = &mut self.renaming_column {
                                let resp = ui.add(
                                    egui::TextEdit::singleline(buf)
                                        .desired_width(COL_W - 40.0),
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
                                *rename_commit = Some((col.id.clone(), name));
                            } else if cancel {
                                self.renaming_column = None;
                            }
                        } else {
                            ui.horizontal(|ui| {
                                let resp = ui.label(
                                    RichText::new(&col.name).size(13.0).strong().color(pal.text),
                                );
                                if resp.double_clicked() {
                                    *rename_start = Some(col.id.clone());
                                }
                                ui.label(
                                    RichText::new(format!("{}", cards.len()))
                                        .size(11.5)
                                        .color(pal.muted),
                                );
                            });
                        }
                        ui.add_space(8.0);

                        // Cards, inside this column's drop zone.
                        let mut card_rects: Vec<(String, egui::Rect)> = Vec::new();
                        let frame = egui::Frame::none();
                        let (zone, _hover) = ui.dnd_drop_zone::<String, _>(frame, |ui| {
                            egui::ScrollArea::vertical()
                                .id_salt(format!("col_scroll_{}", col.id))
                                .max_height((avail_h - 150.0).max(80.0))
                                .auto_shrink([false, true])
                                .show(ui, |ui| {
                                    ui.set_width(COL_W - 20.0);
                                    if cards.is_empty() {
                                        ui.label(
                                            RichText::new("No cards yet. Add one below, or drop a card here.")
                                                .size(12.0)
                                                .color(pal.muted),
                                        );
                                        ui.add_space(4.0);
                                    }
                                    for card in &cards {
                                        let inner = ui.dnd_drag_source(
                                            egui::Id::new(("card", &card.card_id)),
                                            card.card_id.clone(),
                                            |ui| {
                                                Self::card_face(ui, pal, card);
                                            },
                                        );
                                        card_rects.push((card.card_id.clone(), inner.response.rect));
                                        if inner.response.clicked() {
                                            *open_task = Some(card.task_id.clone());
                                        }
                                        inner.response.context_menu(|ui| {
                                            ui.label(RichText::new("Move to").size(11.5).color(pal.muted));
                                            for (cid, cname) in &other_columns {
                                                if ui.button(cname).clicked() {
                                                    *menu_move =
                                                        Some((card.card_id.clone(), cid.clone()));
                                                    ui.close_menu();
                                                }
                                            }
                                        });
                                        ui.add_space(6.0);
                                    }
                                });
                        });
                        if let Some(payload) = zone.response.dnd_release_payload::<String>() {
                            let pos = ui.ctx().pointer_latest_pos().unwrap_or_default();
                            // Index counts positions among the *other* cards,
                            // matching move_card's semantics.
                            let others: Vec<&egui::Rect> = card_rects
                                .iter()
                                .filter(|(cid, _)| cid != &*payload)
                                .map(|(_, rect)| rect)
                                .collect();
                            let index = others
                                .iter()
                                .position(|rect| pos.y < rect.center().y)
                                .unwrap_or(others.len());
                            *drop_move = Some(((*payload).clone(), col.id.clone(), index));
                        }

                        ui.add_space(6.0);
                        // Quick add.
                        let text = self.new_card_text.entry(col.id.clone()).or_default();
                        let resp = ui.add(
                            egui::TextEdit::singleline(text)
                                .hint_text("Add a card…")
                                .desired_width(COL_W - 20.0),
                        );
                        if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            *add_card_to = Some(col.id.clone());
                        }
                    });
            },
        );
    }

    /// The scanning face of a card: title, then small metadata.
    fn card_face(ui: &mut egui::Ui, pal: &Palette, card: &BoardCard) {
        egui::Frame::none()
            .fill(pal.surface)
            .stroke(egui::Stroke::new(1.0, pal.border))
            .rounding(8.0)
            .inner_margin(egui::Margin::same(10.0))
            .show(ui, |ui| {
                ui.set_width(COL_W - 42.0);
                ui.label(RichText::new(&card.title).size(13.5).color(pal.text));
                let has_meta = card.priority != "none"
                    || card.due_date.is_some()
                    || !card.description.trim().is_empty();
                if has_meta {
                    ui.add_space(5.0);
                    ui.horizontal(|ui| {
                        if card.priority != "none" {
                            let (dot, _) = ui.allocate_exact_size(
                                egui::vec2(8.0, 8.0),
                                egui::Sense::hover(),
                            );
                            ui.painter()
                                .circle_filled(dot.center(), 4.0, priority_color(&card.priority));
                            ui.label(
                                RichText::new(&card.priority)
                                    .size(11.0)
                                    .color(priority_color(&card.priority)),
                            );
                        }
                        if let Some(iso) = &card.due_date {
                            if let Some(label) = due_label(iso) {
                                ui.label(RichText::new(label).size(11.0).color(pal.secondary));
                            }
                        }
                        if !card.description.trim().is_empty() {
                            let (rect, _) = ui.allocate_exact_size(
                                egui::vec2(13.0, 13.0),
                                egui::Sense::hover(),
                            );
                            crate::icons::paint(ui.painter(), Icon::Page, rect, pal.muted);
                            ui.label(RichText::new("Notes").size(11.0).color(pal.muted));
                        }
                    });
                }
            });
    }

    /// Detail editor for the open card: title, column, priority, due
    /// date and — the point of the view — the work's notes.
    fn card_detail_window(&mut self, ctx: &egui::Context) {
        let Some(task_id) = self.open_card.clone() else {
            return;
        };
        let pal = theme::palette(self.dark);
        // If the card vanished (deleted elsewhere), close quietly.
        if self.card_of(&task_id).is_none() {
            self.open_card = None;
            return;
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
            .fixed_size(egui::vec2(540.0, 560.0))
            .frame(
                egui::Frame::none()
                    .fill(pal.elevated)
                    .stroke(egui::Stroke::new(1.0, pal.border))
                    .rounding(12.0)
                    .inner_margin(egui::Margin::same(18.0)),
            )
            .open(&mut open)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Card").size(12.0).strong().color(pal.muted));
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
                ui.add_space(12.0);

                // Column picker.
                components::section_label(ui, &pal, "Column");
                ui.horizontal_wrapped(|ui| {
                    for col in self.board_columns.clone() {
                        let selected = self.card_column_id == col.id;
                        let resp = ui.selectable_label(selected, &col.name);
                        if resp.clicked() {
                            self.card_column_id = col.id.clone();
                        }
                    }
                });
                ui.add_space(10.0);

                // Priority.
                components::section_label(ui, &pal, "Priority");
                let cur = PRIORITIES.iter().position(|p| *p == self.card_priority).unwrap_or(0);
                ui.allocate_ui_with_layout(
                    egui::vec2(340.0, 28.0),
                    egui::Layout::left_to_right(egui::Align::TOP),
                    |ui| {
                        if let Some(idx) = components::segmented(ui, &pal, &PRIORITY_LABELS, cur) {
                            self.card_priority = PRIORITIES[idx].to_string();
                        }
                    },
                );
                ui.add_space(10.0);

                // Due date (AD), with its BS reading beside it.
                components::section_label(ui, &pal, "Due date");
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.card_due_buf)
                            .hint_text("YYYY-MM-DD")
                            .desired_width(120.0),
                    );
                    if let Some(label) = due_label(&self.card_due_buf) {
                        ui.label(RichText::new(label).size(12.5).color(pal.secondary));
                    } else if !self.card_due_buf.trim().is_empty() {
                        ui.label(
                            RichText::new("Use YYYY-MM-DD")
                                .size(12.0)
                                .color(priority_color("urgent")),
                        );
                    }
                });
                ui.add_space(10.0);

                // Notes — the work's context.
                components::section_label(ui, &pal, "Notes");
                ui.add(
                    egui::TextEdit::multiline(&mut self.card_notes_buf)
                        .hint_text("Write notes about this work — what it is, what done looks like, links, next steps…")
                        .desired_width(f32::INFINITY)
                        .desired_rows(9),
                );
                if let Some(err) = &self.card_err {
                    ui.add_space(6.0);
                    ui.label(RichText::new(err).size(12.0).color(priority_color("urgent")));
                }
                ui.add_space(14.0);

                ui.horizontal(|ui| {
                    if self.card_delete_armed {
                        if ui
                            .add(egui::Button::new(
                                RichText::new("Delete this card for good?")
                                    .color(priority_color("urgent")),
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
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if components::primary_button(ui, "Save").clicked() {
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
            self.card_err = None;
            return;
        }
        if do_delete {
            if let Some(db) = &self.db {
                let _ = db.delete_task(&task_id);
            }
            self.open_card = None;
            self.reload_board();
            self.reload_tasks();
            return;
        }
        if do_save {
            let due_trim = self.card_due_buf.trim().to_string();
            let due: Option<String> = if due_trim.is_empty() {
                None
            } else if parse_ad(&due_trim).is_some() {
                Some(due_trim.clone())
            } else {
                self.card_err = Some("Due date must be a valid date as YYYY-MM-DD.".to_string());
                return;
            };
            let title = self.card_title_buf.trim().to_string();
            if title.is_empty() {
                self.card_err = Some("The card needs a title.".to_string());
                return;
            }
            let current_column = self.card_of(&task_id).map(|c| c.column_id.clone());
            if let Some(db) = &self.db {
                let _ = db.update_task_details(
                    &task_id,
                    &title,
                    &self.card_notes_buf,
                    &self.card_priority,
                    due.as_deref(),
                );
                if current_column.as_deref() != Some(self.card_column_id.as_str()) {
                    if let Some(card) = self.card_of(&task_id) {
                        let card_id = card.card_id.clone();
                        let _ = db.move_card(&card_id, &self.card_column_id, usize::MAX);
                    }
                }
            }
            self.open_card = None;
            self.card_err = None;
            self.reload_board();
            self.reload_tasks();
        }
    }
}
