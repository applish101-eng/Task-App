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
pub fn priority_label(p: &str) -> String {
    // Part 6: custom priorities show their own name.
    PRIORITIES
        .iter()
        .position(|x| *x == p)
        .map(|i| PRIORITY_LABELS[i].to_string())
        .unwrap_or_else(|| {
            let mut chars = p.chars();
            match chars.next() {
                Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
                None => "None".to_string(),
            }
        })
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
    task_card_face_lifted(ui, pal, title, priority, start, due, has_notes, done, width, 0.0)
}

/// Card face; `lift` is 0 at rest, ~0.4 on hover (§3: card
/// lifts 2px with a soft shadow over 120ms) and 1 while
/// dragging (deeper shadow, stronger edge, reads as picked
/// up while egui paints it following the pointer).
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
    lift: f32,
) {
    let lift = lift.clamp(0.0, 1.0);
    let shadow = egui::epaint::Shadow {
        offset: egui::vec2(0.0, 1.0 + 7.0 * lift),
        blur: 5.0 + 19.0 * lift,
        spread: 0.0,
        color: if pal.dark {
            Color32::from_rgba_unmultiplied(0, 0, 0, (70.0 + 70.0 * lift) as u8)
        } else {
            Color32::from_rgba_unmultiplied(40, 32, 24, (20.0 + 60.0 * lift) as u8)
        },
    };
    egui::Frame::none()
        .fill(crate::motion::lerp(pal.surface, pal.elevated, lift))
        .stroke(egui::Stroke::new(
            1.0 + 0.5 * lift,
            if lift > 0.6 { pal.accent } else { pal.border },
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
                let w = tokens::S2 + tokens::S1 + measure(ui, &priority_label(priority));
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
                                    &priority_label(priority),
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
                    if self.adding_column_scroll {
                        // Opened from a column title menu (A3):
                        // bring the input into view instead of
                        // making the user scroll to the far end.
                        resp.scroll_to_me(Some(egui::Align::Center));
                        self.adding_column_scroll = false;
                    }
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

        // Switching Kanban/Schedule/List is a view switch
        // (§3): fade + rise 8px, 220ms. Subtle fades only.
        let mode_t = crate::motion::enter_t(
            ui.ctx(),
            egui::Id::new(("board_mode_anim", self.board_mode)),
            tokens::MOTION_VIEW_SECS,
        );
        let mode_rise = if crate::motion::movement(ui.ctx()) {
            (1.0 - mode_t) * tokens::POPUP_RISE
        } else {
            0.0
        };
        crate::motion::translate(ui, egui::vec2(0.0, mode_rise), |ui| {
            ui.scope(|ui| {
                ui.set_opacity(mode_t);
                match self.board_mode {
                    1 => self.schedule_view(ui),
                    2 => self.list_view(ui),
                    _ => self.board_columns_view(ui),
                }
            });
        });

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
    /// Part A (A3): "Add column" from a column title menu —
    /// opens the add-column input and scrolls it into view.
    add_column_menu: bool,
    duplicate_task: Option<String>,
    recolour_col: Option<(String, Option<String>)>,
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
            add_column_menu: false,
            duplicate_task: None,
            recolour_col: None,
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
            // Drop settle (§3: 180ms, tiny overshoot) + glow
            // where the card lands.
            crate::motion::start_glow(
                ui.ctx(),
                egui::Id::new(("card_settle", &card_id)),
            );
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
        if let Some(task_id) = it.duplicate_task {
            if let Some(db) = &self.db {
                match db.duplicate_task(&task_id) {
                    Ok(copy) => {
                        self.reload_board();
                        self.reload_tasks();
                        let title = self
                            .tasks
                            .iter()
                            .find(|t| t.id == task_id)
                            .map(|t| t.title.clone())
                            .unwrap_or_default();
                        self.push_undo(crate::manage::UndoAction::TrashTodo {
                            id: copy,
                            label: format!("Duplicated to-do “{title}”"),
                        });
                    }
                    Err(e) => self.status = e.to_string(),
                }
            }
        }
        if let Some((col_id, colour)) = it.recolour_col {
            if let Some(db) = &self.db {
                let _ = db.set_board_column_color(&col_id, colour.as_deref());
            }
            self.reload_board();
        }
        if it.add_column_menu {
            self.adding_column = true;
            self.adding_column_focus = true;
            self.adding_column_scroll = true;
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
                resp.context_menu(|ui| {
                    if components::menu_item(ui, pal, Icon::Plus, "Add column").clicked() {
                        it.add_column_menu = true;
                        ui.close_menu();
                    }
                    components::menu_divider(ui, pal);
                    if components::menu_item(ui, pal, Icon::Expand, "Expand column")
                        .clicked()
                    {
                        it.toggle_collapse = Some(col.id.clone());
                        ui.close_menu();
                    }
                });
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
        let dot = col.color.as_deref().and_then(crate::manage::parse_hex_colour).unwrap_or(dot);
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
                        // Exactly the column width, clipped to
                        // it: the rename field must never paint
                        // over the next column's header (Part B
                        // item 2).
                        let clip = egui::Rect::from_min_size(
                            ui.cursor().min,
                            egui::vec2(COL_W, tokens::CONTROL_H),
                        );
                        let prev_clip = ui.clip_rect();
                        ui.set_clip_rect(prev_clip.intersect(clip));
                        let resp = components::text_input(ui, pal, buf, "Column name", COL_W);
                        ui.set_clip_rect(prev_clip);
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
                            // Click sense: a hover-only label
                            // never reports double-click or
                            // right-click, so Rename was
                            // unreachable (found 2026-12-30).
                            let resp = ui.add(
                                egui::Label::new(
                                    RichText::new(&col.name)
                                        .size(tokens::TYPE_UI.size)
                                        .strong()
                                        .color(pal.text),
                                )
                                .sense(egui::Sense::click_and_drag()),
                            );
                            // Count badge: shared 20px pill,
                            // centred on the column title by
                            // this centre-aligned header row.
                            components::count_badge(ui, pal, all_cards.len());
                            if resp.double_clicked() {
                                it.rename_start = Some(col.id.clone());
                            }
                            resp.context_menu(|ui| {
                                // A3: adding a column must not
                                // require scrolling to the far end.
                                if components::menu_item(ui, pal, Icon::Plus, "Add column")
                                    .clicked()
                                {
                                    it.add_column_menu = true;
                                    ui.close_menu();
                                }
                                components::menu_divider(ui, pal);
                                if components::menu_item(ui, pal, Icon::Pencil, "Rename")
                                    .clicked()
                                {
                                    it.rename_start = Some(col.id.clone());
                                    ui.close_menu();
                                }
                                if components::menu_item(ui, pal, Icon::ArrowLeft, "Move left")
                                    .clicked()
                                {
                                    it.move_col = Some((col.id.clone(), -1));
                                    ui.close_menu();
                                }
                                if components::menu_item(ui, pal, Icon::ArrowRight, "Move right")
                                    .clicked()
                                {
                                    it.move_col = Some((col.id.clone(), 1));
                                    ui.close_menu();
                                }
                                components::submenu_item(
                                    ui,
                                    pal,
                                    Icon::Palette,
                                    "Colour",
                                    |ui, pal| {
                                    for choice in crate::manage::COLOUR_CHOICES {
                                        if crate::components::check_menu_button(
                                            ui,
                                            pal,
                                            Icon::Palette,
                                            col.color.as_deref() == Some(choice),
                                            choice,
                                            true,
                                        )
                                        .clicked()
                                        {
                                            it.recolour_col = Some((col.id.clone(), Some(choice.to_string())));
                                            ui.close_menu();
                                        }
                                    }
                                    components::menu_divider(ui, pal);
                                    if components::menu_item(
                                        ui,
                                        pal,
                                        Icon::Minus,
                                        "Default colour",
                                    )
                                    .clicked()
                                    {
                                        it.recolour_col = Some((col.id.clone(), None));
                                        ui.close_menu();
                                    }
                                    },
                                );
                                if components::menu_item(ui, pal, Icon::Compress, "Collapse")
                                    .clicked()
                                {
                                    it.toggle_collapse = Some(col.id.clone());
                                    ui.close_menu();
                                }
                                components::menu_divider(ui, pal);
                                if components::menu_item_danger(
                                    ui,
                                    pal,
                                    Icon::Trash,
                                    "Delete column…",
                                )
                                .clicked()
                                {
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
                // Header + gaps + quick-add reserve the rest,
                // including an 8px gap between the card list
                // and "Add a card…" so the input never sits
                // flush over a cut card (Part B item 2).
                let scroll_max = (avail_h
                    - tokens::CONTROL_H
                    - tokens::CONTROL_H
                    - 3.0 * tokens::S2)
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
                                    let gap_h = crate::motion::glide_travel(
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
                                    // Hover lift (§3: 2px + soft
                                    // shadow, 120ms). Hover is read
                                    // from last frame's response so
                                    // the lift can wrap this frame's
                                    // painting; layout never moves.
                                    let hover_key =
                                        egui::Id::new(("card_hovered", &card.card_id));
                                    let was_hovered = ui
                                        .ctx()
                                        .data(|d| d.get_temp::<bool>(hover_key))
                                        .unwrap_or(false);
                                    let hover_t = crate::motion::hover_t(
                                        ui,
                                        card_drag_id,
                                        was_hovered && !lifted,
                                    );
                                    // Added cards fade/rise in and
                                    // glow once; a just-dropped card
                                    // settles with tiny overshoot.
                                    let (enter_o, enter_rise, enter_glow) =
                                        match crate::motion::row_anim(
                                            ui.ctx(),
                                            &card.task_id,
                                        ) {
                                            Some((
                                                crate::motion::RowAnimKind::Add,
                                                t,
                                            )) => {
                                                let (h, o, g) =
                                                    crate::motion::add_phases(
                                                        t,
                                                        crate::motion::mode(ui.ctx()),
                                                    );
                                                let rise = if crate::motion::movement(
                                                    ui.ctx(),
                                                ) {
                                                    (1.0 - h) * tokens::POPUP_RISE
                                                } else {
                                                    0.0
                                                };
                                                (o, rise, g)
                                            }
                                            _ => (1.0, 0.0, 0.0),
                                        };
                                    let settle_id =
                                        egui::Id::new(("card_settle", &card.card_id));
                                    let settle_dy =
                                        crate::motion::settle_dy(ui.ctx(), settle_id);
                                    let glow = enter_glow.max(
                                        crate::motion::glow_alpha(ui.ctx(), settle_id),
                                    );
                                    let lift = if lifted {
                                        1.0
                                    } else {
                                        hover_t * 0.4
                                    };
                                    let dy = enter_rise + settle_dy
                                        - if crate::motion::movement(ui.ctx()) {
                                            2.0 * hover_t
                                        } else {
                                            0.0
                                        };
                                    let mut inner = None;
                                    crate::motion::translate(
                                        ui,
                                        egui::vec2(0.0, dy),
                                        |ui| {
                                            ui.scope(|ui| {
                                                ui.set_opacity(enter_o);
                                                inner = Some(ui.dnd_drag_source(
                                                    card_drag_id,
                                                    DragItem::Card(
                                                        card.card_id.clone(),
                                                    ),
                                                    |ui| {
                                                        task_card_face_lifted(
                                                            ui,
                                                            pal,
                                                            &card.title,
                                                            &card.priority,
                                                            card.start_date.as_deref(),
                                                            card.due_date.as_deref(),
                                                            !card
                                                                .description
                                                                .trim()
                                                                .is_empty(),
                                                            card.status == "done",
                                                            card_content_w,
                                                            lift,
                                                        );
                                                    },
                                                ));
                                            });
                                        },
                                    );
                                    let inner = inner.expect("card rendered");
                                    ui.ctx().data_mut(|d| {
                                        d.insert_temp(
                                            hover_key,
                                            inner.response.hovered(),
                                        )
                                    });
                                    if glow > 0.0 && !lifted {
                                        ui.painter().rect_filled(
                                            inner.response.rect,
                                            tokens::RADIUS_CARD,
                                            crate::motion::lerp(
                                                egui::Color32::TRANSPARENT,
                                                pal.accent,
                                                glow * 0.35,
                                            ),
                                        );
                                    }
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
                                        if components::menu_item(
                                            ui,
                                            pal,
                                            Icon::ListTodo,
                                            "Open",
                                        )
                                        .clicked()
                                        {
                                            it.open_task =
                                                Some(card.task_id.clone());
                                            ui.close_menu();
                                        }
                                        components::menu_divider(ui, pal);
                                        ui.label(
                                            RichText::new("Move to")
                                                .size(tokens::TYPE_CAPTION.size)
                                                .color(pal.secondary),
                                        );
                                        for (cid, cname) in &other_columns {
                                            if components::menu_item(
                                                ui,
                                                pal,
                                                Icon::Board,
                                                cname,
                                            )
                                            .clicked()
                                            {
                                                it.menu_move = Some((card.card_id.clone(), cid.clone()));
                                                ui.close_menu();
                                            }
                                        }
                                        if components::menu_item(
                                            ui,
                                            pal,
                                            Icon::CopyPlus,
                                            "Duplicate",
                                        )
                                        .clicked()
                                        {
                                            it.duplicate_task = Some(card.task_id.clone());
                                            ui.close_menu();
                                        }
                                        components::menu_divider(ui, pal);
                                        if components::menu_item_danger(
                                            ui,
                                            pal,
                                            Icon::Trash,
                                            "Delete to-do…",
                                        )
                                        .clicked()
                                        {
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
                                let gap_h = crate::motion::glide_travel(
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
                            })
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

                // Fade the cut card at the list's bottom edge
                // when more cards sit below, so "Add a card…"
                // never reads as covering the last card.
                components::scroll_fade_bottom(
                    ui,
                    pal.workspace,
                    zone.inner.inner_rect,
                    zone.inner.content_size.y,
                    zone.inner.state.offset.y,
                );
                // 8px gap under the card list (empty columns:
                // message S1 + this S2 ≈ the same rhythm).
                ui.add_space(tokens::S2);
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
// To-do drawer (Round 3 §2.5): replaces the centre modal. 420px,
// slides in from the right edge over the right column, list stays
// visible. Autosaves debounced like notes, flushes on close /
// switch / exit, and every save (and delete) can be undone.
// Shared by Kanban, Schedule, List, Calendar, Home, right panel.
// ---------------------------------------------------------------------------

/// Undo stack cap: deep enough for a working session, bounded.
const UNDO_CAP: usize = 50;
/// Date-picker popover height (header, subtitle, weekday row,
/// six week rows, footer, padding) — fixed so its rect is known
/// before it renders (outside-click and flip-above maths).
const PICKER_H: f32 = 348.0;
const AD_MONTHS_FULL: [&str; 12] = [
    "January", "February", "March", "April", "May", "June", "July", "August",
    "September", "October", "November", "December",
];

/// Push an undo entry, dropping the oldest past the cap. Pure
/// so the stack behaviour is unit-tested.
pub fn push_undo_entry(
    stack: &mut Vec<crate::app::TodoUndo>,
    entry: crate::app::TodoUndo,
    cap: usize,
) {
    stack.push(entry);
    if stack.len() > cap {
        stack.drain(0..stack.len() - cap);
    }
}

/// The picker's AD month grid: whole weeks (Sunday first), None
/// for the padding cells before the 1st / after the last day.
/// Each real cell is an AD date; its BS day comes from the
/// same sutra-core conversion the calendar uses.
pub fn picker_grid(year: i32, month: u32) -> Vec<Option<AdDate>> {
    let first = AdDate {
        year,
        month,
        day: 1,
    };
    let first_wd = ad_to_bs(first)
        .ok()
        .and_then(|bs| sutra_core::calendar::bs_weekday(bs).ok())
        .unwrap_or(0) as usize;
    let days = crate::calendar::days_in_ad_month(year, month) as usize;
    let cells = (first_wd + days).div_ceil(7) * 7;
    (0..cells)
        .map(|i| {
            if i < first_wd || i >= first_wd + days {
                None
            } else {
                Some(AdDate {
                    year,
                    month,
                    day: (i - first_wd + 1) as u32,
                })
            }
        })
        .collect()
}

/// The picker's BS month grid (Part A A3): whole weeks
/// (Sunday first), None for padding. Primary grid in BS and
/// Full display modes, where the BS day is the large number
/// and the AD day sits small under it.
pub fn picker_grid_bs(
    year: i32,
    month: u32,
) -> Vec<Option<sutra_core::calendar::BsDate>> {
    use sutra_core::calendar::{bs_weekday, days_in_bs_month, BsDate};
    let first_wd = bs_weekday(BsDate {
        year,
        month,
        day: 1,
    })
    .unwrap_or(0) as usize;
    let days = days_in_bs_month(year, month).unwrap_or(30) as usize;
    let cells = (first_wd + days).div_ceil(7) * 7;
    (0..cells)
        .map(|i| {
            if i < first_wd || i >= first_wd + days {
                None
            } else {
                Some(BsDate {
                    year,
                    month,
                    day: (i - first_wd + 1) as u32,
                })
            }
        })
        .collect()
}

/// Shift a (year, month) by whole months, wrapping the year.
pub fn shift_month(year: i32, month: u32, delta: i32) -> (i32, u32) {
    let total = year * 12 + (month as i32 - 1) + delta;
    (total.div_euclid(12), (total.rem_euclid(12) + 1) as u32)
}

/// BS day number shown under an AD date in the picker.
pub fn picker_bs_day(ad: AdDate) -> Option<u32> {
    ad_to_bs(ad).ok().map(|bs| bs.day)
}

/// Picker popover rect (Part A A3): beside the field, on its
/// left, tops aligned — never covering the drawer title.
/// Only when there is no room on the left (very narrow
/// window) does it drop below the field, still clear of the
/// title. Always clamped inside the screen.
pub fn picker_rect(screen: egui::Rect, anchor: egui::Rect) -> egui::Rect {
    let w = tokens::PICKER_W;
    let left_x = anchor.left() - tokens::S2 - w;
    if left_x >= screen.left() + tokens::S2 {
        let y = anchor
            .top()
            .clamp(
                screen.top() + tokens::S2,
                (screen.bottom() - PICKER_H - tokens::S2)
                    .max(screen.top() + tokens::S2),
            );
        return egui::Rect::from_min_size(
            egui::pos2(left_x, y),
            egui::vec2(w, PICKER_H),
        );
    }
    let x = anchor
        .left()
        .min(screen.right() - w - tokens::S3)
        .max(screen.left() + tokens::S3);
    let mut y = anchor.bottom() + tokens::S2;
    if y + PICKER_H > screen.bottom() - tokens::S3 {
        y = (anchor.top() - PICKER_H - tokens::S2).max(screen.top() + tokens::S3);
    }
    egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, PICKER_H))
}

/// Undo toast x for bottom-centre placement (Part A A3):
/// centred on the screen, clamped inside it.
pub fn toast_centre_x(screen: egui::Rect, toast_w: f32) -> f32 {
    (screen.center().x - toast_w / 2.0).clamp(
        screen.left() + tokens::S3,
        (screen.right() - toast_w - tokens::S3).max(screen.left() + tokens::S3),
    )
}

#[cfg(test)]
mod drawer_tests {
    use super::*;
    use crate::app::{TodoSnapshot, TodoUndo};
    use sutra_core::calendar::{bs_to_ad, BsDate};

    fn snap(title: &str) -> TodoSnapshot {
        TodoSnapshot {
            title: title.to_string(),
            notes: String::new(),
            priority: "none".to_string(),
            start: None,
            due: None,
            done: false,
            column_id: "col".to_string(),
        }
    }

    #[test]
    fn undo_stack_is_lifo_and_capped() {
        let mut stack: Vec<TodoUndo> = Vec::new();
        for i in 0..60 {
            push_undo_entry(
                &mut stack,
                TodoUndo {
                    task_id: Some(format!("t{i}")),
                    snapshot: snap(&format!("title {i}")),
                    label: "edit".to_string(),
                },
                UNDO_CAP,
            );
        }
        assert_eq!(stack.len(), UNDO_CAP);
        // Oldest dropped, newest pops first.
        assert_eq!(stack.first().unwrap().snapshot.title, "title 10");
        assert_eq!(stack.pop().unwrap().snapshot.title, "title 59");
        assert_eq!(stack.pop().unwrap().snapshot.title, "title 58");
    }

    #[test]
    fn picker_grid_and_bs_conversion_agree_with_calendar() {
        // Nepali new year 2081 BS = 13 April 2024 AD (known
        // anchor, same engine as the calendar views).
        let ad = bs_to_ad(BsDate {
            year: 2081,
            month: 1,
            day: 1,
        })
        .unwrap();
        assert_eq!(
            ad,
            AdDate {
                year: 2024,
                month: 4,
                day: 13
            }
        );
        assert_eq!(picker_bs_day(ad), Some(1));
        // Round trip through the picker cell conversion.
        let bs = ad_to_bs(ad).unwrap();
        assert_eq!(bs_to_ad(bs).unwrap(), ad);
        // December 2026: 31 days, whole weeks only.
        let grid = picker_grid(2026, 12);
        assert_eq!(grid.len() % 7, 0);
        let real: Vec<AdDate> = grid.iter().flatten().copied().collect();
        assert_eq!(real.len(), 31);
        assert_eq!(real.first().unwrap().day, 1);
        assert_eq!(real.last().unwrap().day, 31);
        // Every cell converts to a BS date and back.
        for cell in real {
            let bs = ad_to_bs(cell).unwrap();
            assert_eq!(bs_to_ad(bs).unwrap(), cell);
        }
    }

    #[test]
    fn picker_bs_grid_and_month_shift() {
        // Poush 2083 (the QA "today" month): whole weeks,
        // every cell converts to AD and back.
        let grid = picker_grid_bs(2083, 9);
        assert_eq!(grid.len() % 7, 0);
        let real: Vec<_> = grid.iter().flatten().copied().collect();
        assert!((29..=32).contains(&real.len()));
        assert_eq!(real.first().unwrap().day, 1);
        for cell in real {
            let ad = bs_to_ad(cell).unwrap();
            assert_eq!(ad_to_bs(ad).unwrap(), cell);
        }
        assert_eq!(shift_month(2083, 12, 1), (2084, 1));
        assert_eq!(shift_month(2083, 1, -1), (2082, 12));
        assert_eq!(shift_month(2026, 12, 1), (2027, 1));
    }

    #[test]
    fn picker_opens_beside_field_not_over_drawer_title() {
        let screen = egui::Rect::from_min_size(
            egui::pos2(0.0, 0.0),
            egui::vec2(1365.0, 768.0),
        );
        // Due-date field inside the 420px drawer at the right.
        let anchor = egui::Rect::from_min_size(
            egui::pos2(969.0, 420.0),
            egui::vec2(168.0, 32.0),
        );
        let rect = picker_rect(screen, anchor);
        // Beside the field: entirely left of it, top aligned,
        // so the drawer title (top of the drawer) is clear.
        assert!(rect.right() <= anchor.left());
        // Top-aligned with the field unless clamped up to fit.
        assert!(rect.top() <= anchor.top());
        assert!(rect.bottom() <= screen.bottom() - tokens::S2);
        assert!(screen.contains_rect(rect));
        // Field near the bottom: clamped up, still beside.
        let low = egui::Rect::from_min_size(
            egui::pos2(969.0, 700.0),
            egui::vec2(168.0, 32.0),
        );
        let rect = picker_rect(screen, low);
        assert!(rect.right() <= low.left());
        assert!(screen.contains_rect(rect));
        // Very narrow window: no room beside, drops below the
        // field instead of covering the title.
        let narrow = egui::Rect::from_min_size(
            egui::pos2(0.0, 0.0),
            egui::vec2(500.0, 768.0),
        );
        let anchor = egui::Rect::from_min_size(
            egui::pos2(104.0, 300.0),
            egui::vec2(168.0, 32.0),
        );
        let rect = picker_rect(narrow, anchor);
        assert!(rect.top() >= anchor.bottom());
        assert!(narrow.contains_rect(rect));
    }

    #[test]
    fn undo_toast_centres_at_bottom() {
        let screen = egui::Rect::from_min_size(
            egui::pos2(0.0, 0.0),
            egui::vec2(1365.0, 768.0),
        );
        let x = toast_centre_x(screen, 320.0);
        assert!((x + 160.0 - screen.center().x).abs() < 0.5);
        // Wider than the screen clamps inside.
        assert_eq!(toast_centre_x(screen, 2000.0), tokens::S3);
    }
}

impl SutraApp {
    /// Drawer buffers as a snapshot, or why they cannot save
    /// yet (empty title, a date that is not YYYY-MM-DD). An
    /// invalid buffer never reaches the database.
    pub fn buffer_snapshot(&self) -> Result<crate::app::TodoSnapshot, String> {
        let title = self.card_title_buf.trim().to_string();
        if title.is_empty() {
            return Err("The to-do needs a title.".to_string());
        }
        let parse_field = |buf: &str| -> Result<Option<String>, String> {
            let t = buf.trim();
            if t.is_empty() {
                Ok(None)
            } else if parse_ad(t).is_some() {
                Ok(Some(t.to_string()))
            } else {
                Err("Dates must be valid and written as YYYY-MM-DD.".to_string())
            }
        };
        Ok(crate::app::TodoSnapshot {
            title,
            notes: self.card_notes_buf.clone(),
            priority: self.card_priority.clone(),
            start: parse_field(&self.card_start_buf)?,
            due: parse_field(&self.card_due_buf)?,
            done: self.card_done,
            column_id: self.card_column_id.clone(),
        })
    }

    /// Raw buffer fingerprint for edit detection (valid or not).
    pub fn buffer_fingerprint(&self) -> String {
        format!(
            "{}\u{1}{}\u{1}{}\u{1}{}\u{1}{}\u{1}{}\u{1}{}",
            self.card_title_buf,
            self.card_notes_buf,
            self.card_priority,
            self.card_start_buf,
            self.card_due_buf,
            self.card_done,
            self.card_column_id
        )
    }

    fn load_buffers(&mut self, snap: &crate::app::TodoSnapshot) {
        self.card_title_buf = snap.title.clone();
        self.card_notes_buf = snap.notes.clone();
        self.card_priority = snap.priority.clone();
        self.card_start_buf = snap.start.clone().unwrap_or_default();
        self.card_due_buf = snap.due.clone().unwrap_or_default();
        self.card_done = snap.done;
        self.card_column_id = snap.column_id.clone();
        self.card_delete_armed = false;
        self.card_err = None;
        self.card_picker = None;
        self.card_last_edit = None;
        self.card_just_saved = false;
        self.card_prev_buffers = Some(self.buffer_fingerprint());
    }

    /// Snapshot of a stored to-do (for delete undo).
    fn snapshot_of_task(&self, task_id: &str) -> Option<crate::app::TodoSnapshot> {
        if let Some(card) = self.card_of(task_id) {
            return Some(crate::app::TodoSnapshot {
                title: card.title.clone(),
                notes: card.description.clone(),
                priority: card.priority.clone(),
                start: card.start_date.clone(),
                due: card.due_date.clone(),
                done: card.status == "done",
                column_id: card.column_id.clone(),
            });
        }
        self.tasks.iter().find(|t| t.id == task_id).map(|t| {
            crate::app::TodoSnapshot {
                title: t.title.clone(),
                notes: t.description.clone(),
                priority: t.priority.clone(),
                start: t.start_date.clone(),
                due: t.due_date.clone(),
                done: t.status == "done",
                column_id: String::new(),
            }
        })
    }

    /// Write a snapshot to the one shared record and refresh
    /// every view's cache. Column and tick are two spellings
    /// of the same fact (Done = complete): a changed column
    /// wins and the tick follows it; otherwise a changed tick
    /// moves the card (to Done, or back to its previous
    /// column). Applying both would let them undo each other.
    fn apply_snapshot(&mut self, task_id: &str, snap: &crate::app::TodoSnapshot) {
        let Some(db) = &self.db else { return };
        let _ = db.update_task_details(
            task_id,
            &snap.title,
            &snap.notes,
            &snap.priority,
            snap.start.as_deref(),
            snap.due.as_deref(),
        );
        let current_done = self
            .tasks
            .iter()
            .find(|t| t.id == task_id)
            .map(|t| t.status == "done")
            .unwrap_or(false);
        let column_changed = !snap.column_id.is_empty()
            && match self.card_of(task_id) {
                Some(card) => card.column_id != snap.column_id,
                None => true,
            };
        if column_changed {
            match self.card_of(task_id) {
                Some(card) => {
                    let card_id = card.card_id.clone();
                    let _ = db.move_card(&card_id, &snap.column_id, usize::MAX);
                }
                None => {
                    if let Some(board) = &self.board_id {
                        let _ = db.place_task_on_board(board, task_id, &snap.column_id);
                    }
                }
            }
        } else if snap.done != current_done {
            let _ = db.set_task_status(task_id, if snap.done { "done" } else { "todo" });
        }
        self.reload_board();
        self.reload_tasks();
    }

    /// After a write, the database is the truth for done +
    /// column (Done move ticks, untick returns to the previous
    /// column): sync those two buffers and the saved snapshot
    /// so the drawer never shows a stale tick or column.
    fn sync_saved_from_db(&mut self, task_id: &str, mut snap: crate::app::TodoSnapshot) {
        if let Some(card) = self.card_of(task_id) {
            snap.column_id = card.column_id.clone();
            snap.done = card.status == "done";
            self.card_column_id = snap.column_id.clone();
            self.card_done = snap.done;
        }
        self.card_saved = Some(snap);
        self.card_prev_buffers = Some(self.buffer_fingerprint());
        self.card_last_edit = None;
        self.card_just_saved = true;
        self.card_err = None;
    }

    /// Autosave the drawer now. False when the buffers cannot
    /// save yet (the error is shown in the drawer and nothing
    /// was written). Create mode creates the to-do on its
    /// first save, then edits it like any other.
    fn save_card_drawer(&mut self) -> bool {
        let snap = match self.buffer_snapshot() {
            Ok(s) => s,
            Err(e) => {
                self.card_err = Some(e);
                return false;
            }
        };
        if self.creating_card.is_some() {
            let Some(db) = &self.db else { return false };
            let Some(board) = self.board_id.clone() else {
                return false;
            };
            let column = if snap.column_id.is_empty() {
                self.default_todo_column_id()
            } else {
                Some(snap.column_id.clone())
            };
            let Some(column) = column else { return false };
            let Ok(task_id) = db.add_card(&board, &column, &self.workspace_id, &snap.title)
            else {
                return false;
            };
            let _ = db.update_task_details(
                &task_id,
                &snap.title,
                &snap.notes,
                &snap.priority,
                snap.start.as_deref(),
                snap.due.as_deref(),
            );
            if snap.done {
                let _ = db.set_task_status(&task_id, "done");
            }
            self.creating_card = None;
            self.open_card = Some(task_id.clone());
            self.reload_board();
            self.reload_tasks();
            // Creation itself is not pushed: Undo is for edits
            // and deletes (§2.5); deleting the new to-do is
            // one click away in the same drawer.
            self.sync_saved_from_db(&task_id, snap);
            return true;
        }
        let Some(task_id) = self.open_card.clone() else {
            return true;
        };
        if self.card_saved.as_ref() == Some(&snap) {
            return true;
        }
        if let Some(prev) = self.card_saved.clone() {
            push_undo_entry(
                &mut self.card_undo,
                crate::app::TodoUndo {
                    task_id: Some(task_id.clone()),
                    snapshot: prev,
                    label: format!("Edited “{}”", snap.title),
                },
                UNDO_CAP,
            );
        }
        self.apply_snapshot(&task_id, &snap);
        self.sync_saved_from_db(&task_id, snap);
        true
    }

    /// Flush any pending drawer edit immediately (close,
    /// switch to another to-do, app exit). False = the buffers
    /// are invalid and the drawer must stay open on them —
    /// never silently drop an edit. An untouched new to-do
    /// (no title yet) is simply discarded.
    pub fn flush_card_drawer(&mut self) -> bool {
        if self.open_card.is_none() && self.creating_card.is_none() {
            return true;
        }
        if self.creating_card.is_some() && self.card_title_buf.trim().is_empty() {
            self.creating_card = None;
            self.card_picker = None;
            self.card_saved = None;
            return true;
        }
        match self.buffer_snapshot() {
            Err(e) => {
                self.card_err = Some(e);
                false
            }
            Ok(snap) => {
                if self.creating_card.is_none() && self.card_saved.as_ref() == Some(&snap) {
                    true
                } else {
                    self.save_card_drawer()
                }
            }
        }
    }

    fn close_card_drawer(&mut self) {
        if self.flush_card_drawer() {
            self.open_card = None;
            self.creating_card = None;
            self.card_saved = None;
            self.card_picker = None;
            self.card_delete_armed = false;
            self.card_err = None;
        }
    }

    /// Undo the last autosaved edit or delete (§2.5). Edits
    /// restore the previous snapshot in place; a delete
    /// recreates the to-do (new id) in its column with its
    /// dates, priority, notes and completion, and reopens it.
    pub fn undo_card_change(&mut self) {
        // A pending edit saves first (pushing its own undo
        // entry), so Undo always steps back one saved state.
        if (self.open_card.is_some() || self.creating_card.is_some())
            && !self.flush_card_drawer()
        {
            return;
        }
        let Some(entry) = self.card_undo.pop() else {
            return;
        };
        self.card_undo_toast = None;
        self.status = format!("Undid: {}", entry.label);
        let snap = entry.snapshot;
        let existing = entry.task_id.filter(|tid| {
            self.card_of(tid).is_some() || self.tasks.iter().any(|t| &t.id == tid)
        });
        if let Some(task_id) = existing {
            self.apply_snapshot(&task_id, &snap);
            self.open_card = Some(task_id.clone());
            self.creating_card = None;
            self.load_buffers(&snap);
            self.sync_saved_from_db(&task_id, snap);
            self.card_just_saved = false;
            return;
        }
        // Recreate a deleted to-do.
        let Some(db) = &self.db else { return };
        let Some(board) = self.board_id.clone() else {
            return;
        };
        let column = if self.board_columns.iter().any(|c| c.id == snap.column_id) {
            Some(snap.column_id.clone())
        } else {
            self.default_todo_column_id()
        };
        let Some(column) = column else { return };
        let Ok(task_id) = db.add_card(&board, &column, &self.workspace_id, &snap.title)
        else {
            return;
        };
        let _ = db.update_task_details(
            &task_id,
            &snap.title,
            &snap.notes,
            &snap.priority,
            snap.start.as_deref(),
            snap.due.as_deref(),
        );
        if snap.done {
            let _ = db.set_task_status(&task_id, "done");
        }
        self.reload_board();
        self.reload_tasks();
        self.open_card = Some(task_id.clone());
        self.creating_card = None;
        self.load_buffers(&snap);
        self.sync_saved_from_db(&task_id, snap);
        self.card_just_saved = false;
    }

    /// Delete with an Undo offer: the snapshot is pushed
    /// before the row goes, and the toast offers it back.
    fn delete_todo_with_undo(&mut self, task_id: &str) {
        if let Some(snap) = self.snapshot_of_task(task_id) {
            let label = format!("Deleted “{}”", snap.title);
            push_undo_entry(
                &mut self.card_undo,
                crate::app::TodoUndo {
                    task_id: None,
                    snapshot: snap,
                    label: label.clone(),
                },
                UNDO_CAP,
            );
            self.card_undo_toast = Some((label, std::time::Instant::now()));
        }
        if let Some(db) = &self.db {
            let _ = db.delete_task(task_id);
        }
        if self.open_card.as_deref() == Some(task_id) {
            self.open_card = None;
            self.card_saved = None;
            self.card_picker = None;
            self.card_delete_armed = false;
        }
        self.reload_board();
        self.reload_tasks();
    }

    /// The Undo toast after a delete: the one shared
    /// wording/look (Part C item 3), 8s like everywhere.
    fn undo_toast(&mut self, ctx: &egui::Context) {
        let Some((label, since)) = self.card_undo_toast.clone() else {
            return;
        };
        if since.elapsed() > std::time::Duration::from_secs(8) {
            self.card_undo_toast = None;
            return;
        }
        ctx.request_repaint_after(std::time::Duration::from_secs(1));
        let pal = self.pal();
        match components::undo_toast(ctx, &pal, "todo_undo_toast", &label) {
            Some(components::UndoToastAction::Undo) => self.undo_card_change(),
            Some(components::UndoToastAction::Dismiss) => {
                self.card_undo_toast = None;
            }
            None => {}
        }
    }

    /// One drawer date row (§2.5): typed YYYY-MM-DD field (wide
    /// enough never to clip, B8), calendar button opening the
    /// BS+AD picker, and the BS reading beside it.
    fn drawer_date_row(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        field: crate::app::DateField,
        label: &str,
    ) {
        components::section_label(ui, pal, label);
        let buf = match field {
            crate::app::DateField::Start => &mut self.card_start_buf,
            _ => &mut self.card_due_buf,
        };
        let mut anchor = None;
        let mut toggle_picker = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = tokens::S2;
            let resp = components::text_input(ui, pal, buf, "YYYY-MM-DD", 168.0);
            anchor = Some(resp.rect);
            if components::icon_button(ui, pal, Icon::Calendar, "Pick a date (BS and AD)")
                .clicked()
            {
                toggle_picker = true;
            }
            if let Some(bs) = due_label(buf) {
                ui.label(
                    RichText::new(bs)
                        .size(tokens::TYPE_CAPTION.size)
                        .color(pal.secondary),
                );
            } else if !buf.trim().is_empty() {
                ui.label(
                    RichText::new("Use YYYY-MM-DD")
                        .size(tokens::TYPE_CAPTION.size)
                        .color(pal.error),
                );
            }
        });
        let Some(anchor) = anchor else { return };
        // QA hook: SUTRA_OPEN_DATE_PICKER=start|due opens the
        // picker once, for screenshot verification.
        let qa = std::env::var("SUTRA_OPEN_DATE_PICKER").unwrap_or_default();
        let qa_field = match qa.as_str() {
            "start" => Some(crate::app::DateField::Start),
            "due" => Some(crate::app::DateField::Due),
            _ => None,
        };
        if qa_field == Some(field) && self.card_picker.is_none() {
            let done_id = egui::Id::new("qa_picker_opened");
            if !ui.ctx().data(|d| d.get_temp::<bool>(done_id).unwrap_or(false)) {
                ui.ctx().data_mut(|d| d.insert_temp(done_id, true));
                toggle_picker = true;
            }
        }
        if toggle_picker {
            if matches!(&self.card_picker, Some(p) if p.field == field) {
                self.card_picker = None;
            } else {
                let buf_now = match field {
                    crate::app::DateField::Start => &self.card_start_buf,
                    _ => &self.card_due_buf,
                };
                let shown = parse_ad(buf_now).unwrap_or_else(crate::calendar::today_ad);
                let shown_bs = ad_to_bs(shown).unwrap_or(
                    sutra_core::calendar::BsDate {
                        year: 2083,
                        month: 1,
                        day: 1,
                    },
                );
                self.card_picker = Some(crate::app::DatePicker {
                    field,
                    year: shown.year,
                    month: shown.month,
                    bs_year: shown_bs.year,
                    bs_month: shown_bs.month,
                    anchor,
                });
            }
        } else if let Some(p) = &mut self.card_picker {
            // Keep the anchor glued to the field while sliding.
            if p.field == field {
                p.anchor = anchor;
            }
        }
    }

    /// The date picker (Part A A3, v0.1.7 item 2): follows
    /// the Calendar dates setting like the rest of the app.
    /// One large number per day, as in the right panel — BS
    /// in BS/Full display, AD in AD display; the second
    /// calendar never stacks inside the cell. The selected
    /// date in BS and AD sits in one line under the grid.
    /// Today / Tomorrow / Clear below; typing the date in
    /// the field stays possible. Opens beside the field
    /// (picker_rect), never over the drawer title. Also
    /// serves the event editor's start/end dates.
    pub fn date_picker_popup(&mut self, ctx: &egui::Context, pal: &Palette) {
        let Some(picker) = self.card_picker else {
            return;
        };
        let screen = ctx.screen_rect();
        let rect = picker_rect(screen, picker.anchor);
        let today = crate::calendar::today_ad();
        let selected = parse_ad(match picker.field {
            crate::app::DateField::Start => &self.card_start_buf,
            crate::app::DateField::Due => &self.card_due_buf,
            crate::app::DateField::EventStart => &self.ev_ad_start,
            crate::app::DateField::EventEnd => &self.ev_ad_end,
        });
        // 0 = BS, 1 = AD, 2 = Full (BS large + AD small).
        let ad_primary = self.cal_display == 1;
        let mut pick: Option<Option<AdDate>> = None; // Some(None) = Clear
        let mut shift: i32 = 0;
        egui::Area::new(egui::Id::new("todo_date_picker"))
            .order(egui::Order::Foreground)
            .fixed_pos(rect.min)
            .show(ctx, |ui| {
                crate::popup::popup_frame(ui, &pal, egui::Margin::same(tokens::S3), |ui, pal| {
                        ui.set_width(tokens::PICKER_W - tokens::S3 * 2.0);
                        ui.set_height(PICKER_H - tokens::S3 * 2.0);
                        // Header: primary month large, the other
                        // calendar's span small under it.
                        let (title, subtitle) = if ad_primary {
                            let first_bs = ad_to_bs(AdDate {
                                year: picker.year,
                                month: picker.month,
                                day: 1,
                            })
                            .ok();
                            let last_bs = ad_to_bs(AdDate {
                                year: picker.year,
                                month: picker.month,
                                day: crate::calendar::days_in_ad_month(
                                    picker.year,
                                    picker.month,
                                ),
                            })
                            .ok();
                            let sub = match (first_bs, last_bs) {
                                (Some(a), Some(b)) if a.month == b.month => {
                                    format!(
                                        "{} {} BS",
                                        crate::calendar::BS_MONTHS
                                            [(a.month - 1) as usize],
                                        a.year
                                    )
                                }
                                (Some(a), Some(b)) => format!(
                                    "{}–{} {} BS",
                                    crate::calendar::BS_MONTHS
                                        [(a.month - 1) as usize],
                                    crate::calendar::BS_MONTHS
                                        [(b.month - 1) as usize],
                                    b.year
                                ),
                                _ => String::new(),
                            };
                            (
                                format!(
                                    "{} {}",
                                    AD_MONTHS_FULL[(picker.month - 1) as usize],
                                    picker.year
                                ),
                                sub,
                            )
                        } else {
                            let first_ad = sutra_core::calendar::bs_to_ad(
                                sutra_core::calendar::BsDate {
                                    year: picker.bs_year,
                                    month: picker.bs_month,
                                    day: 1,
                                },
                            )
                            .ok();
                            let last_day =
                                sutra_core::calendar::days_in_bs_month(
                                    picker.bs_year,
                                    picker.bs_month,
                                )
                                .unwrap_or(30);
                            let last_ad = sutra_core::calendar::bs_to_ad(
                                sutra_core::calendar::BsDate {
                                    year: picker.bs_year,
                                    month: picker.bs_month,
                                    day: last_day,
                                },
                            )
                            .ok();
                            let sub = match (first_ad, last_ad) {
                                (Some(a), Some(b)) if a.month == b.month => {
                                    format!(
                                        "{} {} AD",
                                        AD_MONTHS_FULL[(a.month - 1) as usize],
                                        a.year
                                    )
                                }
                                (Some(a), Some(b)) => format!(
                                    "{}–{} {} AD",
                                    AD_MONTHS_FULL[(a.month - 1) as usize],
                                    AD_MONTHS_FULL[(b.month - 1) as usize],
                                    b.year
                                ),
                                _ => String::new(),
                            };
                            (
                                format!(
                                    "{} {} BS",
                                    crate::calendar::BS_MONTHS
                                        [(picker.bs_month - 1) as usize],
                                    picker.bs_year
                                ),
                                sub,
                            )
                        };
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = tokens::S1;
                            if components::icon_button(
                                ui,
                                pal,
                                Icon::ChevronLeft,
                                "Previous month",
                            )
                            .clicked()
                            {
                                shift = -1;
                            }
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 0.0;
                                ui.label(
                                    RichText::new(title)
                                        .size(tokens::TYPE_UI.size)
                                        .strong()
                                        .color(pal.text),
                                );
                                ui.label(
                                    RichText::new(subtitle)
                                        .size(tokens::TYPE_CAPTION.size)
                                        .color(pal.secondary),
                                );
                            });
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if components::icon_button(
                                        ui,
                                        pal,
                                        Icon::ChevronRight,
                                        "Next month",
                                    )
                                    .clicked()
                                    {
                                        shift = 1;
                                    }
                                },
                            );
                        });
                        ui.add_space(tokens::S2);
                        // Weekday header + grid. Cells resolve to
                        // (AD date, the one day number shown) in
                        // every mode; picking always writes the
                        // AD ISO date the field holds.
                        let cells: Vec<Option<(AdDate, u32)>> =
                            if ad_primary {
                                picker_grid(picker.year, picker.month)
                                    .into_iter()
                                    .map(|c| c.map(|ad| (ad, ad.day)))
                                    .collect()
                            } else {
                                picker_grid_bs(picker.bs_year, picker.bs_month)
                                    .into_iter()
                                    .map(|c| {
                                        c.and_then(|bs| {
                                            sutra_core::calendar::bs_to_ad(bs)
                                                .ok()
                                                .map(|ad| (ad, bs.day))
                                        })
                                    })
                                    .collect()
                            };
                        egui::Grid::new("picker_grid")
                            .spacing(egui::vec2(0.0, 0.0))
                            .show(ui, |ui| {
                                for wd in ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"] {
                                    ui.allocate_ui_with_layout(
                                        egui::vec2(
                                            tokens::PICKER_CELL_W,
                                            tokens::TYPE_CAPTION.line_height,
                                        ),
                                        egui::Layout::centered_and_justified(
                                            egui::Direction::LeftToRight,
                                        ),
                                        |ui| {
                                            ui.label(
                                                RichText::new(wd)
                                                    .size(tokens::TYPE_CAPTION.size)
                                                    .color(pal.meta),
                                            );
                                        },
                                    );
                                }
                                ui.end_row();
                                for (i, cell) in cells.iter().enumerate() {
                                    let (cell_rect, resp) = ui.allocate_exact_size(
                                        egui::vec2(
                                            tokens::PICKER_CELL_W,
                                            tokens::PICKER_CELL_H,
                                        ),
                                        if cell.is_some() {
                                            egui::Sense::click()
                                        } else {
                                            egui::Sense::hover()
                                        },
                                    );
                                    if let Some((ad, primary)) = cell {
                                        let is_selected = selected == Some(*ad);
                                        let is_today = *ad == today;
                                        if is_selected {
                                            ui.painter().rect_filled(
                                                cell_rect.shrink(2.0),
                                                tokens::RADIUS_CONTROL,
                                                pal.accent_bg,
                                            );
                                        } else if resp.hovered() {
                                            ui.painter().rect_filled(
                                                cell_rect.shrink(2.0),
                                                tokens::RADIUS_CONTROL,
                                                pal.hover,
                                            );
                                        }
                                        if is_today {
                                            ui.painter().rect_stroke(
                                                cell_rect.shrink(2.0),
                                                tokens::RADIUS_CONTROL,
                                                egui::Stroke::new(1.0, pal.accent),
                                            );
                                        }
                                        // One large number, centred
                                        // like the right panel's day
                                        // cells; nothing stacks under
                                        // it (v0.1.7 item 2).
                                        ui.painter().text(
                                            cell_rect.center(),
                                            egui::Align2::CENTER_CENTER,
                                            primary.to_string(),
                                            egui::FontId::new(
                                                tokens::TYPE_CAL_DAY.size,
                                                egui::FontFamily::Name(
                                                    "Inter-Bold".into(),
                                                ),
                                            ),
                                            pal.text,
                                        );
                                        if resp.hovered() {
                                            ui.ctx().set_cursor_icon(
                                                egui::CursorIcon::PointingHand,
                                            );
                                        }
                                        if resp.clicked() {
                                            pick = Some(Some(*ad));
                                        }
                                    }
                                    if i % 7 == 6 {
                                        ui.end_row();
                                    }
                                }
                            });
                        ui.add_space(tokens::S2);
                        // Selected date in both calendars, one
                        // line under the grid (item 2).
                        let selected_line = match selected {
                            Some(ad) => {
                                let bs = ad_to_bs(ad).ok();
                                match bs {
                                    Some(bs) => format!(
                                        "{} {} {} BS · {} {} {} AD",
                                        bs.day,
                                        crate::calendar::BS_MONTHS
                                            [(bs.month - 1) as usize],
                                        bs.year,
                                        ad.day,
                                        crate::calendar::AD_MONTHS
                                            [(ad.month - 1) as usize],
                                        ad.year
                                    ),
                                    None => format!(
                                        "{} {} {} AD",
                                        ad.day,
                                        crate::calendar::AD_MONTHS
                                            [(ad.month - 1) as usize],
                                        ad.year
                                    ),
                                }
                            }
                            None => "No date selected".to_string(),
                        };
                        ui.label(
                            RichText::new(selected_line)
                                .size(tokens::TYPE_CAPTION.size)
                                .color(pal.secondary),
                        );
                        ui.add_space(tokens::S2);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = tokens::S2;
                            if components::secondary_button(ui, pal, "Today").clicked() {
                                pick = Some(Some(today));
                            }
                            if components::secondary_button(ui, pal, "Tomorrow")
                                .clicked()
                            {
                                pick =
                                    Some(Some(crate::schedule::add_days(today, 1)));
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if components::ghost_button(ui, pal, "Clear")
                                        .clicked()
                                    {
                                        pick = Some(None);
                                    }
                                },
                            );
                        });
                    });
            });
        if shift != 0 {
            if let Some(p) = &mut self.card_picker {
                if ad_primary {
                    let (y, m) = shift_month(p.year, p.month, shift);
                    p.year = y;
                    p.month = m;
                    if let Ok(bs) = ad_to_bs(AdDate {
                        year: y,
                        month: m,
                        day: 1,
                    }) {
                        p.bs_year = bs.year;
                        p.bs_month = bs.month;
                    }
                } else {
                    let (y, m) = shift_month(p.bs_year, p.bs_month, shift);
                    p.bs_year = y;
                    p.bs_month = m;
                    if let Ok(ad) = sutra_core::calendar::bs_to_ad(
                        sutra_core::calendar::BsDate {
                            year: y,
                            month: m,
                            day: 1,
                        },
                    ) {
                        p.year = ad.year;
                        p.month = ad.month;
                    }
                }
            }
        }
        if let Some(choice) = pick {
            let value = choice.map(crate::schedule::iso_of).unwrap_or_default();
            match picker.field {
                crate::app::DateField::Start => self.card_start_buf = value,
                crate::app::DateField::Due => self.card_due_buf = value,
                crate::app::DateField::EventStart => {
                    self.ev_ad_start = value;
                    if let Some(bs) = choice.and_then(|ad| ad_to_bs(ad).ok()) {
                        self.ev_bs_start = format!(
                            "{:04}-{:02}-{:02}",
                            bs.year, bs.month, bs.day
                        );
                    }
                }
                crate::app::DateField::EventEnd => {
                    self.ev_ad_end = value;
                    if let Some(bs) = choice.and_then(|ad| ad_to_bs(ad).ok()) {
                        self.ev_bs_end = format!(
                            "{:04}-{:02}-{:02}",
                            bs.year, bs.month, bs.day
                        );
                    }
                }
            }
            self.card_picker = None;
        }
    }

    /// The drawer itself (§2.5), rendered globally so opening a
    /// to-do from any view shows the same editor. Order:
    /// title, complete, column + priority dropdowns, dates,
    /// notes; Delete bottom-left in the warning colour.
    pub fn todo_drawer(&mut self, ctx: &egui::Context) {
        // QA affordance: SUTRA_OPEN_CARD=<task id> opens the
        // drawer directly (screenshot checks, any tab).
        if !self.card_env_done {
            self.card_env_done = true;
            if let Ok(task_id) = std::env::var("SUTRA_OPEN_CARD") {
                if !task_id.is_empty() {
                    self.open_card_detail(&task_id);
                }
            }
        }
        self.undo_toast(ctx);
        let creating = self.creating_card.is_some();
        if !creating && self.open_card.is_none() {
            return;
        }
        // If the task vanished (deleted elsewhere), close quietly.
        if !creating {
            let tid = self.open_card.clone().unwrap_or_default();
            let exists =
                self.card_of(&tid).is_some() || self.tasks.iter().any(|t| t.id == tid);
            if !exists {
                self.open_card = None;
                self.card_saved = None;
                self.card_picker = None;
                return;
            }
        }
        let pal = self.pal();
        let screen = ctx.screen_rect();
        let width = tokens::DRAWER_W.min(screen.width() - tokens::S8);
        // Drawer (§3: slide 240ms Lively, fade Subtle).
        let (slide, drawer_opacity) =
            crate::motion::drawer_t(ctx, egui::Id::new("todo_drawer"));
        let x = screen.right() - width + (1.0 - slide) * width;
        let drawer_rect = egui::Rect::from_min_size(
            egui::pos2(x, screen.top()),
            egui::vec2(width, screen.height()),
        );

        // Debounced autosave, same safety as notes (§2.5):
        // spot the edit, wait ~600ms after typing stops, then
        // write. Flush on close/switch/exit covers the rest.
        let fingerprint = self.buffer_fingerprint();
        if self.card_prev_buffers.as_deref() != Some(fingerprint.as_str()) {
            self.card_prev_buffers = Some(fingerprint);
            self.card_last_edit = Some(std::time::Instant::now());
            self.card_just_saved = false;
        }
        let dirty = if creating {
            !self.card_title_buf.trim().is_empty()
        } else {
            match self.buffer_snapshot() {
                Ok(snap) => self.card_saved.as_ref() != Some(&snap),
                Err(_) => true,
            }
        };
        if dirty {
            if let Some(t) = self.card_last_edit {
                if t.elapsed() > std::time::Duration::from_millis(600) {
                    self.save_card_drawer();
                }
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }

        // Esc backs out one level: picker, then dropdown, then
        // the drawer. Settings/search above keep their own Esc.
        let overlays_open = self.settings_open || self.search_open || self.sync_open;
        if !overlays_open
            && ctx.input(|i| i.key_pressed(egui::Key::Escape))
        {
            if self.card_picker.is_some() {
                ctx.input_mut(|i| {
                    i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
                });
                self.card_picker = None;
                return;
            }
            if !ctx.memory(|m| m.any_popup_open()) {
                ctx.input_mut(|i| {
                    i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
                });
                self.close_card_drawer();
                return;
            }
        }
        // Ctrl+Z undoes the last saved change when no text
        // field owns it (a focused field undoes its own text).
        if ctx.input(|i| {
            i.key_pressed(egui::Key::Z) && i.modifiers.ctrl && !i.modifiers.shift
        }) && ctx.memory(|m| m.focused().is_none())
            && !self.card_undo.is_empty()
        {
            self.undo_card_change();
            return;
        }
        // Outside click closes (and flushes). Clicks into the
        // picker or a dropdown popup are inside, not outside.
        let picker_rect = self
            .card_picker
            .map(|p| picker_rect(screen, p.anchor));
        let pressed_outside = ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer.interact_pos().is_some_and(|p| {
                    !drawer_rect.contains(p)
                        && !picker_rect.is_some_and(|r| r.contains(p))
                })
        });
        if pressed_outside
            && !overlays_open
            && self.pending_delete_todo.is_none()
            && !ctx.memory(|m| m.any_popup_open())
        {
            self.close_card_drawer();
            if self.open_card.is_none() && self.creating_card.is_none() {
                return;
            }
        }

        // Part A (A3): light dim behind the drawer, so rows
        // it covers (date badges cut in half at its edge) read
        // as behind an overlay, not as broken layout. Painted
        // only left of the drawer's resting edge; the drawer
        // itself stays undimmed. Non-interactive: outside
        // click still closes, as before.
        let resting_left = screen.right() - width;
        if resting_left > screen.left() {
            ctx.layer_painter(egui::LayerId::new(
                egui::Order::Middle,
                egui::Id::new("todo_drawer_scrim"),
            ))
            .rect_filled(
                egui::Rect::from_min_max(
                    screen.min,
                    egui::pos2(resting_left, screen.bottom()),
                ),
                0.0,
                egui::Color32::from_black_alpha(64),
            );
        }
        let mut do_close = false;
        let mut do_delete = false;
        let mut do_undo = false;
        egui::Area::new(egui::Id::new("todo_drawer"))
            .order(egui::Order::Middle)
            // constrain(false): egui otherwise clamps the area
            // fully on-screen, which silently ate the slide-in
            // (the drawer appeared at its final x instantly).
            .constrain(false)
            .fixed_pos(drawer_rect.min)
            .show(ctx, |ui| {
                ui.set_opacity(drawer_opacity);
                // Drawer: 12px radius on the free (left)
                // edge, square where it meets the window edge.
                crate::popup::themed_frame(
                    ui,
                    &pal,
                    egui::Margin::same(tokens::S6),
                    egui::Rounding { nw: tokens::RADIUS_CARD, ne: 0.0, sw: tokens::RADIUS_CARD, se: 0.0 },
                    |ui, pal| {
                        ui.set_width(width - tokens::S6 * 2.0);
                        ui.set_height(screen.height() - tokens::S6 * 2.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(if creating {
                                    "New to-do"
                                } else {
                                    "To-do"
                                })
                                .size(tokens::TYPE_CAPTION.size)
                                .strong()
                                .color(pal.secondary),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if components::icon_button(
                                        ui,
                                        &pal,
                                        Icon::X,
                                        "Close (Esc)",
                                    )
                                    .clicked()
                                    {
                                        do_close = true;
                                    }
                                },
                            );
                        });
                        // Fields scroll inside the drawer; the
                        // footer (Delete / Saved / Undo) is
                        // pinned at the bottom.
                        let footer_h = tokens::CONTROL_H + tokens::S3;
                        let scroll_h =
                            (ui.available_height() - footer_h).max(120.0);
                        egui::ScrollArea::vertical()
                            .max_height(scroll_h)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                egui::Frame::none()
                                    .inner_margin(egui::Margin {
                                        left: 0.0,
                                        right: tokens::S4,
                                        top: tokens::S2,
                                        bottom: tokens::S4,
                                    })
                                    .show(ui, |ui| {
                                        ui.add(
                                            egui::TextEdit::singleline(
                                                &mut self.card_title_buf,
                                            )
                                            .font(egui::TextStyle::Heading)
                                            .frame(false)
                                            .hint_text("To-do title")
                                            .desired_width(f32::INFINITY),
                                        );
                                        ui.add_space(tokens::S2);
                                        if components::checkbox(
                                            ui,
                                            &pal,
                                            self.card_done,
                                            "Mark complete",
                                        ) {
                                            self.card_done = !self.card_done;
                                        }
                                        ui.add_space(tokens::S4);

                                        // Column + priority as
                                        // dropdowns (§2.5).
                                        components::section_label(
                                            ui, &pal, "Column",
                                        );
                                        let column_name = self
                                            .board_columns
                                            .iter()
                                            .find(|c| c.id == self.card_column_id)
                                            .map(|c| c.name.clone())
                                            .unwrap_or_else(|| "To Do".to_string());
                                        let columns = self.board_columns.clone();
                                        let dd_w = ui.available_width();
                                        components::dropdown(
                                            ui,
                                            &pal,
                                            "drawer_column",
                                            &column_name,
                                            dd_w,
                                            |ui, pal| {
                                                for col in &columns {
                                                    if components::check_menu_button(
                                                        ui,
                                                        pal,
                                                        Icon::Board,
                                                        self.card_column_id == col.id,
                                                        &col.name,
                                                        true,
                                                    )
                                                    .clicked()
                                                    {
                                                        self.card_column_id =
                                                            col.id.clone();
                                                    }
                                                }
                                            },
                                        );
                                        ui.add_space(tokens::S3);
                                        components::section_label(
                                            ui, &pal, "Priority · This device only",
                                        );
                                        let priority_name =
                                            priority_label(&self.card_priority);
                                        components::dropdown(
                                            ui,
                                            &pal,
                                            "drawer_priority",
                                            &priority_name,
                                            dd_w,
                                            |ui, pal| {
                                                let options: Vec<(String, String)> = self
                                                    .db
                                                    .as_ref()
                                                    .and_then(|db| db.list_labels("priority").ok())
                                                    .map(|ls| ls.iter().map(|l| (l.name.clone(), priority_label(&l.name))).collect())
                                                    .filter(|v: &Vec<(String, String)>| !v.is_empty())
                                                    .unwrap_or_else(|| PRIORITIES.iter().zip(PRIORITY_LABELS.iter()).map(|(v, l)| (v.to_string(), l.to_string())).collect());
                                                for (value, label) in &options {
                                                    if components::check_menu_button(
                                                        ui,
                                                        pal,
                                                        Icon::Flag,
                                                        &self.card_priority == value,
                                                        label,
                                                        true,
                                                    )
                                                    .clicked()
                                                    {
                                                        self.card_priority = value.clone();
                                                    }
                                                }
                                            },
                                        );
                                        ui.add_space(tokens::S3);

                                        self.drawer_date_row(
                                            ui,
                                            &pal,
                                            crate::app::DateField::Start,
                                            "Start date",
                                        );
                                        ui.add_space(tokens::S3);
                                        self.drawer_date_row(
                                            ui,
                                            &pal,
                                            crate::app::DateField::Due,
                                            "Due date",
                                        );
                                        ui.add_space(tokens::S3);

                                        components::section_label(
                                            ui, &pal, "Notes",
                                        );
                                        ui.add(
                                            egui::TextEdit::multiline(
                                                &mut self.card_notes_buf,
                                            )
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
                                    });
                            });
                        ui.add_space(tokens::S3);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = tokens::S2;
                            // Delete bottom-left, warning
                            // colour, with confirm (§2.5).
                            if !creating {
                                if self.card_delete_armed {
                                    if components::danger_button(
                                        ui,
                                        &pal,
                                        "Delete for good?",
                                    )
                                    .clicked()
                                    {
                                        do_delete = true;
                                    }
                                    if components::secondary_button(ui, &pal, "Keep")
                                        .clicked()
                                    {
                                        self.card_delete_armed = false;
                                    }
                                } else if components::danger_button(
                                    ui,
                                    &pal,
                                    "Delete to-do",
                                )
                                .clicked()
                                {
                                    self.card_delete_armed = true;
                                }
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.spacing_mut().item_spacing.x = tokens::S2;
                                    if !self.card_undo.is_empty()
                                        && components::secondary_button(
                                            ui, &pal, "Undo",
                                        )
                                        .clicked()
                                    {
                                        do_undo = true;
                                    }
                                    // "Saved" only after the write
                                    // landed; while typing it says
                                    // what will happen instead.
                                    let status = if dirty {
                                        "Autosaves as you type"
                                    } else if self.card_just_saved {
                                        "Saved"
                                    } else {
                                        ""
                                    };
                                    if !status.is_empty() {
                                        ui.label(
                                            RichText::new(status)
                                                .size(tokens::TYPE_CAPTION.size)
                                                .color(pal.secondary),
                                        );
                                    }
                                },
                            );
                        });
                    });
            });
        self.date_picker_popup(ctx, &pal);
        if do_delete {
            if let Some(task_id) = self.open_card.clone() {
                self.delete_todo_with_undo(&task_id);
            }
        } else if do_undo {
            self.undo_card_change();
        } else if do_close {
            self.close_card_drawer();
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
        // Bulk delete (To Do multi-select) shares this
        // confirmation: same wording, count instead of title.
        let many = self.pending_delete_todos.clone();
        let (task_id, title) = if !many.is_empty() {
            (String::new(), format!("{} to-dos", many.len()))
        } else if let Some(one) = self.pending_delete_todo.clone() {
            one
        } else {
            return;
        };
        let pal = self.pal();
        let mut do_delete = false;
        let mut do_cancel = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let mut open = true;
        let (fade, rise) = crate::motion::popup_t(ctx, egui::Id::new("todo_delete_confirm"));
        crate::popup::scrim(ctx, "todo_delete_confirm_scrim", (115.0 * fade) as u8);
        egui::Window::new("")
            .id(egui::Id::new("todo_delete_confirm"))
            .order(egui::Order::Foreground)
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, rise))
            .fixed_size(egui::vec2(420.0, 0.0))
            .frame(egui::Frame::none())
            .open(&mut open)
            .show(ctx, |ui| {
                ui.set_opacity(fade);
                crate::popup::popup_frame(ui, &pal, egui::Margin::same(tokens::S6), |ui, pal| {
                ui.label(
                    RichText::new(if many.is_empty() {
                        "Delete this to-do?".to_string()
                    } else {
                        format!("Delete {} to-dos?", many.len())
                    })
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
                        if components::danger_button(
                        ui,
                        &pal,
                        if many.is_empty() { "Delete to-do" } else { "Delete to-dos" },
                    )
                    .clicked()
                    {
                            do_delete = true;
                        }
                    });
                });
                });
            });
        if do_delete {
            // Same Undo offer as the drawer delete (§2.5);
            // bulk deletes push one Undo entry per to-do.
            self.pending_delete_todo = None;
            self.pending_delete_todos.clear();
            self.todo_checked.clear();
            if many.is_empty() {
                self.delete_todo_with_undo(&task_id);
            } else {
                for (id, _) in &many {
                    self.delete_todo_with_undo(id);
                }
            }
        } else if do_cancel || !open {
            self.pending_delete_todo = None;
            self.pending_delete_todos.clear();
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
        crate::popup::scrim(ctx, "column_delete_confirm_scrim", (115.0 * fade) as u8);
        egui::Window::new("")
            .id(egui::Id::new("column_delete_confirm"))
            .order(egui::Order::Foreground)
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, rise))
            .fixed_size(egui::vec2(440.0, 0.0))
            .frame(egui::Frame::none())
            .open(&mut open)
            .show(ctx, |ui| {
                ui.set_opacity(fade);
                crate::popup::popup_frame(ui, &pal, egui::Margin::same(tokens::S6), |ui, pal| {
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
            });
        if let Some(disposition) = choice {
            if let Some(db) = &self.db {
                let _ = db.delete_board_column_with(&column_id, &disposition);
            }
            self.pending_delete_column = None;
            self.reload_board();
            self.reload_tasks();
            self.push_undo(crate::manage::UndoAction::RestoreColumn {
                id: column_id.clone(),
                label: format!("Deleted column “{}”", column.name),
            });
        } else if do_cancel || !open {
            self.pending_delete_column = None;
        }
    }
}
