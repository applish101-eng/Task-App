//! Home dashboard: cover hero (waa's own image when set,
//! else the custom background / muted gradient), Recent
//! notes with actions, Overview, Calendar + Upcoming, then
//! widget cards — every number and row derived from real
//! objects, to-dos and events. No dummy data: a widget with
//! no backing object says so and offers to create that
//! object; it never invents habits, meals, shopping items
//! or money. No collection-card row and no dash before
//! section headings (2026-12-31 fix round, waa).

use eframe::egui::{self, Align2, Rect, RichText, Sense, Stroke};
use std::collections::{HashMap, HashSet};
use sutra_core::calendar::{ad_to_bs, bs_to_ad, format_bs_en};

use crate::allnotes::{edited_labels, links_label, today_days, NoteRow};
use crate::app::{SutraApp, TabView};
use crate::calendar::today_ad;
use crate::centre::{
    count_vault_notes, due_label, due_state, group_header, home_overdue_shown,
    plural, stat_segment, task_group, TaskGroup,
};
use crate::components;
use crate::icons::{self, Icon};
use crate::theme::Palette;
use crate::tokens;

/// Widget definitions: (title, create-title, tag, keywords).
pub const WIDGETS: [(&str, &str, &str, &[&str]); 4] = [
    (
        "Habit Tracker",
        "Habit Tracker",
        "habit",
        &["habit", "habits"],
    ),
    (
        "Meal Planner",
        "Meal Planner",
        "meal",
        &["meal", "meals", "recipe", "recipes"],
    ),
    (
        "Shopping List",
        "Shopping List",
        "shopping",
        &["shopping", "groceries", "grocery"],
    ),
    (
        "Finance",
        "Finance",
        "finance",
        &["finance", "money", "budget"],
    ),
];

/// The real object backing a widget, if one exists:
/// keyword in its name or tag/collection labels, most
/// recently edited first. Pure, tested.
pub fn widget_object<'a>(
    rows: &'a [NoteRow],
    keywords: &[&str],
) -> Option<&'a NoteRow> {
    rows.iter()
        .filter(|r| {
            keywords.iter().any(|k| {
                r.name.to_lowercase().contains(k)
                    || r.tag_labels()
                        .iter()
                        .any(|l| l.to_lowercase().contains(k))
            })
        })
        .max_by_key(|r| r.mtime)
}

#[derive(Default)]
struct Intents {
    search_notes: bool,
    tasks: bool,
    calendar: bool,
    new_note: bool,
    open_note: Option<String>,
    create_widget: Option<(&'static str, &'static str)>,
    toggle_overdue: bool,
    quick_add: bool,
    date_clicked: Option<sutra_core::calendar::BsDate>,
}

fn section_title(ui: &mut egui::Ui, pal: &Palette, label: &str, count: Option<usize>) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = tokens::S2;
        // No dash/rule before the heading (2026-12-31 fix
        // round): the label itself is the section mark.
        ui.label(
            RichText::new(label)
                .size(tokens::TYPE_C_BODY.size)
                .strong()
                .color(pal.text),
        );
        if let Some(n) = count {
            ui.label(
                RichText::new(n.to_string())
                    .size(tokens::TYPE_C_META.size)
                    .color(pal.muted),
            );
        }
    });
    ui.add_space(tokens::S2);
}

fn paint_line(
    ui: &egui::Ui,
    pos: egui::Pos2,
    text: &str,
    ty: tokens::TypeRole,
    color: egui::Color32,
    max_w: f32,
    strong: bool,
) {
    let mut job = egui::text::LayoutJob::default();
    job.append(
        text,
        0.0,
        egui::TextFormat {
            font_id: if strong {
                egui::FontId::new(
                    ty.size,
                    egui::FontFamily::Name("Inter-Bold".into()),
                )
            } else {
                ty.font_id()
            },
            line_height: Some(ty.line_height),
            color,
            ..Default::default()
        },
    );
    job.wrap.max_width = max_w.max(16.0);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = false;
    job.wrap.overflow_character = Some('…');
    let galley = ui.fonts(|f| f.layout_job(job));
    ui.painter().galley(pos, galley, color);
}

/// Wrapped text in a reserved block (max_rows lines,
/// ellipsis only past that) — widget empty copy wraps
/// instead of truncating mid-sentence.
fn paint_wrapped(
    ui: &egui::Ui,
    pos: egui::Pos2,
    text: &str,
    ty: tokens::TypeRole,
    color: egui::Color32,
    max_w: f32,
    max_rows: usize,
) {
    let mut job = egui::text::LayoutJob::default();
    job.append(
        text,
        0.0,
        egui::TextFormat {
            font_id: ty.font_id(),
            line_height: Some(ty.line_height),
            color,
            ..Default::default()
        },
    );
    job.wrap.max_width = max_w.max(16.0);
    job.wrap.max_rows = max_rows;
    job.wrap.break_anywhere = false;
    job.wrap.overflow_character = Some('…');
    let galley = ui.fonts(|f| f.layout_job(job));
    ui.painter().galley(pos, galley, color);
}

