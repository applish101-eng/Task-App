//! Middle column (overhaul Pass 1): the note/object list
//! between the left sidebar and the open note, like the
//! reference's "All notes" column — title, date and a
//! one-line preview per row, selected row highlighted,
//! click opens. **Closed by default**; toggled from the
//! sidebar list button or Ctrl+Shift+L, and the choice is
//! remembered (`middle_open` in ui.layout).
//!
//! Ordering: Pinned (pin order), then Recent (opened
//! order), then everything else by last edited. Search
//! filters titles, tags/collections and previews inside
//! the column. Rows are compact (MIDDLE_ROW_H); hover and
//! selection change fill only — the ⋮ slot is always
//! reserved, so nothing shifts.
//!
//! Narrow windows: when an inline column would squeeze
//! the centre under its 480px minimum, the column becomes
//! an overlay over the centre's left edge instead (Esc,
//! outside click, or opening a note dismisses it; the
//! saved open choice is untouched, so widening restores
//! the inline column). At 800px that is the overlay path.

use eframe::egui::{self, Align2, Rect, RichText, Sense, Stroke};
use std::collections::HashSet;

use crate::allnotes::{edited_labels, today_days, NoteRow};
use crate::app::{SutraApp, TabView};
use crate::components;
use crate::icons::{self, Icon};
use crate::theme::Palette;
use crate::tokens;

/// One middle-column row, resolved for painting.
#[derive(Clone, Debug, PartialEq)]
pub struct MiddleRow {
    pub rel: String,
    pub name: String,
    pub mtime: i64,
    pub pinned: bool,
    /// 0 = Pinned, 1 = Recent, 2 = All notes.
    pub group: u8,
}

/// Order objects for the column: pinned first (pin order),
/// then recent (opened order, pinned not repeated), then
/// the rest by last edited, newest first. Pure, tested.
pub fn middle_order(
    rows: &[NoteRow],
    pinned: &[String],
    recents: &[String],
) -> Vec<MiddleRow> {
    let by_rel: std::collections::HashMap<&str, &NoteRow> =
        rows.iter().map(|r| (r.rel.as_str(), r)).collect();
    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<MiddleRow> = Vec::new();
    let mut push = |rel: &str, group: u8, out: &mut Vec<MiddleRow>| {
        if seen.contains(rel) {
            return;
        }
        if let Some(r) = by_rel.get(rel) {
            seen.insert(rel.to_string());
            out.push(MiddleRow {
                rel: r.rel.clone(),
                name: r.name.clone(),
                mtime: r.mtime,
                pinned: group == 0,
                group,
            });
        }
    };
    for rel in pinned {
        push(rel, 0, &mut out);
    }
    for rel in recents {
        push(rel, 1, &mut out);
    }
    let mut rest: Vec<&NoteRow> =
        rows.iter().filter(|r| !seen.contains(r.rel.as_str())).collect();
    rest.sort_by(|a, b| {
        b.mtime
            .cmp(&a.mtime)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    for r in rest {
        out.push(MiddleRow {
            rel: r.rel.clone(),
            name: r.name.clone(),
            mtime: r.mtime,
            pinned: false,
            group: 2,
        });
    }
    out
}

/// Search filter: title, tag/collection labels or preview
/// contains the query (case-insensitive). Pure, tested.
pub fn middle_matches(
    name: &str,
    labels: &[String],
    preview: Option<&str>,
    query: &str,
) -> bool {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return true;
    }
    name.to_lowercase().contains(&q)
        || labels.iter().any(|l| l.to_lowercase().contains(&q))
        || preview.is_some_and(|p| p.to_lowercase().contains(&q))
}

/// Inline or overlay? Inline only while the centre keeps
/// its minimum width; otherwise the column floats over
/// the centre so the note is never squeezed. Pure, tested.
pub fn middle_is_overlay(
    window_w: f32,
    left_w: f32,
    right_w: f32,
    centre_min: f32,
) -> bool {
    window_w - left_w - right_w - tokens::MIDDLE_W < centre_min
}

#[derive(Default)]
struct Intents {
    open: Option<String>,
    pin_toggle: Option<String>,
    new_note: bool,
    open_all_notes: bool,
    close: bool,
    clear_search: bool,
}

fn group_label(group: u8) -> &'static str {
    match group {
        0 => "Pinned",
        1 => "Recent",
        _ => "All notes",
    }
}

