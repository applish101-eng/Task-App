//! Home dashboard (overhaul Pass 1, lofi style): cover
//! hero, a row of collection cards, Overview, Calendar +
//! Upcoming, then widget cards — every number and row
//! derived from real objects, to-dos and events. No
//! dummy data: a widget with no backing object says so
//! and offers to create that object; it never invents
//! habits, meals, shopping items or money.
//!
//! Collections come from real tags/collection labels
//! (frontmatter `tags:` win, else folder-as-label, the
//! All-notes rule). The lofi buckets Daily / Planners /
//! Personal / Goals appear when matching objects exist;
//! otherwise the largest real collections fill the row,
//! then Pinned / Recent / Unlinked / All objects. Card
//! click opens All notes filtered to that collection
//! (or the matching tab); the object rows under a card
//! open those objects directly.

use eframe::egui::{self, Align2, Rect, RichText, Sense, Stroke};
use std::collections::{HashMap, HashSet};
use sutra_core::calendar::{ad_to_bs, bs_to_ad, format_bs_en};

use crate::allnotes::{edited_labels, links_label, today_days, NoteRow, ObjectTab};
use crate::app::{SutraApp, TabView};
use crate::calendar::today_ad;
use crate::centre::{
    count_vault_notes, due_label, due_state, group_header, home_overdue_shown,
    page_title, plural, stat_segment, task_group, TaskGroup,
};
use crate::components;
use crate::icons::{self, Icon};
use crate::theme::Palette;
use crate::tokens;

/// What a collection card opens.
#[derive(Clone, Debug, PartialEq)]
pub enum CollectionKind {
    /// All notes filtered to these tag/collection labels.
    Labels(Vec<String>),
    Tab(ObjectTab),
}

#[derive(Clone, Debug, PartialEq)]
pub struct CollectionCard {
    pub label: String,
    pub kind: CollectionKind,
    /// Member object rels, most recently edited first.
    pub rels: Vec<String>,
    pub link_total: usize,
}

const BUCKETS: [(&str, &[&str]); 4] = [
    ("Daily", &["daily", "journal", "day"]),
    ("Planners", &["planner", "planners", "planning", "plan"]),
    ("Personal", &["personal"]),
    ("Goals", &["goal", "goals", "vision"]),
];

fn label_matches(label: &str, synonyms: &[&str]) -> bool {
    let l = label.to_lowercase();
    synonyms.iter().any(|s| {
        l == *s
            || l.split(|c: char| !c.is_alphanumeric())
                .any(|w| w == *s)
    })
}

