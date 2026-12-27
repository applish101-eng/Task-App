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
use crate::theme::Palette;
use crate::tokens::{self, color, DueState};

/// Column width (§2.2: 240-280px, equal width, 12px gaps).
/// 240 is what fits three full columns at 1365px with the
/// default panels: 1365 - 232 left - 288 right - 2x44 centre
/// margin = 757 available; 3x240 + 2x12 gaps = 744 <= 757.
/// (248 needed 768 and clipped the third column.)
pub const COL_W: f32 = 240.0;
pub const COL_GAP: f32 = tokens::S3;

/// How many full columns fit in `available` (§2.2 proof).
pub fn columns_fit(available: f32, col_w: f32, gap: f32) -> usize {
    if available < col_w {
        return 0;
    }
    ((available + gap) / (col_w + gap)).floor() as usize
}

#[cfg(test)]
mod column_fit_tests {
    use super::{columns_fit, COL_GAP, COL_W};

    #[test]
    fn three_full_columns_at_1365_with_default_panels() {
        assert!((240.0..=280.0).contains(&COL_W));
        assert_eq!(COL_GAP, 12.0);
        // 1365 window - 232 left - 288 right (default) - 2x44
        // centre margin = 757 for the columns.
        let available = 1365.0 - 232.0 - 288.0 - 2.0 * 44.0;
        assert_eq!(available, 757.0);
        assert!(3.0 * COL_W + 2.0 * COL_GAP <= available);
        assert_eq!(columns_fit(available, COL_W, COL_GAP), 3);
        // Narrow window: columns scroll instead of shrinking.
        assert_eq!(columns_fit(292.0, COL_W, COL_GAP), 1);
        assert_eq!(columns_fit(100.0, COL_W, COL_GAP), 0);
    }
}
pub const PRIORITIES: [&str; 5] = ["none", "low", "medium", "high", "urgent"];
pub const PRIORITY_LABELS: [&str; 5] = ["None", "Low", "Medium", "High", "Urgent"];

/// Visible board names in one place: Phase 4 renames "Board" to
/// "Kanban" (title, tab, switcher) by changing these two
/// constants and the tab label — no other string surgery.
pub const BOARD_TITLE: &str = "Kanban";
pub const BOARD_VIEW_LABELS: [&str; 3] = ["Kanban", "Schedule", "List"];
/// Toolbar geometry (§2.2): row 1 title/count left, New card
/// right; row 2 view switcher left, Search/Priority right,
/// all 32px high.
const SWITCHER_W: f32 = 300.0;
const SEARCH_W: f32 = 160.0;

/// The toolbar wraps when switcher + gap + the right-hand group
/// no longer fit: the group moves to a second row, left aligned.
pub fn toolbar_wraps(available: f32, group_w: f32) -> bool {
    available < SWITCHER_W + tokens::S4 + group_w
}

#[cfg(test)]
mod toolbar_tests {
    use super::*;

    #[test]
    fn toolbar_wraps_only_when_group_does_not_fit() {
        // §2.2 row 2 group: 160 search + ~110 priority + gap.
        let group = 278.0;
        assert!(!toolbar_wraps(773.0, group)); // 1365 window centre content
        assert!(!toolbar_wraps(SWITCHER_W + tokens::S4 + group, group));
        assert!(toolbar_wraps(SWITCHER_W + tokens::S4 + group - 1.0, group));
        assert!(toolbar_wraps(432.0, group)); // 1024 window centre content
    }
}

/// Map a drop position among the *visible* cards of a column
/// (search/priority filter may hide some) to the index move_card
/// expects among *all* cards in the column, excluding the dragged
/// card. Dropping before a visible card lands before that card;
/// dropping after the last visible card lands at the very end.
pub fn drop_index(all_ids: &[String], visible_other_ids: &[String], visible_index: usize) -> usize {
    match visible_other_ids.get(visible_index) {
        Some(before_id) => all_ids
            .iter()
            .position(|id| id == before_id)
            .unwrap_or(all_ids.len()),
        None => all_ids.len(),
    }
}

#[cfg(test)]
mod drop_index_tests {
    use super::drop_index;

    fn ids(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn unfiltered_drop_index_is_identity() {
        let all = ids(&["a", "b", "c"]);
        assert_eq!(drop_index(&all, &all, 0), 0);
        assert_eq!(drop_index(&all, &all, 2), 2);
        assert_eq!(drop_index(&all, &all, 3), 3);
    }

    #[test]
    fn filtered_drop_lands_before_the_visible_card() {
        // Column a,b,c,d; filter shows b,d; dragged card is elsewhere.
        let all = ids(&["a", "b", "c", "d"]);
        let visible = ids(&["b", "d"]);
        assert_eq!(drop_index(&all, &visible, 0), 1); // before b
        assert_eq!(drop_index(&all, &visible, 1), 3); // before d
        assert_eq!(drop_index(&all, &visible, 2), 4); // end
    }
}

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
    tokens::priority_dot(p)
}

/// Capitalised priority label ("Urgent"), for the dot-plus-label
/// treatment on card faces.
pub fn priority_label(p: &str) -> &'static str {
    PRIORITIES
        .iter()
        .position(|x| *x == p)
        .map(|i| PRIORITY_LABELS[i])
        .unwrap_or("None")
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

/// Wrap chip widths into rows inside `max_w` (B4): greedy,
/// `gap` between chips, a chip wider than the row gets its own
/// row at the cap. Returns rows of item indices. Pure so the
/// card-width maths is unit-tested without egui.
pub fn wrap_chip_rows(widths: &[f32], max_w: f32, gap: f32) -> Vec<Vec<usize>> {
    let mut rows: Vec<Vec<usize>> = Vec::new();
    let mut row: Vec<usize> = Vec::new();
    let mut row_w = 0.0f32;
    for (i, w) in widths.iter().enumerate() {
        let w = (*w).min(max_w);
        let needed = if row.is_empty() { w } else { row_w + gap + w };
        if !row.is_empty() && needed > max_w {
            rows.push(std::mem::take(&mut row));
            row_w = 0.0;
        }
        row_w = if row.is_empty() { w } else { row_w + gap + w };
        row.push(i);
    }
    if !row.is_empty() {
        rows.push(row);
    }
    rows
}

/// Outer width of a Kanban card: exactly the column width
/// (B4). The content width handed to the card face is this
/// minus the card's s3 padding on both sides.
pub fn card_outer_width(column_w: f32) -> f32 {
    column_w
}
pub fn card_content_width(column_w: f32) -> f32 {
    (card_outer_width(column_w) - 2.0 * tokens::S3).max(0.0)
}

