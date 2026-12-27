//! Right side: a stack of panels (Today / Calendar / To Do / Focus
//! Timer) toggled from the icon row on top. Pressing an icon stacks
//! that panel on top of the others (or removes it if already shown);
//! panel headers drag to reorder, and the detach icon floats a panel
//! as its own window that can be placed anywhere and re-docked.
//! Board / Tasks icons after the separator open centre tabs as before.
//! Panels render the same task/event data as the centre; nothing here
//! owns separate records. The timer keeps running while panels are
//! closed or detached (state lives in the app, not the widget).

use std::collections::HashSet;

use eframe::egui::{self, RichText, Stroke};
use sutra_core::calendar::{bs_to_ad, format_bs_en, BsDate};

use crate::app::{SidePanelKind, SutraApp, TabView};
use crate::tokens;
use crate::calendar::{self, today_ad};
use crate::components;
use crate::icons::Icon;
use crate::pomodoro::{Mode, Pomodoro};
use crate::theme::Palette;

const WEEKDAYS: [&str; 7] = [
    "Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday",
];

/// Display data precomputed once per frame so panel closures never
/// fight borrows with `&mut self`.
struct PanelData {
    marked: HashSet<(i32, u32, u32)>,
    selected_iso: String,
    due_tasks: Vec<(String, String, bool, Option<String>)>,
    anytime: Vec<(String, String, bool, Option<String>)>,
    today_tasks: Vec<(String, String, bool, Option<String>)>,
    today_iso: String,
    today_events: Vec<String>,
    weekday: &'static str,
    today_weekday: &'static str,
    timer_frac: f32,
}

#[derive(Default)]
struct PanelIntents {
    toggles: Vec<(String, bool)>,
    opens: Vec<String>,
    deletes: Vec<(String, String)>,
    add_quick: bool,
    add_today: bool,
    toggle_quick_add: bool,
    toggle_today_add: bool,
    date_clicked: Option<BsDate>,
    go: Option<TabView>,
    go_today_note: bool,
    toggle_panel: Option<SidePanelKind>,
    close_panel: Option<SidePanelKind>,
    detach_panel: Option<SidePanelKind>,
    redock_panel: Option<SidePanelKind>,
    /// (dragged, drop target) — dragged lands above target;
    /// target None = dropped below the stack (move to end).
    reorder: Option<(SidePanelKind, Option<SidePanelKind>)>,
    move_detached: Option<(SidePanelKind, egui::Vec2)>,
    detached_pos: Vec<(SidePanelKind, [f32; 2])>,
}

/// One to-do row in a right panel: tick, click to edit,
/// right-click delete (confirmed centrally), and the same due
/// badge as every other view so overdue looks overdue here too.
fn panel_todo_row(
    ui: &mut egui::Ui,
    pal: &Palette,
    today_iso: &str,
    row: &(String, String, bool, Option<String>),
    it: &mut PanelIntents,
) {
    let (id, title, done, due) = row;
    let meta = due.as_deref().and_then(crate::board::due_label);
    let action = components::task_row_due(
        ui,
        pal,
        id,
        title,
        *done,
        meta.as_deref(),
        crate::centre::due_state(*done, due.as_deref(), today_iso),
    );
    if let Some(new_done) = action.toggle {
        it.toggles.push((id.clone(), new_done));
    }
    if action.open {
        it.opens.push(id.clone());
    }
    if action.delete {
        it.deletes.push((id.clone(), title.clone()));
    }
}

/// Height the pinned Focus Timer panel occupies in the right
/// stack (B1): card frame margins + header + segmented control
/// + time/Start/Reset row + progress bar, plus the optional
/// note / session-count lines. The scrolling panels above get
/// whatever height is left, so the timer's time, Start and
/// Reset are always fully visible at 768px with all three
/// panels open and a long to-do list. (The full three-zone
/// right column is Round 3 step 2; this is the step-1 pin.)
pub fn timer_panel_reserve(has_note: bool, has_count: bool) -> f32 {
    let mut h = 2.0 * tokens::S1 // card frame top+bottom
        + tokens::CONTROL_H // header
        + tokens::S2 // header to body
        + tokens::CONTROL_H // segmented control
        + tokens::S2
        + tokens::CONTROL_H // time + Start + Reset row
        + tokens::S2
        + 6.0 // progress bar
        + 9.0 * tokens::S1; // egui item_spacing between the rows + bottom breathing room
    if has_note {
        h += tokens::S1 + tokens::TYPE_CAPTION.line_height;
    }
    if has_count {
        h += tokens::S1 + tokens::TYPE_CAPTION.line_height;
    }
    h
}

/// Height left for the scrolling part of the right stack once
/// the icon row and the pinned timer reserve are taken out.
/// Never negative; a very short window squeezes the scroll
/// area, never the timer.
pub fn stack_scroll_height(available: f32, timer_reserve: f32) -> f32 {
    (available - timer_reserve).max(0.0)
}