/// Truncated one-line text painted at `pos`, width-capped.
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
    /// Toggle from the sidebar button / Ctrl+Shift+L. The
    /// saved choice flips; a dismissed overlay reopens.
    pub fn toggle_middle(&mut self) {
        self.middle_open = !self.middle_open;
        self.middle_overlay_closed = false;
        self.layout_dirty = true;
    }

    /// Inline middle column (wide window): a left side
    /// panel between the sidebar and the centre.
    pub fn show_middle(&mut self, ctx: &egui::Context) {
        let pal = self.pal();
        egui::SidePanel::left("middle_panel")
            .resizable(false)
            .exact_width(tokens::MIDDLE_W)
            .frame(
                egui::Frame::none()
                    .fill(pal.sidebar)
                    .inner_margin(egui::Margin::symmetric(
                        tokens::MIDDLE_PAD,
                        tokens::S3,
                    )),
            )
            .show(ctx, |ui| {
                self.middle_body(ui, &pal, false);
            });
    }

    /// Overlay middle column (narrow window): floats over
    /// the centre's left edge at full height. Esc, an
    /// outside click, or opening a note dismisses it
    /// without touching the saved open choice.
    pub fn show_middle_overlay(&mut self, ctx: &egui::Context, left_w: f32) {
        let pal = self.pal();
        let screen = ctx.screen_rect();
        let rect = Rect::from_min_size(
            egui::pos2(screen.left() + left_w, screen.top()),
            egui::vec2(tokens::MIDDLE_W, screen.height()),
        );
        // Soft shadow + hairline so it reads as a layer
        // over the note, not part of it.
        ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::new("middle_overlay_shadow"),
        ))
        .rect_filled(
            rect.translate(egui::vec2(tokens::S1, 0.0)),
            0.0,
            egui::Color32::from_black_alpha(90),
        );
        let area = egui::Area::new(egui::Id::new("middle_overlay"))
            .order(egui::Order::Foreground)
            .fixed_pos(rect.min)
            .show(ctx, |ui| {
                // Frosted overlay surface (submenu subtlety),
                // not opaque black over the note/background.
                crate::popup::paint_card_surface(
                    ui,
                    &pal,
                    rect,
                    egui::Rounding::ZERO,
                    crate::popup::CardState::Rest,
                );
                egui::Frame::none()
                    .fill(egui::Color32::TRANSPARENT)
                    .inner_margin(egui::Margin::symmetric(
                        tokens::MIDDLE_PAD,
                        tokens::S3,
                    ))
                    .show(ui, |ui| {
                        ui.set_width(tokens::MIDDLE_W - 2.0 * tokens::MIDDLE_PAD);
                        ui.set_height(screen.height() - 2.0 * tokens::S3);
                        self.middle_body(ui, &pal, true);
                    });
            });
        let _ = area;
        let pressed_outside = ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|pos| !rect.contains(pos))
        });
        if pressed_outside
            || ctx.input(|i| i.key_pressed(egui::Key::Escape))
        {
            self.middle_overlay_closed = true;
        }
    }

    fn middle_body(&mut self, ui: &mut egui::Ui, pal: &Palette, overlay: bool) {
        ui.spacing_mut().item_spacing.y = 0.0;
        let rows = self.object_index();
        let pinned: Vec<String> = self.widgets.pinned.clone();
        let pinned_set: HashSet<String> = pinned.iter().cloned().collect();
        let recents: Vec<String> = self
            .recents
            .iter()
            .filter_map(|r| r.strip_prefix("note:").map(|s| s.to_string()))
            .collect();
        let ordered = middle_order(&rows, &pinned, &recents);
        let by_rel: std::collections::HashMap<&str, &NoteRow> =
            rows.iter().map(|r| (r.rel.as_str(), r)).collect();
        let active_rel = match self.active_view() {
            TabView::Note(rel) => Some(rel),
            _ => None,
        };
        let query = self.middle_query.clone();
        let searching = !query.trim().is_empty();
        // Previews register metadata interest for visible
        // rows only (note_preview_text); resolve matches
        // before painting so counts are honest.
        let mut previews: std::collections::HashMap<String, String> =
            std::collections::HashMap::new();
        let mut visible: Vec<MiddleRow> = Vec::new();
        for row in &ordered {
            let preview = self.note_preview_text(&row.rel);
            if let Some(p) = &preview {
                previews.insert(row.rel.clone(), p.clone());
            }
            let labels = by_rel
                .get(row.rel.as_str())
                .map(|r| r.tag_labels())
                .unwrap_or_default();
            if middle_matches(&row.name, &labels, preview.as_deref(), &query) {
                visible.push(row.clone());
            }
        }
        let mut it = Intents::default();

        // ---- header: title + count, ⋮ menu ----
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = tokens::S2;
            ui.allocate_ui_with_layout(
                egui::vec2(
                    ui.available_width()
                        - tokens::COMPACT_ICON_BTN
                        - tokens::S2,
                    tokens::COMPACT_CONTROL_H,
                ),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = tokens::S2;
                    ui.label(
                        RichText::new("All notes")
                            .size(tokens::TYPE_C_TITLE.size)
                            .strong()
                            .color(pal.text),
                    );
                    ui.label(
                        RichText::new(if searching {
                            format!("{} of {}", visible.len(), ordered.len())
                        } else {
                            ordered.len().to_string()
                        })
                        .size(tokens::TYPE_C_META.size)
                        .color(pal.muted),
                    );
                },
            );
            components::more_menu_button(ui, pal, "More actions", |ui, pal| {
                if components::menu_item_c(ui, pal, Icon::Plus, "New object")
                    .clicked()
                {
                    it.new_note = true;
                    ui.close_menu();
                }
                if components::menu_item_c(
                    ui,
                    pal,
                    Icon::LayoutGrid,
                    "Open All notes",
                )
                .clicked()
                {
                    it.open_all_notes = true;
                    ui.close_menu();
                }
                components::menu_divider(ui, pal);
                if components::menu_item_c(
                    ui,
                    pal,
                    Icon::PanelLeft,
                    "Close notes list",
                )
                .clicked()
                {
                    it.close = true;
                    ui.close_menu();
                }
            });
        });
        ui.add_space(tokens::S2);

        // ---- search / filter inside the column ----
        let search_w = ui.available_width();
        let search_top = ui.cursor().min;
        let resp = components::text_input_c(
            ui,
            pal,
            &mut self.middle_query,
            "Search notes…",
            search_w,
        );
        if resp.has_focus()
            && ui.input(|i| i.key_pressed(egui::Key::Escape))
        {
            it.clear_search = true;
        }
        if searching {
            let clear_rect = Rect::from_min_size(
                egui::pos2(
                    search_top.x + search_w - tokens::SEARCH_CLEAR_W,
                    search_top.y,
                ),
                egui::vec2(tokens::SEARCH_CLEAR_W, tokens::COMPACT_CONTROL_H),
            );
            let clear_resp = ui.interact(
                clear_rect,
                ui.id().with("middle_search_clear"),
                Sense::click(),
            );
            ui.painter().rect_filled(
                clear_rect.shrink2(egui::vec2(2.0, 2.0)),
                tokens::COMPACT_RADIUS,
                if clear_resp.hovered() { pal.hover } else { pal.well },
            );
            ui.painter().text(
                clear_rect.center(),
                Align2::CENTER_CENTER,
                "Clear",
                tokens::TYPE_C_CONTROL.font_id(),
                pal.secondary,
            );
            if clear_resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if clear_resp.clicked() {
                it.clear_search = true;
            }
        }
        ui.add_space(tokens::S2);

        // ---- rows ----
        let today = today_days();
        let list_h = ui.available_height().max(64.0);
        egui::ScrollArea::vertical()
            .id_salt("middle_list")
            .auto_shrink([false, false])
            .max_height(list_h)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if visible.is_empty() {
                    ui.add_space(tokens::S3);
                    let (title, body) = if searching {
                        (
                            "No notes match".to_string(),
                            "Try a shorter search, or clear it.".to_string(),
                        )
                    } else if self.vault.is_none() {
                        (
                            "No vault open".to_string(),
                            "Open or create a vault from the sidebar \
                             row below."
                                .to_string(),
                        )
                    } else {
                        (
                            "No notes yet".to_string(),
                            "Create your first object.".to_string(),
                        )
                    };
                    ui.label(
                        RichText::new(title)
                            .size(tokens::TYPE_C_BODY.size)
                            .strong()
                            .color(pal.text),
                    );
                    ui.add_space(tokens::S1);
                    ui.label(
                        RichText::new(body)
                            .size(tokens::TYPE_C_META.size)
                            .color(pal.secondary),
                    );
                    ui.add_space(tokens::S3);
                    if searching {
                        if components::secondary_button_c(
                            ui,
                            pal,
                            "Clear search",
                        )
                        .clicked()
                        {
                            it.clear_search = true;
                        }
                    } else if self.vault.is_some()
                        && components::primary_button_c(ui, pal, "New object")
                            .clicked()
                    {
                        it.new_note = true;
                    }
                    return;
                }
                let mut last_group: Option<u8> = None;
                for row in &visible {
                    if !searching && last_group != Some(row.group) {
                        last_group = Some(row.group);
                        let (rect, _) = ui.allocate_exact_size(
                            egui::vec2(
                                ui.available_width(),
                                tokens::S6,
                            ),
                            Sense::hover(),
                        );
                        ui.painter().text(
                            egui::pos2(rect.left() + tokens::S2, rect.center().y),
                            Align2::LEFT_CENTER,
                            group_label(row.group),
                            tokens::TYPE_C_META.font_id(),
                            pal.muted,
                        );
                    }
                    self.middle_row(
                        ui,
                        pal,
                        row,
                        active_rel.as_deref() == Some(row.rel.as_str()),
                        pinned_set.contains(&row.rel),
                        previews.get(&row.rel).map(|s| s.as_str()),
                        today,
                        &mut it,
                    );
                }
                ui.add_space(tokens::S3);
            });

        // ---- apply intents ----
        if it.clear_search {
            self.middle_query.clear();
        }
        if it.new_note {
            self.new_note();
        }
        if it.open_all_notes {
            self.open_view(TabView::AllNotes);
        }
        if let Some(rel) = it.pin_toggle {
            self.toggle_pin_note(&rel);
        }
        if it.close {
            if overlay {
                self.middle_overlay_closed = true;
            } else {
                self.middle_open = false;
                self.layout_dirty = true;
            }
        }
        if let Some(rel) = it.open {
            self.open_view(TabView::Note(rel));
            if overlay {
                // Opening from the overlay dismisses it so
                // the note gets the full narrow window.
                self.middle_overlay_closed = true;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn middle_row(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        row: &MiddleRow,
        selected: bool,
        is_pinned: bool,
        preview: Option<&str>,
        today: i64,
        it: &mut Intents,
    ) {
        let (rect, resp) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), tokens::MIDDLE_ROW_H),
            Sense::click(),
        );
        // Hover anywhere on the row area shows the ⋮
        // (2026-12-31 fix round): pointer-in-rect, not
        // resp.hovered() — the ⋮/tooltip widgets registered
        // over the row steal hovered() from the empty parts
        // of the row, so it only appeared over the title.
        // Slot is always reserved; nothing shifts.
        let row_hovered = ui.rect_contains_pointer(rect)
            || std::env::var("SUTRA_QA_ROW_HOVER").as_deref() == Ok("1");
        // Fill only: selected warm fill + clay bar (shape,
        // not colour alone), hover wash. Geometry fixed.
        if selected {
            ui.painter()
                .rect_filled(rect, tokens::COMPACT_RADIUS, pal.accent_bg);
            let bar = Rect::from_min_size(
                egui::pos2(rect.left() + 2.0, rect.center().y - 8.0),
                egui::vec2(2.0, 16.0),
            );
            ui.painter().rect_filled(bar, 1.0, pal.accent);
        } else {
            let t = crate::motion::hover_t(ui, resp.id, row_hovered);
            if t > 0.0 {
                ui.painter().rect_filled(
                    rect,
                    tokens::COMPACT_RADIUS,
                    crate::motion::lerp(
                        egui::Color32::TRANSPARENT,
                        pal.hover,
                        t,
                    ),
                );
            }
        }
        if row_hovered {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        // Icon slot (note's own icon, Step 3).
        let icon_rect = Rect::from_min_size(
            egui::pos2(
                rect.left() + tokens::S2,
                rect.top() + tokens::S2 + 1.0,
            ),
            egui::vec2(icons::ICON_MD, icons::ICON_MD),
        );
        self.paint_note_icon(
            ui,
            icon_rect,
            &row.rel,
            if selected { pal.text } else { pal.secondary },
        );
        // ⋮ slot always reserved at the row's right.
        let menu_rect = Rect::from_center_size(
            egui::pos2(
                rect.right() - tokens::COMPACT_ICON_BTN / 2.0 - tokens::S1,
                rect.top() + tokens::S2 + tokens::TYPE_C_BODY.line_height / 2.0,
            ),
            egui::vec2(tokens::COMPACT_ICON_BTN, tokens::COMPACT_ICON_BTN),
        );
        let text_x = rect.left() + tokens::S2 + icons::ICON_MD + tokens::S2;
        let (date, date_tip) = edited_labels(row.mtime, today);
        let date_w = ui
            .fonts(|f| {
                f.layout_no_wrap(
                    date.clone(),
                    tokens::TYPE_C_META.font_id(),
                    pal.secondary,
                )
                .size()
                .x
            })
            .min(72.0);
        // Title line: name, then date meta before the ⋮.
        let title_w =
            (menu_rect.left() - tokens::S1 - date_w - tokens::S2 - text_x)
                .max(32.0);
        paint_line(
            ui,
            egui::pos2(text_x, rect.top() + tokens::S2),
            &row.name,
            tokens::TYPE_C_BODY,
            pal.text,
            title_w,
            selected,
        );
        ui.painter().text(
            egui::pos2(menu_rect.left() - tokens::S1, rect.top() + tokens::S2 + tokens::TYPE_C_META.line_height / 2.0),
            Align2::RIGHT_CENTER,
            &date,
            tokens::TYPE_C_META.font_id(),
            pal.secondary,
        );
        resp.clone().on_hover_text(format!("{}\n{date_tip}", row.name));
        // Preview line: one line, muted, pin mark first
        // when pinned (reserved by the text offset only
        // for pinned rows — pinned rows never move).
        let preview_y = rect.top()
            + tokens::S2
            + tokens::TYPE_C_BODY.line_height
            + tokens::S1;
        let mut preview_x = text_x;
        if is_pinned {
            icons::paint(
                ui.painter(),
                Icon::Pin,
                Rect::from_min_size(
                    egui::pos2(preview_x, preview_y + 1.0),
                    egui::vec2(icons::ICON_SM, icons::ICON_SM),
                ),
                pal.secondary,
            );
            preview_x += icons::ICON_SM + tokens::S1;
        }
        paint_line(
            ui,
            egui::pos2(preview_x, preview_y),
            preview.unwrap_or(""),
            tokens::TYPE_C_META,
            pal.secondary,
            (menu_rect.left() - tokens::S1 - preview_x).max(24.0),
            false,
        );
        if resp.clicked() {
            it.open = Some(row.rel.clone());
        }
        let rel = row.rel.clone();
        components::more_menu_button_at(
            ui,
            pal,
            menu_rect,
            ("middle", rel.as_str()),
            "More actions",
            selected || row_hovered,
            |ui, pal| {
                if components::menu_item_c(ui, pal, Icon::Page, "Open")
                    .clicked()
                {
                    it.open = Some(rel.clone());
                    ui.close_menu();
                }
                if components::menu_item_c(
                    ui,
                    pal,
                    Icon::Pin,
                    if is_pinned { "Unpin" } else { "Pin" },
                )
                .clicked()
                {
                    it.pin_toggle = Some(rel.clone());
                    ui.close_menu();
                }
            },
        );
    }
}