#[cfg(test)]
mod chip_wrap_tests {
    use super::{card_content_width, card_outer_width, wrap_chip_rows, COL_W};

    #[test]
    fn chips_wrap_instead_of_widening_the_card() {
        // Urgent + due badge + Notes in a 240 column (216 content):
        // the third chip wraps to its own row.
        let rows = wrap_chip_rows(&[62.0, 118.0, 58.0], card_content_width(COL_W), 8.0);
        assert_eq!(rows, vec![vec![0, 1], vec![2]]);
        // Everything fits: one row.
        assert_eq!(wrap_chip_rows(&[50.0, 60.0], 216.0, 8.0), vec![vec![0, 1]]);
        // A single over-wide chip is capped to its own row.
        assert_eq!(wrap_chip_rows(&[400.0, 50.0], 216.0, 8.0), vec![vec![0], vec![1]]);
        assert!(wrap_chip_rows(&[], 216.0, 8.0).is_empty());
    }

    #[test]
    fn card_is_exactly_the_column_width() {
        assert_eq!(card_outer_width(COL_W), COL_W);
        assert_eq!(card_content_width(COL_W), COL_W - 24.0);
    }
}

/// The scanning face shared by board and schedule cards. `width`
/// is the content width; the card's outer width is `width` plus
/// s3 padding on both sides, so callers pass column width minus
/// 2*s3 and every card spans its column exactly.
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
    task_card_face_lifted(ui, pal, title, priority, start, due, has_notes, done, width, false)
}