fn card_from(
    label: String,
    kind: CollectionKind,
    mut members: Vec<&NoteRow>,
) -> CollectionCard {
    members.sort_by(|a, b| {
        b.mtime
            .cmp(&a.mtime)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    CollectionCard {
        label,
        kind,
        link_total: members.iter().map(|r| r.link_count()).sum(),
        rels: members.iter().map(|r| r.rel.clone()).collect(),
    }
}

/// The four collection cards for Home. Pure, tested:
/// named buckets first (only when backed by objects),
/// then the largest remaining real collections, then
/// Pinned / Recent / Unlinked / All objects fillers —
/// each only when it has members, All always last.
pub fn collection_cards(
    rows: &[NoteRow],
    pinned: &[String],
    recents: &[String],
) -> Vec<CollectionCard> {
    let mut cards: Vec<CollectionCard> = Vec::new();
    let mut used_labels: HashSet<String> = HashSet::new();
    for (bucket, synonyms) in BUCKETS {
        let mut labels: Vec<String> = Vec::new();
        let mut members: Vec<&NoteRow> = Vec::new();
        for row in rows {
            let hits: Vec<String> = row
                .tag_labels()
                .into_iter()
                .filter(|l| label_matches(l, synonyms))
                .collect();
            if !hits.is_empty() {
                for h in hits {
                    if !labels.contains(&h) {
                        labels.push(h);
                    }
                }
                members.push(row);
            }
        }
        if !members.is_empty() {
            for l in &labels {
                used_labels.insert(l.to_lowercase());
            }
            cards.push(card_from(
                bucket.to_string(),
                CollectionKind::Labels(labels),
                members,
            ));
        }
    }
    if cards.len() < 4 {
        // Largest remaining real collections by member count.
        let mut by_label: HashMap<String, Vec<&NoteRow>> = HashMap::new();
        for row in rows {
            for label in row.tag_labels() {
                if label == "Note" || used_labels.contains(&label.to_lowercase()) {
                    continue;
                }
                by_label.entry(label).or_default().push(row);
            }
        }
        let mut groups: Vec<(String, Vec<&NoteRow>)> =
            by_label.into_iter().collect();
        groups.sort_by(|a, b| {
            b.1.len()
                .cmp(&a.1.len())
                .then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase()))
        });
        for (label, members) in groups {
            if cards.len() >= 4 {
                break;
            }
            cards.push(card_from(
                label.clone(),
                CollectionKind::Labels(vec![label]),
                members,
            ));
        }
    }
    if cards.len() < 4 {
        let by_rel: HashMap<&str, &NoteRow> =
            rows.iter().map(|r| (r.rel.as_str(), r)).collect();
        let pick = |rels: &[String]| -> Vec<&NoteRow> {
            let mut seen = HashSet::new();
            rels.iter()
                .filter(|r| seen.insert(r.as_str()))
                .filter_map(|r| by_rel.get(r.as_str()).copied())
                .collect()
        };
        let fillers: [(&str, ObjectTab, Vec<&NoteRow>); 3] = [
            ("Pinned", ObjectTab::Pinned, pick(pinned)),
            ("Recent", ObjectTab::Recent, pick(recents)),
            (
                "Unlinked",
                ObjectTab::Unlinked,
                rows.iter().filter(|r| r.link_count() == 0).collect(),
            ),
        ];
        for (label, tab, members) in fillers {
            if cards.len() >= 4 {
                break;
            }
            if !members.is_empty()
                && !cards.iter().any(|c| c.label == label)
            {
                cards.push(card_from(
                    label.to_string(),
                    CollectionKind::Tab(tab),
                    members,
                ));
            }
        }
    }
    if cards.len() < 4 && !rows.is_empty() {
        cards.push(card_from(
            "All objects".to_string(),
            CollectionKind::Tab(ObjectTab::All),
            rows.iter().collect(),
        ));
    }
    cards.truncate(4);
    cards
}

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
    open_collection: Option<(String, Vec<String>)>,
    open_tab: Option<ObjectTab>,
    create_widget: Option<(&'static str, &'static str)>,
    toggle_overdue: bool,
    quick_add: bool,
    date_clicked: Option<sutra_core::calendar::BsDate>,
}