impl SutraApp {
    fn panel_data(&self) -> PanelData {
        let selected_iso = self.selected_ad_iso();
        let today = today_ad();
        let today_iso = format!("{:04}-{:02}-{:02}", today.year, today.month, today.day);
        let due_tasks = self
            .tasks
            .iter()
            .filter(|t| t.due_date.as_deref() == Some(selected_iso.as_str()))
            .map(|t| (t.id.clone(), t.title.clone(), t.status == "done", t.due_date.clone()))
            .collect();
        let anytime = self
            .tasks
            .iter()
            .filter(|t| t.due_date.is_none() && t.status != "done")
            .take(6)
            .map(|t| (t.id.clone(), t.title.clone(), false, None))
            .collect();
        let today_tasks = self
            .tasks
            .iter()
            .filter(|t| t.due_date.as_deref() == Some(today_iso.as_str()))
            .map(|t| (t.id.clone(), t.title.clone(), t.status == "done", t.due_date.clone()))
            .collect();
        let today_events = self
            .events
            .iter()
            .filter(|e| e.start_date == today_iso)
            .map(|e| e.title.clone())
            .collect();
        let weekday = sutra_core::calendar::bs_weekday(self.selected_bs)
            .map(|w| WEEKDAYS[w as usize])
            .unwrap_or("");
        let today_weekday = sutra_core::calendar::ad_to_bs(today)
            .ok()
            .and_then(|bs| sutra_core::calendar::bs_weekday(bs).ok())
            .map(|w| WEEKDAYS[w as usize])
            .unwrap_or("");
        let timer_frac = {
            let total = Pomodoro::len_for(self.pomodoro.mode).as_secs_f32();
            let remaining = self.pomodoro.remaining_now().as_secs_f32();
            if total > 0.0 { 1.0 - remaining / total } else { 0.0 }
        };
        PanelData {
            marked: self.marked_days(),
            selected_iso,
            today_iso,
            due_tasks,
            anytime,
            today_tasks,
            today_events,
            weekday,
            today_weekday,
            timer_frac,
        }
    }

    fn panel_open(&self, kind: SidePanelKind) -> bool {
        self.panel_stack.contains(&kind)
            || self.panel_detached.iter().any(|(k, _)| *k == kind)
    }