/// Card face; `lifted` is the drag state (Phase 5): deeper
/// shadow and a stronger edge so the card reads as picked up
/// while egui paints it following the pointer.
#[allow(clippy::too_many_arguments)]
pub fn task_card_face_lifted(
    ui: &mut egui::Ui,
    pal: &Palette,
    title: &str,
    priority: &str,
    start: Option<&str>,
    due: Option<&str>,
    has_notes: bool,
    done: bool,
    width: f32,
    lifted: bool,
) {
    let shadow = if lifted {
        egui::epaint::Shadow {
            offset: egui::vec2(0.0, 8.0),
            blur: 24.0,
            spread: 0.0,
            color: Color32::from_rgba_unmultiplied(0, 0, 0, 140),
        }
    } else if pal.dark {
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
        .fill(if lifted { pal.elevated } else { pal.surface })
        .stroke(egui::Stroke::new(
            if lifted { 1.5_f32 } else { 1.0_f32 },
            if lifted { pal.accent } else { pal.border },
        ))
        .rounding(tokens::RADIUS_CARD)
        .shadow(shadow)
        .inner_margin(egui::Margin::same(tokens::S3))
        .show(ui, |ui| {
            // Every card spans the column: equal left and right edges,
            // never sized by its own content.
            ui.set_width(width);
            ui.set_min_width(width);
            // Title, at most two lines, allocated at exactly the
            // content width so the frame is exactly the column
            // inner width whatever the title length (B4).
            let mut job = egui::text::LayoutJob::default();
            job.append(
                title,
                0.0,
                egui::TextFormat {
                    font_id: tokens::TYPE_UI.font_id(),
                    line_height: Some(tokens::TYPE_UI.line_height),
                    // Done reads quieter via strikethrough + text-2;
                    // muted on the card surface is 3.83:1 (too low).
                    color: if done { pal.secondary } else { pal.text },
                    strikethrough: if done {
                        egui::Stroke::new(1.0, pal.secondary)
                    } else {
                        egui::Stroke::NONE
                    },
                    ..Default::default()
                },
            );
            job.wrap.max_width = width;
            job.wrap.max_rows = 2;
            let galley = ui.fonts(|f| f.layout_job(job));
            let (rect, _) =
                ui.allocate_exact_size(egui::vec2(width, galley.size().y), egui::Sense::hover());
            ui.painter().galley(rect.min, galley, pal.text);

            // Meta chips, laid out manually (B4): egui's
            // horizontal_wrapped saw the parent column width,
            // not the card content width, so chips overflowed
            // and widened the card. Measure each chip, wrap
            // with wrap_chip_rows, paint each in its own rect.
            #[derive(Clone)]
            enum MetaChip {
                Priority,
                Due(String, Color32, Color32),
                Notes,
            }
            let mut chips: Vec<(MetaChip, f32)> = Vec::new();
            let caption = tokens::TYPE_CAPTION.size;
            let measure = |ui: &egui::Ui, t: &str| {
                ui.fonts(|f| {
                    f.layout_no_wrap(
                        t.to_string(),
                        egui::FontId::proportional(caption),
                        pal.text,
                    )
                })
                .size()
                .x
            };
            if priority != "none" {
                let w = tokens::S2 + tokens::S1 + measure(ui, priority_label(priority));
                chips.push((MetaChip::Priority, w));
            }
            if let Some(iso) = due {
                if let Some(label) = due_label(iso) {
                    let today = crate::calendar::today_ad();
                    let t_days =
                        crate::schedule::days_from_civil(today.year, today.month, today.day);
                    let d_days =
                        parse_ad(iso).map(|d| crate::schedule::days_from_civil(d.year, d.month, d.day));
                    let state = if done {
                        DueState::Done
                    } else {
                        match d_days {
                            Some(d) if d < t_days && t_days - d >= 2 => DueState::Overdue2Plus,
                            Some(d) if d < t_days => DueState::Overdue1,
                            Some(d) if d - t_days <= 1 => DueState::TodaySoon,
                            _ => DueState::Neutral,
                        }
                    };
                    let badge = tokens::due_badge(state, pal.dark);
                    // A range in one BS month reads short:
                    // "17 -> 19 Mangsir 2083", never the month twice.
                    let text = match start {
                        Some(st) if Some(st) != due => {
                            let short = (|| {
                                let sad = parse_ad(st)?;
                                let dad = parse_ad(iso)?;
                                let sbs = ad_to_bs(sad).ok()?;
                                let dbs = ad_to_bs(dad).ok()?;
                                if sbs.year == dbs.year && sbs.month == dbs.month {
                                    Some(format!("{} \u{2192} {label}", sbs.day))
                                } else {
                                    None
                                }
                            })();
                            match short.or_else(|| {
                                due_label(st).map(|sl| format!("{sl} \u{2192} {label}"))
                            }) {
                                Some(t) => t,
                                None => label.clone(),
                            }
                        }
                        _ => label,
                    };
                    let w = (measure(ui, &text) + 2.0 * tokens::BADGE_PAD_X).min(width);
                    chips.push((MetaChip::Due(text, badge.bg, badge.fg), w));
                }
            }
            if has_notes {
                let w = tokens::ICON_SM + tokens::S1 + measure(ui, "Notes");
                chips.push((MetaChip::Notes, w));
            }
            if !chips.is_empty() {
                ui.add_space(tokens::S2);
                let widths: Vec<f32> = chips.iter().map(|c| c.1).collect();
                let rows = wrap_chip_rows(&widths, width, tokens::S2);
                for (ri, row) in rows.iter().enumerate() {
                    if ri > 0 {
                        ui.add_space(tokens::S2);
                    }
                    let (row_rect, _) = ui.allocate_exact_size(
                        egui::vec2(width, tokens::BADGE_H),
                        egui::Sense::hover(),
                    );
                    let mut x = row_rect.left();
                    for &ci in row {
                        let (chip, w) = &chips[ci];
                        let w = (*w).min(width);
                        let cell = egui::Rect::from_min_size(
                            egui::pos2(x, row_rect.top()),
                            egui::vec2(w, tokens::BADGE_H),
                        );
                        match chip {
                            MetaChip::Priority => {
                                ui.painter().circle_filled(
                                    egui::pos2(
                                        cell.left() + tokens::S2 / 2.0,
                                        cell.center().y,
                                    ),
                                    tokens::S2 / 2.0,
                                    priority_dot(priority),
                                );
                                ui.painter().text(
                                    egui::pos2(
                                        cell.left() + tokens::S2 + tokens::S1,
                                        cell.center().y,
                                    ),
                                    egui::Align2::LEFT_CENTER,
                                    priority_label(priority),
                                    egui::FontId::proportional(caption),
                                    tokens::priority_label(pal.dark),
                                );
                            }
                            MetaChip::Due(text, bg, fg) => {
                                ui.allocate_ui_at_rect(cell, |ui| {
                                    components::badge_pill_capped(ui, *bg, *fg, text, w);
                                });
                            }
                            MetaChip::Notes => {
                                let icon_rect = egui::Rect::from_center_size(
                                    egui::pos2(
                                        cell.left() + tokens::ICON_SM / 2.0,
                                        cell.center().y,
                                    ),
                                    egui::vec2(tokens::ICON_SM, tokens::ICON_SM),
                                );
                                crate::icons::paint(
                                    ui.painter(),
                                    Icon::Page,
                                    icon_rect,
                                    pal.secondary,
                                );
                                ui.painter().text(
                                    egui::pos2(
                                        cell.left() + tokens::ICON_SM + tokens::S1,
                                        cell.center().y,
                                    ),
                                    egui::Align2::LEFT_CENTER,
                                    "Notes",
                                    egui::FontId::proportional(caption),
                                    pal.secondary,
                                );
                            }
                        }
                        x += w + tokens::S2;
                    }
                }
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

    /// Quiet "+ Add column" at the end of the columns (§2.2),
    /// scrolling with them; expands to a name input + Add /
    /// Cancel in a column-width slot (Enter commits, Esc
    /// cancels). Returns (add, cancel).
    fn add_column_controls(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        avail_h: f32,
    ) -> (bool, bool) {
        let mut add = false;
        let mut cancel = false;
        ui.allocate_ui_with_layout(
            egui::vec2(COL_W, avail_h),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                ui.spacing_mut().item_spacing.y = tokens::S2;
                if self.adding_column {
                    let resp = components::text_input(
                        ui,
                        pal,
                        &mut self.new_column_text,
                        "Column name",
                        COL_W,
                    );
                    if self.adding_column_focus {
                        resp.request_focus();
                        self.adding_column_focus = false;
                    }
                    if resp.lost_focus()
                        && ui.input(|i| i.key_pressed(egui::Key::Enter))
                    {
                        add = true;
                    }
                    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        cancel = true;
                    }
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = tokens::S2;
                        if components::secondary_button(ui, pal, "Add").clicked() {
                            add = true;
                        }
                        if components::secondary_button(ui, pal, "Cancel").clicked() {
                            cancel = true;
                        }
                    });
                } else if components::ghost_button(ui, pal, "+ Add column").clicked() {
                    self.adding_column = true;
                    self.adding_column_focus = true;
                }
            },
        );
        (add, cancel)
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

        ui.add_space(tokens::S4);
        // ---- header (§2.2) ----
        // Row 1: "Kanban" + card count on the left, New card on
        // the right. Row 2 (toolbar below): view switcher left,
        // Search + Priority right. No floating Add column: a
        // quiet "+ Add column" sits at the end of the columns.
        let mut create_new = false;
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(BOARD_TITLE)
                        .size(crate::theme::T_TITLE)
                        .strong()
                        .color(pal.text),
                );
                ui.label(
                    RichText::new(format!(
                        "{} cards · {} columns",
                        self.board_cards.len(),
                        self.board_columns.len()
                    ))
                    .size(tokens::TYPE_CAPTION.size)
                    .color(pal.meta),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if components::primary_button(ui, &pal, "New card").clicked() {
                    create_new = true;
                }
            });
        });
        ui.add_space(tokens::S3);

        // ---- toolbar row 2 (§2.2) ----
        // View switcher left, Search cards / Priority right,
        // every control 32px high. When the group no longer
        // fits beside the switcher it wraps onto a second row,
        // left aligned, in the same reading order.
        let filter_label = match &self.board_priority_filter {
            None => "Priority: All".to_string(),
            Some(p) => format!(
                "Priority: {}",
                PRIORITIES
                    .iter()
                    .position(|x| x == p)
                    .map(|i| PRIORITY_LABELS[i])
                    .unwrap_or(p.as_str())
            ),
        };
        let text_w = |ui: &egui::Ui, label: &str| {
            ui.fonts(|f| {
                f.layout_no_wrap(
                    label.to_string(),
                    tokens::TYPE_UI.font_id(),
                    pal.text,
                )
                .size()
                .x
            }) + 24.0 // button side padding (components::painted_button)
        };
        let group_w = SEARCH_W + text_w(ui, &filter_label) + tokens::S2;
        let mut cycle_priority = false;
        let wraps = toolbar_wraps(ui.available_width(), group_w);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = tokens::S2;
            ui.allocate_ui_with_layout(
                egui::vec2(SWITCHER_W, tokens::CONTROL_H),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    if let Some(idx) = components::segmented(
                        ui,
                        &pal,
                        &BOARD_VIEW_LABELS,
                        self.board_mode as usize,
                    ) {
                        if idx as u8 != self.board_mode {
                            self.board_mode = idx as u8;
                            self.layout_dirty = true;
                            if self.board_mode == 1 {
                                // §2.3: Schedule opens with
                                // today in view.
                                self.schedule_anchor =
                                    crate::calendar::today_ad();
                                self.schedule_offset = 0.0;
                                self.schedule_offset_target = 0.0;
                                self.schedule_wheel_acc = 0.0;
                            }
                        }
                    }
                },
            );
            if !wraps {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = tokens::S2;
                    // Right-to-left: Priority first lands rightmost.
                    if components::secondary_button(ui, &pal, &filter_label).clicked() {
                        cycle_priority = true;
                    }
                    components::text_input(
                        ui,
                        &pal,
                        &mut self.board_search,
                        "Search cards",
                        SEARCH_W,
                    );
                });
            }
        });
        if wraps {
            ui.add_space(tokens::S2);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = tokens::S2;
                components::text_input(
                    ui,
                    &pal,
                    &mut self.board_search,
                    "Search cards",
                    SEARCH_W,
                );
                if components::secondary_button(ui, &pal, &filter_label).clicked() {
                    cycle_priority = true;
                }
            });
        }
        if cycle_priority {
            // Cycles All → Urgent → High → … → None.
            self.board_priority_filter = match &self.board_priority_filter {
                None => Some("urgent".to_string()),
                Some(p) if p == "urgent" => Some("high".to_string()),
                Some(p) if p == "high" => Some("medium".to_string()),
                Some(p) if p == "medium" => Some("low".to_string()),
                Some(p) if p == "low" => Some("none".to_string()),
                _ => None,
            };
        }
        if create_new {
            // New to-dos go to the "To Do" column unless created
            // inside another column (Final Phase 4).
            if let Some(col) = self.default_todo_column_id() {
                self.open_card_create(&col);
            }
        }
        ui.add_space(tokens::S3);

        match self.board_mode {
            1 => self.schedule_view(ui),
            2 => self.list_view(ui),
            _ => self.board_columns_view(ui),
        }

        // The detail editor + delete confirmations render once,
        // globally (main.rs), so opening a to-do from Calendar,
        // search, Home or the right panel shows it too — it used
        // to render only inside this view.
    }
}