fn section_title(ui: &mut egui::Ui, pal: &Palette, label: &str, count: Option<usize>) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = tokens::S2;
        // Lofi section mark: short clay rule, then label.
        let (bar, _) = ui.allocate_exact_size(
            egui::vec2(tokens::S3, 2.0),
            Sense::hover(),
        );
        ui.painter().rect_filled(bar, 1.0, pal.accent);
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

        // Real objects + collections.
        let rows = self.object_index();
        let by_rel: HashMap<String, NoteRow> =
            rows.iter().map(|r| (r.rel.clone(), r.clone())).collect();
        let pinned: Vec<String> = self.widgets.pinned.clone();
        let recents: Vec<String> = self
            .recents
            .iter()
            .filter_map(|r| r.strip_prefix("note:").map(|s| s.to_string()))
            .filter(|rel| by_rel.contains_key(rel))
            .collect();
        let cards = collection_cards(&rows, &pinned, &recents);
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

                            // ---- collections ----
                            crate::motion::stagger_section(ui, 1, |ui| {
                                ui.add_space(tokens::HOME_SECTION_GAP);
                                page_title(
                                    ui,
                                    &pal,
                                    &vault_name,
                                    ui.available_width(),
                                );
                                ui.add_space(tokens::S1);
                                ui.label(
                                    RichText::new(
                                        "All your thoughts in one private place.",
                                    )
                                    .size(tokens::TYPE_UI.size)
                                    .color(pal.secondary),
                                );
                                ui.add_space(tokens::S3);
                                if cards.is_empty() {
                                    ui.label(
                                        RichText::new(
                                            "No objects yet — create your \
                                             first one and collections will \
                                             grow from its tags.",
                                        )
                                        .size(tokens::TYPE_UI.size)
                                        .color(pal.secondary),
                                    );
                                    ui.add_space(tokens::S3);
                                    if components::primary_button_c(
                                        ui,
                                        &pal,
                                        "New object",
                                    )
                                    .clicked()
                                    {
                                        it.new_note = true;
                                    }
                                } else {
                                    self.home_collection_cards(
                                        ui,
                                        &pal,
                                        &cards,
                                        &by_rel,
                                        &mut it,
                                    );
                                }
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
                            });

                            // ---- recent + actions ----
                            crate::motion::stagger_section(ui, 5, |ui| {
                                ui.add_space(tokens::HOME_SECTION_GAP);
                                group_header(
                                    ui,
                                    &pal,
                                    "Recent notes",
                                    recent_notes.len(),
                                );
                                if recent_notes.is_empty() {
                                    ui.horizontal(|ui| {
                                        ui.add_space(tokens::S2);
                                        ui.label(
                                            RichText::new(
                                                "Notes you open will appear here.",
                                            )
                                            .size(tokens::TYPE_UI.size)
                                            .color(pal.secondary),
                                        );
                                    });
                                }
                                for (rel, title) in &recent_notes {
                                    let (rect, resp) =
                                        ui.allocate_exact_size(
                                            egui::vec2(
                                                ui.available_width(),
                                                tokens::ROW_H,
                                            ),
                                            Sense::click(),
                                        );
                                    if resp.hovered() {
                                        ui.painter().rect_filled(
                                            rect,
                                            tokens::RADIUS_CONTROL,
                                            pal.hover,
                                        );
                                        ui.ctx().set_cursor_icon(
                                            egui::CursorIcon::PointingHand,
                                        );
                                    }
                                    let icon_rect = Rect::from_min_size(
                                        rect.min
                                            + egui::vec2(
                                                tokens::S2,
                                                (tokens::ROW_H
                                                    - icons::ICON_MD)
                                                    / 2.0,
                                            ),
                                        egui::vec2(
                                            icons::ICON_MD,
                                            icons::ICON_MD,
                                        ),
                                    );
                                    self.paint_note_icon(
                                        ui,
                                        icon_rect,
                                        rel,
                                        pal.secondary,
                                    );
                                    paint_line(
                                        ui,
                                        egui::pos2(
                                            rect.left() + tokens::S8,
                                            rect.center().y
                                                - tokens::TYPE_UI
                                                    .line_height
                                                    / 2.0,
                                        ),
                                        title,
                                        tokens::TYPE_UI,
                                        if resp.hovered() {
                                            pal.text
                                        } else {
                                            pal.secondary
                                        },
                                        rect.width() - tokens::S8 - tokens::S2,
                                        false,
                                    );
                                    if resp.clicked() {
                                        it.open_note = Some(rel.clone());
                                    }
                                }
                                ui.add_space(tokens::S3);
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x =
                                        tokens::S2;
                                    if components::primary_button_c(
                                        ui,
                                        &pal,
                                        "New note",
                                    )
                                    .clicked()
                                    {
                                        it.new_note = true;
                                    }
                                    if components::secondary_button_c(
                                        ui,
                                        &pal,
                                        "Open To Do",
                                    )
                                    .clicked()
                                    {
                                        it.tasks = true;
                                    }
                                });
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
        if let Some((label, labels)) = it.open_collection {
            self.open_collection(&label, &labels);
        }
        if let Some(tab) = it.open_tab {
            self.open_objects_tab(tab);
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

    /// Cover hero: the custom background/cover when set,
    /// else a muted warm gradient. Big title over a dim
    /// so text stays readable on any image.
    fn home_hero(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        width: f32,
        vault_name: &str,
        today: sutra_core::calendar::AdDate,
    ) {
        let (rect, _) = ui.allocate_exact_size(
            egui::vec2(width, tokens::HOME_HERO_H),
            Sense::hover(),
        );
        if !self.bg.paint_hero(ui, rect) {
            self.paint_gradient_rounded(ui, rect, "ember");
        }
        // Dim for title contrast (image or gradient alike).
        ui.painter().rect_filled(
            rect,
            tokens::RADIUS_CARD,
            egui::Color32::from_black_alpha(96),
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
            egui::Color32::from_white_alpha(220),
        );
    }

    fn home_collection_cards(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        cards: &[CollectionCard],
        by_rel: &HashMap<String, NoteRow>,
        it: &mut Intents,
    ) {
        let avail = ui.available_width();
        let cols = if avail >= 640.0 { 4 } else { 2 };
        let gap = tokens::OBJECT_CARD_GAP;
        let card_w = (avail - (cols - 1) as f32 * gap) / cols as f32;
        let card_h = tokens::HOME_COLLECTION_CARD_H;
        for chunk in cards.chunks(cols) {
            let (row_rect, _) = ui.allocate_exact_size(
                egui::vec2(avail, card_h + gap),
                Sense::hover(),
            );
            for (col, card) in chunk.iter().enumerate() {
                let rect = Rect::from_min_size(
                    egui::pos2(
                        row_rect.left() + col as f32 * (card_w + gap),
                        row_rect.top(),
                    ),
                    egui::vec2(card_w, card_h),
                );
                self.home_collection_card(ui, pal, rect, card, by_rel, it);
            }
        }
    }

    fn home_collection_card(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        rect: Rect,
        card: &CollectionCard,
        by_rel: &HashMap<String, NoteRow>,
        it: &mut Intents,
    ) {
        let resp = ui.interact(
            rect,
            ui.id().with(("home_collection", card.label.as_str())),
            Sense::click(),
        );
        ui.painter()
            .rect_filled(rect, tokens::RADIUS_CARD, pal.surface);
        ui.painter().rect_stroke(
            rect,
            tokens::RADIUS_CARD,
            Stroke::new(
                1.0_f32,
                if resp.hovered() {
                    pal.secondary
                } else {
                    pal.border
                },
            ),
        );
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let inner = rect.shrink(tokens::OBJECT_CARD_PAD);
        // Cover: first member with a real cover, else the
        // muted gradient + icon placeholder (All-notes
        // card language, no grey box).
        let cover = Rect::from_min_size(
            inner.min,
            egui::vec2(inner.width(), tokens::OBJECT_COVER_H),
        );
        let mut painted = false;
        for rel in &card.rels {
            if self.paint_note_cover_thumb(ui, cover, rel, pal) {
                painted = true;
                break;
            }
        }
        if !painted {
            if let Some(rel) = card.rels.first() {
                self.paint_object_cover_placeholder(ui, cover, rel, pal);
            } else {
                ui.painter()
                    .rect_filled(cover, tokens::COMPACT_RADIUS, pal.faint);
            }
        }
        // Title row below the cover, ⋮ reserved right.
        let title_y = cover.bottom() + tokens::S2;
        let title_cy = title_y + tokens::TYPE_C_BODY.line_height / 2.0;
        let menu_rect = Rect::from_center_size(
            egui::pos2(
                inner.right() - tokens::COMPACT_ICON_BTN / 2.0,
                title_cy,
            ),
            egui::vec2(tokens::COMPACT_ICON_BTN, tokens::COMPACT_ICON_BTN),
        );
        paint_line(
            ui,
            egui::pos2(inner.left(), title_y),
            &card.label,
            tokens::TYPE_C_BODY,
            pal.text,
            (menu_rect.left() - tokens::S1 - inner.left()).max(32.0),
            true,
        );
        // Meta: real object + link counts.
        let meta_y = title_y + tokens::TYPE_C_BODY.line_height + tokens::S1;
        paint_line(
            ui,
            egui::pos2(inner.left(), meta_y),
            &format!(
                "{} {} · {}",
                card.rels.len(),
                plural(card.rels.len(), "object", "objects"),
                links_label(card.link_total)
            ),
            tokens::TYPE_C_META,
            pal.secondary,
            inner.width(),
            false,
        );
        // Linked objects under the card (lofi sub-links):
        // up to two, each opens that object.
        let mut link_y =
            meta_y + tokens::TYPE_C_META.line_height + tokens::S2;
        for rel in card.rels.iter().take(2) {
            let Some(row) = by_rel.get(rel) else { continue };
            let link_rect = Rect::from_min_size(
                egui::pos2(inner.left(), link_y),
                egui::vec2(inner.width(), tokens::COMPACT_ROW_H - tokens::S2),
            );
            let link_resp = ui.interact(
                link_rect,
                ui.id().with(("home_collection_link", rel.as_str())),
                Sense::click(),
            );
            if link_resp.hovered() {
                ui.painter().rect_filled(
                    link_rect,
                    tokens::COMPACT_RADIUS,
                    pal.hover,
                );
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            let icon_rect = Rect::from_min_size(
                egui::pos2(
                    link_rect.left() + tokens::S1,
                    link_rect.center().y - icons::ICON_SM / 2.0,
                ),
                egui::vec2(icons::ICON_SM, icons::ICON_SM),
            );
            self.paint_note_icon(ui, icon_rect, rel, pal.secondary);
            paint_line(
                ui,
                egui::pos2(
                    link_rect.left() + tokens::S1 + icons::ICON_SM + tokens::S1,
                    link_rect.center().y
                        - tokens::TYPE_C_META.line_height / 2.0,
                ),
                &row.name,
                tokens::TYPE_C_META,
                if link_resp.hovered() {
                    pal.text
                } else {
                    pal.secondary
                },
                (link_rect.width() - tokens::S6).max(24.0),
                false,
            );
            if link_resp.clicked() {
                it.open_note = Some(rel.clone());
            }
            link_y += tokens::COMPACT_ROW_H - tokens::S2 + tokens::S1;
        }
        if resp.clicked() {
            match &card.kind {
                CollectionKind::Labels(labels) => {
                    it.open_collection =
                        Some((card.label.clone(), labels.clone()));
                }
                CollectionKind::Tab(tab) => it.open_tab = Some(*tab),
            }
        }
        let card_label = card.label.clone();
        let card_kind = card.kind.clone();
        components::more_menu_button_at(
            ui,
            pal,
            menu_rect,
            ("home_collection_menu", card_label.as_str()),
            "More actions",
            resp.hovered(),
            |ui, pal| {
                if components::menu_item_c(
                    ui,
                    pal,
                    Icon::LayoutGrid,
                    "Open in All notes",
                )
                .clicked()
                {
                    match &card_kind {
                        CollectionKind::Labels(labels) => {
                            it.open_collection =
                                Some((card_label.clone(), labels.clone()));
                        }
                        CollectionKind::Tab(tab) => {
                            it.open_tab = Some(*tab)
                        }
                    }
                    ui.close_menu();
                }
            },
        );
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
        ui.painter()
            .rect_filled(rect, tokens::RADIUS_CARD, pal.surface);
        ui.painter().rect_stroke(
            rect,
            tokens::RADIUS_CARD,
            Stroke::new(
                1.0_f32,
                if resp.hovered() {
                    pal.secondary
                } else {
                    pal.border
                },
            ),
        );
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let inner = rect.shrink(tokens::OBJECT_CARD_PAD);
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
                paint_line(
                    ui,
                    egui::pos2(
                        inner.left(),
                        body_y + tokens::TYPE_C_META.line_height + tokens::S1,
                    ),
                    "Create one and it will live here.",
                    tokens::TYPE_C_META,
                    pal.muted,
                    inner.width(),
                    false,
                );
                let btn_rect = Rect::from_min_size(
                    egui::pos2(
                        inner.left(),
                        inner.bottom() - tokens::COMPACT_CONTROL_H,
                    ),
                    egui::vec2(
                        inner.width().min(120.0),
                        tokens::COMPACT_CONTROL_H,
                    ),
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
            resp.hovered(),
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
    use super::{collection_cards, widget_object, CollectionKind};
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
    fn buckets_come_from_real_tags_only() {
        let rows = vec![
            row("Journal.md", &["daily"], 10),
            row("Meal Plan.md", &["planners"], 20),
            row("Books.md", &["personal"], 30),
            row("Vision.md", &["goals"], 40),
            row("Random.md", &["misc"], 50),
        ];
        let cards = collection_cards(&rows, &[], &[]);
        let labels: Vec<&str> =
            cards.iter().map(|c| c.label.as_str()).collect();
        assert_eq!(labels, vec!["Daily", "Planners", "Personal", "Goals"]);
        assert!(matches!(
            &cards[0].kind,
            CollectionKind::Labels(l) if l == &vec!["daily".to_string()]
        ));
        assert_eq!(cards[0].rels, vec!["Journal.md".to_string()]);
    }

    #[test]
    fn missing_buckets_fill_with_real_collections_then_tabs() {
        let rows = vec![
            row("A.md", &["work"], 10),
            row("B.md", &["work"], 20),
            row("C.md", &[], 30),
        ];
        let cards = collection_cards(
            &rows,
            &["C.md".to_string()],
            &["A.md".to_string()],
        );
        let labels: Vec<&str> =
            cards.iter().map(|c| c.label.as_str()).collect();
        // work (2 objects) first, then Pinned, Recent,
        // Unlinked (all three have no links).
        assert_eq!(labels, vec!["work", "Pinned", "Recent", "Unlinked"]);
        assert_eq!(cards[0].rels.len(), 2);
    }

    #[test]
    fn no_objects_no_cards() {
        assert!(collection_cards(&[], &[], &[]).is_empty());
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