#[cfg(test)]
mod middle_tests {
    use super::{middle_is_overlay, middle_matches, middle_order};
    use crate::allnotes::NoteRow;

    fn row(rel: &str, mtime: i64) -> NoteRow {
        NoteRow {
            rel: rel.to_string(),
            name: rel.trim_end_matches(".md").to_string(),
            mtime,
            ..Default::default()
        }
    }

    #[test]
    fn order_is_pinned_then_recent_then_edited() {
        let rows = vec![
            row("Old.md", 100),
            row("Pinned.md", 50),
            row("Recent.md", 60),
            row("Newest.md", 300),
            row("Mid.md", 200),
        ];
        let pinned = vec!["Pinned.md".to_string(), "Gone.md".to_string()];
        let recents = vec![
            "Recent.md".to_string(),
            "Pinned.md".to_string(),
            "Gone.md".to_string(),
        ];
        let out = middle_order(&rows, &pinned, &recents);
        let rels: Vec<&str> = out.iter().map(|r| r.rel.as_str()).collect();
        assert_eq!(
            rels,
            vec!["Pinned.md", "Recent.md", "Newest.md", "Mid.md", "Old.md"]
        );
        assert_eq!(out[0].group, 0);
        assert_eq!(out[1].group, 1);
        assert_eq!(out[2].group, 2);
        assert!(out[0].pinned && !out[1].pinned);
    }

    #[test]
    fn search_matches_title_labels_and_preview() {
        let labels = vec!["Daily".to_string()];
        assert!(middle_matches("Journal", &labels, None, "jour"));
        assert!(middle_matches("Journal", &labels, None, "DAILY"));
        assert!(middle_matches(
            "Journal",
            &labels,
            Some("Morning pages"),
            "morning"
        ));
        assert!(!middle_matches("Journal", &labels, None, "finance"));
        assert!(middle_matches("Journal", &labels, None, "  "));
    }

    #[test]
    fn overlay_only_when_centre_would_squeeze() {
        // 1365 with both panels open: centre keeps 581.
        assert!(!middle_is_overlay(1365.0, 232.0, 288.0, 480.0));
        // 800 with both rails: inline would leave 440.
        assert!(middle_is_overlay(800.0, 48.0, 48.0, 480.0));
        // 1100 with panels open: 316 — overlay.
        assert!(middle_is_overlay(1100.0, 232.0, 288.0, 480.0));
    }
}