// ---------------------------------------------------------------------------
// Board mode: status columns
// ---------------------------------------------------------------------------

/// Gradient strip (s8 wide) fading the scroll viewport's edge into
/// the workspace colour. Painted as a two-triangle mesh: plain
/// shapes render identically everywhere, a textured mesh does not
/// (same reasoning as the glass backdrop bands).
pub(crate) fn edge_fade(ui: &egui::Ui, pal: &Palette, viewport: egui::Rect, right: bool) {
    let fade = if pal.glass {
        Color32::from_rgba_unmultiplied(0xFA, 0xF9, 0xF5, 220)
    } else {
        pal.workspace
    };
    let clear = Color32::from_rgba_unmultiplied(fade.r(), fade.g(), fade.b(), 0);
    let w = tokens::S8.min(viewport.width());
    let (x0, x1) = if right {
        (viewport.right() - w, viewport.right())
    } else {
        (viewport.left() + w, viewport.left())
    };
    let (top, bottom) = (viewport.top(), viewport.bottom());
    let mut mesh = egui::Mesh::default();
    // Vertices: inner-top, inner-bottom (clear), edge-top, edge-bottom (solid).
    mesh.colored_vertex(egui::pos2(x0, top), clear);
    mesh.colored_vertex(egui::pos2(x0, bottom), clear);
    mesh.colored_vertex(egui::pos2(x1, top), fade);
    mesh.colored_vertex(egui::pos2(x1, bottom), fade);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 3, 2);
    ui.painter().add(egui::Shape::mesh(mesh));
}

/// Per-column drag geometry from the last frame, for the
/// make-room gap (Phase 5): where cards were, where the gap
/// was open and how tall it was, so this frame can compute the
/// insertion slot from gap-free ("base") positions and never
/// oscillate as the gap pushes cards down.
#[derive(Clone, Default)]
struct ColDragState {
    rects: Vec<(String, egui::Rect)>,
    zone: Option<egui::Rect>,
    gap_slot: Option<usize>,
    gap_h: f32,
}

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
    delete_task: Option<(String, String)>,
    add_column: bool,
    cancel_add_column: bool,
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
            delete_task: None,
            add_column: false,
            cancel_add_column: false,
        }
    }
}