    pub fn show_right(&mut self, ctx: &egui::Context, shown_width: f32) {
        // Whether the panel shows at all is decided in main.rs
        // (effective_panels: centre minimum, right collapses
        // first, saved width untouched). Width is the saved
        // preference (220–420) driven by the divider drag in
        // app.rs — exact_width, not egui's own panel resize, so
        // drag-to-collapse and the centre cap are exact.
        let pal = self.pal();
        let data = self.panel_data();
        let active = self.active_view();
        let stack = self.panel_stack.clone();

        let mut collapse = false;
        let mut it = PanelIntents::default();

        egui::SidePanel::right("right_panel")
            .resizable(false)
            // Displayed width: glides between rail and saved
            // width on open/close (main.rs), exact otherwise.
            .exact_width(shown_width)
            .frame(
                egui::Frame::none()
                    .fill(pal.sidebar)
                    .inner_margin(egui::Margin::symmetric(tokens::S3, tokens::S2)),
            )
            .show(ctx, |ui| {
                ui.add_space(4.0);
                // Icon row: panel toggles, separator, centre
                // openers, collapse. Seven 32px icon buttons are
                // 224px + separator/gaps; at the 220px panel
                // minimum (196px content) they cannot share one
                // row, so the centre openers + collapse take a
                // second row instead of clipping (Phase 5).
                let row_w = ui.available_width();
                let one_row = row_w >= 240.0;
                let open_states: Vec<(SidePanelKind, bool)> = SidePanelKind::ALL
                    .iter()
                    .map(|k| (*k, self.panel_open(*k)))
                    .collect();
                let mut toggles = |ui: &mut egui::Ui, it: &mut PanelIntents| {
                    for (kind, open) in &open_states {
                        let tip = if *open {
                            format!("Hide {} panel", kind.label())
                        } else {
                            format!("Show {} panel", kind.label())
                        };
                        if components::icon_button_active(ui, &pal, kind.icon(), &tip, *open)
                            .clicked()
                        {
                            it.toggle_panel = Some(*kind);
                        }
                    }
                };
                let mut openers = |ui: &mut egui::Ui,
                                   it: &mut PanelIntents,
                                   collapse: &mut bool| {
                    if components::icon_button_active(
                        ui,
                        &pal,
                        Icon::ListChecks,
                        "To Do — open as tab",
                        active == TabView::Tasks,
                    )
                    .clicked()
                    {
                        it.go = Some(TabView::Tasks);
                    }
                    if components::icon_button_active(
                        ui,
                        &pal,
                        Icon::Board,
                        "Kanban — open as tab",
                        active == TabView::Board,
                    )
                    .clicked()
                    {
                        it.go = Some(TabView::Board);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if components::icon_button(ui, &pal, Icon::PanelLeft, "Collapse panel")
                            .clicked()
                        {
                            *collapse = true;
                        }
                    });
                };
                if one_row {
                    let gap = ((row_w - 224.0 - tokens::S2) / 7.0).clamp(0.0, tokens::S1);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        toggles(ui, &mut it);
                        let (sep, _) = ui.allocate_exact_size(
                            egui::vec2(tokens::S2, tokens::ICON_BTN),
                            egui::Sense::hover(),
                        );
                        ui.painter().vline(
                            sep.center().x,
                            sep.top() + 5.0..=sep.bottom() - 5.0,
                            Stroke::new(1.0, pal.border),
                        );
                        openers(ui, &mut it, &mut collapse);
                    });
                } else {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = tokens::S1;
                        toggles(ui, &mut it);
                    });
                    ui.add_space(tokens::S1);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = tokens::S1;
                        openers(ui, &mut it, &mut collapse);
                    });
                }
                ui.add_space(8.0);

                // B1: the Focus Timer is pinned below the
                // scrolling stack (when it is in the stack, not
                // detached), so a long to-do list can never push
                // its time/Start/Reset off the bottom. The other
                // panels scroll in the height that remains.
                let timer_pinned = stack.contains(&SidePanelKind::Timer)
                    || self
                        .panel_closing
                        .iter()
                        .any(|(k, _)| *k == SidePanelKind::Timer);
                let timer_reserve = if timer_pinned {
                    tokens::S5
                        + timer_panel_reserve(
                            self.pomodoro.note.is_some(),
                            self.pomodoro.focus_count > 0,
                        )
                } else {
                    0.0
                };
                let scroll_h = stack_scroll_height(ui.available_height(), timer_reserve);
                egui::ScrollArea::vertical()
                    .id_salt("right_stack_scroll")
                    .max_height(scroll_h)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                    if stack.is_empty() && !timer_pinned {
                        ui.label(
                            RichText::new(
                                "No panels stacked. Use the icons above to add one.",
                            )
                            .size(12.5)
                            .color(pal.muted),
                        );
                    }
                    // Render list: open panels plus any still
                    // gliding shut, at their old stack index.
                    let mut render_list: Vec<(SidePanelKind, bool)> = stack
                        .iter()
                        .filter(|k| **k != SidePanelKind::Timer)
                        .map(|k| (*k, true))
                        .collect();
                    for (kind, idx) in &self.panel_closing {
                        if *kind != SidePanelKind::Timer && !stack.contains(kind) {
                            let at = (*idx).min(render_list.len());
                            render_list.insert(at, (*kind, false));
                        }
                    }
                    let mut still_closing: Vec<(SidePanelKind, usize)> = Vec::new();
                    for (pos, (kind, open)) in render_list.iter().enumerate() {
                        // Panels glide open/closed (200ms): the
                        // body clips to an animated height.
                        let visible = crate::motion::collapsible(
                            ui,
                            egui::Id::new(("side_panel", kind.id())),
                            *open,
                            |ui| {
                                // Frameless drop zone: panels stay
                                // borderless (tone difference only).
                                let (zone, hover, released) =
                                    components::drop_zone::<SidePanelKind, _>(ui, |ui| {
                                        self.panel_card(ui, &pal, *kind, &data, &mut it, false);
                                    });
                                if hover.is_some() {
                                    ui.painter().rect_stroke(
                                        zone.response.rect,
                                        crate::theme::R_MD,
                                        Stroke::new(1.5, pal.accent),
                                    );
                                }
                                if let Some(payload) = released {
                                    if *payload != *kind {
                                        it.reorder = Some((*payload, Some(*kind)));
                                    }
                                }
                            },
                        );
                        if !open && visible {
                            still_closing.push((*kind, pos));
                        }
                        if visible {
                            // Panels have no background/border;
                            // spacing alone separates them.
                            ui.add_space(20.0);
                        }
                    }
                    self.panel_closing = still_closing;
                    // Bottom padding so the last panel never sits
                    // flush against the window edge (skill §3).
                    ui.add_space(tokens::S6);
                    // Drop below the stack = move to the end. Only
                    // present while a panel drag is in flight.
                    if stack.len() > 1
                        && egui::DragAndDrop::has_payload_of_type::<SidePanelKind>(
                            ui.ctx(),
                        )
                    {
                        let (zone, hover, released) =
                            components::drop_zone::<SidePanelKind, _>(ui, |ui| {
                                ui.allocate_exact_size(
                                    egui::vec2(ui.available_width(), 24.0),
                                    egui::Sense::hover(),
                                );
                            });
                        if hover.is_some() {
                            ui.painter().rect_stroke(
                                zone.response.rect,
                                crate::theme::R_MD,
                                Stroke::new(1.5, pal.accent),
                            );
                        }
                        if let Some(payload) = released {
                            it.reorder = Some((*payload, None));
                        }
                    }
                });
                if timer_pinned {
                    ui.add_space(tokens::S5);
                    let timer_open = stack.contains(&SidePanelKind::Timer);
                    let visible = crate::motion::collapsible(
                        ui,
                        egui::Id::new(("side_panel", SidePanelKind::Timer.id())),
                        timer_open,
                        |ui| {
                            self.panel_card(
                                ui,
                                &pal,
                                SidePanelKind::Timer,
                                &data,
                                &mut it,
                                false,
                            );
                        },
                    );
                    if !timer_open && !visible {
                        self.panel_closing
                            .retain(|(k, _)| *k != SidePanelKind::Timer);
                    }
                }
            });

        self.show_detached_panels(ctx, &pal, &data, &mut it);

        if collapse {
            self.right_open = false;
            self.layout_dirty = true;
        }
        self.apply_panel_intents(it, &data.selected_iso);
    }

    /// Floating detached panels. Rendered whether the right side is
    /// open or collapsed to its rail.
    fn show_detached_panels(
        &mut self,
        ctx: &egui::Context,
        pal: &Palette,
        data: &PanelData,
        it: &mut PanelIntents,
    ) {
        let detached = self.panel_detached.clone();
        for (kind, pos) in detached {
            let resp = egui::Window::new(kind.label())
                .id(egui::Id::new(("detached_panel", kind.id())))
                .title_bar(false)
                .collapsible(false)
                .resizable(true)
                .fixed_pos(egui::pos2(pos[0], pos[1]))
                .default_width(272.0)
                .frame(
                    egui::Frame::none()
                        .fill(pal.elevated)
                        .rounding(crate::theme::R_MD)
                        .shadow(egui::epaint::Shadow {
                            offset: egui::vec2(0.0, 6.0),
                            blur: 18.0,
                            spread: 0.0,
                            color: egui::Color32::from_black_alpha(90),
                        })
                        .inner_margin(egui::Margin::same(tokens::S3)),
                )
                .show(ctx, |ui| {
                    ui.set_width(ui.available_width().max(232.0));
                    self.panel_card(ui, pal, kind, data, it, true);
                });
            if let Some(inner) = resp {
                // Clamp inside the window (skill §9): the stored
                // position is corrected, so a header drag can never
                // strand a panel off-screen.
                let rect = inner.response.rect;
                let screen = ctx.screen_rect();
                let target = match it.move_detached {
                    Some((k, delta)) if k == kind => {
                        egui::pos2(pos[0] + delta.x, pos[1] + delta.y)
                    }
                    _ => rect.min,
                };
                let clamped = egui::pos2(
                    target.x.clamp(
                        screen.left() + tokens::S2,
                        (screen.right() - rect.width() - tokens::S2)
                            .max(screen.left() + tokens::S2),
                    ),
                    target.y.clamp(
                        screen.top() + tokens::S2,
                        (screen.bottom() - rect.height() - tokens::S2)
                            .max(screen.top() + tokens::S2),
                    ),
                );
                if (clamped.x - pos[0]).abs() > 1.0 || (clamped.y - pos[1]).abs() > 1.0 {
                    it.detached_pos.push((kind, [clamped.x, clamped.y]));
                    if it.move_detached.map(|(k, _)| k) == Some(kind) {
                        // Position already includes the drag delta.
                        it.move_detached = None;
                    }
                }
            }
        }
    }

    /// One panel card: header (drag handle, label, extra controls,
    /// detach/dock, close) + body. In the stack the header's
    /// icon+label is the drag source for reordering; detached, it
    /// drags the floating window.
    fn panel_card(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        kind: SidePanelKind,
        data: &PanelData,
        it: &mut PanelIntents,
        detached: bool,
    ) {
        // The stack wraps panels in a stroke-free style scope for
        // the drop zone; restore the app visuals for panel content
        // (checkboxes, inputs) inside the card.
        *ui.style_mut() = (*ui.ctx().style()).clone();
        // One content inset for every panel, stacked or detached:
        // outer frame S3 + card S1 on both sides, so Calendar,
        // To Do, Today and Timer share identical left/right
        // content edges and nothing clusters left (round 13).
        // No background, no border in the stack; the detached
        // window paints its own surface fill.
        let _ = detached;
        let frame =
            egui::Frame::none().inner_margin(egui::Margin::symmetric(tokens::S1, tokens::S1));
        frame.show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if detached {
                    // Visible grip = the drag handle (skill §9).
                    let (rect, resp) = ui.allocate_exact_size(
                        egui::vec2(140.0, tokens::CONTROL_H),
                        egui::Sense::click_and_drag(),
                    );
                    let grip_rect = egui::Rect::from_center_size(
                        egui::pos2(rect.left() + tokens::ICON_SM / 2.0, rect.center().y),
                        egui::vec2(tokens::ICON_SM, tokens::ICON_SM),
                    );
                    crate::icons::paint(ui.painter(), Icon::Grip, grip_rect, pal.muted);
                    let icon_x = rect.left() + tokens::ICON_SM + tokens::S1;
                    let icon_rect = egui::Rect::from_min_size(
                        egui::pos2(icon_x, rect.center().y - tokens::ICON_MD / 2.0),
                        egui::vec2(tokens::ICON_MD, tokens::ICON_MD),
                    );
                    crate::icons::paint(ui.painter(), kind.icon(), icon_rect, pal.secondary);
                    ui.painter().text(
                        egui::pos2(icon_x + tokens::ICON_MD + tokens::S2, rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        kind.label(),
                        tokens::TYPE_UI.font_id(),
                        pal.text,
                    );
                    if resp.dragged() {
                        it.move_detached = Some((kind, resp.drag_delta()));
                    }
                    if kind == SidePanelKind::Calendar && resp.clicked() {
                        it.go = Some(TabView::Calendar);
                    }
                    resp.on_hover_text(if kind == SidePanelKind::Calendar {
                        "Drag to move panel · click title opens Calendar"
                    } else {
                        "Drag to move panel"
                    });
                } else {
                    let header_resp = ui
                        .dnd_drag_source(
                            egui::Id::new(("panel_drag", kind.id())),
                            kind,
                            |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = tokens::S2;
                                    let (rect, _) = ui.allocate_exact_size(
                                        egui::vec2(
                                            tokens::ICON_MD,
                                            tokens::CONTROL_H,
                                        ),
                                        egui::Sense::hover(),
                                    );
                                    let icon_rect = egui::Rect::from_center_size(
                                        rect.center(),
                                        egui::vec2(tokens::ICON_MD, tokens::ICON_MD),
                                    );
                                    crate::icons::paint(
                                        ui.painter(),
                                        kind.icon(),
                                        icon_rect,
                                        pal.secondary,
                                    );
                                    ui.label(
                                        RichText::new(kind.label())
                                            .size(tokens::TYPE_UI.size)
                                            .strong()
                                            .color(pal.text),
                                    );
                                });
                            },
                        )
                        .response;
                    if kind == SidePanelKind::Calendar && header_resp.clicked() {
                        it.go = Some(TabView::Calendar);
                    }
                    header_resp.on_hover_text(if kind == SidePanelKind::Calendar {
                        "Drag to reorder panels · click title opens Calendar"
                    } else {
                        "Drag to reorder panels"
                    });
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = tokens::S1;
                    if components::icon_button(
                        ui,
                        pal,
                        Icon::X,
                        &format!("Close {} panel", kind.label()),
                    )
                    .clicked()
                    {
                        it.close_panel = Some(kind);
                    }
                    if detached {
                        if components::icon_button(
                            ui,
                            pal,
                            Icon::Dock,
                            &format!("Dock {} panel back", kind.label()),
                        )
                        .clicked()
                        {
                            it.redock_panel = Some(kind);
                        }
                    } else if components::icon_button(
                        ui,
                        pal,
                        Icon::Detach,
                        &format!("Detach {} panel", kind.label()),
                    )
                    .clicked()
                    {
                        it.detach_panel = Some(kind);
                    }
                    // Per-panel header extras, left of detach/close.
                    // (B5: Calendar used to add a second, identical
                    // detach icon here to open the workspace; the
                    // panel title click does that now, leaving one
                    // detach icon with one meaning.)
                    match kind {
                        SidePanelKind::Today => {
                            if components::icon_button(
                                ui,
                                pal,
                                Icon::Plus,
                                "Add a to-do for today",
                            )
                            .clicked()
                            {
                                it.toggle_today_add = true;
                            }
                        }
                        SidePanelKind::Todo => {
                            if components::icon_button(
                                ui,
                                pal,
                                Icon::Plus,
                                "Add a to-do for this date",
                            )
                            .clicked()
                            {
                                it.toggle_quick_add = true;
                            }
                        }
                        _ => {}
                    }
                });
            });
            ui.add_space(8.0);
            self.panel_body(ui, pal, kind, data, it);
        });
    }

    fn panel_body(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        kind: SidePanelKind,
        data: &PanelData,
        it: &mut PanelIntents,
    ) {
        match kind {
            SidePanelKind::Today => {
                let today = today_ad();
                let today_bs = sutra_core::calendar::ad_to_bs(today).ok();
                ui.label(
                    RichText::new(format!(
                        "{} · {}",
                        today_bs.map(format_bs_en).unwrap_or_default(),
                        data.today_weekday
                    ))
                    .size(14.0)
                    .color(pal.text),
                );
                ui.label(
                    RichText::new(format!(
                        "AD {:04}-{:02}-{:02}",
                        today.year, today.month, today.day
                    ))
                    .size(12.0)
                    .color(pal.secondary),
                );
                ui.add_space(8.0);
                for title in &data.today_events {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = tokens::S2;
                        ui.label(RichText::new("•").color(pal.accent));
                        // Long titles truncate with a tooltip as
                        // the panel narrows, never clip or wrap
                        // the row taller (Final Phase 3).
                        components::truncated_label(
                            ui,
                            title,
                            tokens::TYPE_UI.font_id(),
                            pal.text,
                        );
                    });
                }
                for row in &data.today_tasks {
                    panel_todo_row(ui, pal, &data.today_iso, row, it);
                }
                if data.today_events.is_empty() && data.today_tasks.is_empty() {
                    ui.label(
                        RichText::new("Nothing scheduled for today.")
                            .size(12.5)
                            .color(pal.muted),
                    );
                }
                // Quick-add for today (Final Phase 4: creating in
                // Today lands in Kanban/To Do/Schedule/Calendar).
                if self.today_add_open {
                    ui.add_space(4.0);
                    let resp = components::text_input(
                        ui,
                        pal,
                        &mut self.today_task,
                        "Add to-do for today — Enter",
                        f32::INFINITY,
                    );
                    if self.today_add_focus {
                        resp.request_focus();
                        self.today_add_focus = false;
                    }
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        it.add_today = true;
                    }
                    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        self.today_add_open = false;
                        self.today_task.clear();
                    }
                }
                ui.add_space(8.0);
                if components::secondary_button_wide(ui, pal, "Open today's note").clicked() {
                    it.go_today_note = true;
                }
            }
            SidePanelKind::Calendar => {
                // BS/AD/Full lives only in Settings now
                // (persisted cal_display); panel is just the grid.
                if let Some(d) = calendar::compact(
                    ui,
                    &mut self.right_cal,
                    self.selected_bs,
                    &data.marked,
                    self.cal_display,
                ) {
                    it.date_clicked = Some(d);
                }
                ui.add_space(4.0);
                ui.label(
                    RichText::new(format!(
                        "{} · {}",
                        format_bs_en(self.selected_bs),
                        data.weekday
                    ))
                    .size(12.0)
                    .color(pal.secondary),
                );
                if let Some(ad) = bs_to_ad(self.selected_bs).ok() {
                    ui.label(
                        RichText::new(format!(
                            "AD {:04}-{:02}-{:02}",
                            ad.year, ad.month, ad.day
                        ))
                        .size(11.5)
                        .color(pal.muted),
                    );
                }
            }
            SidePanelKind::Todo => {
                ui.label(
                    RichText::new(format!("For {}", format_bs_en(self.selected_bs)))
                        .size(12.0)
                        .color(pal.secondary),
                );
                ui.add_space(4.0);
                for row in &data.due_tasks {
                    panel_todo_row(ui, pal, &data.today_iso, row, it);
                }
                if data.due_tasks.is_empty() {
                    ui.label(
                        RichText::new("Nothing due on this date.")
                            .size(12.5)
                            .color(pal.muted),
                    );
                }
                // Inline quick-add, revealed by the header +.
                // Enter adds, Esc cancels; no permanent input row.
                if self.quick_add_open {
                    ui.add_space(4.0);
                    let resp = components::text_input(
                        ui,
                        pal,
                        &mut self.quick_task,
                        "Add to-do — Enter",
                        f32::INFINITY,
                    );
                    if self.quick_add_focus {
                        resp.request_focus();
                        self.quick_add_focus = false;
                    }
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        it.add_quick = true;
                    }
                    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        self.quick_add_open = false;
                        self.quick_task.clear();
                    }
                }
                if !data.anytime.is_empty() {
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new("Anytime")
                            .size(crate::theme::T_LABEL)
                            .strong()
                            .color(pal.muted),
                    );
                    for row in &data.anytime {
                        panel_todo_row(ui, pal, &data.today_iso, row, it);
                    }
                }
            }
            SidePanelKind::Timer => {
                // Compact (P0): mode segment, then time + Start/
                // Pause + Reset on ONE row, progress under. No
                // repeated mode label under the time — the segment
                // already says it. Primary action stays visible in
                // the default 3-panel stack at 768px height, and
                // the stack scrolls for anything beyond that.
                let modes = [Mode::Focus, Mode::Break, Mode::LongBreak];
                let current =
                    modes.iter().position(|m| *m == self.pomodoro.mode).unwrap_or(0);
                if let Some(idx) =
                    components::segmented(ui, pal, &["Focus", "Short", "Long"], current)
                {
                    self.pomodoro.set_mode(modes[idx]);
                }
                ui.add_space(tokens::S2);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = tokens::S2;
                    ui.label(
                        RichText::new(self.pomodoro.display())
                            .size(tokens::TYPE_H1.size)
                            .color(pal.text),
                    );
                    // Reset is the small secondary beside the
                    // primary; primary takes the remaining width.
                    // The floor stays low so the row still fits at
                    // the 220px panel minimum (188px of content)
                    // instead of clipping Reset (Final Phase 3).
                    let reset_w = 56.0;
                    let primary_w =
                        (ui.available_width() - reset_w - tokens::S2).max(40.0);
                    let label = if self.pomodoro.running { "Pause" } else { "Start" };
                    if components::primary_button_wide(ui, pal, label, primary_w).clicked() {
                        if self.pomodoro.running {
                            self.pomodoro.pause();
                        } else {
                            self.pomodoro.start();
                        }
                    }
                    if components::secondary_button(ui, pal, "Reset").clicked() {
                        self.pomodoro.reset();
                    }
                });
                ui.add_space(tokens::S2);
                components::progress_bar(ui, pal, data.timer_frac);
                if let Some(note) = &self.pomodoro.note {
                    ui.add_space(tokens::S1);
                    ui.label(
                        RichText::new(note)
                            .size(tokens::TYPE_CAPTION.size)
                            .color(pal.secondary),
                    );
                }
                if self.pomodoro.focus_count > 0 {
                    ui.add_space(tokens::S1);
                    ui.label(
                        RichText::new(format!(
                            "{} focus session(s) completed",
                            self.pomodoro.focus_count
                        ))
                        .size(tokens::TYPE_CAPTION.size)
                        .color(pal.muted),
                    );
                }
            }
        }
    }

    fn apply_panel_intents(&mut self, it: PanelIntents, selected_iso: &str) {
        if let Some(kind) = it.toggle_panel {
            if self.panel_open(kind) {
                if let Some(idx) = self.panel_stack.iter().position(|k| *k == kind) {
                    self.panel_closing.push((kind, idx));
                }
                self.panel_stack.retain(|k| *k != kind);
                self.panel_detached.retain(|(k, _)| *k != kind);
            } else {
                self.panel_closing.retain(|(k, _)| *k != kind);
                // New panels stack on top of the others.
                self.panel_stack.insert(0, kind);
                self.right_open = true;
            }
            self.layout_dirty = true;
        }
        if let Some(kind) = it.close_panel {
            if let Some(idx) = self.panel_stack.iter().position(|k| *k == kind) {
                self.panel_closing.push((kind, idx));
            }
            self.panel_stack.retain(|k| *k != kind);
            self.panel_detached.retain(|(k, _)| *k != kind);
            self.layout_dirty = true;
        }
        if let Some(kind) = it.detach_panel {
            self.panel_stack.retain(|k| *k != kind);
            if !self.panel_detached.iter().any(|(k, _)| *k == kind) {
                // Float over the centre, cascading by detached count.
                let n = self.panel_detached.len() as f32;
                self.panel_detached
                    .push((kind, [760.0 - n * 28.0, 110.0 + n * 28.0]));
            }
            self.layout_dirty = true;
        }
        if let Some(kind) = it.redock_panel {
            self.panel_detached.retain(|(k, _)| *k != kind);
            if !self.panel_stack.contains(&kind) {
                self.panel_stack.insert(0, kind);
            }
            self.right_open = true;
            self.layout_dirty = true;
        }
        if let Some((dragged, target)) = it.reorder {
            self.panel_stack.retain(|k| *k != dragged);
            match target {
                Some(t) => {
                    let idx = self
                        .panel_stack
                        .iter()
                        .position(|k| *k == t)
                        .unwrap_or(self.panel_stack.len());
                    self.panel_stack.insert(idx, dragged);
                }
                None => self.panel_stack.push(dragged),
            }
            self.layout_dirty = true;
        }
        if let Some((kind, delta)) = it.move_detached {
            if let Some((_, pos)) =
                self.panel_detached.iter_mut().find(|(k, _)| *k == kind)
            {
                pos[0] += delta.x;
                pos[1] += delta.y;
            }
            self.layout_dirty = true;
        }
        for (kind, pos) in it.detached_pos {
            if let Some((_, stored)) =
                self.panel_detached.iter_mut().find(|(k, _)| *k == kind)
            {
                // Only adopt egui's position when it differs from a
                // header drag we already applied this frame.
                if it.move_detached.map(|(k, _)| k) != Some(kind) {
                    *stored = pos;
                    self.layout_dirty = true;
                }
            }
        }
        if it.toggle_quick_add {
            self.quick_add_open = !self.quick_add_open;
            if self.quick_add_open {
                self.quick_add_focus = true;
            }
        }
        if it.toggle_today_add {
            self.today_add_open = !self.today_add_open;
            if self.today_add_open {
                self.today_add_focus = true;
            }
        }
        if it.go_today_note {
            self.open_today();
        }
        if let Some(view) = it.go {
            self.open_view(view);
        }
        if let Some(d) = it.date_clicked {
            self.selected_bs = d;
            self.right_cal.year = d.year;
            self.right_cal.month = d.month;
        }
        for (id, done) in it.toggles {
            self.toggle_task(&id, done);
        }
        for id in it.opens {
            self.open_card_detail(&id);
        }
        for (id, title) in it.deletes {
            self.pending_delete_todo = Some((id, title));
        }
        if it.add_quick {
            self.quick_add_open = false;
            if !self.quick_task.trim().is_empty() {
                let title = self.quick_task.trim().to_string();
                self.quick_task.clear();
                self.create_todo_everywhere(&title, Some(selected_iso));
            }
        }
        if it.add_today {
            self.today_add_open = false;
            if !self.today_task.trim().is_empty() {
                let title = self.today_task.trim().to_string();
                self.today_task.clear();
                let today = today_ad();
                let iso = format!("{:04}-{:02}-{:02}", today.year, today.month, today.day);
                self.create_todo_everywhere(&title, Some(&iso));
            }
        }
    }

    pub fn show_right_rail(&mut self, ctx: &egui::Context) {
        let pal = self.pal();
        let data = self.panel_data();
        let active = self.active_view();
        let mut open = false;
        let mut it = PanelIntents::default();
        egui::SidePanel::right("right_rail")
            .exact_width(48.0)
            .resizable(false)
            .frame(egui::Frame::none().fill(pal.sidebar))
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(8.0);
                    if components::icon_button(
                        ui,
                        &pal,
                        Icon::PanelLeft,
                        "Open right panel",
                    )
                    .clicked()
                    {
                        open = true;
                    }
                    ui.separator();
                    // Panel toggles, vertical; adding one opens the side.
                    for kind in SidePanelKind::ALL {
                        let tip = if self.panel_open(kind) {
                            format!("Hide {} panel", kind.label())
                        } else {
                            format!("Show {} panel", kind.label())
                        };
                        if components::icon_button_active(
                            ui,
                            &pal,
                            kind.icon(),
                            &tip,
                            self.panel_open(kind),
                        )
                        .clicked()
                        {
                            it.toggle_panel = Some(kind);
                        }
                    }
                    ui.separator();
                    if components::icon_button_active(
                        ui,
                        &pal,
                        Icon::ListChecks,
                        "To Do — open as tab",
                        active == TabView::Tasks,
                    )
                    .clicked()
                    {
                        it.go = Some(TabView::Tasks);
                    }
                    if components::icon_button_active(
                        ui,
                        &pal,
                        Icon::Board,
                        "Kanban — open as tab",
                        active == TabView::Board,
                    )
                    .clicked()
                    {
                        it.go = Some(TabView::Board);
                    }
                    ui.separator();
                    // Rail is 48px: day number only, full date
                    // in the tooltip (QA W2 clipped text).
                    ui.label(
                        RichText::new(format!("{}", self.selected_bs.day))
                            .size(tokens::TYPE_CAPTION.size)
                            .color(pal.muted),
                    )
                    .on_hover_text(format_bs_en(self.selected_bs));
                    ui.separator();
                    ui.label(
                        RichText::new(self.pomodoro.display())
                            .size(tokens::TYPE_CAPTION.size)
                            .color(pal.secondary),
                    );
                });
            });
        // Detached panels float regardless of the rail.
        self.show_detached_panels(ctx, &pal, &data, &mut it);
        if open {
            self.right_open = true;
            self.layout_dirty = true;
        }
        self.apply_panel_intents(it, &data.selected_iso);
    }
}

#[cfg(test)]
mod timer_pin_tests {
    use super::{stack_scroll_height, timer_panel_reserve};

    #[test]
    fn timer_reserve_covers_time_start_reset() {
        // Header + segmented + time row + progress + margins.
        let base = timer_panel_reserve(false, false);
        assert!(base >= 160.0 && base <= 190.0, "reserve {base}");
        assert!(timer_panel_reserve(true, true) > base);
    }

    #[test]
    fn scroll_height_leaves_timer_fully_visible_at_768() {
        // 768 window: side panel inner margin 8+8, icon row
        // 4+32+8, leaving ~708 for stack + pinned timer.
        let avail = 768.0 - 16.0 - 44.0;
        let reserve = crate::tokens::S5 + timer_panel_reserve(true, true);
        let scroll = stack_scroll_height(avail, reserve);
        assert!(scroll > 300.0, "calendar+todo still get room: {scroll}");
        assert!(scroll + reserve <= avail);
        // A very short window squeezes scroll, never the timer.
        assert_eq!(stack_scroll_height(100.0, reserve), 0.0);
    }
}