impl SutraApp {
    pub fn home_dashboard(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal();
        let today = today_ad();
        let today_iso =
            format!("{}-{:02}-{:02}", today.year, today.month, today.day);
        let notes_n = count_vault_notes(&self.vault_tree);
        let open_n =
            self.tasks.iter().filter(|t| t.status != "done").count();
        let events_today: Vec<String> = self
            .events
            .iter()
            .filter(|e| e.start_date == today_iso)
            .map(|e| e.title.clone())
            .collect();

        // Real objects.
        let rows = self.object_index();
        let by_rel: HashMap<String, NoteRow> =
            rows.iter().map(|r| (r.rel.clone(), r.clone())).collect();
        let recents: Vec<String> = self
            .recents
            .iter()
            .filter_map(|r| r.strip_prefix("note:").map(|s| s.to_string()))
            .filter(|rel| by_rel.contains_key(rel))
            .collect();
        let widget_rows: Vec<Option<NoteRow>> = WIDGETS
            .iter()
            .map(|(_, _, _, kw)| widget_object(&rows, kw).cloned())
            .collect();
        let recent_notes: Vec<(String, String)> = recents
            .iter()
            .take(8)
            .map(|rel| {
                (
                    rel.clone(),
                    by_rel
                        .get(rel)
                        .map(|r| r.name.clone())
                        .unwrap_or_else(|| rel.clone()),
                )
            })
            .collect();

        // To-dos: overdue (capped, Show all), today,
        // upcoming — one dataset, same rows as To Do.
        let ctx = ui.ctx().clone();
        let mut overdue: Vec<(String, String, Option<String>, bool)> = self
            .tasks
            .iter()
            .filter(|t| {
                let done = t.status == "done";
                task_group(done, t.due_date.as_deref(), &today_iso)
                    == TaskGroup::Overdue
                    || (crate::motion::tick_holding_from(&ctx, &t.id)
                        == Some(false)
                        && t.due_date
                            .as_deref()
                            .is_some_and(|d| d < today_iso.as_str()))
            })
            .map(|t| {
                (
                    t.id.clone(),
                    t.title.clone(),
                    t.due_date.clone(),
                    t.status == "done",
                )
            })
            .collect();
        for (ghost, _) in crate::motion::delete_ghosts(&ctx) {
            if !ghost.done
                && ghost
                    .due
                    .as_deref()
                    .is_some_and(|d| d < today_iso.as_str())
            {
                overdue.push((ghost.id, ghost.title, ghost.due, false));
            }
        }
        overdue.sort_by(|a, b| a.2.cmp(&b.2).then(a.1.cmp(&b.1)));
        let overdue_total = overdue.len();
        let overdue_shown =
            home_overdue_shown(overdue_total, self.home_show_all_overdue);
        let mut due_today: Vec<(String, String, bool, Option<String>)> = self
            .tasks
            .iter()
            .filter(|t| t.due_date.as_deref() == Some(today_iso.as_str()))
            .map(|t| {
                (
                    t.id.clone(),
                    t.title.clone(),
                    t.status == "done",
                    t.due_date.clone(),
                )
            })
            .collect();
        due_today.sort_by(|a, b| a.2.cmp(&b.2).then(a.1.cmp(&b.1)));

        // Overview: open to-dos with dates, soonest first
        // (overdue included), capped; Show all goes to To Do.
        let mut overview: Vec<(String, String, Option<String>, String)> =
            self.tasks
                .iter()
                .filter(|t| t.status != "done" && t.due_date.is_some())
                .map(|t| {
                    (
                        t.id.clone(),
                        t.title.clone(),
                        t.due_date.clone(),
                        t.priority.clone(),
                    )
                })
                .collect();
        overview.sort_by(|a, b| a.2.cmp(&b.2).then(a.1.cmp(&b.1)));
        let overview_total = overview.len();
        overview.truncate(6);

        // Upcoming (next 7 days): events + due to-dos.
        let horizon = crate::schedule::add_days(today, 7);
        let horizon_iso = crate::schedule::iso_of(horizon);
        let mut upcoming: Vec<(String, String, bool, Option<String>)> =
            Vec::new(); // (date, title, is_event, task id)
        for e in &self.events {
            if e.start_date >= today_iso && e.start_date <= horizon_iso {
                upcoming.push((e.start_date.clone(), e.title.clone(), true, None));
            }
        }
        for t in &self.tasks {
            if t.status != "done" {
                if let Some(due) = &t.due_date {
                    if due.as_str() >= today_iso.as_str()
                        && due.as_str() <= horizon_iso.as_str()
                    {
                        upcoming.push((
                            due.clone(),
                            t.title.clone(),
                            false,
                            Some(t.id.clone()),
                        ));
                    }
                }
            }
        }
        upcoming.sort();
        upcoming.truncate(9);

        // Calendar marked days (BS): events + due to-dos.
        let mut marked: HashSet<(i32, u32, u32)> = HashSet::new();
        let mut mark = |iso: &str| {
            if let Some(ad) = crate::app::parse_ad_iso(iso) {
                if let Ok(bs) = ad_to_bs(ad) {
                    marked.insert((bs.year, bs.month, bs.day));
                }
            }
        };
        for e in &self.events {
            mark(&e.start_date);
        }
        for t in &self.tasks {
            if t.status != "done" {
                if let Some(due) = &t.due_date {
                    mark(due);
                }
            }
        }

        let vault_name = self
            .vault
            .as_ref()
            .map(|v| {
                self.manage
                    .vault_names
                    .get(&v.root.display().to_string())
                    .cloned()
                    .unwrap_or_else(|| v.display_name())
            })
            .unwrap_or_else(|| "My Workspace".to_string());

        let mut it = Intents::default();
        let mut toggles: Vec<(String, bool)> = Vec::new();
        let mut opens: Vec<String> = Vec::new();
        let mut deletes: Vec<(String, String)> = Vec::new();
        let mut duplicates: Vec<String> = Vec::new();

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Frame::none()
                    .inner_margin(egui::Margin {
                        left: 0.0,
                        right: tokens::S4,
                        top: 0.0,
                        bottom: 0.0,
                    })
                    .show(ui, |ui| {
                        components::canvas(ui, 860.0, |ui| {
                            let width = ui.available_width();
                            // ---- hero ----
                            crate::motion::stagger_section(ui, 0, |ui| {
                                ui.add_space(tokens::PAGE_TOP);
                                self.home_hero(
                                    ui,
                                    &pal,
                                    width,
                                    &vault_name,
                                    today,
                                );
                                ui.add_space(tokens::S3);
                                // Date + compact stats line
                                // (kept from the old Home).
                                let bs = ad_to_bs(today).ok();
                                ui.label(
                                    RichText::new(format!(
                                        "Today · {} · AD {}-{:02}-{:02}",
                                        bs.map(format_bs_en)
                                            .unwrap_or_default(),
                                        today.year,
                                        today.month,
                                        today.day
                                    ))
                                    .size(tokens::TYPE_UI.size)
                                    .color(pal.secondary),
                                );
                                ui.add_space(tokens::S1);
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x =
                                        tokens::S1;
                                    if stat_segment(
                                        ui,
                                        &pal,
                                        &notes_n.to_string(),
                                        &plural(notes_n, "note", "notes"),
                                        "Search notes (Ctrl+K)",
                                    )
                                    .clicked()
                                    {
                                        it.search_notes = true;
                                    }
                                    ui.label(
                                        RichText::new("·")
                                            .size(tokens::TYPE_UI.size)
                                            .color(pal.meta),
                                    );
                                    if stat_segment(
                                        ui,
                                        &pal,
                                        &open_n.to_string(),
                                        &plural(
                                            open_n,
                                            "open to-do",
                                            "open to-dos",
                                        ),
                                        "Open To Do",
                                    )
                                    .clicked()
                                    {
                                        it.tasks = true;
                                    }
                                    ui.label(
                                        RichText::new("·")
                                            .size(tokens::TYPE_UI.size)
                                            .color(pal.meta),
                                    );
                                    if stat_segment(
                                        ui,
                                        &pal,
                                        &events_today.len().to_string(),
                                        &plural(
                                            events_today.len(),
                                            "event today",
                                            "events today",
                                        ),
                                        "Open Calendar",
                                    )
                                    .clicked()
                                    {
                                        it.calendar = true;
                                    }
                                });
                            });

                            // ---- recent notes (top, where the
                            // vault title/collection row was) ----
                            crate::motion::stagger_section(ui, 1, |ui| {
                                ui.add_space(tokens::HOME_SECTION_GAP);
                                self.home_recent_notes(
                                    ui,
                                    &pal,
                                    &recent_notes,
                                    &mut it,
                                );
                            });

                            // ---- overview ----
                            crate::motion::stagger_section(ui, 2, |ui| {
                                ui.add_space(tokens::HOME_SECTION_GAP);
                                section_title(
                                    ui,
                                    &pal,
                                    "Overview",
                                    Some(overview_total),
                                );
                                let quick_resp = components::text_input_c(
                                    ui,
                                    &pal,
                                    &mut self.home_quick_task,
                                    "Add a to-do for today…",
                                    f32::INFINITY,
                                );
                                if quick_resp.lost_focus()
                                    && ui.input(|i| {
                                        i.key_pressed(egui::Key::Enter)
                                    })
                                    && !self.home_quick_task.trim().is_empty()
                                {
                                    it.quick_add = true;
                                    quick_resp.request_focus();
                                }
                                ui.add_space(tokens::S2);
                                if overview.is_empty()
                                    && overdue_total == 0
                                {
                                    ui.label(
                                        RichText::new(
                                            "No dated to-dos. Add one \
                                             above, or open To Do for \
                                             everything.",
                                        )
                                        .size(tokens::TYPE_C_BODY.size)
                                        .color(pal.secondary),
                                    );
                                }
                                for (id, title, due, priority) in &overview {
                                    let meta =
                                        due.as_deref().and_then(due_label);
                                    let meta = match (
                                        meta,
                                        priority.as_str(),
                                    ) {
                                        (Some(m), "high") => {
                                            format!("{m} · High")
                                        }
                                        (Some(m), "medium") => {
                                            format!("{m} · Medium")
                                        }
                                        (m, _) => m.unwrap_or_default(),
                                    };
                                    let action =
                                        components::task_row_due(
                                            ui,
                                            &pal,
                                            id,
                                            title,
                                            false,
                                            if meta.is_empty() {
                                                None
                                            } else {
                                                Some(meta.as_str())
                                            },
                                            due_state(
                                                false,
                                                due.as_deref(),
                                                &today_iso,
                                            ),
                                        );
                                    if let Some(d) = action.toggle {
                                        toggles.push((id.clone(), d));
                                    }
                                    if action.open {
                                        opens.push(id.clone());
                                    }
                                    if action.delete {
                                        deletes
                                            .push((id.clone(), title.clone()));
                                    }
                                    if action.duplicate {
                                        duplicates.push(id.clone());
                                    }
                                }
                                if overview_total > overview.len() {
                                    ui.add_space(tokens::S1);
                                    if components::ghost_button_c(
                                        ui,
                                        &pal,
                                        &format!(
                                            "Show all {overview_total} in To Do"
                                        ),
                                    )
                                    .clicked()
                                    {
                                        it.tasks = true;
                                    }
                                }
                                // Overdue detail (cap + Show
                                // all) stays reachable here.
                                if overdue_total > 0 {
                                    ui.add_space(tokens::S3);
                                    group_header(
                                        ui,
                                        &pal,
                                        "Overdue",
                                        overdue_total,
                                    );
                                    for (id, title, due, done) in
                                        overdue.iter().take(overdue_shown)
                                    {
                                        let meta =
                                            due.as_deref().and_then(due_label);
                                        let action =
                                            components::task_row_due(
                                                ui,
                                                &pal,
                                                id,
                                                title,
                                                *done,
                                                meta.as_deref(),
                                                due_state(
                                                    *done,
                                                    due.as_deref(),
                                                    &today_iso,
                                                ),
                                            );
                                        if let Some(d) = action.toggle {
                                            toggles.push((id.clone(), d));
                                        }
                                        if action.open {
                                            opens.push(id.clone());
                                        }
                                        if action.delete {
                                            deletes.push((
                                                id.clone(),
                                                title.clone(),
                                            ));
                                        }
                                        if action.duplicate {
                                            duplicates.push(id.clone());
                                        }
                                    }
                                    if overdue_total > 5
                                        && components::ghost_button_c(
                                            ui,
                                            &pal,
                                            if self.home_show_all_overdue {
                                                "Show less"
                                            } else {
                                                "Show all overdue"
                                            },
                                        )
                                        .clicked()
                                    {
                                        it.toggle_overdue = true;
                                    }
                                }
                                if !due_today.is_empty()
                                    || !events_today.is_empty()
                                {
                                    ui.add_space(tokens::S3);
                                    group_header(
                                        ui,
                                        &pal,
                                        "Today",
                                        due_today.len()
                                            + events_today.len(),
                                    );
                                    for (id, title, done, due) in
                                        &due_today
                                    {
                                        let meta =
                                            due.as_deref().and_then(due_label);
                                        let action =
                                            components::task_row_due(
                                                ui,
                                                &pal,
                                                id,
                                                title,
                                                *done,
                                                meta.as_deref(),
                                                due_state(
                                                    *done,
                                                    due.as_deref(),
                                                    &today_iso,
                                                ),
                                            );
                                        if let Some(d) = action.toggle {
                                            toggles.push((id.clone(), d));
                                        }
                                        if action.open {
                                            opens.push(id.clone());
                                        }
                                        if action.delete {
                                            deletes.push((
                                                id.clone(),
                                                title.clone(),
                                            ));
                                        }
                                    }
                                    for title in &events_today {
                                        let (rect, _) =
                                            ui.allocate_exact_size(
                                                egui::vec2(
                                                    ui.available_width(),
                                                    tokens::ROW_H,
                                                ),
                                                Sense::hover(),
                                            );
                                        ui.painter().circle_filled(
                                            egui::pos2(
                                                rect.left()
                                                    + tokens::S2
                                                    + 8.0,
                                                rect.center().y,
                                            ),
                                            tokens::S1,
                                            pal.accent,
                                        );
                                        paint_line(
                                            ui,
                                            egui::pos2(
                                                rect.left()
                                                    + tokens::S2
                                                    + 16.0
                                                    + tokens::S2,
                                                rect.center().y
                                                    - tokens::TYPE_UI
                                                        .line_height
                                                        / 2.0,
                                            ),
                                            title,
                                            tokens::TYPE_UI,
                                            pal.text,
                                            rect.width() - tokens::S8,
                                            false,
                                        );
                                    }
                                }
                            });

                            // ---- calendar + upcoming ----
                            crate::motion::stagger_section(ui, 3, |ui| {
                                ui.add_space(tokens::HOME_SECTION_GAP);
                                self.home_calendar_upcoming(
                                    ui,
                                    &pal,
                                    &marked,
                                    &upcoming,
                                    &today_iso,
                                    today,
                                    &mut it,
                                    &mut opens,
                                );
                            });

                            // ---- widgets ----
                            crate::motion::stagger_section(ui, 4, |ui| {
                                ui.add_space(tokens::HOME_SECTION_GAP);
                                self.home_widgets(
                                    ui,
                                    &pal,
                                    &widget_rows,
                                    &mut it,
                                );
                                ui.add_space(tokens::HOME_SECTION_GAP);
                            });
                        });
                    });
            });

        for (id, done) in toggles {
            self.toggle_task(&id, done);
        }
        for id in opens {
            self.todo_selected = Some(id.clone());
            self.open_card_detail(&id);
        }
        for (id, title) in deletes {
            self.pending_delete_todo = Some((id, title));
        }
        for id in duplicates {
            self.duplicate_todo(&id);
        }
        if it.search_notes {
            self.search_open = true;
            self.search_focus = true;
        }
        if it.tasks {
            self.open_view(TabView::Tasks);
        }
        if it.calendar {
            self.open_view(TabView::Calendar);
        }
        if it.new_note {
            self.new_note();
        }
        if let Some(rel) = it.open_note {
            self.open_view(TabView::Note(rel));
        }
        if let Some((title, tag)) = it.create_widget {
            self.create_named_object(title, tag);
        }
        if it.toggle_overdue {
            self.home_show_all_overdue = !self.home_show_all_overdue;
        }
        if it.quick_add {
            let title = self.home_quick_task.trim().to_string();
            self.home_quick_task.clear();
            if !title.is_empty() {
                self.create_todo_everywhere(&title, Some(&today_iso));
            }
        }
        if let Some(bs) = it.date_clicked {
            self.selected_bs = bs;
            if let Ok(ad) = bs_to_ad(bs) {
                self.cal_anchor = ad;
            }
            self.open_view(TabView::Calendar);
        }
    }

    /// Recent notes at the top of Home (2026-12-31 fix
    /// round: where the vault title + collection cards
    /// were), action buttons on the right of the section
    /// header. Rows hover anywhere on the row area.
    fn home_recent_notes(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        recent_notes: &[(String, String)],
        it: &mut Intents,
    ) {
        let (head, _) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), tokens::COMPACT_CONTROL_H),
            Sense::hover(),
        );
        ui.painter().text(
            egui::pos2(head.left(), head.center().y),
            Align2::LEFT_CENTER,
            "Recent notes",
            egui::FontId::new(
                tokens::TYPE_C_BODY.size,
                egui::FontFamily::Name("Inter-Bold".into()),
            ),
            pal.text,
        );
        let title_w = ui
            .fonts(|f| {
                f.layout_no_wrap(
                    "Recent notes".to_string(),
                    egui::FontId::new(
                        tokens::TYPE_C_BODY.size,
                        egui::FontFamily::Name("Inter-Bold".into()),
                    ),
                    pal.text,
                )
                .size()
                .x
            });
        ui.painter().text(
            egui::pos2(head.left() + title_w + tokens::S2, head.center().y),
            Align2::LEFT_CENTER,
            recent_notes.len().to_string(),
            tokens::TYPE_C_META.font_id(),
            pal.muted,
        );
        // Actions on the right side of the section top.
        let btn_rect = Rect::from_min_max(
            egui::pos2(head.center().x, head.top()),
            head.max,
        );
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(btn_rect)
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        child.spacing_mut().item_spacing.x = tokens::S2;
        if components::secondary_button_c(&mut child, pal, "Open To Do").clicked() {
            it.tasks = true;
        }
        if components::primary_button_c(&mut child, pal, "New note").clicked() {
            it.new_note = true;
        }
        ui.add_space(tokens::S2);
        if recent_notes.is_empty() {
            ui.horizontal(|ui| {
                ui.add_space(tokens::S2);
                ui.label(
                    RichText::new("Notes you open will appear here.")
                        .size(tokens::TYPE_UI.size)
                        .color(pal.secondary),
                );
            });
        }
        for (rel, title) in recent_notes {
            let (rect, resp) = ui.allocate_exact_size(
                egui::vec2(ui.available_width(), tokens::ROW_H),
                Sense::click(),
            );
            // Hover anywhere on the row area, not only the
            // title text (rect_contains_pointer, like the
            // task rows; resp.hovered() loses to widgets
            // registered over the row).
            let hovered = ui.rect_contains_pointer(rect);
            if hovered {
                ui.painter()
                    .rect_filled(rect, tokens::RADIUS_CONTROL, pal.hover);
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            let icon_rect = Rect::from_min_size(
                rect.min
                    + egui::vec2(
                        tokens::S2,
                        (tokens::ROW_H - icons::ICON_MD) / 2.0,
                    ),
                egui::vec2(icons::ICON_MD, icons::ICON_MD),
            );
            self.paint_note_icon(ui, icon_rect, rel, pal.secondary);
            paint_line(
                ui,
                egui::pos2(
                    rect.left() + tokens::S8,
                    rect.center().y - tokens::TYPE_UI.line_height / 2.0,
                ),
                title,
                tokens::TYPE_UI,
                if hovered { pal.text } else { pal.secondary },
                rect.width() - tokens::S8 - tokens::S2,
                false,
            );
            if resp.clicked() {
                it.open_note = Some(rel.clone());
            }
        }
    }

    /// Copy a chosen hero image into vault `assets/` (never
    /// overwrites — the same copy path as note covers/icons)
    /// and persist the vault-relative path. The original is
    /// never modified.
    fn set_home_hero_from_path(&mut self, src: &std::path::Path) {
        let Some(vault) = self.vault.clone() else {
            self.home_hero_error =
                Some("Open a vault first, then choose a hero image.".to_string());
            return;
        };
        match vault.copy_asset(src) {
            Ok(rel) => {
                self.image_tex_cache.retain(|key, _| {
                    key.split_once('|').is_none_or(|(r, _)| r != rel)
                });
                self.home_hero = Some(rel);
                self.home_hero_error = None;
                self.layout_dirty = true;
            }
            Err(e) => self.home_hero_error = Some(e),
        }
    }

    /// Native image picker for the hero. QA hooks:
    /// SUTRA_QA_PICK_IMAGE=<path>|cancel feeds the same copy
    /// path without a dialog (shared with note covers).
    fn pick_home_hero(&mut self) {
        if let Ok(v) = std::env::var("SUTRA_QA_PICK_IMAGE") {
            if v != "cancel" {
                self.set_home_hero_from_path(std::path::Path::new(&v));
            }
            return;
        }
        let mut dialog = rfd::FileDialog::new()
            .set_title("Choose a hero image")
            .add_filter("Images", &["png", "jpg", "jpeg"]);
        if let Some(vault) = &self.vault {
            dialog = dialog.set_directory(vault.root.clone());
        }
        if let Some(path) = dialog.pick_file() {
            self.set_home_hero_from_path(&path);
        }
    }

    /// Cover hero: waa's own image when set (cover-fit
    /// crop, title scrim), else the custom background,
    /// else a muted warm gradient. Hover shows Change /
    /// Remove (or Add hero image); right-click is the same
    /// menu. Buttons sit in a reserved corner — appearing
    /// on hover never shifts the title.
    fn home_hero(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        width: f32,
        vault_name: &str,
        today: sutra_core::calendar::AdDate,
    ) {
        // QA hook: SUTRA_QA_HERO_IMAGE=<path> feeds the same
        // copy path once, so screenshots prove the picker
        // result without driving a native dialog.
        if !self.home_hero_qa_done {
            self.home_hero_qa_done = true;
            if let Ok(v) = std::env::var("SUTRA_QA_HERO_IMAGE") {
                self.set_home_hero_from_path(std::path::Path::new(&v));
            }
        }
        let (rect, resp) = ui.allocate_exact_size(
            egui::vec2(width, tokens::HOME_HERO_H),
            Sense::click(),
        );
        let mut painted = false;
        if let Some(rel) = self.home_hero.clone() {
            if let Some((tex, size)) = self.image_texture(&rel, (1600, 900)) {
                crate::noteui::paint_texture_cover(
                    ui.painter(),
                    rect,
                    &tex,
                    size,
                    0.5,
                    tokens::RADIUS_CARD,
                );
                painted = true;
            }
        }
        if !painted && !self.bg.paint_hero(ui, rect) {
            self.paint_gradient_rounded(ui, rect, "ember");
        }
        // Title contrast scrim (image or gradient alike):
        // black alpha 150 over any pixel keeps white title
        // text ≥4.5:1 (worst case white image → #696969,
        // 5.49:1 measured).
        ui.painter().rect_filled(
            rect,
            tokens::RADIUS_CARD,
            egui::Color32::from_black_alpha(150),
        );
        ui.painter().rect_stroke(
            rect,
            tokens::RADIUS_CARD,
            Stroke::new(1.0_f32, pal.border),
        );
        let bs = ad_to_bs(today)
            .map(format_bs_en)
            .unwrap_or_default();
        ui.painter().text(
            egui::pos2(rect.center().x, rect.center().y - tokens::S3),
            Align2::CENTER_CENTER,
            "Organize your life.",
            egui::FontId::new(
                tokens::TYPE_TITLE.size,
                egui::FontFamily::Name("Title-Bold".into()),
            ),
            egui::Color32::WHITE,
        );
        ui.painter().text(
            egui::pos2(rect.center().x, rect.center().y + tokens::S5),
            Align2::CENTER_CENTER,
            format!("{vault_name} · {bs}"),
            tokens::TYPE_C_BODY.font_id(),
            egui::Color32::from_white_alpha(235),
        );
        let has_hero = self.home_hero.is_some();
        let hovered = ui.rect_contains_pointer(rect)
            || std::env::var("SUTRA_HEADER_HOVER").as_deref() == Ok("1");
        if hovered {
            // Change/Remove (or Add) top-right over the hero.
            let btn_rect = Rect::from_min_max(
                egui::pos2(rect.center().x, rect.top() + tokens::S3),
                egui::pos2(rect.right() - tokens::S3, rect.top() + tokens::S3 + tokens::COMPACT_CONTROL_H),
            );
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(btn_rect)
                    .layout(egui::Layout::right_to_left(egui::Align::Center)),
            );
            child.spacing_mut().item_spacing.x = tokens::S2;
            let mut act: Option<&str> = None;
            if has_hero {
                if components::secondary_button_c(&mut child, pal, "Remove").clicked() {
                    act = Some("remove");
                }
                if components::secondary_button_c(&mut child, pal, "Change hero image")
                    .clicked()
                {
                    act = Some("change");
                }
            } else if components::secondary_button_c(&mut child, pal, "Add hero image")
                .clicked()
            {
                act = Some("change");
            }
            match act {
                Some("change") => self.pick_home_hero(),
                Some("remove") => {
                    self.home_hero = None;
                    self.home_hero_error = None;
                    self.layout_dirty = true;
                }
                _ => {}
            }
        }
        let mut act: Option<&str> = None;
        resp.context_menu(|ui| {
            if components::menu_item_c(
                ui,
                pal,
                Icon::Image,
                if has_hero { "Change hero image" } else { "Add hero image" },
            )
            .clicked()
            {
                act = Some("change");
                ui.close_menu();
            }
            if has_hero {
                components::menu_divider(ui, pal);
                if components::menu_item_c_danger(ui, pal, Icon::Trash, "Remove hero image")
                    .clicked()
                {
                    act = Some("remove");
                    ui.close_menu();
                }
            }
        });
        match act {
            Some("change") => self.pick_home_hero(),
            Some("remove") => {
                self.home_hero = None;
                self.home_hero_error = None;
                self.layout_dirty = true;
            }
            _ => {}
        }
        if let Some(err) = self.home_hero_error.clone() {
            ui.add_space(tokens::S1);
            ui.label(
                RichText::new(err)
                    .size(tokens::TYPE_C_META.size)
                    .color(pal.error),
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn home_calendar_upcoming(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        marked: &HashSet<(i32, u32, u32)>,
        upcoming: &[(String, String, bool, Option<String>)],
        today_iso: &str,
        today: sutra_core::calendar::AdDate,
        it: &mut Intents,
        opens: &mut Vec<String>,
    ) {
        let avail = ui.available_width();
        let two_col = avail >= 640.0;
        let col_w = if two_col {
            (avail - tokens::S6) / 2.0
        } else {
            avail
        };
        let top = ui.cursor().min;
        // Calendar (left): the shared compact month grid,
        // same BS/AD display choice as the right panel.
        let mut cal_rect = Rect::from_min_size(top, egui::vec2(col_w, 0.0));
        ui.allocate_ui_with_layout(
            egui::vec2(col_w, 320.0),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                section_title(ui, pal, "Calendar", None);
                let (primary, secondary) = crate::calendar::compact_title(
                    &self.right_cal,
                    self.cal_display,
                );
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = tokens::S2;
                    ui.label(
                        RichText::new(primary)
                            .size(tokens::TYPE_C_BODY.size)
                            .strong()
                            .color(pal.text),
                    );
                    ui.label(
                        RichText::new(secondary)
                            .size(tokens::TYPE_C_META.size)
                            .color(pal.muted),
                    );
                    ui.with_layout(
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            ui.spacing_mut().item_spacing.x = tokens::S1;
                            if components::icon_button_c(
                                ui,
                                pal,
                                Icon::ChevronRight,
                                "Next month",
                            )
                            .clicked()
                            {
                                crate::calendar::compact_step(
                                    &mut self.right_cal,
                                    self.cal_display,
                                    1,
                                );
                            }
                            if components::icon_button_c(
                                ui,
                                pal,
                                Icon::ChevronLeft,
                                "Previous month",
                            )
                            .clicked()
                            {
                                crate::calendar::compact_step(
                                    &mut self.right_cal,
                                    self.cal_display,
                                    -1,
                                );
                            }
                        },
                    );
                });
                ui.add_space(tokens::S2);
                if let Some(d) = crate::calendar::compact(
                    ui,
                    &mut self.right_cal,
                    self.selected_bs,
                    marked,
                    self.cal_display,
                    tokens::CAL_CELL_H,
                    None,
                ) {
                    it.date_clicked = Some(d);
                }
                cal_rect = Rect::from_min_max(top, ui.cursor().min);
            },
        );
        // Upcoming (right, or below when narrow).
        let up_top = if two_col {
            egui::pos2(top.x + col_w + tokens::S6, top.y)
        } else {
            egui::pos2(top.x, cal_rect.bottom() + tokens::S4)
        };
        let mut up_bottom = up_top.y;
        ui.allocate_ui_at_rect(
            Rect::from_min_size(up_top, egui::vec2(col_w, 400.0)),
            |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                section_title(ui, pal, "Upcoming", Some(upcoming.len()));
                if upcoming.is_empty() {
                    ui.label(
                        RichText::new(
                            "Nothing due in the next 7 days.",
                        )
                        .size(tokens::TYPE_C_BODY.size)
                        .color(pal.secondary),
                    );
                }
                let tomorrow_iso =
                    crate::schedule::iso_of(crate::schedule::add_days(today, 1));
                let mut last_date: Option<&str> = None;
                for (date, title, is_event, task_id) in upcoming {
                    if last_date != Some(date.as_str()) {
                        last_date = Some(date.as_str());
                        let label = if date == today_iso {
                            "Today".to_string()
                        } else if date == &tomorrow_iso {
                            "Tomorrow".to_string()
                        } else {
                            due_label(date).unwrap_or_else(|| date.clone())
                        };
                        let (rect, _) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width(), tokens::S6),
                            Sense::hover(),
                        );
                        ui.painter().text(
                            egui::pos2(
                                rect.left() + tokens::S2,
                                rect.center().y,
                            ),
                            Align2::LEFT_CENTER,
                            label,
                            tokens::TYPE_C_META.font_id(),
                            pal.muted,
                        );
                    }
                    let (rect, resp) = ui.allocate_exact_size(
                        egui::vec2(
                            ui.available_width(),
                            tokens::COMPACT_ROW_H,
                        ),
                        Sense::click(),
                    );
                    if resp.hovered() {
                        ui.painter().rect_filled(
                            rect,
                            tokens::COMPACT_RADIUS,
                            pal.hover,
                        );
                        ui.ctx()
                            .set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    ui.painter().circle_stroke(
                        egui::pos2(
                            rect.left() + tokens::S2 + 6.0,
                            rect.center().y,
                        ),
                        5.0,
                        Stroke::new(
                            1.5_f32,
                            if *is_event {
                                pal.accent
                            } else {
                                pal.secondary
                            },
                        ),
                    );
                    paint_line(
                        ui,
                        egui::pos2(
                            rect.left() + tokens::S2 + 16.0 + tokens::S2,
                            rect.center().y
                                - tokens::TYPE_C_BODY.line_height / 2.0,
                        ),
                        title,
                        tokens::TYPE_C_BODY,
                        pal.text,
                        (rect.width() - tokens::S8 - tokens::S4).max(32.0),
                        false,
                    );
                    if resp.clicked() {
                        match task_id {
                            Some(id) => opens.push(id.clone()),
                            None => it.calendar = true,
                        }
                    }
                }
                up_bottom = ui.cursor().min.y;
            },
        );
        // Reserve the taller column's height in the flow.
        let bottom = cal_rect.bottom().max(up_bottom);
        let used = bottom - top.y;
        if used > 320.0 {
            ui.add_space(used - 320.0);
        }
    }

    fn home_widgets(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        widget_rows: &[Option<NoteRow>],
        it: &mut Intents,
    ) {
        let avail = ui.available_width();
        let cols = if avail >= 640.0 { 4 } else { 2 };
        let gap = tokens::OBJECT_CARD_GAP;
        let card_w = (avail - (cols - 1) as f32 * gap) / cols as f32;
        let card_h = tokens::HOME_WIDGET_CARD_H;
        let today = today_days();
        for (i, (title, create_title, tag, _kw)) in WIDGETS.iter().enumerate() {
            if i % cols == 0 {
                if i > 0 {
                    ui.add_space(gap);
                }
                // Reserve the row; cards paint at fixed rects.
                let (row_rect, _) = ui.allocate_exact_size(
                    egui::vec2(avail, card_h),
                    Sense::hover(),
                );
                for col in 0..cols {
                    let Some(j) = (i + col < WIDGETS.len()).then_some(i + col)
                    else {
                        break;
                    };
                    let (t, ct, tg, _) = &WIDGETS[j];
                    let rect = Rect::from_min_size(
                        egui::pos2(
                            row_rect.left() + col as f32 * (card_w + gap),
                            row_rect.top(),
                        ),
                        egui::vec2(card_w, card_h),
                    );
                    self.home_widget_card(
                        ui,
                        pal,
                        rect,
                        t,
                        ct,
                        tg,
                        widget_rows[j].as_ref(),
                        today,
                        it,
                    );
                }
            }
            let _ = (title, create_title, tag);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn home_widget_card(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        rect: Rect,
        title: &'static str,
        create_title: &'static str,
        tag: &'static str,
        backing: Option<&NoteRow>,
        today: i64,
        it: &mut Intents,
    ) {
        let resp = ui.interact(
            rect,
            ui.id().with(("home_widget", title)),
            Sense::click(),
        );
        // Frosted card surface; hover is a tonal wash —
        // geometry never moves, no border.
        let hovered = ui.rect_contains_pointer(rect);
        crate::popup::paint_card_surface(
            ui,
            pal,
            rect,
            egui::Rounding::same(tokens::RADIUS_CARD),
            if hovered {
                crate::popup::CardState::Hover
            } else {
                crate::popup::CardState::Rest
            },
        );
        if hovered {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let inner = rect.shrink(tokens::HOME_WIDGET_CARD_PAD);
        // Section label + ⋮ reserved right of the title.
        let title_cy =
            inner.top() + tokens::TYPE_C_BODY.line_height / 2.0;
        let menu_rect = Rect::from_center_size(
            egui::pos2(
                inner.right() - tokens::COMPACT_ICON_BTN / 2.0,
                title_cy,
            ),
            egui::vec2(tokens::COMPACT_ICON_BTN, tokens::COMPACT_ICON_BTN),
        );
        paint_line(
            ui,
            egui::pos2(inner.left(), inner.top()),
            title,
            tokens::TYPE_C_BODY,
            pal.text,
            (menu_rect.left() - tokens::S1 - inner.left()).max(32.0),
            true,
        );
        let body_y = inner.top() + tokens::TYPE_C_BODY.line_height + tokens::S2;
        match backing {
            Some(row) => {
                // Real object: name, preview, link/date meta.
                let icon_rect = Rect::from_min_size(
                    egui::pos2(inner.left(), body_y + 1.0),
                    egui::vec2(icons::ICON_MD, icons::ICON_MD),
                );
                self.paint_note_icon(ui, icon_rect, &row.rel, pal.secondary);
                paint_line(
                    ui,
                    egui::pos2(
                        inner.left() + icons::ICON_MD + tokens::S2,
                        body_y,
                    ),
                    &row.name,
                    tokens::TYPE_C_BODY,
                    pal.text,
                    (inner.width() - icons::ICON_MD - tokens::S2).max(32.0),
                    false,
                );
                let preview =
                    self.note_preview_text(&row.rel).unwrap_or_default();
                paint_line(
                    ui,
                    egui::pos2(
                        inner.left(),
                        body_y + tokens::TYPE_C_BODY.line_height + tokens::S1,
                    ),
                    &preview,
                    tokens::TYPE_C_META,
                    pal.secondary,
                    inner.width(),
                    false,
                );
                let (date, _tip) = edited_labels(row.mtime, today);
                paint_line(
                    ui,
                    egui::pos2(
                        inner.left(),
                        inner.bottom() - tokens::TYPE_C_META.line_height,
                    ),
                    &format!("{} · {date}", links_label(row.link_count())),
                    tokens::TYPE_C_META,
                    pal.secondary,
                    inner.width(),
                    false,
                );
                if resp.clicked() {
                    it.open_note = Some(row.rel.clone());
                }
            }
            None => {
                // Honest empty: no backing object, no numbers.
                paint_line(
                    ui,
                    egui::pos2(inner.left(), body_y),
                    &format!("No {tag} object yet."),
                    tokens::TYPE_C_META,
                    pal.secondary,
                    inner.width(),
                    false,
                );
                // Wrap, never ellipsis: two reserved lines.
                paint_wrapped(
                    ui,
                    egui::pos2(
                        inner.left(),
                        body_y + tokens::TYPE_C_META.line_height + tokens::S1,
                    ),
                    "Create one and it will live here.",
                    tokens::TYPE_C_META,
                    pal.secondary,
                    inner.width(),
                    2,
                );
                let btn_rect = Rect::from_min_size(
                    egui::pos2(
                        inner.left(),
                        inner.bottom() - tokens::COMPACT_CONTROL_H,
                    ),
                    // Full inner width: "Create Habit
                    // Tracker" / "Create Shopping List"
                    // fit whole, never truncated.
                    egui::vec2(inner.width(), tokens::COMPACT_CONTROL_H),
                );
                ui.allocate_new_ui(
                    egui::UiBuilder::new().max_rect(btn_rect),
                    |ui| {
                        if components::secondary_button_c_wide(
                            ui,
                            pal,
                            &format!("Create {create_title}"),
                        )
                        .clicked()
                        {
                            it.create_widget =
                                Some((create_title, tag));
                        }
                    },
                );
            }
        }
        let backing_rel = backing.map(|r| r.rel.clone());
        components::more_menu_button_at(
            ui,
            pal,
            menu_rect,
            ("home_widget_menu", title),
            "More actions",
            hovered,
            |ui, pal| {
                if let Some(rel) = &backing_rel {
                    if components::menu_item_c(ui, pal, Icon::Page, "Open")
                        .clicked()
                    {
                        it.open_note = Some(rel.clone());
                        ui.close_menu();
                    }
                } else if components::menu_item_c(
                    ui,
                    pal,
                    Icon::Plus,
                    &format!("Create {create_title}"),
                )
                .clicked()
                {
                    it.create_widget = Some((create_title, tag));
                    ui.close_menu();
                }
            },
        );
    }
}

#[cfg(test)]
mod home_tests {
    use super::widget_object;
    use crate::allnotes::NoteRow;

    fn row(rel: &str, tags: &[&str], mtime: i64) -> NoteRow {
        NoteRow {
            rel: rel.to_string(),
            name: rel.trim_end_matches(".md").to_string(),
            tags: tags.iter().map(|t| t.to_string()).collect(),
            mtime,
            ..Default::default()
        }
    }

    #[test]
    fn widget_needs_a_real_object() {
        let rows = vec![
            row("Habit Tracker.md", &["habit"], 10),
            row("Old habits.md", &[], 5),
            row("Shopping List.md", &["shopping"], 10),
        ];
        let habit = widget_object(&rows, &["habit", "habits"]).unwrap();
        assert_eq!(habit.rel, "Habit Tracker.md");
        assert!(widget_object(&rows, &["finance", "money", "budget"]).is_none());
    }
}