impl SutraApp {
    fn board_columns_view(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal();
        let avail_h = ui.available_height();
        let columns = self.board_columns.clone();
        let mut it = ColIntents::default();

        let out = egui::ScrollArea::horizontal()
            .id_salt("board_hscroll")
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    // §2.2: equal columns, 12px gaps. Column
                    // titles sit above each column's own
                    // vertical scroll area, so they stay visible
                    // while its cards scroll; horizontally they
                    // travel with their column.
                    ui.spacing_mut().item_spacing.x = COL_GAP;
                    for (idx, col) in columns.iter().enumerate() {
                        if self.collapsed_columns.contains(&col.id) {
                            self.collapsed_column(ui, &pal, col, avail_h, &mut it);
                        } else {
                            self.board_column(ui, &pal, col, idx, avail_h, &mut it);
                        }
                    }
                    // §2.2: quiet "+ Add column" after the last
                    // column, scrolling with them.
                    let (add, cancel) =
                        self.add_column_controls(ui, &pal, avail_h);
                    it.add_column = add;
                    it.cancel_add_column = cancel;
                });
            });
        // Edge fade cue: when columns continue off-screen, the cut
        // column fades into the canvas instead of ending mid-card
        // with only a thin scrollbar as the hint.
        let max_offset = (out.content_size.x - out.inner_rect.width()).max(0.0);
        if out.state.offset.x < max_offset - 0.5 {
            edge_fade(ui, &pal, out.inner_rect, true);
        }
        if out.state.offset.x > 0.5 {
            edge_fade(ui, &pal, out.inner_rect, false);
        }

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
            // Moving into/out of Done also ticked/unticked it.
            self.reload_board();
            self.reload_tasks();
        }
        if let Some((card_id, column_id)) = it.menu_move {
            if let Some(db) = &self.db {
                let _ = db.move_card(&card_id, &column_id, usize::MAX);
            }
            self.reload_board();
            self.reload_tasks();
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
            // Ask where its cards go before deleting (Phase 4);
            // the dialog renders globally with the editor.
            self.pending_delete_column = Some(col_id);
        }
        if let Some((task_id, title)) = it.delete_task {
            self.pending_delete_todo = Some((task_id, title));
        }
        if it.cancel_add_column {
            self.adding_column = false;
            self.new_column_text.clear();
        }
        if it.add_column {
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
            egui::vec2(48.0, avail_h),
            egui::Layout::top_down(egui::Align::Center),
            |ui| {
                let resp = egui::Frame::none()
                    .fill(bg)
                    .rounding(tokens::RADIUS_CARD)
                    .inner_margin(egui::Margin::symmetric(tokens::S2, tokens::S3))
                    .show(ui, |ui| {
                        ui.set_width(tokens::ROW_H);
                        ui.set_height((avail_h - 2.0 * tokens::S3).max(60.0));
                        if components::icon_button(ui, pal, Icon::PanelLeft, "Expand column").clicked() {
                            it.toggle_collapse = Some(col.id.clone());
                        }
                        ui.add_space(tokens::S2);
                        ui.label(
                            RichText::new(format!("{count}"))
                                .size(tokens::TYPE_CAPTION.size)
                                .strong()
                                .color(pal.secondary),
                        );
                        ui.add_space(tokens::S2);
                        let stacked: String = col
                            .name
                            .chars()
                            .take(14)
                            .map(|c| c.to_string())
                            .collect::<Vec<_>>()
                            .join("\n");
                        ui.label(
                            RichText::new(stacked)
                                .size(tokens::TYPE_CAPTION.size)
                                .color(pal.secondary),
                        );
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
        let (dot, _bg) = column_tint(pal, &col.name, col_index);
        let filtering = !self.board_search.trim().is_empty() || self.board_priority_filter.is_some();

        // Column > card, no middle box: the column is spacing and a
        // header on the canvas, cards are the only filled layer.
        // Header, cards and quick-add share one left edge and the
        // full column width.
        ui.allocate_ui_with_layout(
            egui::vec2(COL_W, avail_h),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                // ---- header ----
                let renaming_here =
                    matches!(&self.renaming_column, Some((id, _)) if id == &col.id);
                if renaming_here {
                    let mut commit_name: Option<String> = None;
                    let mut cancel = false;
                    if let Some((_, buf)) = &mut self.renaming_column {
                        let resp = components::text_input(ui, pal, buf, "Column name", COL_W);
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
                    ui.allocate_ui_with_layout(
                        egui::vec2(COL_W, tokens::CONTROL_H),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.spacing_mut().item_spacing.x = tokens::S2;
                            let (drect, _) = ui.allocate_exact_size(
                                egui::vec2(tokens::S2, tokens::S2),
                                egui::Sense::hover(),
                            );
                            ui.painter()
                                .circle_filled(drect.center(), tokens::S2 / 2.0, dot);
                            let resp = ui.label(
                                RichText::new(&col.name)
                                    .size(tokens::TYPE_UI.size)
                                    .strong()
                                    .color(pal.text),
                            );
                            // Count badge: shared 20px pill,
                            // centred on the column title by
                            // this centre-aligned header row.
                            components::count_badge(ui, pal, all_cards.len());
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
                                if ui.button("Delete column…").clicked() {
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
                        },
                    );
                }
                ui.add_space(tokens::S2);

                // ---- cards in this column's drop zone ----
                // Header + gaps + quick-add reserve the rest.
                let scroll_max = (avail_h
                    - tokens::CONTROL_H
                    - tokens::CONTROL_H
                    - 2.0 * tokens::S2)
                    .max(80.0);
                let mut card_rects: Vec<(String, egui::Rect)> = Vec::new();
                // Make-room (Phase 5): while a card from another
                // column hovers here, a gap the dragged card's
                // height glides open at the insertion slot and
                // the other cards shift to make room (150ms).
                // In the source column the dragged card's own
                // slot is the room (painted as a placeholder).
                let drag_id = egui::DragAndDrop::payload::<DragItem>(ui.ctx()).and_then(|p| {
                    match &*p {
                        DragItem::Card(id) => Some(id.clone()),
                        DragItem::Task(_) => None,
                    }
                });
                let drag_state_id = egui::Id::new(("col_drag", &col.id));
                let prev_drag: ColDragState = ui
                    .ctx()
                    .data(|d| d.get_temp(drag_state_id))
                    .unwrap_or_default();
                let pointer = ui.ctx().pointer_latest_pos();
                let insertion: Option<usize> = match (&drag_id, pointer, prev_drag.zone) {
                    (Some(id), Some(pos), Some(zone))
                        if zone.contains(pos)
                            && !cards.iter().any(|c| &c.card_id == id) =>
                    {
                        // Base positions: undo last frame's gap.
                        let base: Vec<egui::Rect> = prev_drag
                            .rects
                            .iter()
                            .enumerate()
                            .map(|(i, (_, r))| {
                                if prev_drag.gap_slot.is_some_and(|g| i >= g) {
                                    r.translate(egui::vec2(0.0, -prev_drag.gap_h))
                                } else {
                                    *r
                                }
                            })
                            .collect();
                        Some(
                            base.iter()
                                .position(|r| pos.y < r.center().y)
                                .unwrap_or(cards.len()),
                        )
                    }
                    _ => None,
                };
                let drag_h = drag_id
                    .as_ref()
                    .and_then(|id| {
                        ui.ctx()
                            .data(|d| d.get_temp::<f32>(egui::Id::new(("card_h", id))))
                    })
                    .unwrap_or(64.0);
                let mut gap_now = 0.0f32;
                let (zone, hover, released) = components::drop_zone::<DragItem, _>(
                    ui,
                    |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt(format!("col_scroll_{}", col.id))
                            .max_height(scroll_max)
                            // B3: shrink to the cards so
                            // "Add a card..." sits 8px under the
                            // last card, not on the bottom edge.
                            // Long columns still scroll inside
                            // at scroll_max.
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 0.0;
                                // Every card spans the full available
                                // column width (whatever the scrollbar
                                // leaves), never sized by its content.
                                // B4: exactly the column inner
                                // width in every column, whether
                                // or not it scrolls.
                                let card_content_w = card_content_width(COL_W);
                                if cards.is_empty() {
                                    ui.label(
                                        RichText::new(if filtering {
                                            "No cards match the filter."
                                        } else {
                                            "No cards yet. Add one below, or drop a card here."
                                        })
                                        .size(tokens::TYPE_CAPTION.size)
                                        .color(pal.meta),
                                    );
                                    ui.add_space(tokens::S1);
                                }
                                for (slot, card) in cards.iter().enumerate() {
                                    // Make-room gap before this slot.
                                    let gap_target = if insertion == Some(slot) {
                                        drag_h + tokens::S2
                                    } else {
                                        0.0
                                    };
                                    let gap_h = crate::motion::value(
                                        ui.ctx(),
                                        egui::Id::new(("col_gap", &col.id, slot)),
                                        gap_target,
                                        tokens::MOTION_DRAG_SECS,
                                    );
                                    if insertion == Some(slot) {
                                        gap_now = gap_h;
                                    }
                                    if gap_h > 0.5 {
                                        ui.allocate_exact_size(
                                            egui::vec2(ui.available_width(), gap_h),
                                            egui::Sense::hover(),
                                        );
                                    }
                                    let card_drag_id =
                                        egui::Id::new(("card", &card.card_id));
                                    let lifted = ui.ctx().is_being_dragged(card_drag_id);
                                    let inner = ui.dnd_drag_source(
                                        card_drag_id,
                                        DragItem::Card(card.card_id.clone()),
                                        |ui| {
                                            task_card_face_lifted(
                                                ui,
                                                pal,
                                                &card.title,
                                                &card.priority,
                                                card.start_date.as_deref(),
                                                card.due_date.as_deref(),
                                                !card.description.trim().is_empty(),
                                                card.status == "done",
                                                card_content_w,
                                                lifted,
                                            );
                                        },
                                    );
                                    if lifted {
                                        // Placeholder where the card
                                        // was lifted from.
                                        let r = inner.response.rect;
                                        ui.painter().rect_filled(
                                            r,
                                            tokens::RADIUS_CARD,
                                            pal.faint,
                                        );
                                        ui.painter().rect_stroke(
                                            r,
                                            tokens::RADIUS_CARD,
                                            egui::Stroke::new(1.0, pal.border),
                                        );
                                    }
                                    ui.ctx().data_mut(|d| {
                                        d.insert_temp(
                                            egui::Id::new(("card_h", &card.card_id)),
                                            inner.response.rect.height(),
                                        )
                                    });
                                    card_rects.push((card.card_id.clone(), inner.response.rect));
                                    if inner.response.clicked() {
                                        it.open_task = Some(card.task_id.clone());
                                    }
                                    inner.response.context_menu(|ui| {
                                        ui.label(
                                            RichText::new("Move to")
                                                .size(tokens::TYPE_CAPTION.size)
                                                .color(pal.secondary),
                                        );
                                        for (cid, cname) in &other_columns {
                                            if ui.button(cname).clicked() {
                                                it.menu_move = Some((card.card_id.clone(), cid.clone()));
                                                ui.close_menu();
                                            }
                                        }
                                        ui.separator();
                                        if ui.button("Delete to-do…").clicked() {
                                            it.delete_task = Some((
                                                card.task_id.clone(),
                                                card.title.clone(),
                                            ));
                                            ui.close_menu();
                                        }
                                    });
                                    ui.add_space(tokens::S2);
                                }
                                // Make-room gap at the end slot.
                                let end_slot = cards.len();
                                let gap_target = if insertion == Some(end_slot) {
                                    drag_h + tokens::S2
                                } else {
                                    0.0
                                };
                                let gap_h = crate::motion::value(
                                    ui.ctx(),
                                    egui::Id::new(("col_gap", &col.id, end_slot)),
                                    gap_target,
                                    tokens::MOTION_DRAG_SECS,
                                );
                                if insertion == Some(end_slot) {
                                    gap_now = gap_h;
                                }
                                if gap_h > 0.5 {
                                    ui.allocate_exact_size(
                                        egui::vec2(ui.available_width(), gap_h),
                                        egui::Sense::hover(),
                                    );
                                }
                            });
                    },
                );
                ui.ctx().data_mut(|d| {
                    d.insert_temp(
                        drag_state_id,
                        ColDragState {
                            rects: card_rects.clone(),
                            zone: Some(zone.response.rect),
                            gap_slot: insertion,
                            gap_h: gap_now,
                        },
                    )
                });
                // Clear drop marker (Final Phase 4): the column
                // outlines and a clay insertion line shows exactly
                // where the card will land, between/within columns.
                let drag_card_id = match &hover {
                    Some(payload) => match &**payload {
                        DragItem::Card(id) => Some(id.clone()),
                        DragItem::Task(_) => None,
                    },
                    None => None,
                };
                if let Some(drag_id) = &drag_card_id {
                    ui.painter().rect_stroke(
                        zone.response.rect,
                        tokens::RADIUS_CARD,
                        egui::Stroke::new(1.5, pal.accent),
                    );
                    let pos = ui.ctx().pointer_latest_pos().unwrap_or_default();
                    let others: Vec<&(String, egui::Rect)> = card_rects
                        .iter()
                        .filter(|(cid, _)| cid != drag_id)
                        .collect();
                    let index = others
                        .iter()
                        .position(|(_, rect)| pos.y < rect.center().y)
                        .unwrap_or(others.len());
                    let y = if let Some((_, rect)) = others.get(index) {
                        rect.top() - tokens::S1
                    } else if let Some((_, rect)) = others.last() {
                        rect.bottom() + tokens::S1
                    } else {
                        zone.response.rect.top() + tokens::S1
                    };
                    let x0 = zone.response.rect.left();
                    let x1 = zone.response.rect.right();
                    ui.painter().hline(
                        x0..=x1,
                        y,
                        egui::Stroke::new(2.0, pal.accent),
                    );
                    ui.painter()
                        .circle_filled(egui::pos2(x0 + tokens::S1, y), tokens::S1, pal.accent);
                }
                if let Some(payload) = released {
                    if let DragItem::Card(card_id) = &*payload {
                        let pos = ui.ctx().pointer_latest_pos().unwrap_or_default();
                        let others: Vec<&(String, egui::Rect)> = card_rects
                            .iter()
                            .filter(|(cid, _)| cid != card_id)
                            .collect();
                        let visible_index = others
                            .iter()
                            .position(|(_, rect)| pos.y < rect.center().y)
                            .unwrap_or(others.len());
                        // The filter may hide cards: map the visible
                        // position to the full column order.
                        let all_ids: Vec<String> = all_cards
                            .iter()
                            .map(|c| c.card_id.clone())
                            .filter(|id| id != card_id)
                            .collect();
                        let visible_ids: Vec<String> =
                            others.iter().map(|(cid, _)| cid.clone()).collect();
                        let index = drop_index(&all_ids, &visible_ids, visible_index);
                        it.drop_move = Some((card_id.clone(), col.id.clone(), index));
                    }
                }

                // B3: 8px under the last card. Each card already
                // adds its trailing S2 gap inside the scroll
                // area; an empty column's message adds S1, so it
                // needs one more S1 to reach 8.
                if cards.is_empty() {
                    ui.add_space(tokens::S1);
                }
                // ---- quick add ----
                let text = self.new_card_text.entry(col.id.clone()).or_default();
                let resp = components::text_input(ui, pal, text, "Add a card…", COL_W);
                if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    it.add_card_to = Some(col.id.clone());
                }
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
        let (fade, rise) = crate::motion::popup_t(ctx, egui::Id::new("card_detail"));
        // B8: dim the app behind the detail modal (skill §7
        // level 3 scrim), fading with the modal.
        {
            let screen = ctx.screen_rect();
            egui::Area::new(egui::Id::new("card_detail_scrim"))
                .order(egui::Order::Middle)
                .fixed_pos(screen.min)
                .interactable(false)
                .show(ctx, |ui| {
                    let (rect, _) =
                        ui.allocate_exact_size(screen.size(), egui::Sense::hover());
                    ui.painter().rect_filled(
                        rect,
                        0.0,
                        egui::Color32::from_black_alpha((128.0 * fade) as u8),
                    );
                });
        }
        egui::Window::new("")
            .id(egui::Id::new("card_detail"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, rise))
            .fixed_size(egui::vec2(540.0, 600.0))
            .frame(
                egui::Frame::none()
                    .fill(pal.elevated)
                    .stroke(egui::Stroke::new(1.0, pal.border))
                    .rounding(tokens::RADIUS_CARD)
                    .inner_margin(egui::Margin::same(tokens::S6)),
            )
            .open(&mut open)
            .show(ctx, |ui| {
                ui.set_opacity(fade);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(if creating { "New to-do" } else { "To-do" })
                            .size(tokens::TYPE_CAPTION.size)
                            .strong()
                            .color(pal.secondary),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if components::icon_button(ui, &pal, Icon::X, "Close").clicked() {
                            do_close = true;
                        }
                    });
                });
                ui.add_space(tokens::S1);
                ui.add(
                    egui::TextEdit::singleline(&mut self.card_title_buf)
                        .font(egui::TextStyle::Heading)
                        .frame(false)
                        .hint_text("To-do title")
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(tokens::S2);
                if components::checkbox(ui, &pal, self.card_done, "Mark complete") {
                    self.card_done = !self.card_done;
                }
                ui.add_space(tokens::S2);

                // Column (board placement).
                components::section_label(ui, &pal, "Column");
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing =
                        egui::vec2(tokens::CONTROL_GAP, tokens::CONTROL_GAP);
                    for col in self.board_columns.clone() {
                        let selected = self.card_column_id == col.id;
                        if components::chip_button(ui, &pal, &col.name, selected, None).clicked() {
                            self.card_column_id = col.id.clone();
                        }
                    }
                });
                ui.add_space(tokens::S3);

                // Priority.
                components::section_label(ui, &pal, "Priority");
                let cur = PRIORITIES
                    .iter()
                    .position(|p| *p == self.card_priority)
                    .unwrap_or(0);
                ui.allocate_ui_with_layout(
                    egui::vec2(340.0, tokens::CONTROL_H),
                    egui::Layout::left_to_right(egui::Align::TOP),
                    |ui| {
                        if let Some(idx) = components::segmented(ui, &pal, &PRIORITY_LABELS, cur) {
                            self.card_priority = PRIORITIES[idx].to_string();
                        }
                    },
                );
                ui.add_space(tokens::S3);

                // Start + due dates (AD), each with its BS reading.
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        components::section_label(ui, &pal, "Start date");
                        components::text_input(
                            ui,
                            &pal,
                            &mut self.card_start_buf,
                            "YYYY-MM-DD",
                            152.0,
                        );
                        if let Some(label) = due_label(&self.card_start_buf) {
                            ui.label(
                                RichText::new(label)
                                    .size(tokens::TYPE_CAPTION.size)
                                    .color(pal.secondary),
                            );
                        }
                    });
                    ui.add_space(tokens::S5);
                    ui.vertical(|ui| {
                        components::section_label(ui, &pal, "Due date");
                        components::text_input(
                            ui,
                            &pal,
                            &mut self.card_due_buf,
                            "YYYY-MM-DD",
                            152.0,
                        );
                        if let Some(label) = due_label(&self.card_due_buf) {
                            ui.label(
                                RichText::new(label)
                                    .size(tokens::TYPE_CAPTION.size)
                                    .color(pal.secondary),
                            );
                        } else if !self.card_due_buf.trim().is_empty() {
                            ui.label(
                                RichText::new("Use YYYY-MM-DD")
                                    .size(tokens::TYPE_CAPTION.size)
                                    .color(pal.error),
                            );
                        }
                    });
                });
                ui.add_space(tokens::S3);

                // Notes — the work's context.
                components::section_label(ui, &pal, "Notes");
                ui.add(
                    egui::TextEdit::multiline(&mut self.card_notes_buf)
                        .hint_text("Write notes about this work — what it is, what done looks like, links, next steps…")
                        .desired_width(f32::INFINITY)
                        .desired_rows(8),
                );
                if let Some(err) = &self.card_err {
                    ui.add_space(tokens::S2);
                    ui.label(
                        RichText::new(err)
                            .size(tokens::TYPE_CAPTION.size)
                            .color(pal.error),
                    );
                }
                ui.add_space(tokens::S4);

                ui.horizontal(|ui| {
                    if !creating {
                        if self.card_delete_armed {
                            if components::danger_button(ui, &pal, "Delete for good?")
                                .clicked()
                            {
                                do_delete = true;
                            }
                            ui.add_space(tokens::CONTROL_GAP);
                            if components::secondary_button(ui, &pal, "Keep").clicked() {
                                self.card_delete_armed = false;
                            }
                        } else if components::ghost_button(ui, &pal, "Delete to-do").clicked() {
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
                self.card_err = Some("The to-do needs a title.".to_string());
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
                    self.default_todo_column_id()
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
                // Column and tick are two spellings of the same
                // fact (Done = complete). If the column choice
                // changed, it wins and the tick follows it;
                // otherwise a changed tick moves the card (to Done,
                // or back to its previous column). Applying both
                // would let them undo each other.
                let column_changed = !self.card_column_id.is_empty()
                    && match self.card_of(&task_id) {
                        Some(card) => card.column_id != self.card_column_id,
                        None => true,
                    };
                if column_changed {
                    match self.card_of(&task_id) {
                        Some(card) => {
                            let card_id = card.card_id.clone();
                            let _ = db.move_card(&card_id, &self.card_column_id, usize::MAX);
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
                    }
                } else if self.card_done != current_done {
                    let _ = db.set_task_status(
                        &task_id,
                        if self.card_done { "done" } else { "todo" },
                    );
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

// ---------------------------------------------------------------------------
// Delete confirmations (Final Phase 4): one shared confirmation for
// deleting a to-do from any view, and the where-do-its-cards-go
// choice for deleting a Kanban column. Rendered globally (main.rs)
// alongside the detail editor.
// ---------------------------------------------------------------------------

impl SutraApp {
    pub fn todo_delete_dialog(&mut self, ctx: &egui::Context) {
        let Some((task_id, title)) = self.pending_delete_todo.clone() else {
            return;
        };
        let pal = self.pal();
        let mut do_delete = false;
        let mut do_cancel = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let mut open = true;
        let (fade, rise) = crate::motion::popup_t(ctx, egui::Id::new("todo_delete_confirm"));
        egui::Window::new("")
            .id(egui::Id::new("todo_delete_confirm"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, rise))
            .fixed_size(egui::vec2(420.0, 0.0))
            .frame(
                egui::Frame::none()
                    .fill(pal.elevated)
                    .stroke(egui::Stroke::new(1.0, pal.border))
                    .rounding(tokens::RADIUS_CARD)
                    .inner_margin(egui::Margin::same(tokens::S6)),
            )
            .open(&mut open)
            .show(ctx, |ui| {
                ui.set_opacity(fade);
                ui.label(
                    RichText::new("Delete this to-do?")
                        .size(tokens::TYPE_H3.size)
                        .strong()
                        .color(pal.text),
                );
                ui.add_space(tokens::S2);
                ui.label(
                    RichText::new(format!(
                        "“{title}” will be removed from Kanban, To Do, Schedule, \
                         Calendar and the right panel."
                    ))
                    .size(tokens::TYPE_UI.size)
                    .color(pal.secondary),
                );
                ui.add_space(tokens::S4);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = tokens::S2;
                    if components::secondary_button(ui, &pal, "Keep").clicked() {
                        do_cancel = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if components::danger_button(ui, &pal, "Delete to-do").clicked() {
                            do_delete = true;
                        }
                    });
                });
            });
        if do_delete {
            if let Some(db) = &self.db {
                let _ = db.delete_task(&task_id);
            }
            if self.open_card.as_deref() == Some(task_id.as_str()) {
                self.open_card = None;
            }
            self.pending_delete_todo = None;
            self.reload_board();
            self.reload_tasks();
        } else if do_cancel || !open {
            self.pending_delete_todo = None;
        }
    }

    pub fn column_delete_dialog(&mut self, ctx: &egui::Context) {
        let Some(column_id) = self.pending_delete_column.clone() else {
            return;
        };
        let Some(column) = self
            .board_columns
            .iter()
            .find(|c| c.id == column_id)
            .cloned()
        else {
            self.pending_delete_column = None;
            return;
        };
        let pal = self.pal();
        let card_n = self
            .board_cards
            .iter()
            .filter(|c| c.column_id == column_id)
            .count();
        let others: Vec<sutra_db::BoardColumn> = self
            .board_columns
            .iter()
            .filter(|c| c.id != column_id)
            .cloned()
            .collect();
        let mut choice: Option<sutra_db::ColumnDisposition> = None;
        let mut do_cancel = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let mut open = true;
        let (fade, rise) = crate::motion::popup_t(ctx, egui::Id::new("column_delete_confirm"));
        egui::Window::new("")
            .id(egui::Id::new("column_delete_confirm"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, rise))
            .fixed_size(egui::vec2(440.0, 0.0))
            .frame(
                egui::Frame::none()
                    .fill(pal.elevated)
                    .stroke(egui::Stroke::new(1.0, pal.border))
                    .rounding(tokens::RADIUS_CARD)
                    .inner_margin(egui::Margin::same(tokens::S6)),
            )
            .open(&mut open)
            .show(ctx, |ui| {
                ui.set_opacity(fade);
                ui.label(
                    RichText::new(format!("Delete the “{}” column?", column.name))
                        .size(tokens::TYPE_H3.size)
                        .strong()
                        .color(pal.text),
                );
                ui.add_space(tokens::S2);
                if card_n == 0 {
                    ui.label(
                        RichText::new("It has no cards.")
                            .size(tokens::TYPE_UI.size)
                            .color(pal.secondary),
                    );
                } else {
                    ui.label(
                        RichText::new(format!(
                            "It has {card_n} card{}. Where should they go?",
                            if card_n == 1 { "" } else { "s" }
                        ))
                        .size(tokens::TYPE_UI.size)
                        .color(pal.secondary),
                    );
                    ui.add_space(tokens::S3);
                    for other in &others {
                        if components::secondary_button_wide(
                            ui,
                            &pal,
                            &format!("Move cards to “{}”", other.name),
                        )
                        .clicked()
                        {
                            choice = Some(sutra_db::ColumnDisposition::MoveTo(
                                other.id.clone(),
                            ));
                        }
                        ui.add_space(tokens::S2);
                    }
                }
                ui.add_space(tokens::S2);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = tokens::S2;
                    if components::secondary_button(ui, &pal, "Cancel").clicked() {
                        do_cancel = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let label = if card_n == 0 {
                            "Delete column".to_string()
                        } else {
                            format!(
                                "Delete column and its {card_n} to-do{}",
                                if card_n == 1 { "" } else { "s" }
                            )
                        };
                        if components::danger_button(ui, &pal, &label).clicked() {
                            choice = Some(sutra_db::ColumnDisposition::DeleteCards);
                        }
                    });
                });
            });
        if let Some(disposition) = choice {
            if let Some(db) = &self.db {
                let _ = db.delete_board_column_with(&column_id, &disposition);
            }
            self.pending_delete_column = None;
            self.reload_board();
            self.reload_tasks();
        } else if do_cancel || !open {
            self.pending_delete_column = None;
        }
    }
}
