//! Application state and all database glue for the native shell.
//! Rendering lives in left.rs / centre.rs / right.rs; this file owns
//! data plus the Settings modal and Ctrl+K palette overlays.

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Instant;
use sutra_core::calendar::{ad_to_bs, bs_to_ad, format_bs_en, AdDate, BsDate};
use eframe::egui::{self, Align2, FontId, Rect, RichText, Sense, Stroke};
use sutra_db::{now_ms, BlockIn, BoardCard, BoardColumn, ConflictOut, Db, EventOut, EventRow, PageRow, PeerOut, TaskOut};

use crate::calendar::{today_ad, CalState};
use crate::components;
use crate::icons::Icon;
use crate::motion::AnimMode;
use crate::pomodoro::Pomodoro;
use crate::theme::{self, Appearance, Palette};
use crate::tokens;

/// Centre column never goes below this (skill §3); side panels
/// collapse to rails first, right before left.
pub const CENTRE_MIN: f32 = 480.0;
/// Collapsed sidebar rail width (both sides).
pub const RAIL_W: f32 = 48.0;

/// Which side panels actually show at a given window width
/// (Final Phase 3): the centre keeps at least CENTRE_MIN, the
/// right panel collapses to its rail first, then the left.
/// Purely a display decision — the saved open/width preferences
/// are never touched, so widening restores them exactly.
/// Returns (left_shown, right_shown).
/// Below this window width the left sidebar auto-collapses
/// to its rail (v0.1.7 Part B item 4). Derived, not picked:
/// Kanban must keep two 240px columns + 12px gap inside the
/// centre margins (2×44), i.e. centre ≥ 580px; with the left
/// sidebar open (232) and the right railed (48) that needs
/// 860px of window. At 800px both rails give a 704px centre.
pub const LEFT_RAIL_BELOW_W: f32 = 860.0;

pub fn effective_panels(
    window_w: f32,
    left_open: bool,
    left_width: f32,
    right_open: bool,
    right_width: f32,
) -> (bool, bool) {
    let centre = |l: bool, r: bool| {
        window_w
            - if l { left_width } else { RAIL_W }
            - if r { right_width } else { RAIL_W }
    };
    let (mut l, mut r) = (left_open, right_open);
    if centre(l, r) < CENTRE_MIN && r {
        r = false;
    }
    if centre(l, r) < CENTRE_MIN && l {
        l = false;
    }
    // Narrow window: left rail automatically, whatever the
    // saved choice is. Display only — `left_open` itself is
    // never written here, so widening restores it exactly.
    if window_w < LEFT_RAIL_BELOW_W {
        l = false;
    }
    (l, r)
}

/// What a divider drag means (Final Phase 3): the pointer asks
/// for `desired` px of panel; well below the minimum collapses
/// to the rail, otherwise the width clamps to [min, max] — where
/// max is already capped by the caller so the centre keeps its
/// minimum while dragging.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum DividerOutcome {
    Width(f32),
    Collapse,
}

pub fn divider_outcome(desired: f32, min: f32, max: f32) -> DividerOutcome {
    if desired < min - tokens::DIVIDER_COLLAPSE_OVERSHOOT {
        DividerOutcome::Collapse
    } else {
        DividerOutcome::Width(desired.clamp(min, max.max(min)))
    }
}

#[cfg(test)]
mod panel_layout_tests {
    use super::*;

    #[test]
    fn wide_window_shows_both_panels_as_saved() {
        assert_eq!(effective_panels(1365.0, true, 232.0, true, 272.0), (true, true));
        // A manually collapsed panel stays collapsed when wide.
        assert_eq!(effective_panels(1365.0, true, 232.0, false, 272.0), (true, false));
        assert_eq!(effective_panels(1365.0, false, 232.0, true, 272.0), (false, true));
    }

    #[test]
    fn narrow_window_collapses_right_first_then_left() {
        // 1024: centre 520 with both open — nothing collapses.
        assert_eq!(effective_panels(1024.0, true, 232.0, true, 272.0), (true, true));
        // 900: centre 396 both open; right rail gives 620.
        assert_eq!(effective_panels(900.0, true, 232.0, true, 272.0), (true, false));
        // 700: even with the right rail the centre is 420, so the
        // left collapses too (centre 604).
        assert_eq!(effective_panels(700.0, true, 232.0, true, 272.0), (false, false));
        // Wide saved panels collapse sooner: 1100 with a 420 right
        // panel leaves 448, so the right rails despite the width.
        assert_eq!(effective_panels(1100.0, true, 232.0, true, 420.0), (true, false));
        // Right manually closed, left too wide for the window:
        // the left still rails to protect the centre.
        assert_eq!(effective_panels(700.0, true, 340.0, false, 272.0), (false, false));
    }

    #[test]
    fn at_800_left_rails_and_kanban_keeps_two_columns() {
        // 800px: left auto-rails even though it is saved open,
        // and the centre (704) fits two 240px Kanban columns
        // plus gap inside the 44px centre margins.
        let (l, r) = effective_panels(800.0, true, 232.0, true, 288.0);
        assert_eq!((l, r), (false, false));
        let centre = 800.0 - 2.0 * RAIL_W;
        assert!(centre - 2.0 * 44.0 >= 2.0 * 240.0 + 12.0);
        // Just above the breakpoint the saved layout returns:
        // left open again (right still railed for centre min).
        assert_eq!(effective_panels(900.0, true, 232.0, true, 288.0), (true, false));
        // A saved-closed left stays closed when wide.
        assert_eq!(effective_panels(800.0, false, 232.0, false, 288.0), (false, false));
    }

    #[test]
    fn divider_clamps_and_collapses_well_below_minimum() {
        let (min, max) = (tokens::RIGHT_PANEL_MIN, tokens::RIGHT_PANEL_MAX);
        assert_eq!(divider_outcome(300.0, min, max), DividerOutcome::Width(300.0));
        assert_eq!(divider_outcome(999.0, min, max), DividerOutcome::Width(max));
        // Just below the minimum still clamps to it (no collapse).
        assert_eq!(divider_outcome(min - 4.0, min, max), DividerOutcome::Width(min));
        assert_eq!(
            divider_outcome(min - tokens::DIVIDER_COLLAPSE_OVERSHOOT, min, max),
            DividerOutcome::Width(min)
        );
        // Well below collapses.
        assert_eq!(
            divider_outcome(min - tokens::DIVIDER_COLLAPSE_OVERSHOOT - 1.0, min, max),
            DividerOutcome::Collapse
        );
        assert_eq!(divider_outcome(40.0, min, max), DividerOutcome::Collapse);
    }
}
/// Settings modal / search palette width (skill §9).
const MODAL_W: f32 = 560.0;

/// Vault/sync status mark shape: status is never colour alone
/// (skill §6) — circle = ok, diamond = pending, triangle =
/// error. All filled shapes; no ring stroke (v0.1.12).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StatusShape {
    Ok,
    Pending,
    Error,
}

/// Paint a status mark centred in `rect` (16px slot, 8px mark).
pub fn paint_status_mark(painter: &egui::Painter, rect: Rect, shape: StatusShape, color: egui::Color32) {
    let c = rect.center();
    match shape {
        StatusShape::Ok => {
            painter.circle_filled(c, tokens::S1, color);
        }
        StatusShape::Pending => {
            let r = tokens::S1 + 1.0;
            painter.add(egui::Shape::convex_polygon(
                vec![
                    egui::pos2(c.x, c.y - r),
                    egui::pos2(c.x + r, c.y),
                    egui::pos2(c.x, c.y + r),
                    egui::pos2(c.x - r, c.y),
                ],
                color,
                Stroke::NONE,
            ));
        }
        StatusShape::Error => {
            let r = tokens::S2 - 1.0;
            painter.add(egui::Shape::convex_polygon(
                vec![
                    egui::pos2(c.x, c.y - r),
                    egui::pos2(c.x + r, c.y + r - 1.0),
                    egui::pos2(c.x - r, c.y + r - 1.0),
                ],
                color,
                Stroke::NONE,
            ));
        }
    }
}

/// Editor view for a note/page: raw Markdown, both panes, or the
/// clean rendered reading view. Icon-only switch top-right; Ctrl+E
/// cycles Source → Split → Rendered.
#[derive(PartialEq, Eq, Clone, Copy, Debug)]
pub enum EditorMode {
    Source,
    Split,
    Rendered,
}

impl EditorMode {
    pub fn index(self) -> usize {
        match self {
            EditorMode::Source => 0,
            EditorMode::Split => 1,
            EditorMode::Rendered => 2,
        }
    }
    pub fn from_index(i: usize) -> EditorMode {
        match i {
            0 => EditorMode::Source,
            1 => EditorMode::Split,
            _ => EditorMode::Rendered,
        }
    }
    pub fn next(self) -> EditorMode {
        EditorMode::from_index((self.index() + 1) % 3)
    }
    /// Persisted name in ui.layout ("editor_default_view").
    pub fn name(self) -> &'static str {
        match self {
            EditorMode::Source => "source",
            EditorMode::Split => "split",
            EditorMode::Rendered => "rendered",
        }
    }
    pub fn from_name(name: &str) -> Option<EditorMode> {
        match name {
            "source" => Some(EditorMode::Source),
            "split" => Some(EditorMode::Split),
            "rendered" => Some(EditorMode::Rendered),
            _ => None,
        }
    }
}

#[cfg(test)]
mod editor_mode_tests {
    use super::EditorMode;

    #[test]
    fn default_editor_view_is_rendered_and_names_round_trip() {
        // Fresh notes/pages open rendered (no # symbols): the
        // fallback when nothing is saved must be Rendered.
        assert_eq!(EditorMode::from_name("rendered"), Some(EditorMode::Rendered));
        for mode in [EditorMode::Source, EditorMode::Split, EditorMode::Rendered] {
            assert_eq!(EditorMode::from_name(mode.name()), Some(mode));
        }
        assert_eq!(EditorMode::from_name("bogus"), None);
    }
}

/// A panel in the right-side stack. Panels are toggled from the icon
/// row atop the right side, stack on top of each other, can be
/// drag-reordered, and can detach into floating windows.
#[derive(PartialEq, Eq, Clone, Copy, Debug, Hash)]
pub enum SidePanelKind {
    Today,
    Calendar,
    Todo,
    Timer,
}

impl SidePanelKind {
    pub const ALL: [SidePanelKind; 4] = [
        SidePanelKind::Today,
        SidePanelKind::Calendar,
        SidePanelKind::Todo,
        SidePanelKind::Timer,
    ];
    pub fn id(self) -> &'static str {
        match self {
            SidePanelKind::Today => "today",
            SidePanelKind::Calendar => "calendar",
            SidePanelKind::Todo => "todo",
            SidePanelKind::Timer => "timer",
        }
    }
    pub fn from_id(s: &str) -> Option<SidePanelKind> {
        SidePanelKind::ALL.into_iter().find(|k| k.id() == s)
    }
    pub fn label(self) -> &'static str {
        match self {
            SidePanelKind::Today => "Today",
            SidePanelKind::Calendar => "Calendar",
            SidePanelKind::Todo => "To Do",
            SidePanelKind::Timer => "Focus Timer",
        }
    }
    pub fn icon(self) -> crate::icons::Icon {
        match self {
            SidePanelKind::Today => crate::icons::Icon::Clock,
            SidePanelKind::Calendar => crate::icons::Icon::Calendar,
            SidePanelKind::Todo => crate::icons::Icon::Tasks,
            SidePanelKind::Timer => crate::icons::Icon::Timer,
        }
    }
}

#[derive(PartialEq, Clone, Debug)]
pub enum TabView {
    Home,
    Page(String),
    /// A Markdown note in the vault, by vault-relative path.
    Note(String),
    Tasks,
    Board,
    Calendar,
    /// All notes list (Sidebar Part 1 interim page; Part 2
    /// builds the full search/filter/sort page).
    AllNotes,
    /// Graph view: notes as dots, links as lines.
    Graph,
    // Search is an overlay palette (Ctrl+K), never a view.
}

/// The one centre view to restore from a persisted ui.tabs
/// value: its active entry if that still exists, else Home.
/// Pre-no-tabs builds saved several entries; the rest are
/// dropped, not reopened behind the centre.
pub fn restored_view(
    tabs: &[TabView],
    active: usize,
    exists: impl Fn(&TabView) -> bool,
) -> TabView {
    match tabs.get(active) {
        Some(view) if exists(view) => view.clone(),
        _ => TabView::Home,
    }
}

#[cfg(test)]
mod restored_view_tests {
    use super::{restored_view, TabView};

    #[test]
    fn only_the_active_entry_survives() {
        let tabs = vec![TabView::Home, TabView::Board, TabView::Calendar];
        assert_eq!(restored_view(&tabs, 2, |_| true), TabView::Calendar);
        assert_eq!(restored_view(&tabs, 0, |_| true), TabView::Home);
    }

    #[test]
    fn missing_or_out_of_range_lands_home() {
        let tabs = vec![TabView::Home, TabView::Note("gone.md".into())];
        assert_eq!(restored_view(&tabs, 1, |_| false), TabView::Home);
        assert_eq!(restored_view(&tabs, 9, |_| true), TabView::Home);
        assert_eq!(restored_view(&[], 0, |_| true), TabView::Home);
    }
}

/// Settings sections (Round 3 §2.6): left-hand list, one
/// section in the right pane at a time — no single long scroll.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SettingsSection {
    Editor,
    Calendar,
    Appearance,
    Fonts,
    Sync,
    Updates,
    Manage,
    Shortcuts,
}

impl SettingsSection {
    pub const ALL: [SettingsSection; 8] = [
        SettingsSection::Editor,
        SettingsSection::Calendar,
        SettingsSection::Appearance,
        SettingsSection::Fonts,
        SettingsSection::Sync,
        SettingsSection::Updates,
        SettingsSection::Manage,
        SettingsSection::Shortcuts,
    ];
    pub fn label(self) -> &'static str {
        match self {
            SettingsSection::Editor => "Editor",
            SettingsSection::Calendar => "Calendar",
            SettingsSection::Appearance => "Appearance",
            SettingsSection::Fonts => "Fonts",
            SettingsSection::Sync => "Sync",
            SettingsSection::Updates => "Updates",
            SettingsSection::Manage => "Manage",
            SettingsSection::Shortcuts => "Shortcuts",
        }
    }
    /// QA hook value (SUTRA_OPEN_SETTINGS=<name>).
    pub fn from_qa(name: &str) -> Option<SettingsSection> {
        match name {
            "editor" => Some(SettingsSection::Editor),
            "calendar" => Some(SettingsSection::Calendar),
            // The old scroll hooks land on Appearance, where the
            // background controls live.
            "appearance" | "background" => Some(SettingsSection::Appearance),
            "fonts" => Some(SettingsSection::Fonts),
            "sync" => Some(SettingsSection::Sync),
            "updates" => Some(SettingsSection::Updates),
            "manage" | "trash" => Some(SettingsSection::Manage),
            "shortcuts" | "help" => Some(SettingsSection::Shortcuts),
            _ => None,
        }
    }
}

/// One to-do's editable state, as the drawer buffers hold it
/// (Round 3 §2.5). The saved snapshot is what the database
/// holds; a differing buffer snapshot is an unsaved edit.
/// Dates are ISO AD strings ("" = none in buffers, None here).
#[derive(Clone, PartialEq, Debug)]
pub struct TodoSnapshot {
    pub title: String,
    pub notes: String,
    pub priority: String,
    pub start: Option<String>,
    pub due: Option<String>,
    pub done: bool,
    pub column_id: String,
}

/// One undoable drawer change (§2.5): restoring `snapshot`
/// undoes it. `task_id` None means the to-do was deleted, so
/// undo recreates it (a new id; every view reads the same
/// record again once it exists).
#[derive(Clone, Debug)]
pub struct TodoUndo {
    pub task_id: Option<String>,
    pub snapshot: TodoSnapshot,
    pub label: String,
}

/// Which drawer date field the picker is editing (§2.5).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DateField {
    Start,
    Due,
    /// Event editor start / end date (Part A item 6): the
    /// same picker, writing the editor's AD field and
    /// re-syncing its BS twin.
    EventStart,
    EventEnd,
}

/// Date-picker popover state (Part A A3): the field it edits
/// and the month on show in both calendars, so the grid can
/// follow the Calendar dates setting (BS / AD / Full) without
/// losing its place when the setting flips. The popover opens
/// beside the field, never over the drawer title.
#[derive(Clone, Copy, Debug)]
pub struct DatePicker {
    pub field: DateField,
    /// AD month on show (primary in AD display mode).
    pub year: i32,
    pub month: u32,
    /// BS month on show (primary in BS and Full modes).
    pub bs_year: i32,
    pub bs_month: u32,
    /// Screen rect of the field the popover opens beside.
    pub anchor: Rect,
}


/// What the icon picker is editing (Part C Step 3): a note
/// (frontmatter) or a folder (`.lifeos/` widget state).
#[derive(Clone, PartialEq, Debug)]
pub enum IconTarget {
    Note(String),
    Folder(String),
}

/// Icon picker modal state: Emoji / Icons / Upload tabs,
/// search, recent row, remove.
pub struct IconPicker {
    pub target: IconTarget,
    pub tab: usize, // 0 Emoji, 1 Icons, 2 Upload
    pub query: String,
    /// Icons-tab category chip; None = All. Typing a search
    /// searches every category (icon refresh).
    pub category: Option<&'static str>,
    pub lucide_color: egui::Color32,
    pub focus_search: bool,
    pub error: Option<String>,
}

/// Cover picker modal state: Colour / Gradient / Image.
pub struct CoverPicker {
    pub rel: String,
    pub tab: usize, // 0 Colour, 1 Gradient, 2 Image
    pub custom_hex: String,
    pub error: Option<String>,
}

/// One cached note-metadata read (sidebar/tab/search icons).
/// `stamp` is the file stamp the meta was read at; a changed
/// stamp re-reads off-thread.
pub struct MetaCacheEntry {
    pub stamp: Option<(u64, u32, u64)>,
    pub meta: crate::note_meta::NoteMeta,
}

/// One cached decoded image texture. `tex: None` is the
/// quiet fallback: missing/corrupt images stay a chip or
/// the default icon, never an error.
pub struct TexCacheEntry {
    pub stamp: Option<(u64, u32, u64)>,
    pub tex: Option<egui::TextureHandle>,
    pub size: [usize; 2],
}

pub struct SutraApp {
    pub db: Option<std::sync::Arc<Db>>,
    pub db_error: Option<String>,
    pub workspace_id: String,
    pub workspace_name: String,
    pub pages: Vec<PageRow>,
    pub tasks: Vec<TaskOut>,
    pub events: Vec<EventOut>,

    // Centre view: no tab strip (waa, 2026-12-27). `tabs`
    // holds exactly one entry — the current view — kept in
    // this shape so ui.tabs persistence and the rename /
    // delete / vault-switch sweeps keep working unchanged.
    // Opening anything replaces the entry; nothing piles up
    // behind the centre.
    pub tabs: Vec<TabView>,
    pub active_tab: usize,
    pub recents: Vec<String>,
    pending_tabs: Option<(Vec<TabView>, usize)>,

    // Page organisation (device-local, persisted in settings)
    pub favorites: Vec<String>,
    pub archived: Vec<String>,
    pub collapsed: std::collections::HashSet<String>,
    pub renaming: Option<(String, String)>,
    pub pending_delete: Option<String>,

    // Markdown vault (plain .md files are the record for notes)
    pub vault: Option<crate::vault::Vault>,
    /// Saved vault path whose folder no longer exists (QA F16):
    /// shown explicitly, status dot red, never silently green.
    pub vault_missing: Option<String>,
    pub vault_tree: Vec<crate::vault::VaultEntry>,
    pub vault_collapsed: std::collections::HashSet<String>,
    /// Pins/folder icons from `vault/.lifeos/widgets.json`
    /// (Sidebar Part 1 removed the widgets themselves).
    pub widgets: crate::widgets::WidgetState,
    pub widgets_dirty: bool,
    pub widgets_last_save: Option<Instant>,
    /// Sidebar Part 1: note awaiting delete confirmation
    /// (right-click Delete…; confirm moves it to `.trash/`).
    pub sidebar_delete_confirm: Option<String>,
    /// All notes page state (Part 2): index cache, search,
    /// folder chips, sort, selection, drag, Trash, dialogs.
    pub all_notes: crate::allnotes::AllNotesState,
    /// Graph view state (scan cache, layout, filters).
    pub graph: crate::graph::GraphState,
    /// Focus the inline sidebar rename field once, when it
    /// first appears.
    pub vault_rename_focus: bool,
    /// Cached `.trash/` top level (kept for the Part 2 Trash
    /// view; the sidebar Trash widget is gone).
    pub trash_entries: Vec<(String, bool)>,
    /// Note icon/cover/description (Part C Step 3): metadata
    /// for visible sidebar/tab/search/recent rows, read
    /// off-thread (head of file only) and cached by stamp.
    /// Rows register interest in `note_meta_wanted` while
    /// drawing; `poll_note_meta_images` (main.rs, before the
    /// panels) drains results and spawns reads, so drawing
    /// never touches the disk.
    pub note_meta_cache: std::collections::HashMap<String, MetaCacheEntry>,
    pub note_meta_pending: std::collections::HashSet<String>,
    pub note_meta_rx: Option<
        std::sync::mpsc::Receiver<
            Vec<(String, Option<(u64, u32, u64)>, crate::note_meta::NoteMeta)>,
        >,
    >,
    /// Persistent sender: spawning a batch must never
    /// replace the receiver, or an in-flight batch's
    /// results (and its pending marks) are lost.
    pub note_meta_tx: Option<
        std::sync::mpsc::Sender<
            Vec<(String, Option<(u64, u32, u64)>, crate::note_meta::NoteMeta)>,
        >,
    >,
    pub note_meta_wanted: std::collections::HashSet<String>,
    pub note_meta_checked: Option<Instant>,
    /// Decoded image textures (icons, covers, inline body
    /// images), keyed `rel|max_w x max_h`, decoded
    /// off-thread at thumbnail size.
    pub image_tex_cache: std::collections::HashMap<String, TexCacheEntry>,
    pub image_tex_pending: std::collections::HashSet<String>,
    pub image_tex_rx: Option<
        std::sync::mpsc::Receiver<
            Vec<(
                String,
                Option<(u64, u32, u64)>,
                Option<(egui::ColorImage, [usize; 2])>,
            )>,
        >,
    >,
    pub image_tex_tx: Option<
        std::sync::mpsc::Sender<
            Vec<(
                String,
                Option<(u64, u32, u64)>,
                Option<(egui::ColorImage, [usize; 2])>,
            )>,
        >,
    >,
    pub image_wanted: std::collections::HashSet<(String, u32, u32)>,
    /// Emoji textures decoded on demand from the bundled
    /// Noto subset; None = not in the subset (fallback).
    pub emoji_tex_cache:
        std::collections::HashMap<String, Option<egui::TextureHandle>>,
    pub icon_picker: Option<IconPicker>,
    pub cover_picker: Option<CoverPicker>,
    /// Note header buffers (title renames the file on
    /// commit; description writes frontmatter). `*_for` is
    /// the note the buffer belongs to, so switching notes
    /// never carries text across.
    pub note_title_buf: String,
    pub note_title_for: Option<String>,
    pub note_desc_buf: String,
    pub note_desc_for: Option<String>,
    pub note_desc_saved: String,
    pub note_desc_editing: bool,
    pub note_desc_focus: bool,
    /// Cover drag-to-reposition in flight:
    /// (rel, start pointer y, start cover_y).
    pub cover_drag: Option<(String, f32, f32)>,
    /// QA hooks SUTRA_ICON_PICKER / SUTRA_COVER_PICKER fire
    /// once, when the first note header draws.
    pub picker_qa_done: bool,
    /// Last drawn note-header height, for outline jumps.
    pub note_header_h: f32,
    pub vault_renaming: Option<(String, String)>, // (rel_path, edit buffer)
    pub open_note: Option<String>,                // vault-relative path
    pub note_mtime: Option<std::time::SystemTime>,
    pub note_conflict: bool,
    // Editor view per note/page ("note:<rel>" / "page:<id>").
    // Default rendered; Ctrl+E cycles Source/Split/Rendered.
    pub editor_modes: std::collections::HashMap<String, EditorMode>,
    pub editor_default_mode: EditorMode,
    /// Editor column max width in px (Settings slider, persisted).
    pub editor_width: f32,
    /// Centre content left/right margin in px (Settings slider).
    pub centre_margin: f32,
    /// Settings → Fonts role choices (persisted in ui.layout).
    pub font_choices: crate::fonts::FontChoices,
    /// Rebuild egui font definitions next frame (startup + change).
    pub fonts_dirty: bool,
    pub settings_open: bool,
    /// Part 6 manage state (sidebar rows, vault names, saved
    /// backgrounds, undo stack, Manage screen buffers).
    pub manage: crate::manage::ManageState,
    /// Section on show in Settings (§2.6). QA:
    /// SUTRA_OPEN_SETTINGS=editor|calendar|appearance|fonts|
    /// sync|updates|shortcuts (background/help still accepted) opens
    /// Settings on that section.
    pub settings_section: SettingsSection,
    /// Part B: "Check automatically" for updates, off by
    /// default, persisted in ui.layout as `updates_auto`.
    /// When on, one quiet check runs at startup.
    pub update_auto: bool,
    /// Part B update state (Settings > Updates, gear dot).
    pub update: crate::update::UpdateUi,
    /// Home quick-add to-do input (§2.4; creates due today).
    pub home_quick_task: String,
    /// Home hero image (2026-12-31 fix round): vault-relative
    /// `assets/…` path copied in by the hero picker (never
    /// overwrites, same copy path as note covers/icons),
    /// persisted in ui.layout. None = background/gradient.
    pub home_hero: Option<String>,
    pub home_hero_error: Option<String>,
    pub home_hero_qa_done: bool,
    /// Home Overdue "Show all" expanded past the 5 cap (§2.4).
    pub home_show_all_overdue: bool,
    /// Vault switcher popup (bottom of sidebar): hover opens,
    /// click pins, Esc/outside click closes (Final Phase 2).
    pub vault_popup: crate::components::HoverPopup,
    /// Recent vault roots, most recent first (persisted, max 6).
    pub recent_vaults: Vec<String>,

    // Page editor (bound to the page of the active Page tab)
    pub open_page_id: Option<String>,
    pub title_buf: String,
    pub body_buf: String,
    pub block_ids: Vec<String>,
    pub dirty: bool,
    pub last_edit: Option<Instant>,
    /// Continuous editor state (display buffer, undo,
    /// menus, folds). One surface, symbols on cursor line.
    pub cont: crate::contedit::ContState,
    /// Editor PROTOTYPE (2027-01-01): cosmic-text shaped-text
    /// widget over a built-in sample document, behind Settings >
    /// Editor or SUTRA_PROTO_EDITOR=1. Old editor stays default;
    /// the prototype never touches a user note.
    pub proto_editor: bool,
    pub proto: crate::protoedit::ProtoEditor,
    pub status: String,

    // Layout (persisted in the settings table, scope 'device')
    pub left_open: bool,
    pub right_open: bool,
    /// Middle column (overhaul Pass 1): note/object list
    /// between the sidebar and the open note. Closed by
    /// default, remembered in ui.layout (`middle_open`).
    pub middle_open: bool,
    /// Transient: an overlay middle column (narrow window)
    /// dismissed by opening a note / Esc / outside click.
    /// The saved `middle_open` choice is untouched, so
    /// widening the window brings the column back.
    pub middle_overlay_closed: bool,
    /// Middle column search/filter text (not persisted).
    pub middle_query: String,
    pub left_width: f32,
    pub right_width: f32,
    pub dark: bool,
    pub appearance: Appearance,
    /// Appearance follows the OS theme (Settings → System).
    pub follow_system: bool,
    /// Custom background (Settings → Appearance → Background),
    /// persisted per device in ui.layout, never synced.
    pub bg: crate::background::BgState,
    /// Settings → Appearance → "Hide title bar" (Ctrl+Shift+H),
    /// persisted in ui.layout. When on, the OS decorations go
    /// away and a slim drag edge at the centre top / the
    /// window edges take over moving,
    /// maximising and resizing (main.rs + centre.rs).
    pub hide_title_bar: bool,
    /// Settings → Appearance → Animations: Off / Subtle /
    /// Lively (Round 3 §3), default Lively, persisted in
    /// ui.layout as `animations_mode` (the old Phase-5 boolean
    /// migrates on→Lively, off→Off). The Windows
    /// reduced-motion setting is not readable without a new
    /// dependency (see motion.rs), so this setting is the
    /// switch.
    pub anim_mode: AnimMode,
    /// Displayed panel widths while they glide open/closed
    /// (200ms). None until the first frame snaps them to the
    /// saved state, so launch never animates.
    pub left_disp: Option<f32>,
    pub right_disp: Option<f32>,
    /// Right-stack panels animating shut: (kind, stack index).
    /// Rendered clipped until the close finishes, then dropped.
    pub panel_closing: Vec<(SidePanelKind, usize)>,
    /// QA: SUTRA_FRAME_LOG=<path> counts update() calls and
    /// writes "frames elapsed_s" once a second, for idle-CPU
    /// measurement (repaint only while something moves).
    pub frame_count: u64,
    pub frame_log_start: Option<Instant>,
    pub frame_log_written: f64,
    /// Last decorations state sent to the viewport; the update
    /// loop sends a command only when the choice changes.
    pub decorations_applied: Option<bool>,
    /// Width a panel had when its divider drag started, so a
    /// drag-to-collapse restores that width instead of saving
    /// the squeezed one. (is_right, width)
    pub panel_drag_start: Option<(bool, f32)>,
    pub layout_dirty: bool,

    // Right panel
    pub selected_bs: BsDate,
    pub right_cal: CalState,
    /// Right-panel calendar dates: 0 = BS, 1 = AD, 2 = Full (both).
    pub cal_display: u8,
    pub quick_task: String,
    /// Inline quick-add input revealed by the To Do "+" button.
    pub quick_add_open: bool,
    pub quick_add_focus: bool,
    /// Today panel quick-add (creates a to-do due today).
    pub today_task: String,
    pub today_add_open: bool,
    pub today_add_focus: bool,
    /// Right-side panel stack, top first. Icon row toggles panels
    /// onto the top; headers drag to reorder.
    pub panel_stack: Vec<SidePanelKind>,
    /// Detached floating panels with their window positions.
    pub panel_detached: Vec<(SidePanelKind, [f32; 2])>,
    /// Panels folded to their header via the chevron (Round 3
    /// §2.1), persisted in ui.layout under panels.folded.
    pub panel_folded: std::collections::HashSet<SidePanelKind>,
    // Round 6: the right calendar is always the full month
    // (no Week/Month choice to persist; an old panels.cal_month
    // value in ui.layout is simply ignored on load).


    // Centre views
    pub full_cal: CalState,
    pub task_filter: u8, // 0 = All, 1 = Active, 2 = Completed
    pub new_task: String,
    /// To Do page selection (Part C item 4, All-notes parity):
    /// keyboard-selected row + Ctrl+click multi-select set.
    pub todo_selected: Option<String>,
    pub todo_checked: std::collections::HashSet<String>,
    /// Bulk delete confirmation (id, title) list.
    pub pending_delete_todos: Vec<(String, String)>,
    pub search_query: String,
    pub search_results: Vec<(String, String, String)>,
    pub search_vault_results: Vec<(String, String)>,
    /// Ctrl+K overlay palette state.
    pub search_open: bool,
    pub search_focus: bool,
    pub search_selected: usize,
    pub search_ran_for: String,
    /// Ctrl+K search runs off-thread, debounced (Part 2):
    /// typing never blocks on reading the vault.
    pub search_seen_query: String,
    pub search_changed_at: Option<Instant>,
    pub search_gen: u64,
    pub search_pending_query: Option<String>,
    pub search_rx: Option<
        std::sync::mpsc::Receiver<(
            u64,
            String,
            Vec<(String, String, String)>,
            Vec<(String, String)>,
        )>,
    >,

    // Kanban board (cards are placements of tasks — see sutra-db boards)
    pub board_id: Option<String>,
    pub board_columns: Vec<BoardColumn>,
    pub board_cards: Vec<BoardCard>,
    pub new_card_text: std::collections::HashMap<String, String>,
    pub new_column_text: String,
    pub renaming_column: Option<(String, String)>,
    pub board_mode: u8, // 0 = Board, 1 = Schedule, 2 = List
    // Calendar workspace (calws.rs): mode 0 = Week, 1 = Month, 2 = Day.
    pub cal_mode: u8,
    pub cal_anchor: AdDate,
    pub cal_events: Vec<EventRow>,
    pub cal_events_from: String,
    pub cal_events_to: String,
    pub cal_scroll_pending: bool,
    pub cal_drag: Option<crate::calws::CalDrag>,
    /// In-flight drag of a to-do bar in the calendar all-day strip.
    pub cal_task_drag: Option<crate::calws::CalDrag>,
    /// In-flight resize of a timed event by its lower edge
    /// (Part A item 7); `acc.y` is the pointer travel.
    pub cal_resize: Option<crate::calws::CalDrag>,
    /// Open day-items popup (week all-day count chip or
    /// month "+N more", Part A items 3 and 5).
    pub cal_popup: Option<crate::calws::CalDayPopup>,
    // Event editor window state.
    pub ev_open: bool,
    pub ev_id: Option<String>,
    pub ev_title: String,
    pub ev_desc: String,
    pub ev_ad_start: String,
    pub ev_bs_start: String,
    pub ev_ad_end: String,
    pub ev_bs_end: String,
    pub ev_all_day: bool,
    pub ev_start_time: String,
    pub ev_end_time: String,
    pub ev_category: String,
    pub ev_location: String,
    pub ev_err: Option<String>,
    pub ev_delete_armed: bool,
    /// Open time-picker list in the event editor:
    /// (is_start, anchor rect of the clock button).
    pub ev_time_picker: Option<(bool, Rect)>,
    pub adding_column: bool,
    /// Part A (A3): scroll the Kanban columns to the add-column
    /// input once, when it was opened from a column title menu
    /// instead of by scrolling to the far end.
    pub adding_column_scroll: bool,
    pub adding_column_focus: bool,
    pub board_search: String,
    pub board_priority_filter: Option<String>,
    pub collapsed_columns: std::collections::HashSet<String>,
    pub creating_card: Option<String>, // column id preselected in create mode
    pub schedule_anchor: AdDate,       // first day column in Schedule (§2.3)
    /// Schedule (§2.3): completed to-dos hidden from Unscheduled
    /// unless this is on. Persisted in `ui.layout`.
    pub schedule_show_completed: bool,
    /// Schedule horizontal scroll: current offset and the
    /// column-edge target it settles on (§2.3 snap).
    pub schedule_offset: f32,
    pub schedule_offset_target: f32,
    /// Accumulated raw wheel delta toward the next one-day step.
    pub schedule_wheel_acc: f32,
    /// Last accepted wheel step (time, direction): coalesces
    /// press+release wheel pairs some platforms report.
    pub schedule_wheel_last: (f64, i32),
    // Card detail editor (open card = task id)
    pub open_card: Option<String>,
    pub card_title_buf: String,
    pub card_notes_buf: String,
    pub card_priority: String,
    pub card_start_buf: String,
    pub card_due_buf: String,
    pub card_done: bool,
    pub card_column_id: String,
    pub card_err: Option<String>,
    pub card_delete_armed: bool,
    pub card_env_done: bool,
    // To-do drawer autosave + undo (Round 3 §2.5). The saved
    // snapshot mirrors the database; edits debounce ~600ms
    // like notes, flush on close/switch/exit, and each save
    // pushes the previous snapshot for Undo.
    pub card_saved: Option<TodoSnapshot>,
    pub card_last_edit: Option<Instant>,
    /// Buffer fingerprint last frame, to spot a fresh edit and
    /// restart the debounce (typing never saves mid-word).
    pub card_prev_buffers: Option<String>,
    pub card_undo: Vec<TodoUndo>,
    /// "Saved" is claimed only after a write landed (§12.1):
    /// set on autosave, cleared on the next edit.
    pub card_just_saved: bool,
    pub card_picker: Option<DatePicker>,
    /// Undo offer after a delete (label, when it appeared);
    /// the toast expires on its own, the stack entry stays.
    pub card_undo_toast: Option<(String, Instant)>,
    /// To-do awaiting delete confirmation (id, title) — one shared
    /// confirmation for every view that deletes (Final Phase 4).
    pub pending_delete_todo: Option<(String, String)>,
    /// Kanban column awaiting the where-do-its-cards-go choice.
    pub pending_delete_column: Option<String>,

    pub pomodoro: Pomodoro,
    pub id_counter: u64,
    // Sync (Phase C/D): transport state shared with the listener and
    // session threads; the window lives in syncui.rs.
    pub sync_shared: Option<std::sync::Arc<crate::syncnet::SyncShared>>,
    pub sync_rx: Option<std::sync::mpsc::Receiver<Result<crate::syncnet::SyncOutcome, String>>>,
    pub sync_running: bool,
    pub sync_status: String,
    pub sync_open: bool,
    pub sync_addr: String,
    pub sync_code: String,
    pub sync_peers: Vec<PeerOut>,
    pub sync_conflicts: Vec<ConflictOut>,
    pub sync_seen_applied: u64,
    // Automatic background sync (coordinator in autosync.rs). The
    // status fields are a snapshot refreshed by poll_sync for the
    // sidebar label and the Sync window.
    pub autosync: Option<std::sync::Arc<crate::autosync::AutoSync>>,
    pub sync_auto_enabled: bool,
    pub sync_auto_state: crate::autosync::AutoState,
    pub sync_auto_pending: i64,
    pub sync_auto_last_ms: Option<i64>,
    pub sync_auto_error: Option<String>,
}

const LAYOUT_KEY: &str = "ui.layout";
const RECENTS_KEY: &str = "ui.recents";
const FAVORITES_KEY: &str = "ui.favorites";
const ARCHIVED_KEY: &str = "ui.archived";
const COLLAPSED_KEY: &str = "ui.tree_collapsed";
const TABS_KEY: &str = "ui.tabs";
const VAULT_PATH_KEY: &str = "vault.path";
const RECENT_VAULTS_KEY: &str = "vault.recents";

fn tab_to_string(t: &TabView) -> String {
    match t {
        TabView::Home => "home".into(),
        TabView::Tasks => "tasks".into(),
        TabView::Board => "board".into(),
        TabView::Calendar => "calendar".into(),
        TabView::AllNotes => "all-notes".into(),
        TabView::Graph => "graph".into(),
        TabView::Page(id) => format!("page:{id}"),
        TabView::Note(rel) => format!("note:{rel}"),
    }
}

fn tab_from_str(s: &str) -> Option<TabView> {
    match s {
        "home" => Some(TabView::Home),
        "tasks" => Some(TabView::Tasks),
        "board" => Some(TabView::Board),
        "calendar" => Some(TabView::Calendar),
        "all-notes" => Some(TabView::AllNotes),
        "graph" => Some(TabView::Graph),
        // "search" tabs from older builds are dropped: overlay now.
        _ => s
            .strip_prefix("note:")
            .map(|rel| TabView::Note(rel.to_string()))
            .or_else(|| s.strip_prefix("page:").map(|id| TabView::Page(id.to_string()))),
    }
}

impl SutraApp {
    /// `system_dark`: OS theme at startup (None = unknown). Fresh
    /// state follows the system, resolving to Dark when unknown;
    /// a persisted appearance choice always wins over this default.
    pub fn new(system_dark: Option<bool>) -> Self {
        let today = today_ad();
        let selected_bs = ad_to_bs(today).unwrap_or(BsDate { year: 2082, month: 1, day: 1 });
        let mut app = SutraApp {
            db: None,
            db_error: None,
            workspace_id: String::new(),
            workspace_name: "Personal".to_string(),
            pages: Vec::new(),
            tasks: Vec::new(),
            events: Vec::new(),
            tabs: vec![TabView::Home],
            active_tab: 0,
            recents: Vec::new(),
            pending_tabs: None,
            favorites: Vec::new(),
            archived: Vec::new(),
            collapsed: std::collections::HashSet::new(),
            renaming: None,
            pending_delete: None,
            vault: None,
            vault_missing: None,
            vault_tree: Vec::new(),
            vault_collapsed: std::collections::HashSet::new(),
            widgets: crate::widgets::WidgetState::default(),
            widgets_dirty: false,
            widgets_last_save: None,
            sidebar_delete_confirm: None,
            all_notes: crate::allnotes::AllNotesState::new(),
            graph: crate::graph::GraphState::default(),
            vault_rename_focus: false,
            trash_entries: Vec::new(),
            note_meta_cache: std::collections::HashMap::new(),
            note_meta_pending: std::collections::HashSet::new(),
            note_meta_rx: None,
            note_meta_tx: None,
            note_meta_wanted: std::collections::HashSet::new(),
            note_meta_checked: None,
            image_tex_cache: std::collections::HashMap::new(),
            image_tex_pending: std::collections::HashSet::new(),
            image_tex_rx: None,
            image_tex_tx: None,
            image_wanted: std::collections::HashSet::new(),
            emoji_tex_cache: std::collections::HashMap::new(),
            icon_picker: None,
            cover_picker: None,
            note_title_buf: String::new(),
            note_title_for: None,
            note_desc_buf: String::new(),
            note_desc_for: None,
            note_desc_saved: String::new(),
            note_desc_editing: false,
            note_desc_focus: false,
            cover_drag: None,
            picker_qa_done: false,
            note_header_h: 0.0,
            vault_renaming: None,
            open_note: None,
            note_mtime: None,
            note_conflict: false,
            editor_modes: std::collections::HashMap::new(),
            // QA hook: SUTRA_EDITOR_MODE=source|split|rendered.
            editor_default_mode: match std::env::var("SUTRA_EDITOR_MODE").as_deref() {
                Ok("source") => EditorMode::Source,
                Ok("split") => EditorMode::Split,
                _ => EditorMode::Rendered,
            },
            editor_width: 720.0,
            centre_margin: tokens::PAGE_MARGIN_MIN,
            font_choices: crate::fonts::FontChoices::default(),
            fonts_dirty: true,
            settings_open: std::env::var("SUTRA_OPEN_SETTINGS").is_ok(),
            manage: {
                // QA hook: SUTRA_MANAGE_TAB=0..3 opens that tab.
                let mut m = crate::manage::ManageState::default();
                if let Ok(v) = std::env::var("SUTRA_MANAGE_TAB") {
                    m.manage_tab = v.parse().unwrap_or(0);
                }
                m
            },
            settings_section: std::env::var("SUTRA_OPEN_SETTINGS")
                .ok()
                .and_then(|v| SettingsSection::from_qa(&v))
                .unwrap_or(SettingsSection::Editor),
            update_auto: false,
            update: crate::update::UpdateUi::default(),
            home_quick_task: String::new(),
            home_hero: None,
            home_hero_error: None,
            home_hero_qa_done: false,
            home_show_all_overdue: false,
            // QA hook: SUTRA_OPEN_VAULT_MENU=1 pins it open.
            vault_popup: {
                let mut popup = crate::components::HoverPopup::default();
                if std::env::var("SUTRA_OPEN_VAULT_MENU").as_deref() == Ok("1") {
                    popup.pin();
                }
                popup
            },
            recent_vaults: Vec::new(),
            open_page_id: None,
            title_buf: String::new(),
            body_buf: String::new(),
            block_ids: Vec::new(),
            dirty: false,
            last_edit: None,
            cont: crate::contedit::ContState::default(),
            // QA hook: SUTRA_PROTO_EDITOR=1 opens the prototype.
            proto_editor: std::env::var("SUTRA_PROTO_EDITOR").as_deref() == Ok("1"),
            proto: crate::protoedit::ProtoEditor::default(),
            status: String::new(),
            left_open: true,
            right_open: true,
            // QA hook: SUTRA_MIDDLE=1|0 forces the middle
            // column for screenshots (wins over saved).
            middle_open: std::env::var("SUTRA_MIDDLE").as_deref() == Ok("1"),
            middle_overlay_closed: false,
            middle_query: String::new(),
            left_width: tokens::LEFT_PANEL_DEFAULT,
            right_width: tokens::RIGHT_PANEL_DEFAULT,
            hide_title_bar: false,
            // QA hooks: SUTRA_ANIM_MODE=off|subtle|lively (or
            // legacy SUTRA_ANIMATIONS=0|1) force the setting.
            anim_mode: AnimMode::from_env().unwrap_or_default(),
            left_disp: None,
            right_disp: None,
            panel_closing: Vec::new(),
            frame_count: 0,
            frame_log_start: None,
            frame_log_written: -1.0,
            decorations_applied: None,
            panel_drag_start: None,
            dark: true,
            appearance: match std::env::var("SUTRA_THEME").as_deref() {
                Ok("dark") => Appearance::Dark,
                Ok("glass") => Appearance::Glass,
                Ok("light") => Appearance::Light,
                _ if std::env::var("SUTRA_DARK").is_ok_and(|v| v == "1") => Appearance::Dark,
                // Follow the system preference; dark when unknown.
                _ => match system_dark {
                    Some(false) => Appearance::Light,
                    _ => Appearance::Dark,
                },
            },
            follow_system: true,
            // QA hooks: SUTRA_BG_IMAGE=<path> / SUTRA_BG_COLOR=#hex
            // force a custom background; SUTRA_BG_BLUR / _DIM set
            // the sliders. They win over the saved value.
            bg: {
                let mut bg = crate::background::BgState::default();
                if let Ok(c) = std::env::var("SUTRA_BG_COLOR") {
                    if let Some(rgb) = crate::background::parse_hex(&c) {
                        bg.kind = crate::background::BgKind::Solid;
                        bg.solid = rgb;
                        bg.hex_buf = crate::background::format_hex(rgb);
                    }
                }
                if let Ok(p) = std::env::var("SUTRA_BG_IMAGE") {
                    bg.kind = crate::background::BgKind::Image;
                    bg.qa_image = Some(PathBuf::from(p));
                }
                if let Ok(v) = std::env::var("SUTRA_BG_BLUR") {
                    if let Ok(v) = v.parse::<f32>() {
                        bg.blur = v.clamp(0.0, 40.0);
                    }
                }
                if let Ok(v) = std::env::var("SUTRA_BG_DIM") {
                    if let Ok(v) = v.parse::<f32>() {
                        bg.dim = v.clamp(0.0, 90.0);
                    }
                }
                bg
            },
            layout_dirty: false,
            cal_mode: 0,
            cal_anchor: today,
            cal_events: Vec::new(),
            cal_events_from: String::new(),
            cal_events_to: String::new(),
            cal_scroll_pending: true,
            cal_drag: None,
            cal_task_drag: None,
            cal_resize: None,
            cal_popup: None,
            ev_open: false,
            ev_id: None,
            ev_title: String::new(),
            ev_desc: String::new(),
            ev_ad_start: String::new(),
            ev_bs_start: String::new(),
            ev_ad_end: String::new(),
            ev_bs_end: String::new(),
            ev_all_day: false,
            ev_start_time: String::new(),
            ev_end_time: String::new(),
            ev_category: "personal".to_string(),
            ev_location: String::new(),
            ev_err: None,
            ev_delete_armed: false,
            ev_time_picker: None,
            selected_bs,
            right_cal: CalState::current(),
            cal_display: match std::env::var("SUTRA_CAL_DISPLAY").as_deref() {
                Ok("ad") => 1,
                Ok("full") => 2,
                _ => 0,
            },
            quick_task: String::new(),
            quick_add_open: false,
            quick_add_focus: false,
            today_task: String::new(),
            today_add_open: false,
            today_add_focus: false,
            // Default stack matches the old fixed sections so the
            // first run looks familiar. QA hook:
            // SUTRA_DETACH=calendar|today|todo|timer floats that panel.
            panel_stack: vec![
                SidePanelKind::Calendar,
                SidePanelKind::Todo,
                SidePanelKind::Timer,
            ],
            panel_detached: Vec::new(),
            panel_folded: std::collections::HashSet::new(),
            full_cal: CalState::current(),
            task_filter: 0,
            new_task: String::new(),
            todo_selected: None,
            todo_checked: std::collections::HashSet::new(),
            pending_delete_todos: Vec::new(),
            // QA hook: SUTRA_OPEN_SEARCH=1, or =<query> to prefill.
            search_query: match std::env::var("SUTRA_OPEN_SEARCH") {
                Ok(v) if v != "1" => v,
                _ => String::new(),
            },
            search_results: Vec::new(),
            search_vault_results: Vec::new(),
            search_open: std::env::var("SUTRA_OPEN_SEARCH").is_ok(),
            search_focus: true,
            search_selected: 0,
            search_ran_for: String::new(),
            search_seen_query: String::new(),
            search_changed_at: None,
            search_gen: 0,
            search_pending_query: None,
            search_rx: None,
            board_id: None,
            board_columns: Vec::new(),
            board_cards: Vec::new(),
            new_card_text: std::collections::HashMap::new(),
            new_column_text: String::new(),
            renaming_column: None,
            board_mode: 0,
            adding_column: false,
            adding_column_scroll: false,
            adding_column_focus: false,
            board_search: String::new(),
            board_priority_filter: None,
            collapsed_columns: std::collections::HashSet::new(),
            creating_card: None,
            schedule_anchor: today,
            schedule_show_completed: false,
            schedule_offset: 0.0,
            schedule_offset_target: 0.0,
            schedule_wheel_acc: 0.0,
            schedule_wheel_last: (0.0, 0),
            open_card: None,
            card_title_buf: String::new(),
            card_notes_buf: String::new(),
            card_priority: "none".to_string(),
            card_start_buf: String::new(),
            card_due_buf: String::new(),
            card_done: false,
            card_column_id: String::new(),
            card_err: None,
            card_delete_armed: false,
            card_env_done: false,
            card_saved: None,
            card_last_edit: None,
            card_prev_buffers: None,
            card_undo: Vec::new(),
            card_just_saved: false,
            card_picker: None,
            card_undo_toast: None,
            pending_delete_todo: None,
            pending_delete_column: None,
            pomodoro: Pomodoro::new(),
            id_counter: 0,
            sync_shared: None,
            sync_rx: None,
            sync_running: false,
            sync_status: String::new(),
            sync_open: false,
            sync_addr: String::new(),
            sync_code: String::new(),
            sync_peers: Vec::new(),
            sync_conflicts: Vec::new(),
            sync_seen_applied: 0,
            autosync: None,
            sync_auto_enabled: true,
            sync_auto_state: crate::autosync::AutoState::Idle,
            sync_auto_pending: 0,
            sync_auto_last_ms: None,
            sync_auto_error: None,
        };
        app.dark = app.appearance.is_dark();
        app.open_db();
        // QA hooks (win over the saved layout, like SUTRA_THEME):
        // SUTRA_RIGHT_WIDTH / SUTRA_LEFT_WIDTH force a panel width
        // for reflow screenshots; SUTRA_HIDE_TITLE_BAR=1|0 forces
        // the title-bar choice.
        if let Ok(v) = std::env::var("SUTRA_RIGHT_WIDTH") {
            if let Ok(w) = v.parse::<f32>() {
                app.right_width =
                    w.clamp(tokens::RIGHT_PANEL_MIN, tokens::RIGHT_PANEL_MAX);
                app.right_open = true;
            }
        }
        if let Ok(v) = std::env::var("SUTRA_LEFT_WIDTH") {
            if let Ok(w) = v.parse::<f32>() {
                app.left_width =
                    w.clamp(tokens::LEFT_PANEL_MIN, tokens::LEFT_PANEL_MAX);
                app.left_open = true;
            }
        }
        if let Ok(v) = std::env::var("SUTRA_HIDE_TITLE_BAR") {
            app.hide_title_bar = v == "1";
        }
        // main.rs already created the window with the saved
        // decorations choice, so only a later toggle sends a
        // command (no first-frame title-bar flash either way).
        app.decorations_applied = Some(!app.hide_title_bar);
        // QA hook: SUTRA_QA_TIMER=1 starts the focus timer so
        // the running progress bar / 1s repaint can be checked.
        match std::env::var("SUTRA_QA_TIMER").as_deref() {
            Ok("1") => app.pomodoro.start(),
            // Half-elapsed, so the progress bar shows in proof shots.
            Ok("half") => app.pomodoro.qa_start_half(),
            _ => {}
        }
        // QA hook: SUTRA_DETACH=<panel id> floats that panel over the
        // centre so detached rendering can be screenshot-verified.
        if let Ok(v) = std::env::var("SUTRA_DETACH") {
            if let Some(kind) = SidePanelKind::from_id(v.trim()) {
                app.panel_stack.retain(|k| *k != kind);
                app.panel_detached.retain(|(k, _)| *k != kind);
                app.panel_detached.push((kind, [760.0, 110.0]));
            }
        }
        // QA hook: SUTRA_FOLD=calendar,todo folds those panels
        // to their headers for screenshot verification.
        if let Ok(v) = std::env::var("SUTRA_FOLD") {
            for name in v.split(',') {
                if let Some(kind) = SidePanelKind::from_id(name.trim()) {
                    app.panel_folded.insert(kind);
                }
            }
        }
        app.update_startup();
        app
    }

    fn db_path() -> PathBuf {
        let base = dirs::data_dir().unwrap_or_else(|| PathBuf::from("."));
        base.join("Sutra").join("sutra.db")
    }

    /// Peek the saved hide-title-bar choice before the window is
    /// created, so a hidden title bar starts hidden (no flash of
    /// decorations on restart). Read-only in effect: an existing
    /// database is opened and dropped; a missing one is never
    /// created here. Any failure means "show the title bar" and
    /// the real open in `open_db` reports the problem as before.
    pub fn saved_hide_title_bar() -> bool {
        if let Ok(v) = std::env::var("SUTRA_HIDE_TITLE_BAR") {
            return v == "1";
        }
        let path = Self::db_path();
        if !path.exists() {
            return false;
        }
        let Ok(db) = Db::open(&path) else { return false };
        let Ok(Some(json)) = db.get_setting(LAYOUT_KEY) else {
            return false;
        };
        serde_json::from_str::<serde_json::Value>(&json)
            .ok()
            .and_then(|v| v["hide_title_bar"].as_bool())
            .unwrap_or(false)
    }

    /// Settings toggle / Ctrl+Shift+H. The update loop turns the
    /// change into a ViewportCommand::Decorations; the choice
    /// persists in ui.layout like every other layout preference.
    pub fn set_hide_title_bar(&mut self, hide: bool) {
        if self.hide_title_bar != hide {
            self.hide_title_bar = hide;
            self.layout_dirty = true;
        }
    }

    /// The drag divider on a side panel's inner edge (Final
    /// Phase 3): 8px hit area centred on the edge, resize
    /// cursor, width clamped to the panel's range and to what
    /// keeps the centre at CENTRE_MIN, drag well below the
    /// minimum collapses to the rail (restoring the width the
    /// drag started from, so reopening looks as it did).
    /// `other_shown_width` is the opposite side's effective
    /// width (panel or rail) for the centre-minimum cap.
    /// Drawn as a foreground area so the hit strip wins over
    /// panel/centre content on both sides of the edge; callers
    /// skip it while a modal is open.
    pub fn panel_divider(&mut self, ctx: &egui::Context, right: bool, other_shown_width: f32, shown_width: f32) {
        let screen = ctx.screen_rect();
        let (min, max) = if right {
            (tokens::RIGHT_PANEL_MIN, tokens::RIGHT_PANEL_MAX)
        } else {
            (tokens::LEFT_PANEL_MIN, tokens::LEFT_PANEL_MAX)
        };
        let width = if right { self.right_width } else { self.left_width };
        // Edge follows the displayed (gliding) width, so the
        // strip never floats off the panel mid-animation.
        let edge_x = if right {
            screen.right() - shown_width
        } else {
            screen.left() + shown_width
        };
        let half = tokens::DIVIDER_HIT / 2.0;
        let rect = Rect::from_min_max(
            egui::pos2(edge_x - half, screen.top()),
            egui::pos2(edge_x + half, screen.bottom()),
        );
        let pal = self.pal();
        let id = if right { "right_divider" } else { "left_divider" };
        let mut outcome: Option<DividerOutcome> = None;
        let mut drag_started = false;
        let mut drag_stopped = false;
        egui::Area::new(egui::Id::new(id))
            .order(egui::Order::Foreground)
            .fixed_pos(rect.min)
            .show(ctx, |ui| {
                let (r, resp) =
                    ui.allocate_exact_size(rect.size(), egui::Sense::drag());
                if resp.hovered() || resp.dragged() {
                    ctx.set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                    // Resize affordance: a soft tonal wash
                    // strip + filled centre bar on hover/drag
                    // only — at rest the panels separate by
                    // their own tones, no divider line.
                    let color = if resp.dragged() {
                        pal.accent
                    } else {
                        pal.secondary
                    };
                    ui.painter().rect_filled(
                        r,
                        0.0,
                        egui::Color32::from_rgba_unmultiplied(
                            color.r(),
                            color.g(),
                            color.b(),
                            if resp.dragged() { 52 } else { 30 },
                        ),
                    );
                    crate::components::paint_bar(
                        ui.painter(),
                        Rect::from_min_size(
                            egui::pos2(r.center().x - 1.0, r.top()),
                            egui::vec2(2.0, r.height()),
                        ),
                        color,
                    );
                }
                drag_started = resp.drag_started();
                drag_stopped = resp.drag_stopped();
                if resp.dragged() {
                    if let Some(pos) = resp.interact_pointer_pos() {
                        let desired = if right {
                            screen.right() - pos.x
                        } else {
                            pos.x - screen.left()
                        };
                        // Cap by the centre minimum as well as the
                        // panel maximum: dragging wider must never
                        // squeeze the centre into auto-collapse.
                        let centre_cap =
                            screen.width() - other_shown_width - CENTRE_MIN;
                        outcome =
                            Some(divider_outcome(desired, min, max.min(centre_cap)));
                    }
                }
                resp.on_hover_text(
                    "Drag to resize panel · drag well past the edge to collapse it",
                );
            });
        if drag_started {
            self.panel_drag_start = Some((right, width));
        }
        match outcome {
            Some(DividerOutcome::Width(w)) => {
                if (w - width).abs() > 0.5 {
                    if right {
                        self.right_width = w;
                    } else {
                        self.left_width = w;
                    }
                    self.layout_dirty = true;
                }
            }
            Some(DividerOutcome::Collapse) => {
                // Restore the pre-drag width: collapsing is a
                // visibility choice, not a resize to the minimum.
                if let Some((_, start_w)) = self.panel_drag_start.take() {
                    if right {
                        self.right_width = start_w;
                    } else {
                        self.left_width = start_w;
                    }
                }
                if right {
                    self.right_open = false;
                } else {
                    self.left_open = false;
                }
                self.layout_dirty = true;
            }
            None => {}
        }
        if drag_stopped {
            self.panel_drag_start = None;
        }
    }

    /// Window edge/corner resize handles for the hidden-title-bar
    /// mode (Final Phase 3). On Windows, winit decorations-off
    /// also removes WS_SIZEBOX, so the OS gives no resize border
    /// at all — these strips send BeginResize instead. Invisible
    /// (cursor only), foreground so they win at the very edge,
    /// and skipped while maximised (nothing to resize).
    pub fn window_resize_handles(&self, ctx: &egui::Context) {
        if !self.hide_title_bar {
            return;
        }
        if ctx.input(|i| i.viewport().maximized).unwrap_or(false) {
            return;
        }
        use egui::viewport::ResizeDirection as Dir;
        let s = ctx.screen_rect();
        let e = tokens::WINDOW_RESIZE_EDGE;
        let c = tokens::WINDOW_RESIZE_CORNER;
        // (rect, direction, cursor). Edges stop short of the
        // corners; corners are added last so they win overlaps.
        let handles: [(Rect, Dir, egui::CursorIcon); 8] = [
            (
                Rect::from_min_max(
                    egui::pos2(s.left() + c, s.top()),
                    egui::pos2(s.right() - c, s.top() + e),
                ),
                Dir::North,
                egui::CursorIcon::ResizeNorth,
            ),
            (
                Rect::from_min_max(
                    egui::pos2(s.left() + c, s.bottom() - e),
                    egui::pos2(s.right() - c, s.bottom()),
                ),
                Dir::South,
                egui::CursorIcon::ResizeSouth,
            ),
            (
                Rect::from_min_max(
                    egui::pos2(s.left(), s.top() + c),
                    egui::pos2(s.left() + e, s.bottom() - c),
                ),
                Dir::West,
                egui::CursorIcon::ResizeWest,
            ),
            (
                Rect::from_min_max(
                    egui::pos2(s.right() - e, s.top() + c),
                    egui::pos2(s.right(), s.bottom() - c),
                ),
                Dir::East,
                egui::CursorIcon::ResizeEast,
            ),
            (
                Rect::from_min_size(s.min, egui::vec2(c, c)),
                Dir::NorthWest,
                egui::CursorIcon::ResizeNorthWest,
            ),
            (
                Rect::from_min_size(
                    egui::pos2(s.right() - c, s.top()),
                    egui::vec2(c, c),
                ),
                Dir::NorthEast,
                egui::CursorIcon::ResizeNorthEast,
            ),
            (
                Rect::from_min_size(
                    egui::pos2(s.left(), s.bottom() - c),
                    egui::vec2(c, c),
                ),
                Dir::SouthWest,
                egui::CursorIcon::ResizeSouthWest,
            ),
            (
                Rect::from_min_size(
                    egui::pos2(s.right() - c, s.bottom() - c),
                    egui::vec2(c, c),
                ),
                Dir::SouthEast,
                egui::CursorIcon::ResizeSouthEast,
            ),
        ];
        for (i, (rect, dir, cursor)) in handles.into_iter().enumerate() {
            egui::Area::new(egui::Id::new(("window_resize", i)))
                .order(egui::Order::Foreground)
                .fixed_pos(rect.min)
                .show(ctx, |ui| {
                    let (_, resp) =
                        ui.allocate_exact_size(rect.size(), egui::Sense::drag());
                    if resp.hovered() || resp.dragged() {
                        ctx.set_cursor_icon(cursor);
                    }
                    if resp.drag_started() {
                        ctx.send_viewport_cmd(
                            egui::ViewportCommand::BeginResize(dir),
                        );
                    }
                });
        }
    }

    fn open_db(&mut self) {
        let path = Self::db_path();
        let fresh = !path.exists();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        match Db::open(&path) {
            Ok(db) => {
                if let Err(e) = db.migrate() {
                    self.db_error = Some(format!("Database migration failed: {e}"));
                    return;
                }
                match db.get_or_create_default_workspace("Personal") {
                    Ok(ws) => {
                        self.workspace_id = ws;
                        self.db = Some(std::sync::Arc::new(db));
                        // If a previous sync brought in another device's
                        // workspace, converge on the shared one so this
                        // device opens the same body of work.
                        if let Some(db) = &self.db {
                            if let Ok(Some(canon)) = db.converge_workspaces() {
                                self.workspace_id = canon;
                            }
                        }
                        self.load_layout();
                        self.refresh_timer_presets();
                        // Part B first-start health proof: this
                        // version opened its database, so an
                        // update supervisor waiting on the
                        // marker can keep this version.
                        crate::update::mark_healthy_if_matches(
                            &Self::update_health_marker_path(),
                            crate::update::CURRENT_VERSION,
                        );
                        if fresh {
                            self.seed_welcome();
                        }
                        self.reload_pages();
                        self.reload_tasks();
                        self.reload_events();
                        self.reload_board();
                        self.restore_tabs();
                        self.setup_sync();
                    }
                    Err(e) => self.db_error = Some(format!("Workspace setup failed: {e}")),
                }
            }
            Err(e) => {
                self.db_error = Some(format!(
                    "Could not open the database at {}: {e}",
                    path.display()
                ));
            }
        }
    }

    /// Start the sync listener and prepare shared sync state. Runs once
    /// the database is open; sync stays fully optional — nothing here
    /// blocks offline use.
    fn setup_sync(&mut self) {
        let (Some(db), Some(dir)) = (self.db.clone(), Self::db_path().parent().map(|p| p.to_path_buf())) else {
            return;
        };
        let shared = crate::syncnet::shared(&dir);
        // Headless verification hooks (used by the two-process sync test):
        // expose this device's pairing code, and/or auto-sync to an
        // address, writing the outcome as JSON to a result file.
        if let Ok(path) = std::env::var("SUTRA_EXPOSE_CODE_FILE") {
            let _ = std::fs::write(&path, &shared.identity.pairing_code);
        }
        if std::env::var("SUTRA_OPEN_SYNC").is_ok() {
            self.sync_open = true;
        }
        {
            let (db2, shared2) = (db.clone(), shared.clone());
            std::thread::spawn(move || crate::syncnet::run_server(db2, shared2));
        }
        self.sync_shared = Some(shared.clone());
        // Automatic background sync: a coordinator thread that keeps
        // paired devices in sync without the user pressing anything.
        let auto_enabled = db
            .get_setting("sync.auto")
            .ok()
            .flatten()
            .map(|v| v.trim() != "false")
            .unwrap_or(true);
        self.sync_auto_enabled = auto_enabled;
        let auto = crate::autosync::AutoSync::new(auto_enabled);
        {
            let (db3, shared3, auto3) = (db.clone(), shared.clone(), auto.clone());
            std::thread::spawn(move || crate::autosync::run(db3, shared3, auto3));
        }
        self.autosync = Some(auto);
        self.refresh_sync_lists();
        // Headless content hooks for the auto-sync live test: create a
        // page/task through the real op-log path at startup.
        if let Ok(title) = std::env::var("SUTRA_MAKE_PAGE") {
            let _ = db.create_page(&self.workspace_id, None, &title);
        }
        if let Ok(title) = std::env::var("SUTRA_MAKE_TASK") {
            let _ = db.create_task(&self.workspace_id, &title);
        }
        if std::env::var("SUTRA_OPEN_EVENT").is_ok() {
            self.reload_cal_events(true);
            if let Some(ev) = self.cal_events.first().cloned() {
                self.open_event_edit(&ev);
            }
        }
        if let Ok(addr) = std::env::var("SUTRA_SYNC_TO") {
            let code = std::env::var("SUTRA_SYNC_CODE").ok().or_else(|| {
                std::env::var("SUTRA_SYNC_CODE_FILE")
                    .ok()
                    .and_then(|p| std::fs::read_to_string(p).ok())
                    .map(|s| s.trim().to_string())
            });
            let (tx, rx) = std::sync::mpsc::channel();
            self.sync_rx = Some(rx);
            self.sync_running = true;
            std::thread::spawn(move || {
                let result = crate::syncnet::sync_with_address(db, shared, &addr, code);
                if let Ok(path) = std::env::var("SUTRA_SYNC_RESULT_FILE") {
                    let text = match &result {
                        Ok(o) => serde_json::json!({
                            "status": o.status, "peer": o.peer_name,
                            "sent": o.sent, "received": o.received,
                            "conflicts": o.conflicts,
                        })
                        .to_string(),
                        Err(e) => serde_json::json!({ "error": e }).to_string(),
                    };
                    let _ = std::fs::write(&path, text);
                }
                let _ = tx.send(result);
            });
        }
    }

    /// Kick off a user-initiated sync to `self.sync_addr` on a background
    /// thread; the outcome lands via poll_sync. Never blocks the UI.
    pub fn start_sync(&mut self) {
        if self.sync_running {
            return;
        }
        let (Some(db), Some(shared)) = (self.db.clone(), self.sync_shared.clone()) else {
            return;
        };
        let addr = self.sync_addr.trim().to_string();
        if addr.is_empty() {
            self.sync_status = "Enter the other device's address first.".to_string();
            return;
        }
        let code = {
            let c = self.sync_code.trim().to_string();
            if c.is_empty() { None } else { Some(c) }
        };
        let (tx, rx) = std::sync::mpsc::channel();
        self.sync_rx = Some(rx);
        self.sync_running = true;
        self.sync_status = format!("Syncing with {addr}…");
        crate::syncnet::set_session_busy(&shared, true);
        std::thread::spawn(move || {
            let _ = tx.send(crate::syncnet::sync_with_address(db, shared, &addr, code));
        });
    }

    /// Toggle automatic background sync (persisted per device). When
    /// switched on, the coordinator is poked to sync promptly.
    pub fn set_auto_sync(&mut self, on: bool) {
        self.sync_auto_enabled = on;
        if let Some(auto) = &self.autosync {
            auto.enabled.store(on, std::sync::atomic::Ordering::SeqCst);
            if on {
                auto.poke();
            }
        }
        if let Some(db) = &self.db {
            let _ = db.set_setting("sync.auto", if on { "true" } else { "false" });
        }
    }

    /// Per-frame sync housekeeping: collect finished syncs, notice ops
    /// applied by incoming sessions, and refresh views honestly (status
    /// text only ever reflects completed work).
    pub fn poll_sync(&mut self, ctx: &egui::Context) {
        if self.sync_running || self.sync_open {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
        let mut finished: Option<Result<crate::syncnet::SyncOutcome, String>> = None;
        if let Some(rx) = &self.sync_rx {
            match rx.try_recv() {
                Ok(r) => finished = Some(r),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.sync_rx = None;
                    self.sync_running = false;
                    if let Some(shared) = &self.sync_shared {
                        crate::syncnet::set_session_busy(shared, false);
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(result) = finished {
            self.sync_rx = None;
            self.sync_running = false;
            if let Some(shared) = &self.sync_shared {
                crate::syncnet::set_session_busy(shared, false);
            }
            match result {
                Ok(o) if o.status == "needs_pairing" => {
                    self.sync_status = format!(
                        "Found {} — enter the 6-digit code shown on it, then Sync again.",
                        o.peer_name
                    );
                }
                Ok(o) => {
                    self.sync_status = format!(
                        "Synced with {} · sent {} · received {} · {} conflict{}",
                        o.peer_name,
                        o.sent,
                        o.received,
                        o.conflicts,
                        if o.conflicts == 1 { "" } else { "s" },
                    );
                    self.converge_and_reload();
                }
                Err(e) => {
                    self.sync_status = format!("Sync failed: {e}");
                }
            }
            self.refresh_sync_lists();
        }
        if let Some(shared) = &self.sync_shared {
            let n = shared.applied_count();
            if n != self.sync_seen_applied {
                self.sync_seen_applied = n;
                self.converge_and_reload();
                self.refresh_sync_lists();
            }
        }
        // Refresh the auto-sync snapshot for the sidebar and the Sync
        // window, and keep it ticking over while the app is open.
        if let Some(auto) = &self.autosync {
            if let Ok(s) = auto.status.lock() {
                self.sync_auto_state = s.state;
                self.sync_auto_pending = s.pending_total;
                self.sync_auto_last_ms = s.last_sync_ms;
                self.sync_auto_error = s.last_error.clone();
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(1000));
        }
    }

    /// After remote ops land, converge on the shared workspace (a sync
    /// may have brought in the other device's workspace) and reload all
    /// views from it, so newly arrived content is actually visible.
    fn converge_and_reload(&mut self) {
        if let Some(db) = &self.db {
            if let Ok(Some(canon)) = db.converge_workspaces() {
                self.workspace_id = canon;
            }
        }
        self.reload_pages();
        self.reload_tasks();
        self.reload_events();
        self.reload_cal_events(true);
        self.reload_board();
    }

    pub fn refresh_sync_lists(&mut self) {
        if let Some(db) = &self.db {
            self.sync_peers = db.list_peers().unwrap_or_default();
            self.sync_conflicts = db.list_conflicts().unwrap_or_default();
        }
    }

    fn seed_welcome(&self) {
        let Some(db) = &self.db else { return };
        if let Ok(page_id) = db.create_page(&self.workspace_id, None, "Welcome to LifeOS") {
            let body = "Welcome to LifeOS — your offline workspace.\n\
                        सुत्रमा स्वागत छ । यो तपाईंको अफलाइन कार्यक्षेत्र हो ।\n\
                        \n\
                        Everything you write is stored in a local SQLite database on this computer. \
                        No account, no cloud.\n\
                        Left: your navigation and notes. Centre: one view at a time. \
                        Right: today's calendar, to-dos and focus timer.";
            let blocks: Vec<BlockIn> = body
                .lines()
                .enumerate()
                .map(|(i, line)| BlockIn {
                    id: format!("welcome-{i}"),
                    block_type: "text".to_string(),
                    content_json: serde_json::json!({ "text": line }).to_string(),
                    sort_key: format!("{i:04}"),
                })
                .collect();
            let _ = db.save_page_blocks(&page_id, &blocks);
        }
    }

    // ---------- persisted layout ----------

    fn load_layout(&mut self) {
        let Some(db) = &self.db else { return };
        if let Ok(Some(json)) = db.get_setting(LAYOUT_KEY) {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&json) {
                self.left_open = v["left_open"].as_bool().unwrap_or(true);
                self.right_open = v["right_open"].as_bool().unwrap_or(true);
                if std::env::var("SUTRA_MIDDLE").is_err() {
                    // Closed by default (overhaul Pass 1).
                    self.middle_open =
                        v["middle_open"].as_bool().unwrap_or(false);
                }
                // Clamp to the Phase 3 ranges: a width saved by an
                // older build (or edited by hand) can never strand
                // a panel outside what the divider allows.
                self.left_width = (v["left_width"]
                    .as_f64()
                    .unwrap_or(tokens::LEFT_PANEL_DEFAULT as f64) as f32)
                    .clamp(tokens::LEFT_PANEL_MIN, tokens::LEFT_PANEL_MAX);
                // A saved width is respected as-is; only a
                // fresh layout (no saved value) gets the new
                // 288px default (Round 3 §2.1).
                self.right_width = (v["right_width"]
                    .as_f64()
                    .unwrap_or(tokens::RIGHT_PANEL_DEFAULT as f64) as f32)
                    .clamp(tokens::RIGHT_PANEL_MIN, tokens::RIGHT_PANEL_MAX);
                self.hide_title_bar =
                    v["hide_title_bar"].as_bool().unwrap_or(false);
                // Animations: Off/Subtle/Lively, default
                // Lively; the old boolean migrates (on→Lively,
                // off→Off). QA env hook wins.
                if AnimMode::from_env().is_none() {
                    self.anim_mode = AnimMode::migrate(
                        v["animations_mode"].as_str(),
                        v["animations"].as_bool(),
                    );
                }
                self.dark = v["dark"].as_bool().unwrap_or(false);
                // QA hook SUTRA_THEME wins over the saved value.
                if std::env::var("SUTRA_THEME").is_ok() {
                    self.follow_system = false;
                } else {
                self.appearance = match v["appearance"].as_str() {
                    Some("dark") => Appearance::Dark,
                    Some("glass") => Appearance::Glass,
                    Some("light") => Appearance::Light,
                    _ if self.dark => Appearance::Dark,
                    // No saved choice: keep the follow-system default.
                    _ => self.appearance,
                };
                // "system" (or no saved choice at all) follows the OS;
                // an explicit saved appearance wins over the system.
                self.follow_system = match v["appearance"].as_str() {
                    Some("system") => true,
                    Some(_) => false,
                    None => true,
                };
                }
                self.dark = self.appearance.is_dark();
                if let Some(m) = v["board_mode"].as_u64() {
                    self.board_mode = (m as u8).min(2);
                }
                if let Some(m) = v["cal_mode"].as_u64() {
                    self.cal_mode = (m as u8).min(2);
                }
                self.schedule_show_completed =
                    v["schedule_show_completed"].as_bool().unwrap_or(false);
                // All notes view / layout / sort choices are
                // remembered (Polish Part 5; sort since Part 2).
                // QA env hooks win over the saved choice.
                if std::env::var("SUTRA_QA_ALLNOTES_VIEW").is_err() {
                    if let Some(tab) = v["all_notes_view"]
                        .as_str()
                        .and_then(crate::allnotes::ObjectTab::from_name)
                    {
                        self.all_notes.tab = tab;
                    }
                }
                if std::env::var("SUTRA_QA_ALLNOTES_LAYOUT").is_err() {
                    if let Some(layout) = v["all_notes_layout"]
                        .as_str()
                        .and_then(crate::allnotes::NotesLayout::from_name)
                    {
                        self.all_notes.layout = layout;
                    }
                }
                if std::env::var("SUTRA_QA_ALLNOTES_SORT").is_err() {
                if let Some(col) = v["all_notes_sort"]
                    .as_str()
                    .and_then(crate::allnotes::SortCol::from_name)
                {
                    self.all_notes.sort_col = col;
                }
                if let Some(asc) = v["all_notes_sort_asc"].as_bool() {
                    self.all_notes.sort_asc = asc;
                }
                }
                // Part B: automatic update checks, off unless
                // the user turned them on.
                self.update_auto = v["updates_auto"].as_bool().unwrap_or(false);
                if let Some(w) = v["editor_width"].as_f64() {
                    self.editor_width = (w as f32).clamp(560.0, 1000.0);
                }
                // Prototype editor toggle; QA env hook wins.
                if std::env::var("SUTRA_PROTO_EDITOR").is_err() {
                    self.proto_editor =
                        v["proto_editor"].as_bool().unwrap_or(false);
                }
                if let Some(m) = v["centre_margin"].as_f64() {
                    self.centre_margin = (m as f32).clamp(0.0, 96.0);
                }
                // Default editor view for notes/pages with no
                // per-note remembered mode. Missing/invalid = the
                // Rendered default set at construction. The QA env
                // hook SUTRA_EDITOR_MODE wins over the saved value.
                if std::env::var("SUTRA_EDITOR_MODE").is_err() {
                    if let Some(mode) = v["editor_default_view"]
                        .as_str()
                        .and_then(EditorMode::from_name)
                    {
                        self.editor_default_mode = mode;
                    }
                }
                // Font role choices; missing keys keep Inter defaults.
                for (key, slot) in [
                    ("title", &mut self.font_choices.title),
                    ("paragraph", &mut self.font_choices.paragraph),
                    ("interface", &mut self.font_choices.interface),
                    ("code", &mut self.font_choices.code),
                ] {
                    if let Some(f) = v["fonts"][key].as_str() {
                        *slot = f.to_string();
                    }
                }
                self.fonts_dirty = true;
                if let Some(m) = v["cal_display"].as_u64() {
                    // QA hook SUTRA_CAL_DISPLAY wins over the saved value.
                    if std::env::var("SUTRA_CAL_DISPLAY").is_err() {
                        self.cal_display = (m as u8).min(2);
                    }
                }
                // Custom background (per device, not synced). QA
                // hooks SUTRA_BG_* win over the saved value.
                if std::env::var("SUTRA_BG_IMAGE").is_err()
                    && std::env::var("SUTRA_BG_COLOR").is_err()
                {
                    let b = &v["background"];
                    if let Some(kind) =
                        b["kind"].as_str().and_then(crate::background::BgKind::from_name)
                    {
                        self.bg.kind = kind;
                    }
                    if let Some(rgb) =
                        b["color"].as_str().and_then(crate::background::parse_hex)
                    {
                        self.bg.solid = rgb;
                        self.bg.hex_buf = crate::background::format_hex(rgb);
                    }
                    if let Some(f) = b["image"].as_str() {
                        if !f.is_empty() {
                            self.bg.image_file = Some(f.to_string());
                        }
                    }
                    if std::env::var("SUTRA_BG_BLUR").is_err() {
                        if let Some(x) = b["blur"].as_f64() {
                            self.bg.blur = (x as f32).clamp(0.0, 40.0);
                        }
                    }
                    if std::env::var("SUTRA_BG_DIM").is_err() {
                        if let Some(x) = b["dim"].as_f64() {
                            self.bg.dim = (x as f32).clamp(0.0, 90.0);
                        }
                    }
                    if self.bg.kind == crate::background::BgKind::Image {
                        match self.bg.image_path() {
                            Some(p) if p.exists() => self.bg.schedule_reprocess(),
                            _ => {
                                self.bg.message = Some(
                                    "The background image is missing. Showing the theme background instead."
                                        .to_string(),
                                );
                            }
                        }
                    }
                }
                // QA background image: schedule its processing
                // (the saved-value branch above is skipped when
                // SUTRA_BG_IMAGE is set, so nothing loaded it).
                if std::env::var("SUTRA_BG_IMAGE").is_ok() {
                    self.bg.schedule_reprocess();
                }
                // Home hero image (vault-relative assets path).
                if let Some(h) = v["home_hero"].as_str() {
                    if !h.is_empty() {
                        self.home_hero = Some(h.to_string());
                    }
                }
                // Part 6 manage state.
                {
                    let m = &v["manage"];
                    if let Some(arr) = m["nav_order"].as_array() {
                        self.manage.nav_order = arr.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect();
                    }
                    if let Some(arr) = m["nav_hidden"].as_array() {
                        self.manage.nav_hidden = arr.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect();
                    }
                    if let Some(obj) = m["nav_labels"].as_object() {
                        self.manage.nav_labels = obj.iter().filter_map(|(k, val)| val.as_str().map(|s| (k.clone(), s.to_string()))).collect();
                    }
                    if let Some(obj) = m["vault_names"].as_object() {
                        self.manage.vault_names = obj.iter().filter_map(|(k, val)| val.as_str().map(|s| (k.clone(), s.to_string()))).collect();
                    }
                    if let Some(arr) = m["saved_backgrounds"].as_array() {
                        self.manage.saved_backgrounds = arr.iter().map(|b| crate::manage::SavedBackground {
                            name: b["name"].as_str().unwrap_or("Background").to_string(),
                            kind: b["kind"].as_str().unwrap_or("theme").to_string(),
                            color: b["color"].as_str().unwrap_or("").to_string(),
                            image: b["image"].as_str().unwrap_or("").to_string(),
                        }).collect();
                    }
                }
                // Right-side panel stack + detached floating panels.
                if let Some(arr) = v["panels"]["stack"].as_array() {
                    let mut stack: Vec<SidePanelKind> = Vec::new();
                    for item in arr {
                        if let Some(kind) =
                            item.as_str().and_then(SidePanelKind::from_id)
                        {
                            if !stack.contains(&kind) {
                                stack.push(kind);
                            }
                        }
                    }
                    self.panel_stack = stack;
                }
                if let Some(arr) = v["panels"]["detached"].as_array() {
                    let mut detached: Vec<(SidePanelKind, [f32; 2])> = Vec::new();
                    for item in arr {
                        if let Some(kind) =
                            item["kind"].as_str().and_then(SidePanelKind::from_id)
                        {
                            if self.panel_stack.contains(&kind)
                                || detached.iter().any(|(k, _)| *k == kind)
                            {
                                continue;
                            }
                            let x = item["x"].as_f64().unwrap_or(760.0) as f32;
                            let y = item["y"].as_f64().unwrap_or(110.0) as f32;
                            detached.push((kind, [x, y]));
                        }
                    }
                    self.panel_detached = detached;
                }
                if let Some(arr) = v["panels"]["folded"].as_array() {
                    self.panel_folded = arr
                        .iter()
                        .filter_map(|item| {
                            item.as_str().and_then(SidePanelKind::from_id)
                        })
                        .collect();
                }
            }
        }
        if let Ok(Some(json)) = db.get_setting(RECENTS_KEY) {
            if let Ok(v) = serde_json::from_str::<Vec<String>>(&json) {
                self.recents = v;
            }
        }
        let read_list = |key: &str| -> Vec<String> {
            match db.get_setting(key) {
                Ok(Some(json)) => serde_json::from_str(&json).unwrap_or_default(),
                _ => Vec::new(),
            }
        };
        self.favorites = read_list(FAVORITES_KEY);
        self.archived = read_list(ARCHIVED_KEY);
        self.collapsed = read_list(COLLAPSED_KEY).into_iter().collect();
        self.recent_vaults = read_list(RECENT_VAULTS_KEY);
        // QA hooks (screenshots on copied/sample data only):
        // SUTRA_QA_VAULT=<path> opens that vault instead of
        // the saved one; SUTRA_QA_VIEW=<tab string> (home,
        // tasks, board, calendar, all-notes, graph,
        // note:<rel>) opens that centre view.
        let qa_vault = std::env::var("SUTRA_QA_VAULT").ok();
        if let Ok(Some(raw)) = db.get_setting(VAULT_PATH_KEY) {
            // Stored as a plain path; tolerate a JSON-quoted value too.
            let path = qa_vault
                .clone()
                .unwrap_or_else(|| raw.trim().trim_matches('"').to_string());
            if !path.is_empty() {
                let vault = crate::vault::Vault::new(PathBuf::from(&path));
                if vault.exists() {
                    self.vault_tree = vault.scan();
                    self.widgets = crate::widgets::WidgetState::load(&vault.root);
                    self.vault_collapsed = self.widgets.collapsed_folders.clone();
                    self.trash_entries = vault.trash_entries();
                    self.vault = Some(vault);
                    if !self.recent_vaults.contains(&path) {
                        self.recent_vaults.insert(0, path);
                        self.recent_vaults.truncate(6);
                    }
                } else {
                    // Missing folder: keep the setting, say so
                    // explicitly (QA F16).
                    self.vault_missing = Some(path.clone());
                    self.status = format!("Vault folder missing: {path}");
                }
            }
        }
        if self.vault.is_none() {
            if let Some(path) = &qa_vault {
                let vault = crate::vault::Vault::new(PathBuf::from(path));
                if vault.exists() {
                    self.vault_tree = vault.scan();
                    self.widgets = crate::widgets::WidgetState::load(&vault.root);
                    self.vault_collapsed = self.widgets.collapsed_folders.clone();
                    self.trash_entries = vault.trash_entries();
                    self.vault = Some(vault);
                }
            }
        }
        if let Ok(view) = std::env::var("SUTRA_QA_VIEW") {
            if let Some(view) = tab_from_str(&view) {
                self.pending_tabs = Some((vec![view], 0));
            }
        }
        if self.pending_tabs.is_none() {
        if let Ok(Some(json)) = db.get_setting(TABS_KEY) {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&json) {
                let tabs: Vec<TabView> = v["tabs"]
                    .as_array()
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|t| tab_from_str(t.as_str()?))
                            .collect()
                    })
                    .unwrap_or_default();
                let active = v["active"].as_u64().unwrap_or(0) as usize;
                if !tabs.is_empty() {
                    self.pending_tabs = Some((tabs, active));
                }
            }
        }
        }
    }

    pub fn save_layout(&mut self) {
        let Some(db) = &self.db else { return };
        let json = serde_json::json!({
            "left_open": self.left_open,
            "right_open": self.right_open,
            "middle_open": self.middle_open,
            "left_width": self.left_width,
            "right_width": self.right_width,
            "hide_title_bar": self.hide_title_bar,
            "animations_mode": self.anim_mode.name(),
            // Kept in step for older builds reading ui.layout.
            "animations": self.anim_mode.enabled(),
            "dark": self.dark,
            "appearance": if self.follow_system {
                "system"
            } else {
                match self.appearance {
                    Appearance::Light => "light",
                    Appearance::Dark => "dark",
                    Appearance::Glass => "glass",
                }
            },
            "board_mode": self.board_mode,
            "cal_mode": self.cal_mode,
            "schedule_show_completed": self.schedule_show_completed,
            "all_notes_view": self.all_notes.tab.name(),
            "all_notes_layout": self.all_notes.layout.name(),
            "all_notes_sort": self.all_notes.sort_col.name(),
            "all_notes_sort_asc": self.all_notes.sort_asc,
            "updates_auto": self.update_auto,
            "editor_width": self.editor_width,
            "centre_margin": self.centre_margin,
            "proto_editor": self.proto_editor,
            "editor_default_view": self.editor_default_mode.name(),
            "fonts": {
                "title": self.font_choices.title,
                "paragraph": self.font_choices.paragraph,
                "interface": self.font_choices.interface,
                "code": self.font_choices.code,
            },
            "cal_display": self.cal_display,
            "home_hero": self.home_hero.clone().unwrap_or_default(),
            "background": {
                "kind": self.bg.kind.name(),
                "color": crate::background::format_hex(self.bg.solid),
                "image": self.bg.image_file.clone().unwrap_or_default(),
                "blur": self.bg.blur,
                "dim": self.bg.dim,
            },
            "manage": {
                "nav_order": self.manage.nav_order,
                "nav_hidden": self.manage.nav_hidden.iter().collect::<Vec<_>>(),
                "nav_labels": self.manage.nav_labels,
                "vault_names": self.manage.vault_names,
                "saved_backgrounds": self.manage.saved_backgrounds.iter().map(|b| {
                    serde_json::json!({ "name": b.name, "kind": b.kind, "color": b.color, "image": b.image })
                }).collect::<Vec<_>>(),
            },
            "panels": {
                "stack": self.panel_stack.iter().map(|k| k.id()).collect::<Vec<_>>(),
                "detached": self.panel_detached.iter().map(|(k, pos)| {
                    serde_json::json!({ "kind": k.id(), "x": pos[0], "y": pos[1] })
                }).collect::<Vec<_>>(),
                "folded": SidePanelKind::ALL.iter()
                    .filter(|k| self.panel_folded.contains(k))
                    .map(|k| k.id()).collect::<Vec<_>>(),
            },
        })
        .to_string();
        let _ = db.set_setting(LAYOUT_KEY, &json);
        let write = |key: &str, list: &Vec<String>| {
            let s = serde_json::to_string(list).unwrap_or_else(|_| "[]".into());
            let _ = db.set_setting(key, &s);
        };
        write(RECENTS_KEY, &self.recents);
        write(FAVORITES_KEY, &self.favorites);
        write(ARCHIVED_KEY, &self.archived);
        let collapsed: Vec<String> = self.collapsed.iter().cloned().collect();
        write(COLLAPSED_KEY, &collapsed);
        let tabs_json = serde_json::json!({
            "tabs": self.tabs.iter().map(tab_to_string).collect::<Vec<_>>(),
            "active": self.active_tab,
        })
        .to_string();
        let _ = db.set_setting(TABS_KEY, &tabs_json);
        self.layout_dirty = false;
    }

    /// Apply the persisted centre view once pages are loaded.
    /// Older builds saved a whole tab set in ui.tabs; only its
    /// active entry survives (no tab strip any more), and a
    /// deleted page / missing note lands on Home.
    fn restore_tabs(&mut self) {
        let Some((tabs, active)) = self.pending_tabs.take() else {
            return;
        };
        let view = restored_view(&tabs, active, |t| match t {
            TabView::Page(id) => self.pages.iter().any(|p| &p.id == id),
            TabView::Note(rel) => self
                .vault
                .as_ref()
                .is_some_and(|v| v.note_exists(rel)),
            _ => true,
        });
        self.tabs = vec![view];
        self.active_tab = 0;
        match self.active_view() {
            TabView::Page(id) => {
                self.load_page(&id);
                self.touch_recent(&id);
            }
            TabView::Note(rel) => {
                self.load_note(&rel);
                self.touch_recent_note(&rel);
            }
            _ => {}
        }
    }

    // ---------- data reloads ----------

    pub fn reload_pages(&mut self) {
        if let Some(db) = &self.db {
            if let Ok(pages) = db.list_pages_full(&self.workspace_id) {
                self.pages = pages;
            }
        }
    }

    pub fn reload_tasks(&mut self) {
        if let Some(db) = &self.db {
            if let Ok(tasks) = db.list_tasks(&self.workspace_id) {
                self.tasks = tasks;
            }
        }
    }

    pub fn reload_events(&mut self) {
        if let Some(db) = &self.db {
            if let Ok(events) = db.list_events(&self.workspace_id) {
                self.events = events;
            }
        }
    }

    /// Load the full event rows around the calendar anchor (anchor
    /// ±45 days covers the Week, Month and Day views). Reloads when
    /// forced or when the cached range no longer covers the window.
    pub fn reload_cal_events(&mut self, force: bool) {
        let Some(db) = &self.db else { return };
        let from = crate::schedule::iso_of(crate::schedule::add_days(self.cal_anchor, -45));
        let to = crate::schedule::iso_of(crate::schedule::add_days(self.cal_anchor, 45));
        if !force
            && !self.cal_events_from.is_empty()
            && self.cal_events_from <= from
            && self.cal_events_to >= to
        {
            return;
        }
        if let Ok(rows) = db.list_events_range(&self.workspace_id, &from, &to) {
            self.cal_events = rows;
            self.cal_events_from = from;
            self.cal_events_to = to;
        }
    }

    pub fn reload_board(&mut self) {
        if let Some(db) = &self.db {
            // One dataset (Final Phase 4): repair any to-do with
            // no Kanban placement (pre-Phase-4 rows, sync arrivals)
            // before reading the board, so Kanban can never miss a
            // to-do the other views show. Cheap when nothing is
            // unplaced; writes sync ops for what it fixes.
            let _ = db.place_unplaced_tasks(&self.workspace_id);
            if let Ok(board_id) = db.get_or_create_board(&self.workspace_id) {
                self.board_id = Some(board_id.clone());
                if let Ok(cols) = db.list_board_columns(&board_id) {
                    self.board_columns = cols;
                }
                if let Ok(cards) = db.list_board_cards(&board_id) {
                    self.board_cards = cards;
                }
            }
        }
    }

    /// The current palette: appearance palette, or the measured
    /// custom-background palette when one is painting.
    pub fn pal(&self) -> Palette {
        self.bg.palette(self.appearance)
    }

    pub fn set_appearance(&mut self, appearance: Appearance) {
        self.appearance = appearance;
        self.dark = appearance.is_dark();
        self.follow_system = false;
        self.layout_dirty = true;
    }

    /// Open the card detail editor for any task — placed on the board or
    /// not (calendar and schedule tasks may have no placement yet).
    pub fn open_card_detail(&mut self, task_id: &str) {
        // Already editing this one: keep the buffers (and any
        // unsaved keystrokes) exactly as they are.
        if self.open_card.as_deref() == Some(task_id) && self.creating_card.is_none() {
            return;
        }
        // Switching to-dos flushes the drawer first (§2.5
        // autosave safety); an invalid buffer (empty title,
        // bad date) keeps the drawer on the current to-do
        // rather than silently dropping the edit.
        if !self.flush_card_drawer() {
            return;
        }
        self.creating_card = None;
        if let Some(card) = self.board_cards.iter().find(|c| c.task_id == task_id) {
            self.card_title_buf = card.title.clone();
            self.card_notes_buf = card.description.clone();
            self.card_priority = card.priority.clone();
            self.card_start_buf = card.start_date.clone().unwrap_or_default();
            self.card_due_buf = card.due_date.clone().unwrap_or_default();
            self.card_column_id = card.column_id.clone();
            self.card_done = card.status == "done";
            self.card_delete_armed = false;
            self.card_err = None;
            self.open_card = Some(task_id.to_string());
            self.card_saved = self.buffer_snapshot().ok();
            self.card_prev_buffers = Some(self.buffer_fingerprint());
            self.card_last_edit = None;
            self.card_just_saved = false;
            self.card_picker = None;
        } else if let Some(task) = self.tasks.iter().find(|t| t.id == task_id) {
            self.card_title_buf = task.title.clone();
            self.card_notes_buf = task.description.clone();
            self.card_priority = task.priority.clone();
            self.card_start_buf = task.start_date.clone().unwrap_or_default();
            self.card_due_buf = task.due_date.clone().unwrap_or_default();
            self.card_column_id = String::new();
            self.card_done = task.status == "done";
            self.card_delete_armed = false;
            self.card_err = None;
            self.open_card = Some(task_id.to_string());
            self.card_saved = self.buffer_snapshot().ok();
            self.card_prev_buffers = Some(self.buffer_fingerprint());
            self.card_last_edit = None;
            self.card_just_saved = false;
            self.card_picker = None;
        }
    }

    /// Open the detail editor in create mode for a due date
    /// (Calendar "Add to-do"): default column, date prefilled.
    pub fn open_card_create_due(&mut self, due_iso: &str) {
        if let Some(col) = self.default_todo_column_id() {
            self.open_card_create(&col);
            self.card_due_buf = due_iso.to_string();
        }
    }

    /// Open the detail editor in create mode, preselecting a column.
    pub fn open_card_create(&mut self, column_id: &str) {
        if !self.flush_card_drawer() {
            return;
        }
        self.open_card = None;
        self.creating_card = Some(column_id.to_string());
        self.card_title_buf = String::new();
        self.card_notes_buf = String::new();
        self.card_priority = "none".to_string();
        self.card_start_buf = String::new();
        self.card_due_buf = String::new();
        self.card_column_id = column_id.to_string();
        self.card_done = false;
        self.card_delete_armed = false;
        self.card_err = None;
        // Create mode autosaves once a title exists (§2.5);
        // until then there is no saved snapshot.
        self.card_saved = None;
        self.card_prev_buffers = Some(self.buffer_fingerprint());
        self.card_last_edit = None;
        self.card_just_saved = false;
        self.card_picker = None;
    }

    pub fn card_of(&self, task_id: &str) -> Option<&BoardCard> {
        self.board_cards.iter().find(|c| c.task_id == task_id)
    }

    pub fn page_title(&self, id: &str) -> String {
        self.pages
            .iter()
            .find(|p| p.id == id)
            .map(|p| if p.title.is_empty() { "Untitled".to_string() } else { p.title.clone() })
            .unwrap_or_else(|| "Page".to_string())
    }

    // ---------- centre view (no tab strip) ----------

    pub fn active_view(&self) -> TabView {
        self.tabs
            .get(self.active_tab)
            .cloned()
            .unwrap_or(TabView::Home)
    }

    /// Open a view: it replaces whatever the centre showed
    /// (there is no tab strip to keep the old one in).
    /// Re-opening the current view reloads it, as activating
    /// its tab used to.
    pub fn open_view(&mut self, view: TabView) {
        // Flush the outgoing note/page before replacing it,
        // exactly as switching tabs did (activate_tab's own
        // flush then no-ops).
        let reopening_current = self.active_view() == view;
        self.flush_note_title();
        if self.dirty {
            self.save_current();
        }
        // A title flush may have renamed the very note being
        // re-opened; follow it to its new path.
        let view = match (&view, &self.open_note) {
            (TabView::Note(rel), Some(open))
                if reopening_current && rel != open =>
            {
                TabView::Note(open.clone())
            }
            _ => view,
        };
        let entering_calendar = view == TabView::Calendar;
        self.tabs = vec![view];
        self.layout_dirty = true;
        self.activate_tab(0);
        if entering_calendar && self.cal_mode != 1 {
            // Week/Day open with the current time about one
            // third down (Part A item 4) — also when returning
            // to Calendar, not only on first open / mode switch.
            self.cal_scroll_pending = true;
        }
    }

    pub fn activate_tab(&mut self, pos: usize) {
        if pos >= self.tabs.len() {
            return;
        }
        // Leaving a page/note: persist pending edits first.
        // A typed-but-uncommitted note title renames its file
        // here too, so switching views never loses it.
        self.flush_note_title();
        if self.dirty {
            self.save_current();
        }
        self.active_tab = pos;
        match self.tabs[pos].clone() {
            TabView::Page(id) => {
                self.load_page(&id);
                self.touch_recent(&id);
            }
            TabView::Note(rel) => {
                self.load_note(&rel);
                self.touch_recent_note(&rel);
            }
            _ => {}
        }
    }

    /// Point the shared editor buffer at whatever the active tab is.
    fn sync_editor_to_active(&mut self) {
        match self.active_view() {
            TabView::Page(id) => {
                if self.open_page_id.as_deref() != Some(id.as_str()) {
                    self.load_page(&id);
                }
            }
            TabView::Note(rel) => {
                if self.open_note.as_deref() != Some(rel.as_str()) {
                    self.load_note(&rel);
                }
            }
            _ => {
                self.open_page_id = None;
                self.open_note = None;
                self.dirty = false;
            }
        }
    }

    pub fn close_tab(&mut self, pos: usize) {
        if pos >= self.tabs.len() || self.tabs[pos] == TabView::Home {
            return;
        }
        self.flush_note_title();
        match self.tabs[pos].clone() {
            TabView::Page(id) => {
                if self.open_page_id.as_deref() == Some(id.as_str()) && self.dirty {
                    self.save_current();
                }
            }
            TabView::Note(rel) => {
                if self.open_note.as_deref() == Some(rel.as_str()) && self.dirty {
                    self.save_current();
                }
            }
            _ => {}
        }
        self.tabs.remove(pos);
        self.layout_dirty = true;
        if self.tabs.is_empty() {
            // The open view went away (e.g. its page was
            // archived): land on Home, never on nothing.
            self.tabs.push(TabView::Home);
        }
        if self.active_tab >= self.tabs.len() {
            self.active_tab = self.tabs.len() - 1;
        } else if pos < self.active_tab {
            self.active_tab -= 1;
        }
        self.sync_editor_to_active();
    }

    fn touch_recent(&mut self, page_id: &str) {
        self.recents.retain(|r| r != page_id);
        self.recents.insert(0, page_id.to_string());
        self.recents.truncate(24);
        self.layout_dirty = true; // recents persist with the layout write
    }

    /// B9: recently opened vault notes, stored as `note:<rel>`
    /// in the same recents list. Old entries are bare SQLite
    /// page ids; Home filters those out, so the list becomes
    /// vault-only as notes are opened.
    fn touch_recent_note(&mut self, rel: &str) {
        let key = format!("note:{rel}");
        self.recents.retain(|r| r != &key);
        self.recents.insert(0, key);
        self.recents.truncate(24);
        self.layout_dirty = true;
    }

    // ---------- page editor ----------

    pub fn create_page_and_open(&mut self, title: &str) {
        let created = match &self.db {
            Some(db) => db.create_page(&self.workspace_id, None, title).ok(),
            None => None,
        };
        if let Some(id) = created {
            self.reload_pages();
            self.open_view(TabView::Page(id));
        }
    }

    pub fn load_page(&mut self, page_id: &str) {
        self.open_note = None;
        self.note_conflict = false;
        self.open_page_id = Some(page_id.to_string());
        self.title_buf = self
            .pages
            .iter()
            .find(|p| p.id == page_id)
            .map(|p| p.title.clone())
            .unwrap_or_default();
        self.body_buf = String::new();
        self.block_ids = Vec::new();
        if let Some(db) = &self.db {
            if let Ok(blocks) = db.get_page_blocks(page_id) {
                self.block_ids = blocks.iter().map(|b| b.id.clone()).collect();
                self.body_buf = blocks
                    .iter()
                    .map(|b| sutra_db::extract_text(&b.content_json))
                    .collect::<Vec<_>>()
                    .join("\n");
            }
        }
        self.dirty = false;
    }

    fn new_block_id(&mut self) -> String {
        self.id_counter += 1;
        format!("nb{:x}-{}", now_ms(), self.id_counter)
    }

    pub fn save_current(&mut self) {
        if self.open_note.is_some() {
            // Description buffer -> frontmatter first, so the
            // autosave that follows writes it with the body.
            self.commit_description_buffer();
            self.save_note();
            return;
        }
        let Some(page_id) = self.open_page_id.clone() else {
            return;
        };
        let stored_title = self
            .pages
            .iter()
            .find(|p| p.id == page_id)
            .map(|p| p.title.clone());
        if stored_title.as_deref() != Some(self.title_buf.as_str()) {
            let ok = match &self.db {
                Some(db) => db.update_page_title(&page_id, &self.title_buf).is_ok(),
                None => false,
            };
            if ok {
                self.reload_pages();
            }
        }
        let lines: Vec<String> = self.body_buf.split('\n').map(|s| s.to_string()).collect();
        let mut blocks = Vec::with_capacity(lines.len());
        for (i, line) in lines.iter().enumerate() {
            let id = if i < self.block_ids.len() {
                self.block_ids[i].clone()
            } else {
                self.new_block_id()
            };
            blocks.push(BlockIn {
                id,
                block_type: "text".to_string(),
                content_json: serde_json::json!({ "text": line }).to_string(),
                sort_key: format!("{i:04}"),
            });
        }
        let result = match &self.db {
            Some(db) => db.save_page_blocks(&page_id, &blocks),
            None => return,
        };
        match result {
            Ok(()) => {
                self.block_ids = blocks.iter().map(|b| b.id.clone()).collect();
                self.dirty = false;
                self.status = String::new();
            }
            Err(e) => {
                self.status = format!("Save failed: {e}");
            }
        }
    }

    // ---------- shared helpers for the panels ----------

    pub fn selected_ad_iso(&self) -> String {
        match bs_to_ad(self.selected_bs) {
            Ok(ad) => format!("{:04}-{:02}-{:02}", ad.year, ad.month, ad.day),
            Err(_) => String::new(),
        }
    }

    pub fn marked_days(&self) -> HashSet<(i32, u32, u32)> {
        let mut set = HashSet::new();
        for ev in &self.events {
            if let Some(bs) = parse_ad_iso(&ev.start_date).and_then(|ad| ad_to_bs(ad).ok()) {
                set.insert((bs.year, bs.month, bs.day));
            }
        }
        for t in &self.tasks {
            if let Some(due) = &t.due_date {
                if let Some(bs) = parse_ad_iso(due).and_then(|ad| ad_to_bs(ad).ok()) {
                    set.insert((bs.year, bs.month, bs.day));
                }
            }
        }
        set
    }

    /// Titles of events and due tasks per BS day, for calendar annotations.
    pub fn day_annotations(
        &self,
    ) -> std::collections::HashMap<(i32, u32, u32), Vec<String>> {
        let mut map: std::collections::HashMap<(i32, u32, u32), Vec<String>> =
            std::collections::HashMap::new();
        for ev in &self.events {
            if let Some(bs) = parse_ad_iso(&ev.start_date).and_then(|ad| ad_to_bs(ad).ok()) {
                map.entry((bs.year, bs.month, bs.day))
                    .or_default()
                    .push(ev.title.clone());
            }
        }
        for t in &self.tasks {
            if t.status == "done" {
                continue;
            }
            if let Some(due) = &t.due_date {
                if let Some(bs) = parse_ad_iso(due).and_then(|ad| ad_to_bs(ad).ok()) {
                    map.entry((bs.year, bs.month, bs.day))
                        .or_default()
                        .push(t.title.clone());
                }
            }
        }
        map
    }

    pub fn toggle_task(&mut self, task_id: &str, done: bool) {
        if let Some(db) = &self.db {
            if db.set_task_status(task_id, if done { "done" } else { "todo" }).is_ok() {
                // The tick also moved the Kanban card (Done /
                // previous column) in the same transaction.
                self.reload_tasks();
                self.reload_board();
            }
        }
    }

    /// The column new to-dos land in: "To Do" when it exists,
    /// otherwise the first non-Done column, otherwise the first.
    pub fn default_todo_column_id(&self) -> Option<String> {
        self.board_columns
            .iter()
            .find(|c| c.name == "To Do")
            .or_else(|| self.board_columns.iter().find(|c| c.name != "Done"))
            .or_else(|| self.board_columns.first())
            .map(|c| c.id.clone())
    }

    /// Create a to-do from any view (Schedule day, Calendar,
    /// right panel, Today, To Do list) and refresh every view's
    /// cache at once — the record is already in the Kanban's
    /// "To Do" column when this returns.
    pub fn create_todo_everywhere(&mut self, title: &str, due_date: Option<&str>) {
        if let Some(db) = &self.db {
            if db.create_todo(&self.workspace_id, title, due_date).is_ok() {
                self.reload_tasks();
                self.reload_board();
            }
        }
    }

    // ---------- Phase 3: page organisation ----------

    pub fn is_archived(&self, id: &str) -> bool {
        self.archived.iter().any(|a| a == id)
    }

    pub fn is_favorite(&self, id: &str) -> bool {
        self.favorites.iter().any(|f| f == id)
    }

    /// Visible pages in tree order: depth-first from roots, children in
    /// stored order. Archived pages are hidden (their children surface at
    /// the level above). Returns (id, depth, has_children, is_collapsed).
    pub fn tree_rows(&self) -> Vec<(String, usize, bool, bool)> {
        let visible: Vec<&PageRow> = self
            .pages
            .iter()
            .filter(|p| !self.is_archived(&p.id))
            .collect();
        let visible_ids: HashSet<&str> = visible.iter().map(|p| p.id.as_str()).collect();
        let mut children: std::collections::HashMap<Option<String>, Vec<&PageRow>> =
            std::collections::HashMap::new();
        for p in &visible {
            let parent = match &p.parent_id {
                Some(par) if visible_ids.contains(par.as_str()) => Some(par.clone()),
                _ => None,
            };
            children.entry(parent).or_default().push(p);
        }
        let mut out = Vec::new();
        fn walk(
            parent: &Option<String>,
            depth: usize,
            children: &std::collections::HashMap<Option<String>, Vec<&PageRow>>,
            collapsed: &HashSet<String>,
            out: &mut Vec<(String, usize, bool, bool)>,
        ) {
            let Some(kids) = children.get(parent) else { return };
            for kid in kids {
                let has = children.contains_key(&Some(kid.id.clone()));
                let is_collapsed = collapsed.contains(&kid.id);
                out.push((kid.id.clone(), depth, has, is_collapsed));
                if has && !is_collapsed {
                    walk(&Some(kid.id.clone()), depth + 1, children, collapsed, out);
                }
            }
        }
        walk(&None, 0, &children, &self.collapsed, &mut out);
        out
    }

    pub fn descendants(&self, id: &str) -> HashSet<String> {
        let mut out = HashSet::new();
        let mut stack = vec![id.to_string()];
        while let Some(cur) = stack.pop() {
            for p in &self.pages {
                if p.parent_id.as_deref() == Some(cur.as_str()) && out.insert(p.id.clone()) {
                    stack.push(p.id.clone());
                }
            }
        }
        out
    }

    pub fn toggle_favorite(&mut self, id: &str) {
        if self.is_favorite(id) {
            self.favorites.retain(|f| f != id);
        } else {
            self.favorites.push(id.to_string());
        }
        self.layout_dirty = true;
    }

    pub fn archive_page(&mut self, id: &str) {
        if !self.is_archived(id) {
            self.archived.push(id.to_string());
        }
        self.favorites.retain(|f| f != id);
        if let Some(pos) = self.tabs.iter().position(|t| t == &TabView::Page(id.to_string())) {
            self.close_tab(pos);
        }
        self.layout_dirty = true;
    }

    pub fn restore_page(&mut self, id: &str) {
        self.archived.retain(|a| a != id);
        self.layout_dirty = true;
    }

    pub fn create_subpage(&mut self, parent_id: &str) {
        let created = match &self.db {
            Some(db) => db.create_page(&self.workspace_id, Some(parent_id), "Untitled").ok(),
            None => None,
        };
        if let Some(id) = created {
            self.collapsed.remove(parent_id);
            self.layout_dirty = true;
            self.reload_pages();
            self.open_view(TabView::Page(id));
        }
    }

    pub fn duplicate_page(&mut self, id: &str) {
        let Some(db) = &self.db else { return };
        let Some(src) = self.pages.iter().find(|p| p.id == id).cloned() else {
            return;
        };
        let Ok(new_id) = db.create_page(
            &self.workspace_id,
            src.parent_id.as_deref(),
            &format!("{} copy", if src.title.is_empty() { "Untitled" } else { &src.title }),
        ) else {
            return;
        };
        if let Ok(blocks) = db.get_page_blocks(id) {
            let copies: Vec<BlockIn> = blocks
                .iter()
                .enumerate()
                .map(|(i, b)| BlockIn {
                    id: format!("dup{:x}-{i}", now_ms()),
                    block_type: b.block_type.clone(),
                    content_json: b.content_json.clone(),
                    sort_key: b.sort_key.clone(),
                })
                .collect();
            let _ = db.save_page_blocks(&new_id, &copies);
        }
        self.reload_pages();
        self.open_view(TabView::Page(new_id));
    }

    pub fn delete_page_now(&mut self, id: &str) {
        if self.open_page_id.as_deref() == Some(id) && self.dirty {
            self.save_current();
        }
        if let Some(db) = &self.db {
            let _ = db.delete_page(id);
        }
        if let Some(pos) = self.tabs.iter().position(|t| t == &TabView::Page(id.to_string())) {
            // Remove directly: close_tab would save first.
            self.tabs.remove(pos);
            if self.tabs.is_empty() {
                self.tabs.push(TabView::Home);
            }
            if self.active_tab >= self.tabs.len() {
                self.active_tab = self.tabs.len() - 1;
            } else if pos < self.active_tab {
                self.active_tab -= 1;
            }
            self.sync_editor_to_active();
        }
        self.favorites.retain(|f| f != id);
        self.archived.retain(|a| a != id);
        self.recents.retain(|r| r != id);
        self.collapsed.remove(id);
        self.pending_delete = None;
        self.layout_dirty = true;
        self.reload_pages();
    }

    pub fn move_page_to(&mut self, id: &str, parent: Option<String>) {
        if parent.as_deref() == Some(id) {
            return;
        }
        if let Some(db) = &self.db {
            if db.set_page_parent(id, parent.as_deref()).is_ok() {
                if let Some(par) = &parent {
                    self.collapsed.remove(par);
                }
                self.layout_dirty = true;
                self.reload_pages();
            }
        }
    }

    /// Move a page up/down among its siblings by renumbering the sibling
    /// group's sort keys in the new order (create_page leaves sort keys at
    /// the column default, so a plain swap is unreliable).
    pub fn nudge_page(&mut self, id: &str, dir: i32) {
        let Some(me) = self.pages.iter().find(|p| p.id == id).cloned() else {
            return;
        };
        let mut siblings: Vec<PageRow> = self
            .pages
            .iter()
            .filter(|p| p.parent_id == me.parent_id && !self.is_archived(&p.id))
            .cloned()
            .collect();
        let Some(pos) = siblings.iter().position(|p| p.id == id) else {
            return;
        };
        let swap = pos as i32 + dir;
        if swap < 0 || swap as usize >= siblings.len() {
            return;
        }
        siblings.swap(pos, swap as usize);
        if let Some(db) = &self.db {
            for (i, sib) in siblings.iter().enumerate() {
                let key = format!("{:04}", (i + 1) * 10);
                if sib.sort_key != key {
                    let _ = db.set_page_sort_key(&sib.id, &key);
                }
            }
        }
        self.reload_pages();
    }

    pub fn commit_rename(&mut self) {
        let Some((id, raw)) = self.renaming.take() else {
            return;
        };
        let title = raw.trim().to_string();
        if title.is_empty() {
            return;
        }
        if self.page_title(&id) == title {
            return;
        }
        if let Some(db) = &self.db {
            if db.update_page_title(&id, &title).is_ok() {
                if self.open_page_id.as_deref() == Some(id.as_str()) {
                    self.title_buf = title;
                }
                self.reload_pages();
            }
        }
    }

    // ---------- Markdown vault ----------

    pub fn rescan_vault(&mut self) {
        if let Some(vault) = &self.vault {
            self.vault_tree = vault.scan();
            self.trash_entries = vault.trash_entries();
        } else {
            self.vault_tree = Vec::new();
            self.trash_entries = Vec::new();
        }
    }

    /// Persist widget state into `.lifeos/widgets.json`.
    /// Throttled: scroll changes mark dirty every frame, the
    /// file write happens at most once a second (forced on
    /// vault switch / exit). Losing it only resets the look.
    pub fn save_widgets(&mut self, force: bool) {
        if !self.widgets_dirty && !force {
            return;
        }
        let due = force
            || self
                .widgets_last_save
                .is_none_or(|t| t.elapsed() >= std::time::Duration::from_secs(1));
        if !due {
            return;
        }
        self.widgets.collapsed_folders = self.vault_collapsed.clone();
        if let Some(vault) = &self.vault {
            let _ = self.widgets.save(&vault.root);
        }
        self.widgets_dirty = false;
        self.widgets_last_save = Some(Instant::now());
    }

    fn load_widgets_for(&mut self, root: &std::path::Path) {
        self.widgets = crate::widgets::WidgetState::load(root);
        self.vault_collapsed = self.widgets.collapsed_folders.clone();
        self.widgets_dirty = false;
        self.sidebar_delete_confirm = None;
        // Icon/cover caches are per-vault paths; a switch
        // must never paint the old vault's icons.
        self.note_meta_cache.clear();
        self.note_meta_pending.clear();
        self.note_meta_wanted.clear();
        self.image_tex_cache.clear();
        self.image_tex_pending.clear();
        self.image_wanted.clear();
        self.icon_picker = None;
        self.cover_picker = None;
        self.note_title_for = None;
        self.note_desc_for = None;
        self.cover_drag = None;
    }

    /// Rewrite every stored reference after a rename/move.
    pub(crate) fn remap_note_refs(&mut self, old: &str, new: &str) {
        let map = |s: &str| -> Option<String> {
            if s == old {
                Some(new.to_string())
            } else {
                s.strip_prefix(&format!("{old}/"))
                    .map(|rest| format!("{new}/{rest}"))
            }
        };
        for tab in self.tabs.iter_mut() {
            if let TabView::Note(r) = tab {
                if let Some(n) = map(r) {
                    *r = n;
                }
            }
        }
        if let Some(open) = &self.open_note {
            if let Some(n) = map(open) {
                self.open_note = Some(n);
            }
        }
        for r in self.recents.iter_mut() {
            if let Some(rel) = r.strip_prefix("note:") {
                if let Some(n) = map(rel) {
                    *r = format!("note:{n}");
                }
            }
        }
        self.vault_collapsed = self
            .vault_collapsed
            .iter()
            .map(|s| map(s).unwrap_or_else(|| s.clone()))
            .collect();
        self.widgets.remap_prefix(old, new);
        self.widgets_dirty = true;
        self.layout_dirty = true;
        // Step 3: metadata/image caches and header state
        // follow the rename/move.
        let meta_keys: Vec<String> = self.note_meta_cache.keys().cloned().collect();
        for k in meta_keys {
            if let Some(n) = map(&k) {
                if let Some(v) = self.note_meta_cache.remove(&k) {
                    self.note_meta_cache.insert(n, v);
                }
            }
        }
        self.note_meta_wanted = self
            .note_meta_wanted
            .iter()
            .map(|k| map(k).unwrap_or_else(|| k.clone()))
            .collect();
        let tex_keys: Vec<String> = self.image_tex_cache.keys().cloned().collect();
        for k in tex_keys {
            if let Some((rel, bucket)) = k.split_once('|') {
                if let Some(n) = map(rel) {
                    if let Some(v) = self.image_tex_cache.remove(&k) {
                        self.image_tex_cache.insert(format!("{n}|{bucket}"), v);
                    }
                }
            }
        }
        if let Some(for_rel) = &self.note_title_for {
            if let Some(n) = map(for_rel) {
                // Buffer follows only if it still shows the old
                // stem (a typed-but-uncommitted title stays).
                let old_stem = old.rsplit('/').next().unwrap_or(old).trim_end_matches(".md");
                if self.note_title_buf == old_stem {
                    self.note_title_buf = n
                        .rsplit('/')
                        .next()
                        .unwrap_or(&n)
                        .trim_end_matches(".md")
                        .to_string();
                }
                self.note_title_for = Some(n);
            }
        }
        if let Some(for_rel) = &self.note_desc_for {
            if let Some(n) = map(for_rel) {
                self.note_desc_for = Some(n);
            }
        }
        if let Some(picker) = &mut self.icon_picker {
            match &mut picker.target {
                IconTarget::Note(r) | IconTarget::Folder(r) => {
                    if let Some(n) = map(r) {
                        *r = n;
                    }
                }
            }
        }
        if let Some(picker) = &mut self.cover_picker {
            if let Some(n) = map(&picker.rel) {
                picker.rel = n;
            }
        }
    }

    /// Move to… picker / drag onto a folder chip: move the
    /// real file/folder, never overwrite. Returns the status
    /// message and the new rel path when it moved, so the
    /// All notes page can show refusals in place.
    /// Export a copy of a note as a plain .md file wherever
    /// the user chooses (Polish Part 1). The vault file is
    /// never moved or changed; unsaved edits to the open
    /// note are flushed first so the copy is current.
    pub fn export_note_copy(&mut self, rel: &str) {
        if self.open_note.as_deref() == Some(rel) && self.dirty {
            self.save_current();
        }
        let Some(vault) = &self.vault else {
            self.status = "No vault open".to_string();
            return;
        };
        let src = vault.root.join(rel);
        let bytes = match std::fs::read(&src) {
            Ok(b) => b,
            Err(e) => {
                self.status = format!("Export failed: {e}");
                return;
            }
        };
        let file_name = rel.rsplit('/').next().unwrap_or(rel).to_string();
        // QA hook: SUTRA_QA_EXPORT=<path> skips the dialog.
        let dest = match std::env::var("SUTRA_QA_EXPORT") {
            Ok(path) => Some(std::path::PathBuf::from(path)),
            Err(_) => rfd::FileDialog::new()
                .set_title("Export a copy as .md")
                .set_file_name(&file_name)
                .add_filter("Markdown", &["md"])
                .save_file(),
        };
        if let Some(dest) = dest {
            match std::fs::write(&dest, &bytes) {
                Ok(()) => {
                    self.status =
                        format!("Exported a copy to {}", dest.display());
                }
                Err(e) => self.status = format!("Export failed: {e}"),
            }
        }
    }

    pub fn vault_move(
        &mut self,
        rel: &str,
        dest_folder: &str,
    ) -> (String, Option<String>) {
        let Some(vault) = self.vault.clone() else {
            return ("No vault open.".to_string(), None);
        };
        // Persist pending edits first if the open note moves.
        if self.dirty
            && self
                .open_note
                .as_deref()
                .is_some_and(|o| o == rel || o.starts_with(&format!("{rel}/")))
        {
            self.save_current();
        }
        // Notes under the moved entry: their relative asset
        // links (icon/cover/inline images) are rewritten to
        // keep pointing at the same vault files.
        let moved_notes = self.notes_under(rel);
        match vault.move_entry(rel, dest_folder) {
            Ok(new_rel) => {
                if new_rel != rel {
                    self.remap_note_refs(rel, &new_rel);
                    self.rewrite_asset_links(rel, &new_rel, &moved_notes);
                    self.status = format!("Moved to {new_rel}");
                    self.rescan_vault();
                    // [[wikilinks]] follow the move (path forms
                    // for a note, prefix forms for a folder).
                    let stem = rel
                        .rsplit('/')
                        .next()
                        .unwrap_or(rel)
                        .trim_end_matches(".md")
                        .to_string();
                    if vault.abs_path(&new_rel).is_file() {
                        self.rewrite_wikilinks_in_vault(
                            &stem,
                            &stem,
                            rel.trim_end_matches(".md"),
                            new_rel.trim_end_matches(".md"),
                            false,
                        );
                    } else {
                        self.rewrite_wikilinks_in_vault("", "", rel, &new_rel, true);
                    }
                    if self.dirty {
                        self.save_current();
                    }
                }
                self.rescan_vault();
                let moved = if new_rel != rel {
                    Some(new_rel)
                } else {
                    None
                };
                (self.status.clone(), moved)
            }
            Err(msg) => {
                self.status = msg.clone();
                (msg, None)
            }
        }
    }

    pub fn toggle_pin_note(&mut self, rel: &str) {
        let pinned = self.widgets.toggle_pin(rel);
        self.widgets_dirty = true;
        self.status = if pinned {
            format!("Pinned {}", rel.rsplit('/').next().unwrap_or(rel))
        } else {
            format!("Unpinned {}", rel.rsplit('/').next().unwrap_or(rel))
        };
    }

    /// Restore from Trash into a folder ("" = root).
    /// Returns the status message for in-place display.
    pub fn vault_restore_trash(&mut self, name: &str, dest_folder: &str) -> String {
        let Some(vault) = self.vault.clone() else {
            return "No vault open.".to_string();
        };
        match vault.restore_trash(name, dest_folder) {
            Ok(rel) => {
                self.rescan_vault();
                self.status = format!("Restored {rel}");
            }
            Err(msg) => self.status = msg,
        }
        self.status.clone()
    }

    fn set_vault(&mut self, root: PathBuf) {
        let changed = self
            .vault
            .as_ref()
            .is_some_and(|v| v.root != root);
        if changed {
            // Persist pending note edits into the old vault first,
            // then close its note view if it is open.
            if self.dirty && self.open_note.is_some() {
                self.save_current();
            }
            self.save_widgets(true);
            self.tabs.retain(|t| !matches!(t, TabView::Note(_)));
            if self.tabs.is_empty() {
                self.tabs.push(TabView::Home);
            }
            if self.active_tab >= self.tabs.len() {
                self.active_tab = self.tabs.len() - 1;
            }
            self.layout_dirty = true;
        }
        if let Some(db) = &self.db {
            let _ = db.set_setting(VAULT_PATH_KEY, &root.display().to_string());
        }
        let root_str = root.display().to_string();
        self.recent_vaults.retain(|p| p != &root_str);
        self.recent_vaults.insert(0, root_str);
        self.recent_vaults.truncate(6);
        if let Some(db) = &self.db {
            let json = serde_json::to_string(&self.recent_vaults)
                .unwrap_or_else(|_| "[]".into());
            let _ = db.set_setting(RECENT_VAULTS_KEY, &json);
        }
        self.vault_missing = None;
        self.load_widgets_for(&root);
        self.vault = Some(crate::vault::Vault::new(root));
        self.rescan_vault();
        if changed {
            self.sync_editor_to_active();
        }
    }

    /// Switch to a recent vault from the bottom-left switcher.
    pub fn switch_vault(&mut self, root: &str) {
        let path = PathBuf::from(root);
        if self.vault.as_ref().is_some_and(|v| v.root == path) {
            return;
        }
        if !path.is_dir() {
            self.vault_missing = Some(root.to_string());
            self.status = format!("Vault folder missing: {root}");
            return;
        }
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| root.to_string());
        self.set_vault(path);
        self.status = format!("Vault: {name}");
    }

    // ---------- search overlay (Ctrl+K) ----------

    pub fn open_search(&mut self) {
        self.search_open = true;
        self.search_focus = true;
        self.search_selected = 0;
    }

    /// Ctrl+K search, off-thread and debounced (Part 2):
    /// typing never blocks on reading the vault or the
    /// database; stale generations are dropped on arrival.
    fn poll_palette_search(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.search_rx {
            while let Ok((gen, q, db_hits, vault_hits)) = rx.try_recv() {
                if gen == self.search_gen {
                    self.search_results = db_hits;
                    self.search_vault_results = vault_hits;
                    self.search_ran_for = q;
                    self.search_pending_query = None;
                    self.search_selected = 0;
                }
            }
        }
        let query = self.search_query.trim().to_string();
        if query != self.search_seen_query {
            self.search_seen_query = query.clone();
            self.search_changed_at = Some(Instant::now());
        }
        if query.is_empty() {
            if !self.search_results.is_empty()
                || !self.search_vault_results.is_empty()
                || self.search_pending_query.is_some()
            {
                self.search_results = Vec::new();
                self.search_vault_results = Vec::new();
                self.search_pending_query = None;
                self.search_gen += 1;
                self.search_ran_for = String::new();
            }
            return;
        }
        if query == self.search_ran_for
            || self.search_pending_query.as_deref() == Some(query.as_str())
        {
            if self.search_pending_query.is_some() {
                ctx.request_repaint_after(std::time::Duration::from_millis(50));
            }
            return;
        }
        let due = self
            .search_changed_at
            .is_some_and(|t| t.elapsed() >= std::time::Duration::from_millis(120));
        if !due {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
            return;
        }
        self.search_changed_at = None;
        self.search_gen += 1;
        let gen = self.search_gen;
        self.search_pending_query = Some(query.clone());
        let (tx, rx) = std::sync::mpsc::channel();
        self.search_rx = Some(rx);
        let db = self.db.clone();
        let vault = self.vault.clone();
        std::thread::spawn(move || {
            let db_hits = db
                .as_ref()
                .and_then(|db| db.search(&query).ok())
                .unwrap_or_default();
            let vault_hits = vault
                .as_ref()
                .map(|v| v.search(&query))
                .unwrap_or_default();
            let _ = tx.send((gen, query, db_hits, vault_hits));
        });
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
    }

    /// Native folder picker (rfd). Blocking modal; user-initiated only.
    pub fn open_vault_picker(&mut self) {
        let start = self
            .vault
            .as_ref()
            .map(|v| v.root.clone())
            .or_else(dirs::document_dir)
            .or_else(dirs::home_dir);
        let mut dialog = rfd::FileDialog::new().set_title("Open vault folder");
        if let Some(dir) = start {
            dialog = dialog.set_directory(dir);
        }
        if let Some(path) = dialog.pick_folder() {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            self.set_vault(path);
            self.status = format!("Vault open: {name}");
        }
    }

    /// Create (or open) ~/Documents/LifeOS Vault with the Career OS seed.
    /// Seeding never overwrites existing files.
    pub fn create_career_os_vault(&mut self) {
        let base = dirs::document_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("."));
        let root = base.join("LifeOS Vault");
        let vault = crate::vault::Vault::new(root.clone());
        match std::fs::create_dir_all(&root).and_then(|_| vault.seed_career_os()) {
            Ok(()) => {
                self.set_vault(root);
                self.status = "Career OS vault ready".to_string();
                self.open_view(TabView::Note("00-Map/Career-Map.md".to_string()));
            }
            Err(e) => {
                self.status = format!("Could not create the vault: {e}");
            }
        }
    }

    pub fn vault_new_note(&mut self, folder_rel: &str) {
        let Some(vault) = self.vault.clone() else { return };
        match vault.create_note(folder_rel, "Untitled") {
            Ok(rel) => {
                self.vault_collapsed.remove(folder_rel);
                self.rescan_vault();
                self.open_view(TabView::Note(rel.clone()));
                let stem = rel
                    .rsplit('/')
                    .next()
                    .unwrap_or(&rel)
                    .trim_end_matches(".md")
                    .to_string();
                self.vault_renaming = Some((rel, stem));
            }
            Err(e) => self.status = format!("Could not create note: {e}"),
        }
    }

    pub fn vault_new_folder(&mut self, parent_rel: &str) {
        let Some(vault) = self.vault.clone() else { return };
        match vault.create_folder(parent_rel, "New folder") {
            Ok(rel) => {
                self.vault_collapsed.remove(parent_rel);
                self.rescan_vault();
                let name = rel.rsplit('/').next().unwrap_or(&rel).to_string();
                self.vault_renaming = Some((rel, name));
            }
            Err(e) => self.status = format!("Could not create folder: {e}"),
        }
    }

    pub fn vault_import_pages(&mut self) {
        let (Some(vault), Some(db)) = (self.vault.clone(), self.db.clone()) else {
            return;
        };
        match vault.import_pages(&db, &self.workspace_id) {
            Ok(n) => {
                self.rescan_vault();
                self.status = format!("Imported {n} page(s) into the vault");
            }
            Err(e) => self.status = format!("Import failed: {e}"),
        }
    }

    /// Commit an inline sidebar rename; the open view and
    /// editor follow. Refusals land in the status line.
    pub fn vault_commit_rename(&mut self) {
        let Some((rel, raw)) = self.vault_renaming.take() else {
            return;
        };
        if let Err(msg) = self.vault_rename_entry(&rel, &raw) {
            self.status = msg;
        }
    }

    /// Rename a note or folder in place (sidebar inline,
    /// All notes dialog). A name that already exists here is
    /// refused, never silently suffixed or overwritten.
    /// Returns the new rel path.
    pub fn vault_rename_entry(
        &mut self,
        rel: &str,
        raw: &str,
    ) -> Result<String, String> {
        let new_name =
            crate::vault::sanitize_filename(raw.trim().trim_end_matches(".md"));
        if raw.trim().is_empty() {
            return Err("Give it a name.".to_string());
        }
        let vault = self.vault.clone().ok_or("No vault open.")?;
        let parent = rel.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
        let is_note = vault.abs_path(rel).is_file();
        let target = if parent.is_empty() {
            format!("{new_name}{}", if is_note { ".md" } else { "" })
        } else {
            format!("{parent}/{new_name}{}", if is_note { ".md" } else { "" })
        };
        if target != rel && vault.entry_exists(&target) {
            return Err(format!(
                "\"{new_name}\" already exists here. Nothing was overwritten."
            ));
        }
        let moved_notes = self.notes_under(rel);
        let old_stem = rel
            .rsplit('/')
            .next()
            .unwrap_or(rel)
            .trim_end_matches(".md")
            .to_string();
        match vault.rename(rel, &new_name) {
            Ok(new_rel) => {
                if new_rel != rel {
                    self.remap_note_refs(rel, &new_rel);
                    self.rewrite_asset_links(rel, &new_rel, &moved_notes);
                    // Keep a matching leading H1 in step with
                    // the new file name (never two titles,
                    // never a stale one).
                    if self.open_note.as_deref() == Some(new_rel.as_str()) {
                        if let Some(text) = crate::note_meta::replace_leading_h1(
                            &self.body_buf,
                            &old_stem,
                            &new_name,
                        ) {
                            self.body_buf = text;
                            self.dirty = true;
                            self.last_edit = Some(Instant::now());
                            self.save_current();
                        }
                    }
                    self.rescan_vault();
                    // [[wikilinks]] follow the rename/move.
                    if is_note {
                        self.rewrite_wikilinks_in_vault(
                            &old_stem,
                            &new_name,
                            rel.trim_end_matches(".md"),
                            new_rel.trim_end_matches(".md"),
                            false,
                        );
                    } else {
                        self.rewrite_wikilinks_in_vault("", "", rel, &new_rel, true);
                    }
                    if self.dirty {
                        self.save_current();
                    }
                }
                self.rescan_vault();
                Ok(new_rel)
            }
            Err(e) => Err(format!("Rename failed: {e}")),
        }
    }

    /// Delete = move into vault/.trash (recoverable). Closes
    /// the note view if open. Returns the status message.
    pub fn vault_delete(&mut self, rel: &str) -> String {
        let Some(vault) = self.vault.clone() else {
            return "No vault open.".to_string();
        };
        // Persist pending edits first so the trashed copy is current.
        if self.dirty
            && self
                .open_note
                .as_deref()
                .is_some_and(|o| o == rel || o.starts_with(&format!("{rel}/")))
        {
            self.save_current();
        }
        match vault.delete_to_trash(rel) {
            Ok(()) => {
                self.tabs.retain(|t| match t {
                    TabView::Note(r) => r != rel && !r.starts_with(&format!("{rel}/")),
                    _ => true,
                });
                if self.tabs.is_empty() {
                    self.tabs.push(TabView::Home);
                }
                if self.active_tab >= self.tabs.len() {
                    self.active_tab = self.tabs.len() - 1;
                }
                self.layout_dirty = true;
                self.widgets.forget_prefix(rel);
                self.widgets_dirty = true;
                let under = |s: &str| {
                    s == rel || s.starts_with(&format!("{rel}/"))
                };
                self.note_meta_cache.retain(|k, _| !under(k));
                self.note_meta_wanted.retain(|k| !under(k));
                self.image_tex_cache.retain(|k, _| {
                    k.split_once('|').is_none_or(|(r, _)| !under(r))
                });
                if self
                    .icon_picker
                    .as_ref()
                    .is_some_and(|p| match &p.target {
                        IconTarget::Note(r) | IconTarget::Folder(r) => under(r),
                    })
                {
                    self.icon_picker = None;
                }
                if self
                    .cover_picker
                    .as_ref()
                    .is_some_and(|p| under(&p.rel))
                {
                    self.cover_picker = None;
                }
                self.rescan_vault();
                self.sync_editor_to_active();
                self.status = format!(
                    "\u{201c}{}\u{201d} moved to Trash.",
                    rel.rsplit('/').next().unwrap_or(rel).trim_end_matches(".md")
                );
            }
            Err(e) => self.status = format!("Delete failed: {e}"),
        }
        self.status.clone()
    }

    // ---------- editor mode + daily note ----------

    pub fn editor_mode(&self, key: &str) -> EditorMode {
        self.editor_modes
            .get(key)
            .copied()
            .unwrap_or(self.editor_default_mode)
    }

    pub fn set_editor_mode(&mut self, key: &str, mode: EditorMode) {
        self.editor_modes.insert(key.to_string(), mode);
    }

    /// Ctrl+E: cycle Source → Split → Rendered for the active note/page.
    pub fn toggle_editor_mode(&mut self) {
        let key = match self.active_view() {
            TabView::Note(rel) => format!("note:{rel}"),
            TabView::Page(id) => format!("page:{id}"),
            _ => return,
        };
        let now = self.editor_mode(&key);
        self.set_editor_mode(&key, now.next());
    }

    /// Ctrl+N / + icon: new note in the folder of the currently open
    /// note (vault root when no note is open), or a new page when no
    /// vault is open. Opens with inline rename, as before.
    pub fn new_note(&mut self) {
        if self.vault.is_some() {
            let folder = match self.active_view() {
                TabView::Note(rel) => rel
                    .rsplit_once('/')
                    .map(|(dir, _)| dir.to_string())
                    .unwrap_or_default(),
                _ => String::new(),
            };
            self.vault_new_note(&folder);
        } else {
            self.create_page_and_open("Untitled");
        }
    }

    /// The status dot by the vault name: green = saved/synced,
    /// orange = unsynced or pending changes, red = not connected /
    /// error. Detailed text lives in Settings → Sync; the tooltip
    /// carries the one-line reason.
    pub fn status_dot(&self) -> (StatusShape, egui::Color32, String) {
        const GREEN: egui::Color32 = egui::Color32::from_rgb(0x6F, 0xB5, 0x7A);
        const ORANGE: egui::Color32 = egui::Color32::from_rgb(0xE0, 0x8A, 0x3C);
        const RED: egui::Color32 = egui::Color32::from_rgb(0xD6, 0x45, 0x3A);
        if self.db_error.is_some() {
            return (StatusShape::Error, RED, "Database error — see Settings".to_string());
        }
        if let Some(path) = &self.vault_missing {
            return (StatusShape::Error, RED,
                format!("Vault folder missing: {path} — open or create a vault below"),
            );
        }
        if self.note_conflict {
            return (StatusShape::Error, RED,
                "Note changed on disk — reload to see the other version".to_string(),
            );
        }
        if self.status.starts_with("Save failed")
            || self.status.starts_with("Could not")
            || self.status.contains("failed")
        {
            return (StatusShape::Error, RED, self.status.clone());
        }
        if !self.sync_conflicts.is_empty() {
            return (StatusShape::Pending, ORANGE,
                format!(
                    "{} sync conflict(s) to resolve — Settings → Sync",
                    self.sync_conflicts.len()
                ),
            );
        }
        if self.dirty {
            return (StatusShape::Pending, ORANGE, "Unsaved changes".to_string());
        }
        let has_peer = self.sync_peers.iter().any(|p| !p.revoked);
        if has_peer
            && self.sync_auto_state == crate::autosync::AutoState::PeerDown
        {
            return (StatusShape::Error, RED,
                "Not connected — paired device unreachable; changes are saved here"
                    .to_string(),
            );
        }
        if self.sync_auto_pending > 0 {
            return (StatusShape::Pending, ORANGE,
                format!("{} change(s) waiting to sync", self.sync_auto_pending),
            );
        }
        if self.sync_auto_state == crate::autosync::AutoState::Syncing
            || self.sync_running
        {
            return (StatusShape::Pending, ORANGE, "Syncing…".to_string());
        }
        (StatusShape::Ok, GREEN, "Saved · synced".to_string())
    }

    pub fn today_rel(&self) -> String {
        let today = today_ad();
        format!(
            "Daily/{:04}-{:02}-{:02}.md",
            today.year, today.month, today.day
        )
    }

    /// Capacities-style front door: open (creating if needed) today's
    /// daily note in the vault; without a vault, go Home.
    pub fn open_today(&mut self) {
        let Some(vault) = self.vault.clone() else {
            self.open_view(TabView::Home);
            return;
        };
        let rel = self.today_rel();
        if !vault.note_exists(&rel) {
            let today = today_ad();
            let bs = ad_to_bs(today).map(format_bs_en).unwrap_or_default();
            let seed = format!(
                "# {bs} · {:04}-{:02}-{:02}\n\n",
                today.year, today.month, today.day
            );
            if let Err(e) = vault.write_note_atomic(&rel, &seed) {
                self.status = format!("Could not create today's note: {e}");
                return;
            }
            self.rescan_vault();
        }
        self.open_view(TabView::Note(rel));
    }

    /// Home widget placeholder action (overhaul Pass 1):
    /// create (or open) a real named object, e.g. "Habit
    /// Tracker" tagged `habit`. Never overwrites: an
    /// existing file just opens.
    pub fn create_named_object(&mut self, title: &str, tag: &str) {
        let Some(vault) = self.vault.clone() else {
            self.new_note();
            return;
        };
        let rel = format!("{title}.md");
        if !vault.note_exists(&rel) {
            let seed = format!(
                "---\ntags: [{tag}]\n---\n# {title}\n\n"
            );
            if let Err(e) = vault.write_note_atomic(&rel, &seed) {
                self.status = format!("Could not create {title}: {e}");
                return;
            }
            self.rescan_vault();
            self.all_notes.index_stale = true;
        }
        self.open_view(TabView::Note(rel));
    }

    pub fn load_note(&mut self, rel_path: &str) {
        self.open_page_id = None;
        self.open_note = Some(rel_path.to_string());
        self.note_conflict = false;
        self.note_title_buf = rel_path
            .rsplit('/')
            .next()
            .unwrap_or(rel_path)
            .trim_end_matches(".md")
            .to_string();
        self.note_title_for = Some(rel_path.to_string());
        self.note_desc_buf = String::new();
        self.note_desc_saved = String::new();
        self.note_desc_for = Some(rel_path.to_string());
        self.note_desc_editing = false;
        self.body_buf = String::new();
        self.note_mtime = None;
        if let Some(vault) = &self.vault {
            match vault.read_note(rel_path) {
                Ok((text, mtime)) => {
                    let meta = crate::note_meta::parse_meta(&text);
                    self.note_desc_buf = meta.description.clone().unwrap_or_default();
                    self.note_desc_saved = self.note_desc_buf.clone();
                    self.body_buf = text;
                    self.note_mtime = mtime;
                    self.status = String::new();
                }
                Err(e) => {
                    self.status = format!("Could not open note: {e}");
                }
            }
        }
        self.dirty = false;
    }

    /// Autosave a note — but never over an external edit: if the file
    /// changed on disk since load, stop and ask for a reload instead.
    pub fn save_note(&mut self) {
        let (Some(rel), Some(vault)) = (self.open_note.clone(), self.vault.clone()) else {
            return;
        };
        let disk_mtime = vault.note_mtime(&rel);
        if disk_mtime.is_some() && disk_mtime != self.note_mtime {
            self.note_conflict = true;
            self.status =
                "Changed on disk — reload to see the other version".to_string();
            return;
        }
        match vault.write_note_atomic(&rel, &self.body_buf) {
            Ok(()) => {
                // Detailed preview of this note is now stale.
                // Sidebar/tab icon follows the saved metadata
                // at once (no flicker through the fallback).
                let stamp = crate::note_meta::file_stamp(&vault.abs_path(&rel));
                self.note_meta_cache.insert(
                    rel.clone(),
                    MetaCacheEntry {
                        stamp,
                        meta: crate::note_meta::parse_meta(&self.body_buf),
                    },
                );
                self.note_mtime = vault.note_mtime(&rel);
                self.note_conflict = false;
                self.dirty = false;
                self.status = String::new();
            }
            Err(e) => {
                self.status = format!("Save failed: {e}");
            }
        }
    }
}

pub fn parse_ad_iso(s: &str) -> Option<AdDate> {
    let p: Vec<i32> = s.split('-').map(|x| x.parse().unwrap_or(0)).collect();
    if p.len() == 3 && p[0] > 0 {
        Some(AdDate { year: p[0], month: p[1] as u32, day: p[2] as u32 })
    } else {
        None
    }
}

pub fn ad_iso(ad: AdDate) -> String {
    format!("{:04}-{:02}-{:02}", ad.year, ad.month, ad.day)
}

// ---------------------------------------------------------------------------
// Settings modal + Ctrl+K palette (moved from centre.rs in round 12
// chunk 3; centre keeps only the tabbed workspace).
// ---------------------------------------------------------------------------

/// 50% black scrim behind a modal/palette (skill §7 level 3).
/// Non-interactive: outside-press handling stays with the caller.
fn scrim(ctx: &egui::Context, id: &str, alpha: u8) {
    // Painted directly on the Middle layer: an Area's clip
    // rect stops at the centre panel, leaving the right
    // column undimmed (§2.6 wants the whole app dimmed).
    // The modal itself must use Order::Foreground (like
    // search): a Middle window paints UNDER this scrim,
    // which was the real "Settings too dark" bug (Round 6)
    // — the 50% black dimmed the modal along with the app.
    let screen = ctx.screen_rect();
    ctx.layer_painter(egui::LayerId::new(
        egui::Order::Middle,
        egui::Id::new(id),
    ))
    .rect_filled(screen, 0.0, egui::Color32::from_black_alpha(alpha));
}

/// Helper text under a control: text-2 on raised (skill §6),
/// never muted there.
fn settings_helper(ui: &mut egui::Ui, pal: &Palette, text: &str) {
    ui.add_space(tokens::S1);
    ui.label(
        RichText::new(text)
            .size(tokens::TYPE_CAPTION.size)
            .color(pal.secondary),
    );
}

/// Settings slider row: label + px value + custom-painted track
/// (egui's track matches the window fill in this palette and
/// disappears). Returns the new value while dragging/clicking.
fn settings_slider(
    ui: &mut egui::Ui,
    pal: &Palette,
    label: &str,
    value: f32,
    min: f32,
    max: f32,
    step: f32,
    unit: &str,
) -> Option<f32> {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(label)
                .size(tokens::TYPE_UI.size)
                .color(pal.text),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(format!("{} {}", value.round() as i32, unit))
                    .size(tokens::TYPE_CAPTION.size)
                    .color(pal.secondary),
            );
        });
    });
    let (track, resp) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), tokens::S6),
        Sense::click_and_drag(),
    );
    let frac = ((value - min) / (max - min)).clamp(0.0, 1.0);
    let rail = Rect::from_min_size(
        egui::pos2(track.left() + tokens::S2, track.center().y - 2.0),
        egui::vec2(track.width() - tokens::S4, tokens::S1),
    );
    ui.painter().rect_filled(rail, 2.0, pal.accent_bg);
    let filled = Rect::from_min_size(rail.min, egui::vec2(rail.width() * frac, rail.height()));
    ui.painter().rect_filled(filled, 2.0, pal.accent);
    let knob = egui::pos2(rail.left() + rail.width() * frac, track.center().y);
    if resp.has_focus() || resp.dragged() {
        // Focus/drag glow halo behind the knob (no ring).
        ui.painter().circle_filled(
            knob,
            tokens::S2 + 5.0,
            egui::Color32::from_rgba_unmultiplied(
                pal.accent.r(),
                pal.accent.g(),
                pal.accent.b(),
                52,
            ),
        );
    }
    // Knob separates by tone + soft shadow, no outline.
    ui.painter().circle_filled(
        knob + egui::vec2(0.0, 1.0),
        tokens::S2,
        egui::Color32::from_black_alpha(80),
    );
    ui.painter().circle_filled(knob, tokens::S2, pal.primary);
    if resp.dragged() || resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let f = ((pos.x - rail.left()) / rail.width()).clamp(0.0, 1.0);
            let v = ((min + f * (max - min)) / step).round() * step;
            if (v - value).abs() > f32::EPSILON {
                return Some(v.clamp(min, max));
            }
        }
    }
    None
}

impl SutraApp {
    /// Settings window (Round 3 §2.6): 720x560, section list
    /// on the left (Editor / Calendar / Appearance / Fonts /
    /// Sync / Shortcuts), one section at a time in the right
    /// pane — no single long scroll; a tall section scrolls
    /// within its pane only. 24px padding, app dimmed behind,
    /// Esc / outside click closes.
    pub fn settings_window(&mut self, ctx: &egui::Context) {
        if !self.settings_open {
            return;
        }
        // Esc backs out one level: a Sync window or palette above
        // Settings keeps its own Esc.
        if !self.sync_open
            && !self.search_open
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            self.settings_open = false;
            return;
        }
        // Polish Part 3: Settings follows the chosen
        // background (frosted crop or tinted surface via
        // popup_frame, which also derives the inner control
        // steps and measured text roles). The old flat-grey
        // MODAL* surface steps are gone. 720x560 and the
        // section list are unchanged.
        let pal = self.pal();
        // Fade and small rise (150ms); scrim fades with it.
        let (fade, rise) = crate::motion::popup_t(ctx, egui::Id::new("settings_window"));
        scrim(ctx, "settings_scrim", (128.0 * fade) as u8);
        let screen = ctx.screen_rect();
        let width = tokens::SETTINGS_W.min(screen.width() - tokens::S8);
        let height = tokens::SETTINGS_H.min(screen.height() - tokens::S8);
        let mut close = false;
        let resp = egui::Window::new("Settings")
            .order(egui::Order::Foreground)
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .fixed_pos(egui::pos2(
                screen.center().x - width / 2.0,
                screen.center().y - height / 2.0 + rise,
            ))
            .frame(egui::Frame::none())
            .show(ctx, |ui| {
                ui.set_opacity(fade);
                crate::popup::popup_frame(ui, &pal, egui::Margin::same(tokens::S6), |ui, pal| {
                ui.set_width(width - tokens::S6 * 2.0);
                ui.set_height(height - tokens::S6 * 2.0);
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = tokens::S6;
                    // ---- section list ----
                    ui.vertical(|ui| {
                        ui.set_width(tokens::SETTINGS_NAV_W);
                        ui.label(
                            RichText::new("Settings")
                                .size(tokens::TYPE_H3.size)
                                .strong()
                                .color(pal.text),
                        );
                        ui.add_space(tokens::S3); // sections 12
                        for section in SettingsSection::ALL {
                            let selected = self.settings_section == section;
                            let (rect, resp) = ui.allocate_exact_size(
                                egui::vec2(tokens::SETTINGS_NAV_W, tokens::ROW_H),
                                Sense::click(),
                            );
                            let fill = crate::motion::state_fill(
                                ui,
                                resp.id,
                                if selected {
                                    pal.accent_bg
                                } else {
                                    egui::Color32::TRANSPARENT
                                },
                                pal.hover,
                                pal.accent_bg,
                                resp.hovered(),
                                resp.is_pointer_button_down_on(),
                            );
                            ui.painter()
                                .rect_filled(rect, tokens::RADIUS_CONTROL, fill);
                            if selected {
                                // Clay bar marks the section by
                                // shape as well as fill.
                                let bar = egui::Rect::from_min_size(
                                    egui::pos2(rect.left(), rect.top() + tokens::S2),
                                    egui::vec2(3.0, rect.height() - 2.0 * tokens::S2),
                                );
                                ui.painter().rect_filled(bar, 1.5, pal.accent);
                            }
                            ui.painter().text(
                                egui::pos2(rect.left() + tokens::S3, rect.center().y),
                                Align2::LEFT_CENTER,
                                section.label(),
                                tokens::TYPE_UI.font_id(),
                                if selected { pal.text } else { pal.secondary },
                            );
                            if resp.hovered() {
                                ui.ctx()
                                    .set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            if resp.clicked() {
                                self.settings_section = section;
                            }
                        }
                    });
                    // ---- section pane ----
                    ui.vertical(|ui| {
                        let pane_w = width
                            - tokens::S6 * 2.0
                            - tokens::SETTINGS_NAV_W
                            - tokens::S6;
                        ui.set_width(pane_w);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(self.settings_section.label())
                                    .size(tokens::TYPE_H3.size)
                                    .strong()
                                    .color(pal.text),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if components::icon_button(
                                        ui,
                                        &pal,
                                        Icon::X,
                                        "Close settings (Esc)",
                                    )
                                    .clicked()
                                    {
                                        close = true;
                                    }
                                },
                            );
                        });
                        ui.add_space(tokens::S3); // sections 12
                        let scroll_h = ui.available_height();
                        egui::ScrollArea::vertical()
                            .max_height(scroll_h)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                // 16px between content and
                                // scrollbar (§3): slider values
                                // and tracks never touch it.
                                egui::Frame::none()
                                    .inner_margin(egui::Margin {
                                        left: 0.0,
                                        right: tokens::S4,
                                        top: 0.0,
                                        bottom: tokens::S6,
                                    })
                                    .show(ui, |ui| {
                                        // Section switch fades in
                                        // (§3 view switch, opacity).
                                        let fade = crate::motion::enter_t(
                                            ui.ctx(),
                                            egui::Id::new((
                                                "settings_section",
                                                self.settings_section.label(),
                                            )),
                                            tokens::MOTION_VIEW_SECS,
                                        );
                                        ui.set_opacity(fade);
                                        match self.settings_section {
                                        SettingsSection::Editor => {
                                            self.settings_editor(ui, &pal)
                                        }
                                        SettingsSection::Calendar => {
                                            self.settings_calendar(ui, &pal)
                                        }
                                        SettingsSection::Appearance => {
                                            self.settings_appearance(ui, &pal)
                                        }
                                        SettingsSection::Fonts => {
                                            self.settings_fonts(ui, &pal)
                                        }
                                        SettingsSection::Sync => {
                                            self.settings_sync(ui, &pal)
                                        }
                                        SettingsSection::Updates => {
                                            self.settings_updates(ui, &pal)
                                        }
                                        SettingsSection::Manage => {
                                            self.settings_manage(ui, &pal)
                                        }
                                        SettingsSection::Shortcuts => {
                                            self.settings_shortcuts(ui, &pal)
                                        }
                                        }
                                    });
                            });
                    });
                });
                });
            });
        // Click on the scrim closes — but not clicks into a font
        // ComboBox popup, which also lands outside the window rect.
        let pressed_outside = ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer.interact_pos().is_some_and(|p| {
                    resp.as_ref()
                        .is_some_and(|r| !r.response.rect.contains(p))
                })
        });
        if close || (pressed_outside && !ctx.memory(|m| m.any_popup_open())) {
            self.settings_open = false;
        }
    }


    // ---------- Part B: in-app updates ----------

    fn update_health_marker_path() -> PathBuf {
        Self::db_path()
            .parent()
            .map(|d| d.join("update-health.json"))
            .unwrap_or_else(|| PathBuf::from("update-health.json"))
    }

    fn update_ready_marker_path() -> PathBuf {
        Self::db_path()
            .parent()
            .map(|d| d.join("update-ready.json"))
            .unwrap_or_else(|| PathBuf::from("update-ready.json"))
    }

    fn exe_dir() -> Option<PathBuf> {
        std::env::current_exe()
            .ok()?
            .parent()
            .map(|d| d.to_path_buf())
    }

    /// Startup: offer a leftover verified download again
    /// ("Later" from last time, re-verified before offering),
    /// then one quiet automatic check if the user enabled it.
    /// QA hook SUTRA_QA_UPDATE=available|ready|downloading
    /// seeds a state for screenshots without the network.
    fn update_startup(&mut self) {
        use crate::update::*;
        if let Ok(state) = std::env::var("SUTRA_QA_UPDATE") {
            let fake = ReleaseInfo {
                version: Version::parse("0.2.0").unwrap(),
                tag: "v0.2.0".into(),
                notes: "Full month calendar by default.\nFaster note opening.".into(),
                exe_url: String::new(),
                exe_size: 11_000_000,
                checksum_url: String::new(),
                signature_url: String::new(),
            };
            match state.as_str() {
                "available" => {
                    self.update.phase = UpdatePhase::Available;
                    self.update.available = Some(fake);
                }
                "downloading" => {
                    self.update.phase = UpdatePhase::Downloading;
                    self.update.available = Some(fake);
                    self.update.progress = Some((4_200_000, Some(11_000_000)));
                }
                "ready" => {
                    self.update.phase = UpdatePhase::Ready;
                    self.update.ready_version = Some(fake.version);
                    self.update.available = Some(fake);
                }
                _ => {}
            }
            return;
        }
        // Leftover "Later" download: re-verify before offering
        // Restart; anything stale or unverifiable is deleted.
        if let (Some(dir), Ok(text)) = (
            Self::exe_dir(),
            std::fs::read_to_string(Self::update_ready_marker_path()),
        ) {
            if let Ok(marker) = serde_json::from_str::<ReadyMarker>(&text) {
                let ready_path = dir.join(READY_FILE_NAME);
                let version = Version::parse(&marker.version);
                let verified = version.is_some_and(|v| is_newer(v, Version::current()))
                    && ready_path.exists()
                    && verify_download(
                        &ready_path,
                        &marker.checksum_text,
                        &marker.signature_text,
                        UPDATE_PUBKEY_B64,
                    )
                    .is_ok();
                if verified {
                    self.update.phase = UpdatePhase::Ready;
                    self.update.ready_version = version;
                    self.update.ready = Some(VerifiedDownload {
                        path: ready_path,
                        checksum_text: marker.checksum_text,
                        signature_text: marker.signature_text,
                    });
                } else {
                    let _ = std::fs::remove_file(&ready_path);
                    let _ = std::fs::remove_file(Self::update_ready_marker_path());
                }
            }
        }
        if self.update_auto && self.update.phase == UpdatePhase::Idle {
            self.start_update_check(false);
        }
    }

    fn start_update_check(&mut self, manual: bool) {
        use crate::update::*;
        if self.update.busy() {
            return;
        }
        self.update.phase = UpdatePhase::Checking;
        self.update.message = None;
        let (tx, rx) = std::sync::mpsc::channel();
        self.update.rx = Some(rx);
        std::thread::spawn(move || {
            let result = check_for_update(&UreqFetcher, Version::current());
            let _ = tx.send(UpdateMsg::Checked(result, manual));
        });
    }

    fn start_update_download(&mut self) {
        use crate::update::*;
        if self.update.busy() {
            return;
        }
        if SIGNING_KEY_IS_PLACEHOLDER {
            self.update.phase = UpdatePhase::Failed;
            self.update.message = Some(
                "Updates are not set up yet: this build has no release signing key,                  so it will not download one. See LifeOS-Update-Setup.md."
                    .into(),
            );
            return;
        }
        let (Some(release), Some(dir)) = (self.update.available.clone(), Self::exe_dir())
        else {
            self.update.phase = UpdatePhase::Failed;
            self.update.message =
                Some("Could not find the LifeOS folder to download into.".into());
            return;
        };
        self.update.phase = UpdatePhase::Downloading;
        self.update.message = None;
        self.update.progress = Some((0, Some(release.exe_size)));
        let (tx, rx) = std::sync::mpsc::channel();
        self.update.rx = Some(rx);
        std::thread::spawn(move || {
            let progress_tx = tx.clone();
            let result = download_and_verify(
                &UreqFetcher,
                &release,
                &dir,
                UPDATE_PUBKEY_B64,
                &mut move |done, total| {
                    let _ = progress_tx.send(UpdateMsg::Progress(done, total));
                },
            );
            let _ = tx.send(UpdateMsg::Downloaded(result));
        });
    }

    /// Drain update worker messages once a frame. Automatic
    /// check failures stay quiet and never block the app.
    pub fn poll_update(&mut self, ctx: &egui::Context) {
        use crate::update::*;
        let Some(rx) = &self.update.rx else { return };
        let mut finished = false;
        loop {
            match rx.try_recv() {
                Ok(UpdateMsg::Checked(result, manual)) => {
                    finished = true;
                    match result {
                        Ok(Some(release)) => {
                            self.update.phase = UpdatePhase::Available;
                            self.update.message = None;
                            self.update.available = Some(release);
                        }
                        Ok(None) => {
                            self.update.phase = if manual {
                                UpdatePhase::UpToDate
                            } else {
                                UpdatePhase::Idle
                            };
                            self.update.message = manual.then(|| {
                                format!(
                                    "You are on the latest version ({}).",
                                    CURRENT_VERSION
                                )
                            });
                        }
                        Err(e) => {
                            // Offline stays quiet unless the user
                            // asked for this check themselves.
                            self.update.phase = if manual {
                                UpdatePhase::Failed
                            } else {
                                UpdatePhase::Idle
                            };
                            self.update.message = manual.then_some(e);
                        }
                    }
                }
                Ok(UpdateMsg::Progress(done, total)) => {
                    self.update.progress = Some((done, total));
                }
                Ok(UpdateMsg::Downloaded(result)) => {
                    finished = true;
                    self.update.progress = None;
                    match result {
                        Ok(verified) => {
                            let version =
                                self.update.available.as_ref().map(|r| r.version);
                            if let Some(v) = version {
                                let marker = ReadyMarker {
                                    version: v.to_string(),
                                    checksum_text: verified.checksum_text.clone(),
                                    signature_text: verified.signature_text.clone(),
                                };
                                if let Ok(json) = serde_json::to_string(&marker) {
                                    let _ = std::fs::write(
                                        Self::update_ready_marker_path(),
                                        json,
                                    );
                                }
                            }
                            self.update.ready_version = version;
                            self.update.ready = Some(verified);
                            self.update.phase = UpdatePhase::Ready;
                            self.update.ready_dismissed = false;
                            self.update.message = None;
                        }
                        Err(e) => {
                            self.update.phase = UpdatePhase::Failed;
                            self.update.message = Some(e);
                        }
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    finished = true;
                    break;
                }
            }
        }
        if finished {
            self.update.rx = None;
        } else if self.update.busy() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }

    /// "Restart now": flush pending edits, verified database
    /// backup, swap the exe keeping the previous version,
    /// launch the new one and supervise its first start —
    /// roll back and relaunch the old version if it does not
    /// report healthy. Never touches the vault or data
    /// folder; never resets the database.
    fn install_update(&mut self, ctx: &egui::Context) {
        use crate::update::*;
        let (Some(ready), Some(version)) =
            (self.update.ready.clone(), self.update.ready_version)
        else {
            return;
        };
        // Flush pending edits first.
        if self.dirty {
            self.save_current();
        }
        let _ = self.flush_card_drawer();
        if self.layout_dirty {
            self.save_layout();
        }
        // Verified backup before anything moves.
        if let Some(db) = &self.db {
            if let Err(e) =
                backup_db_before_update(db, &Self::db_path(), version, now_ms())
            {
                self.update.phase = UpdatePhase::Failed;
                self.update.message = Some(e);
                return;
            }
        }
        let Ok(current_exe) = std::env::current_exe() else {
            self.update.phase = UpdatePhase::Failed;
            self.update.message = Some("Could not find the running LifeOS file.".into());
            return;
        };
        let previous = match swap_in_new_exe(&current_exe, &ready.path) {
            Ok(previous) => previous,
            Err(e) => {
                self.update.phase = UpdatePhase::Failed;
                self.update.message = Some(e);
                return;
            }
        };
        let marker_path = Self::update_health_marker_path();
        if let Err(e) = write_health_marker(
            &marker_path,
            &HealthMarker {
                version: version.to_string(),
                previous: previous.to_string_lossy().into_owned(),
            },
        ) {
            let _ = rollback_swap(&current_exe, &previous);
            self.update.phase = UpdatePhase::Failed;
            self.update.message = Some(e);
            return;
        }
        let _ = std::fs::remove_file(Self::update_ready_marker_path());
        // Release the database and hide this window while the
        // new version starts; this process supervises, then
        // exits either way.
        self.db = None;
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        let outcome = supervise_new_version(
            std::process::Command::new(&current_exe),
            &marker_path,
            std::time::Duration::from_secs(20),
        );
        match outcome {
            SuperviseOutcome::Healthy => {
                std::process::exit(0);
            }
            SuperviseOutcome::Failed(_why) => {
                let _ = std::fs::remove_file(&marker_path);
                let _ = rollback_swap(&current_exe, &previous);
                let _ = std::process::Command::new(&current_exe).spawn();
                std::process::exit(0);
            }
        }
    }

    fn settings_updates(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        use crate::update::*;
        ui.label(
            RichText::new(format!("LifeOS {}", CURRENT_VERSION))
                .size(tokens::TYPE_UI.size)
                .color(pal.text),
        );
        settings_helper(
            ui,
            pal,
            "Updates come from GitHub Releases. A check sends no vault data, and nothing downloads or installs until you click Update.",
        );
        ui.add_space(tokens::S3); // sections 12
        let busy = self.update.busy();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = tokens::S2;
            if busy {
                // Disabled: 40% opacity, no action; the status
                // text beside it says what is happening.
                ui.scope(|ui| {
                    ui.set_opacity(0.4);
                    let _ = components::secondary_button(ui, pal, "Check for updates");
                });
            } else if components::secondary_button(ui, pal, "Check for updates").clicked() {
                self.start_update_check(true);
            }
            let status = match self.update.phase {
                UpdatePhase::Checking => "Checking…",
                UpdatePhase::Downloading => "Downloading…",
                _ => "",
            };
            if !status.is_empty() {
                ui.label(
                    RichText::new(status)
                        .size(tokens::TYPE_CAPTION.size)
                        .color(pal.secondary),
                );
            }
        });
        ui.add_space(tokens::S2);
        if components::checkbox(ui, pal, self.update_auto, "Check automatically") {
            self.update_auto = !self.update_auto;
            self.layout_dirty = true;
        }
        settings_helper(
            ui,
            pal,
            "Off by default. When on, LifeOS checks once at startup and shows a dot on the settings gear if a newer version exists. It still never downloads on its own.",
        );

        if let Some(message) = self.update.message.clone() {
            ui.add_space(tokens::S3); // sections 12
            ui.label(
                RichText::new(message)
                    .size(tokens::TYPE_CAPTION.size)
                    .color(if self.update.phase == UpdatePhase::Failed {
                        pal.error
                    } else {
                        pal.secondary
                    }),
            );
        }

        match self.update.phase {
            UpdatePhase::Available | UpdatePhase::Downloading => {
                if let Some(release) = self.update.available.clone() {
                    ui.add_space(tokens::S3); // sections 12
                    ui.label(
                        RichText::new(format!("Version {} is available", release.version))
                            .size(tokens::TYPE_UI.size)
                            .strong()
                            .color(pal.text),
                    );
                    if !release.notes.is_empty() {
                        ui.add_space(tokens::S2);
                        ui.label(
                            RichText::new(release.notes.clone())
                                .size(tokens::TYPE_CAPTION.size)
                                .color(pal.secondary),
                        );
                    }
                    ui.add_space(tokens::S3); // sections 12
                    if self.update.phase == UpdatePhase::Downloading {
                        let (done, total) =
                            self.update.progress.unwrap_or((0, Some(release.exe_size)));
                        let frac = total
                            .filter(|t| *t > 0)
                            .map(|t| done as f32 / t as f32)
                            .unwrap_or(0.0);
                        components::progress_bar(ui, pal, frac);
                        ui.add_space(tokens::S2);
                        ui.label(
                            RichText::new(format!(
                                "Downloading {:.1} of {:.1} MB — checksum and signature are checked before anything installs.",
                                done as f64 / 1_000_000.0,
                                total.unwrap_or(release.exe_size) as f64 / 1_000_000.0,
                            ))
                            .size(tokens::TYPE_CAPTION.size)
                            .color(pal.secondary),
                        );
                    } else if SIGNING_KEY_IS_PLACEHOLDER {
                        ui.scope(|ui| {
                            ui.set_opacity(0.4);
                            let _ = components::secondary_button(ui, pal, "Update");
                        });
                        settings_helper(
                            ui,
                            pal,
                            "Updates are not set up yet: this build has no release signing key, so it will not download one. The one-time setup is in LifeOS-Update-Setup.md.",
                        );
                    } else if components::primary_button(ui, pal, "Update").clicked() {
                        self.start_update_download();
                    }
                }
            }
            UpdatePhase::Ready => {
                let version = self
                    .update
                    .ready_version
                    .map(|v| v.to_string())
                    .unwrap_or_default();
                ui.add_space(tokens::S3); // sections 12
                ui.label(
                    RichText::new(format!(
                        "Version {version} is downloaded and verified."
                    ))
                    .size(tokens::TYPE_UI.size)
                    .strong()
                    .color(pal.text),
                );
                settings_helper(
                    ui,
                    pal,
                    "Restarting saves pending edits and backs up the database first. The previous version is kept beside the new one and restored if the new one fails to start. Your vault and data are not touched.",
                );
                ui.add_space(tokens::S3); // sections 12
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = tokens::S2;
                    if components::primary_button(ui, pal, "Restart now").clicked() {
                        let ctx = ui.ctx().clone();
                        self.install_update(&ctx);
                    }
                    if components::secondary_button(ui, pal, "Later").clicked() {
                        self.update.ready_dismissed = true;
                        self.settings_open = false;
                    }
                });
            }
            _ => {}
        }
    }

    fn settings_editor(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        // ---- Editor ----
        if let Some(w) = settings_slider(
            ui, pal, "Editor width", self.editor_width, 560.0, 1000.0, 10.0, "px",
        ) {
            self.editor_width = w;
            self.layout_dirty = true;
        }
        settings_helper(ui, pal, "Max width of the note column.");
        ui.add_space(tokens::S3); // sections 12
        if let Some(m) = settings_slider(
            ui, pal, "Centre margin", self.centre_margin, 0.0, 96.0, 2.0, "px",
        ) {
            self.centre_margin = m;
            self.layout_dirty = true;
        }
        settings_helper(
            ui,
            pal,
            "Space on the left and right of the centre content. Tabs stay full width.",
        );
        ui.add_space(tokens::S3); // sections 12
        ui.label(
            RichText::new("Default editor view")
                .size(tokens::TYPE_UI.size)
                .color(pal.text),
        );
        ui.add_space(tokens::S2);
        if let Some(idx) = components::segmented(
            ui,
            pal,
            &["Source", "Split", "Rendered"],
            self.editor_default_mode.index(),
        ) {
            let mode = EditorMode::from_index(idx);
            if mode != self.editor_default_mode {
                self.editor_default_mode = mode;
                // Settings is the only view control now:
                // apply everywhere, not just new notes.
                self.editor_modes.clear();
                self.layout_dirty = true;
            }
        }
        settings_helper(
            ui,
            pal,
            "How notes open. Rendered hides the Markdown symbols. Changing this applies everywhere; Ctrl+E still cycles the view for the open note.",
        );
        ui.add_space(tokens::S3); // sections 12
        if components::checkbox(ui, pal, self.proto_editor, "Prototype editor (sample document)") {
            self.proto_editor = !self.proto_editor;
            self.layout_dirty = true;
        }
        settings_helper(
            ui,
            pal,
            "A from-scratch shaped-text editor (cosmic-text) over a built-in sample document, for evaluation only. Your notes keep using the current editor; nothing in the prototype is saved. Turn it off to return.",
        );
    }

    fn settings_calendar(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        // ---- Calendar ----
        ui.label(
            RichText::new("Calendar dates")
                .size(tokens::TYPE_UI.size)
                .color(pal.text),
        );
        ui.add_space(tokens::S2);
        if let Some(idx) =
            components::segmented(ui, pal, &["BS", "AD", "Full"], self.cal_display as usize)
        {
            if idx as u8 != self.cal_display {
                // Persisted cal_display; the Calendar
                // panel itself carries no control.
                self.cal_display = idx as u8;
                self.layout_dirty = true;
            }
        }
        settings_helper(
            ui,
            pal,
            "Dates in the right Calendar panel: Bikram Sambat, Gregorian, or both. Full shows the BS number with the AD day under it when the rows have room (44px); otherwise it keeps the single BS number.",
        );
    }

    fn settings_appearance(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        // ---- Appearance ----
        let current_idx = if self.follow_system {
            0
        } else {
            match self.appearance {
                Appearance::Dark => 1,
                Appearance::Light => 2,
                Appearance::Glass => 3,
            }
        };
        if let Some(idx) = components::segmented(
            ui,
            pal,
            &["System", "Dark", "Light", "Glass"],
            current_idx,
        ) {
            match idx {
                0 => {
                    self.follow_system = true;
                    self.layout_dirty = true;
                }
                1 => self.set_appearance(Appearance::Dark),
                2 => self.set_appearance(Appearance::Light),
                _ => self.set_appearance(Appearance::Glass),
            }
        }
        ui.add_space(tokens::S3); // sections 12
        ui.label(
            RichText::new("Animations")
                .size(tokens::TYPE_UI.size)
                .color(pal.text),
        );
        ui.add_space(tokens::S2);
        if let Some(idx) =
            components::segmented(ui, pal, &["Off", "Subtle", "Lively"], self.anim_mode.index())
        {
            let mode = AnimMode::from_index(idx);
            if mode != self.anim_mode {
                self.anim_mode = mode;
                self.layout_dirty = true;
            }
        }
        settings_helper(
            ui,
            pal,
            "Lively: views rise, rows slide, the tick pops. Subtle: fades only, shorter. Off: every change is instant.",
        );
        ui.add_space(tokens::S3); // sections 12
        if components::checkbox(ui, pal, self.hide_title_bar, "Hide title bar") {
            let hide = !self.hide_title_bar;
            self.set_hide_title_bar(hide);
        }
        settings_helper(
            ui,
            pal,
            "No logo or window buttons. Drag the top edge of the centre to move the window, double-click it to maximise, drag the window edges to resize, Alt+F4 to close. Ctrl+Shift+H brings the title bar back.",
        );

        // ---- Background (Phase 2): theme / solid / image ----
        ui.add_space(tokens::S3); // sections 12
        ui.label(
            RichText::new("Background")
                .size(tokens::TYPE_UI.size)
                .color(pal.text),
        );
        ui.add_space(tokens::S2);
        if let Some(idx) = components::segmented(
            ui,
            pal,
            &["Theme default", "Solid colour", "Image"],
            self.bg.kind.index(),
        ) {
            let kind = crate::background::BgKind::from_index(idx);
            if kind != self.bg.kind {
                self.bg.kind = kind;
                if kind == crate::background::BgKind::Image {
                    self.bg.schedule_reprocess();
                }
                self.layout_dirty = true;
            }
        }
        match self.bg.kind {
            crate::background::BgKind::Theme => {
                settings_helper(ui, pal, "The appearance colour, as before.");
            }
            crate::background::BgKind::Solid => {
                ui.add_space(tokens::S3);
                ui.horizontal(|ui| {
                    for (name, rgb) in crate::background::PRESETS {
                        let (rect, resp) = ui.allocate_exact_size(
                            egui::vec2(tokens::ICON_BTN, tokens::ICON_BTN),
                            Sense::click(),
                        );
                        ui.painter().rect_filled(
                            rect,
                            tokens::RADIUS_CONTROL,
                            egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2]),
                        );
                        let selected = self.bg.solid == rgb;
                        if selected || resp.has_focus() {
                            crate::components::paint_focus_glow(
                                ui.painter(),
                                rect,
                                tokens::RADIUS_CONTROL,
                                pal.accent,
                            );
                        }
                        if selected {
                            // Check mark carries selection as
                            // shape, not colour alone.
                            crate::icons::paint(
                                ui.painter(),
                                crate::icons::Icon::Check,
                                Rect::from_center_size(
                                    rect.center(),
                                    egui::vec2(tokens::ICON_MD, tokens::ICON_MD),
                                ),
                                pal.text,
                            );
                        }
                        if resp.on_hover_text(name).clicked() {
                            self.bg.solid = rgb;
                            self.bg.hex_buf = crate::background::format_hex(rgb);
                            self.bg.hex_error = false;
                            self.layout_dirty = true;
                        }
                        ui.add_space(tokens::S1);
                    }
                });
                ui.add_space(tokens::S3);
                ui.horizontal(|ui| {
                    let mut rgb = self.bg.solid;
                    // Colour swatch button at icon-button size:
                    // egui sizes it from interact_size.
                    let color_resp = ui
                        .scope(|ui| {
                            ui.spacing_mut().interact_size =
                                egui::vec2(tokens::ICON_BTN, tokens::ICON_BTN);
                            ui.color_edit_button_srgb(&mut rgb)
                        })
                        .inner;
                    if color_resp.changed() {
                        self.bg.solid = rgb;
                        self.bg.hex_buf = crate::background::format_hex(rgb);
                        self.bg.hex_error = false;
                        self.layout_dirty = true;
                    }
                    ui.add_space(tokens::S2);
                    let resp = components::text_input_font(
                        ui,
                        &pal,
                        &mut self.bg.hex_buf,
                        "#d97757",
                        104.0,
                        egui::FontId::monospace(tokens::TYPE_UI.size),
                    );
                    if resp.changed() {
                        match crate::background::parse_hex(&self.bg.hex_buf) {
                            Some(rgb) => {
                                self.bg.solid = rgb;
                                self.bg.hex_error = false;
                                self.layout_dirty = true;
                            }
                            None => self.bg.hex_error = true,
                        }
                    }
                    ui.label(
                        RichText::new("Hex")
                            .size(tokens::TYPE_CAPTION.size)
                            .color(pal.secondary),
                    );
                });
                if self.bg.hex_error {
                    settings_helper(ui, pal, "Use six hex digits, like #d97757.");
                }
            }
            crate::background::BgKind::Image => {
                ui.add_space(tokens::S3);
                ui.horizontal(|ui| {
                    if components::secondary_button(ui, pal, "Choose image").clicked() {
                        if let Some(src) = rfd::FileDialog::new()
                            .add_filter("Image", &["png", "jpg", "jpeg"])
                            .pick_file()
                        {
                            match crate::background::BgState::import_image(&src) {
                                Ok(name) => {
                                    self.bg.image_file = Some(name);
                                    self.bg.qa_image = None;
                                    self.bg.message = None;
                                    self.bg.schedule_reprocess();
                                    self.layout_dirty = true;
                                }
                                Err(e) => self.bg.message = Some(e),
                            }
                        }
                    }
                    ui.add_space(tokens::S2);
                    let label = match (&self.bg.qa_image, &self.bg.image_file) {
                        (Some(p), _) => p
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default(),
                        (None, Some(f)) => f.clone(),
                        _ => "No image chosen yet".to_string(),
                    };
                    ui.label(
                        RichText::new(label)
                            .size(tokens::TYPE_CAPTION.size)
                            .color(pal.secondary),
                    );
                });
                settings_helper(
                    ui,
                    pal,
                    "PNG or JPEG. Copied into the LifeOS data folder, so it survives the original moving. Cover fit, centred, never stretched.",
                );
                ui.add_space(tokens::S3);
                if let Some(b) = settings_slider(
                    ui, pal, "Blur", self.bg.blur, 0.0, 40.0, 1.0, "px",
                ) {
                    self.bg.blur = b;
                    self.bg.schedule_reprocess();
                    self.layout_dirty = true;
                }
            }
        }
        if self.bg.kind != crate::background::BgKind::Theme {
            ui.add_space(tokens::S3);
            if let Some(d) = settings_slider(
                ui, pal, "Dim", self.bg.dim, 0.0, 90.0, 1.0, "%",
            ) {
                self.bg.dim = d;
                self.layout_dirty = true;
            }
            settings_helper(ui, pal, "Darkens (or lightens) the background so text stays readable.");
            if let Some(read) = self.bg.readability() {
                if read.raised {
                    settings_helper(
                        ui,
                        pal,
                        &format!(
                            "Dim raised to {}% so body text stays at 4.5:1 contrast.",
                            (read.effective_dim * 100.0).round() as i32
                        ),
                    );
                }
            }
            if let Some(msg) = self.bg.message.clone() {
                settings_helper(ui, pal, &msg);
            }
            ui.add_space(tokens::S3);
            if components::secondary_button(ui, pal, "Reset to theme default").clicked() {
                self.bg.reset();
                self.layout_dirty = true;
            }
        }
    }

    fn settings_fonts(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        // ---- Fonts: one picker per role, system families ----
        ui.label(
            RichText::new("Inter everywhere by default. Pick any font installed on this system per role; Newsreader (serif) is bundled.")
                .size(tokens::TYPE_CAPTION.size)
                .color(pal.secondary),
        );
        ui.add_space(tokens::S2);
        let families = crate::fonts::family_names();
        let mut font_changed = false;
        for (label, slot, allow_default) in [
            ("Title", &mut self.font_choices.title, false),
            ("Paragraph", &mut self.font_choices.paragraph, false),
            ("Interface", &mut self.font_choices.interface, false),
            ("Code", &mut self.font_choices.code, true),
        ] {
            ui.horizontal(|ui| {
                ui.add_sized(
                    egui::vec2(84.0, tokens::CONTROL_H),
                    egui::Label::new(
                        RichText::new(label)
                            .size(tokens::TYPE_UI.size)
                            .color(pal.secondary),
                    ),
                );
                let shown = if slot.is_empty() {
                    "Default mono".to_string()
                } else {
                    slot.clone()
                };
                let combo_w = (ui.available_width() - tokens::S2).max(160.0);
                components::dropdown(ui, pal, ("font_role", label), &shown, combo_w, |ui, pal| {
                        if allow_default
                            && components::check_menu_button(
                                ui,
                                pal,
                                Icon::Type,
                                slot.is_empty(),
                                "Default mono",
                                true,
                            )
                            .clicked()
                        {
                            slot.clear();
                            font_changed = true;
                        }
                        for name in families.iter() {
                            if components::check_menu_button(
                                ui,
                                pal,
                                Icon::Type,
                                slot == name,
                                name,
                                true,
                            )
                            .clicked()
                            {
                                *slot = name.clone();
                                font_changed = true;
                            }
                        }
                });
            });
            ui.add_space(tokens::S1);
        }
        if font_changed {
            self.fonts_dirty = true;
            self.layout_dirty = true;
        }
    }

    fn settings_sync(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        // ---- Sync (moved here from the sidebar) ----
        let (shape, dot_color, dot_tip) = self.status_dot();
        ui.horizontal(|ui| {
            let (dot_rect, _) =
                ui.allocate_exact_size(egui::vec2(tokens::S4, tokens::S4), Sense::hover());
            paint_status_mark(ui.painter(), dot_rect, shape, dot_color);
            ui.label(
                RichText::new(&dot_tip)
                    .size(tokens::TYPE_UI.size)
                    .color(pal.secondary),
            );
        });
        if !self.status.is_empty() {
            ui.label(
                RichText::new(&self.status)
                    .size(tokens::TYPE_CAPTION.size)
                    .color(pal.secondary),
            );
        }
        ui.add_space(tokens::S2);
        if components::checkbox(
            ui,
            pal,
            self.sync_auto_enabled,
            "Sync automatically in the background",
        ) {
            let on = !self.sync_auto_enabled;
            self.set_auto_sync(on);
        }
        let peers: Vec<String> = self
            .sync_peers
            .iter()
            .filter(|p| !p.revoked)
            .map(|p| p.display_name.clone())
            .collect();
        ui.label(
            RichText::new(if peers.is_empty() {
                "No devices paired yet.".to_string()
            } else {
                format!("Paired: {}", peers.join(", "))
            })
            .size(tokens::TYPE_CAPTION.size)
            .color(pal.secondary),
        );
        if !self.sync_conflicts.is_empty() {
            ui.label(
                RichText::new(format!(
                    "{} conflict(s) to resolve in Sync & pairing.",
                    self.sync_conflicts.len()
                ))
                .size(tokens::TYPE_CAPTION.size)
                .color(pal.error),
            );
        }
        ui.add_space(tokens::S2);
        if components::secondary_button(ui, pal, "Open sync & pairing").clicked() {
            self.sync_open = true;
            self.refresh_sync_lists();
        }
    }

    fn settings_shortcuts(&mut self, ui: &mut egui::Ui, pal: &Palette) {
        // ---- Help (moved here from the sidebar "?") ----
        let rows = [
            ("Ctrl+H", "Home / dashboard"),
            ("Ctrl+K", "Search notes and to-dos"),
            ("Ctrl+N", "New note in the open note's folder"),
            ("Ctrl+Z", "Undo (editor text, or the last delete/change)"),
            ("Ctrl+Shift+Z / Ctrl+Y", "Redo in the editor"),
            ("Ctrl+E", "Cycle Source / Split / Rendered"),
            ("Ctrl+Shift+O", "Note outline"),
            ("Ctrl+B / Ctrl+I", "Bold / italic (in the editor)"),
            ("Ctrl+Shift+B", "Toggle left sidebar"),
            ("Ctrl+Shift+L", "Toggle notes list (middle column)"),
            ("Ctrl+Shift+H", "Hide / show title bar"),
            ("Ctrl+Shift+D", "Layout debug outlines (spacing in px)"),
            ("Click in a note", "Type where you clicked; symbols show on that line"),
            ("/ in a note", "Insert menu (heading, list, table, image…)"),
            ("[[ in a note", "Link to a note, or create it"),
            ("Ctrl+click a link", "Follow it"),
            ("Ctrl+click a row", "Select more notes / to-dos (All notes, To Do)"),
            ("↑ / ↓ + Enter", "Move and open (search, All notes, To Do)"),
            ("Delete", "Delete the selected note / to-do (asks first)"),
            ("Drag a Kanban card", "Move it; Done column = complete"),
            ("Tick a to-do", "Moves it to Done; untick returns it"),
            ("Right-click a to-do", "Open it, duplicate, or delete"),
            ("Drag in Calendar/Schedule", "Moves the to-do to that day"),
            ("Drag centre top edge", "Move window (title bar hidden)"),
            ("Double-click centre top edge", "Maximise (title bar hidden)"),
            ("Alt+F4", "Close window"),
            ("Esc", "Close search / settings / popups"),
        ];
        for (keys, what) in rows {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(keys)
                        .size(tokens::TYPE_CAPTION.size)
                        .family(egui::FontFamily::Monospace)
                        .color(pal.text),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(what)
                            .size(tokens::TYPE_CAPTION.size)
                            .color(pal.secondary),
                    );
                });
            });
            ui.add_space(tokens::S1);
        }
    }
}

/// Strip Markdown syntax from a search snippet so the palette
/// shows words, not symbols: headings, emphasis, code ticks,
/// links/images (keeping their text), quotes, list markers,
/// checkboxes, strikethrough and HTML tags. Single underscores
/// stay (file_names), whitespace collapses.
pub fn strip_markdown(src: &str) -> String {
    // Links/images first: [text](url), ![alt](url), [text][ref].
    let mut linked = String::with_capacity(src.len());
    let chars: Vec<char> = src.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let is_image = chars[i] == '!' && chars.get(i + 1) == Some(&'[');
        if is_image || chars[i] == '[' {
            let start = if is_image { i + 2 } else { i + 1 };
            if let Some(close) = (start..chars.len()).find(|&j| chars[j] == ']') {
                let after = close + 1;
                let tail_end = match chars.get(after) {
                    Some('(') => (after..chars.len()).find(|&j| chars[j] == ')'),
                    Some('[') => (after..chars.len()).find(|&j| chars[j] == ']'),
                    _ => None,
                };
                if let Some(end) = tail_end {
                    linked.extend(&chars[start..close]);
                    i = end + 1;
                    continue;
                }
            }
        }
        linked.push(chars[i]);
        i += 1;
    }
    // HTML tags.
    let mut no_html = String::with_capacity(linked.len());
    let mut in_tag = false;
    for c in linked.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => no_html.push(c),
            _ => {}
        }
    }
    let mut out_lines: Vec<String> = Vec::new();
    for line in no_html.lines() {
        let mut s = line.trim_start();
        // Blockquote / heading / list markers, possibly stacked.
        loop {
            let t = s.trim_start();
            if let Some(rest) = t.strip_prefix('>') {
                s = rest;
            } else if t.starts_with('#') {
                s = t.trim_start_matches('#');
            } else if let Some(rest) = t
                .strip_prefix("- [ ]")
                .or_else(|| t.strip_prefix("- [x]"))
                .or_else(|| t.strip_prefix("- [X]"))
            {
                s = rest;
            } else if (t.starts_with("- ") || t.starts_with("* ") || t.starts_with("+ "))
                && t.len() > 2
            {
                s = &t[2..];
            } else {
                s = t;
                break;
            }
        }
        // Numbered list marker "1. " / "12) ".
        let digits: usize = s.chars().take_while(|c| c.is_ascii_digit()).count();
        if digits > 0
            && matches!(s[digits..].chars().next(), Some('.' | ')'))
            && s[digits + 1..].starts_with(' ')
        {
            s = &s[digits + 2..];
        }
        out_lines.push(s.to_string());
    }
    let joined = out_lines.join(" ");
    let cleaned = joined
        .replace("**", "")
        .replace("__", "")
        .replace("~~", "")
        .replace('`', "")
        .replace('*', "");
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Byte ranges of every non-overlapping case-insensitive match of
/// `query` in `text` (char-wise, so Devanagari and other scripts
/// match exactly and ranges always land on char boundaries).
pub fn highlight_ranges(text: &str, query: &str) -> Vec<std::ops::Range<usize>> {
    let q: Vec<char> = query.trim().chars().flat_map(|c| c.to_lowercase()).collect();
    if q.is_empty() {
        return Vec::new();
    }
    let t: Vec<(usize, char)> = text.char_indices().collect();
    let lower: Vec<char> = t
        .iter()
        .flat_map(|(_, c)| c.to_lowercase())
        .collect();
    // Lowercasing can expand a char; only trust the mapping when
    // it stayed 1:1, otherwise fall back to exact matching.
    let exact = lower.len() != t.len();
    let hay: Vec<char> = if exact {
        t.iter().map(|(_, c)| *c).collect()
    } else {
        lower
    };
    let needle: Vec<char> = if exact {
        query.trim().chars().collect()
    } else {
        q
    };
    let mut ranges = Vec::new();
    let mut i = 0;
    while i + needle.len() <= hay.len() {
        if hay[i..i + needle.len()] == needle[..] {
            let start = t[i].0;
            let end = t
                .get(i + needle.len())
                .map(|(b, _)| *b)
                .unwrap_or(text.len());
            ranges.push(start..end);
            i += needle.len();
        } else {
            i += 1;
        }
    }
    ranges
}

/// One palette text run with query matches in clay on a
/// tonal highlight fill (no underline, v0.1.12).
pub(crate) fn highlighted_job(
    text: &str,
    query: &str,
    role: tokens::TypeRole,
    base: egui::Color32,
    highlight: egui::Color32,
    max_width: f32,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = max_width;
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    job.wrap.overflow_character = Some('…');
    let fmt = |color: egui::Color32, marked: bool| egui::text::TextFormat {
        font_id: role.font_id(),
        color,
        line_height: Some(role.line_height),
        background: if marked {
            egui::Color32::from_rgba_unmultiplied(
                highlight.r(),
                highlight.g(),
                highlight.b(),
                44,
            )
        } else {
            egui::Color32::TRANSPARENT
        },
        ..Default::default()
    };
    let ranges = highlight_ranges(text, query);
    let mut pos = 0;
    for range in ranges {
        if range.start > pos {
            job.append(&text[pos..range.start], 0.0, fmt(base, false));
        }
        job.append(&text[range.clone()], 0.0, fmt(highlight, true));
        pos = range.end;
    }
    if pos < text.len() {
        job.append(&text[pos..], 0.0, fmt(base, false));
    }
    if job.sections.is_empty() {
        job.append("", 0.0, fmt(base, false));
    }
    job
}

/// One Ctrl+K palette row.
#[derive(Clone, Debug, PartialEq)]
pub struct PaletteHit {
    pub kind: &'static str,
    pub id: String,
    pub title: String,
    pub detail: String,
    /// Vault note rel for icon painting (Step 3).
    pub note_rel: Option<String>,
}

/// The five views Ctrl+K can open, in sidebar order.
const PALETTE_VIEWS: [(&str, &str); 6] = [
    ("home", "Home"),
    ("tasks", "To Do"),
    ("board", "Kanban"),
    ("calendar", "Calendar"),
    ("all-notes", "All notes"),
    ("graph", "Graph"),
];

fn palette_view_matches(title: &str, q: &str) -> bool {
    let t = title.to_lowercase();
    t.contains(q)
        || (title == "To Do" && ("todo".contains(q) || q == "to"))
        || (title == "All notes" && "notes".contains(q))
}

/// Ctrl+K ordering (Part 2): recent items first — on an
/// empty query the last opened notes/pages (that still
/// exist), then the five views; on a query, matching
/// recents, then matching views, then other notes, then
/// to-dos. Nothing stale or duplicated.
pub fn palette_hits(
    query: &str,
    recents: &[String],
    note_exists: &std::collections::HashSet<String>,
    page_titles: &std::collections::HashMap<String, String>,
    vault_results: &[(String, String)],
    db_results: &[(String, String, String)],
) -> Vec<PaletteHit> {
    let q = query.trim().to_lowercase();
    let mut hits: Vec<PaletteHit> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    // Recent notes/pages that still exist, in recents order.
    let mut recent_hits: Vec<PaletteHit> = Vec::new();
    for entry in recents {
        let hit = if let Some(rel) = entry.strip_prefix("note:") {
            if !note_exists.contains(rel) {
                continue;
            }
            PaletteHit {
                kind: "Recent",
                id: entry.clone(),
                title: rel
                    .rsplit('/')
                    .next()
                    .unwrap_or(rel)
                    .trim_end_matches(".md")
                    .to_string(),
                detail: rel.to_string(),
                note_rel: Some(rel.to_string()),
            }
        } else if let Some(title) = page_titles.get(entry) {
            PaletteHit {
                kind: "Recent",
                id: format!("page:{entry}"),
                title: title.clone(),
                detail: "Recent".to_string(),
                note_rel: None,
            }
        } else {
            continue;
        };
        if seen.insert(hit.id.clone()) {
            recent_hits.push(hit);
        }
    }
    if q.is_empty() {
        hits.extend(recent_hits.into_iter().take(8));
        for (id, title) in PALETTE_VIEWS {
            hits.push(PaletteHit {
                kind: "View",
                id: id.to_string(),
                title: title.to_string(),
                detail: String::new(),
                note_rel: None,
            });
        }
        return hits;
    }
    for hit in recent_hits {
        if hit.title.to_lowercase().contains(&q) {
            // The same note must not repeat from vault search.
            if let Some(rel) = &hit.note_rel {
                seen.insert(format!("note:{rel}"));
            }
            hits.push(hit);
        }
    }
    for (id, title) in PALETTE_VIEWS {
        if palette_view_matches(title, &q) {
            hits.push(PaletteHit {
                kind: "View",
                id: id.to_string(),
                title: title.to_string(),
                detail: String::new(),
                note_rel: None,
            });
        }
    }
    for (rel, snippet) in vault_results {
        if !seen.insert(format!("note:{rel}")) {
            continue;
        }
        let detail = strip_markdown(snippet);
        hits.push(PaletteHit {
            kind: "Note",
            id: rel.clone(),
            title: rel
                .rsplit('/')
                .next()
                .unwrap_or(rel)
                .trim_end_matches(".md")
                .to_string(),
            detail: if detail.is_empty() {
                rel.clone()
            } else {
                detail
            },
            note_rel: Some(rel.clone()),
        });
    }
    for (etype, eid, title) in db_results {
        let key = if etype == "page" {
            format!("page:{eid}")
        } else {
            format!("todo:{eid}")
        };
        if !seen.insert(key) {
            continue;
        }
        hits.push(PaletteHit {
            kind: if etype == "page" { "Page" } else { "To-do" },
            id: eid.clone(),
            title: title.clone(),
            detail: String::new(),
            note_rel: None,
        });
    }
    hits.truncate(60);
    hits
}

impl SutraApp {
    /// Ctrl+K search palette (skill §9): 560 wide, top at
    /// ~15% of the window, scrim behind, footer hints.
    /// Everywhere (main.rs shortcut): notes, to-dos and
    /// views, recent items first (Part 2). Search itself is
    /// off-thread and debounced. Arrows + Enter, Esc closes,
    /// click opens.
    pub fn search_overlay(&mut self, ctx: &egui::Context) {
        if !self.search_open {
            return;
        }
        self.poll_palette_search(ctx);
        let pal = self.pal();
        let query = self.search_query.trim().to_string();
        let empty_query = query.is_empty();
        // Existence sets so stale recents never list.
        let mut note_exists: std::collections::HashSet<String> =
            std::collections::HashSet::new();
        fn collect(
            entries: &[crate::vault::VaultEntry],
            out: &mut std::collections::HashSet<String>,
        ) {
            for e in entries {
                match e {
                    crate::vault::VaultEntry::Note { rel_path, .. } => {
                        out.insert(rel_path.clone());
                    }
                    crate::vault::VaultEntry::Folder { children, .. } => {
                        collect(children, out)
                    }
                }
            }
        }
        collect(&self.vault_tree, &mut note_exists);
        let page_titles: std::collections::HashMap<String, String> = self
            .pages
            .iter()
            .map(|p| {
                (
                    p.id.clone(),
                    if p.title.is_empty() {
                        "Untitled".to_string()
                    } else {
                        p.title.clone()
                    },
                )
            })
            .collect();
        let hits = palette_hits(
            &query,
            &self.recents,
            &note_exists,
            &page_titles,
            &self.search_vault_results,
            &self.search_results,
        );
        if self.search_selected >= hits.len() && !hits.is_empty() {
            self.search_selected = hits.len() - 1;
        }

        // Keys first (consume so the editor behind never sees them).
        let (down, up, enter, esc) = ctx.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
                i.consume_key(egui::Modifiers::NONE, egui::Key::Enter),
                i.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
            )
        });
        if esc {
            self.search_open = false;
            return;
        }
        if down && !hits.is_empty() {
            self.search_selected = (self.search_selected + 1).min(hits.len() - 1);
        }
        if up {
            self.search_selected = self.search_selected.saturating_sub(1);
        }
        let mut open_hit: Option<PaletteHit> = None;
        if enter {
            open_hit = hits.get(self.search_selected).cloned();
        }

        // Fade and small rise (150ms); scrim fades with it.
        let (fade, rise) = crate::motion::popup_t(ctx, egui::Id::new("search_overlay"));
        scrim(ctx, "search_scrim", (115.0 * fade) as u8);
        let screen = ctx.screen_rect();
        let width = MODAL_W.min(screen.width() - tokens::S8);
        let pos = egui::pos2(
            screen.center().x - width / 2.0,
            screen.top() + screen.height() * 0.15 + rise,
        );
        let area = egui::Area::new(egui::Id::new("search_overlay"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                ui.set_opacity(fade);
                crate::popup::popup_frame(ui, &pal, egui::Margin::same(tokens::S3), |ui, pal| {
                        ui.set_width(width - tokens::S3 * 2.0);
                        ui.horizontal(|ui| {
                            let (icon_rect, _) = ui.allocate_exact_size(
                                egui::vec2(tokens::S4, tokens::CONTROL_H),
                                Sense::hover(),
                            );
                            crate::icons::paint(
                                ui.painter(),
                                Icon::Search,
                                Rect::from_center_size(
                                    icon_rect.center(),
                                    egui::vec2(tokens::ICON_MD, tokens::ICON_MD),
                                ),
                                pal.secondary,
                            );
                            let resp = ui.add_sized(
                                [ui.available_width(), tokens::CONTROL_H],
                                egui::TextEdit::singleline(&mut self.search_query)
                                    .frame(false)
                                    .hint_text("Search notes and to-dos…")
                                    .font(FontId::proportional(tokens::TYPE_BODY.size)),
                            );
                            if self.search_focus {
                                resp.request_focus();
                                self.search_focus = false;
                            }
                        });
                        ui.add_space(tokens::S2); // gap, no rule
                        if empty_query && hits.len() > 1 {
                            ui.label(
                                RichText::new("Recent")
                                    .size(tokens::TYPE_CAPTION.size)
                                    .strong()
                                    .color(pal.secondary),
                            );
                            ui.add_space(tokens::S1);
                        }
                        if hits.is_empty() {
                            ui.label(
                                RichText::new(
                                    "No results. Try a shorter search.",
                                )
                                .size(tokens::TYPE_UI.size)
                                .color(pal.secondary),
                            );
                        } else {
                            egui::ScrollArea::vertical()
                                .max_height(440.0)
                                .show(ui, |ui| {
                                    for (i, hit) in hits.iter().enumerate() {
                                        if empty_query
                                            && hit.kind == "View"
                                            && (i == 0 || hits[i - 1].kind != "View")
                                        {
                                            ui.add_space(tokens::S2);
                                            ui.label(
                                                RichText::new("Views")
                                                    .size(tokens::TYPE_CAPTION.size)
                                                    .strong()
                                                    .color(pal.secondary),
                                            );
                                            ui.add_space(tokens::S1);
                                        }
                                        let selected = i == self.search_selected;
                                        let h = if hit.detail.is_empty() {
                                            tokens::ROW_H
                                        } else {
                                            tokens::ROW_H + tokens::S4
                                        };
                                        let (rect, resp) = ui.allocate_exact_size(
                                            egui::vec2(ui.available_width(), h),
                                            Sense::click(),
                                        );
                                        if selected {
                                            ui.painter().rect_filled(
                                                rect,
                                                tokens::RADIUS_CONTROL,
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
                                                    tokens::RADIUS_CONTROL,
                                                    crate::motion::lerp(
                                                        egui::Color32::TRANSPARENT,
                                                        pal.hover,
                                                        t,
                                                    ),
                                                );
                                            }
                                        }
                                        // Icon slot reserved on
                                        // every row: note hits show
                                        // the note's own icon
                                        // (Step 3), others their
                                        // kind icon.
                                        let text_x = if let Some(rel) =
                                            &hit.note_rel
                                        {
                                            let icon_rect =
                                                Rect::from_min_size(
                                                    egui::pos2(
                                                        rect.left()
                                                            + tokens::S2,
                                                        rect.top()
                                                            + tokens::S1,
                                                    ),
                                                    egui::vec2(
                                                        tokens::ICON_MD,
                                                        tokens::ICON_MD,
                                                    ),
                                                );
                                            self.paint_note_icon(
                                                ui,
                                                icon_rect,
                                                rel,
                                                pal.secondary,
                                            );
                                            rect.left()
                                                + tokens::S2
                                                + tokens::ICON_MD
                                                + tokens::S2
                                        } else {
                                            let icon = match hit.kind {
                                                "View" => Icon::Compass,
                                                "Recent" => Icon::Clock,
                                                "Page" => Icon::Page,
                                                _ => Icon::ListTodo,
                                            };
                                            crate::icons::paint(
                                                ui.painter(),
                                                icon,
                                                Rect::from_min_size(
                                                    egui::pos2(
                                                        rect.left()
                                                            + tokens::S2,
                                                        rect.top()
                                                            + tokens::S1,
                                                    ),
                                                    egui::vec2(
                                                        tokens::ICON_MD,
                                                        tokens::ICON_MD,
                                                    ),
                                                ),
                                                pal.secondary,
                                            );
                                            rect.left()
                                                + tokens::S2
                                                + tokens::ICON_MD
                                                + tokens::S2
                                        };
                                        let text_w =
                                            rect.width() - tokens::S4 * 2.0 - 56.0;
                                        let title: String =
                                            hit.title.chars().take(64).collect();
                                        let title_galley = ui.fonts(|f| {
                                            f.layout_job(highlighted_job(
                                                &title,
                                                &query,
                                                tokens::TYPE_UI,
                                                pal.text,
                                                pal.accent,
                                                text_w,
                                            ))
                                        });
                                        let title_y = if hit.detail.is_empty() {
                                            rect.center().y - title_galley.size().y / 2.0
                                        } else {
                                            rect.top() + tokens::S1
                                        };
                                        ui.painter().galley(
                                            egui::pos2(text_x, title_y),
                                            title_galley,
                                            pal.text,
                                        );
                                        if !hit.detail.is_empty() {
                                            let detail: String =
                                                hit.detail.chars().take(80).collect();
                                            let detail_galley = ui.fonts(|f| {
                                                f.layout_job(highlighted_job(
                                                    &detail,
                                                    &query,
                                                    tokens::TYPE_CAPTION,
                                                    pal.secondary,
                                                    pal.accent,
                                                    text_w,
                                                ))
                                            });
                                            ui.painter().galley(
                                                egui::pos2(
                                                    text_x,
                                                    rect.top()
                                                        + tokens::S1
                                                        + tokens::TYPE_UI.line_height,
                                                ),
                                                detail_galley,
                                                pal.secondary,
                                            );
                                        }
                                        ui.painter().text(
                                            egui::pos2(
                                                rect.right() - tokens::S2,
                                                rect.top() + tokens::S2,
                                            ),
                                            Align2::RIGHT_TOP,
                                            if hit.kind == "Page" {
                                                "Note"
                                            } else {
                                                hit.kind
                                            },
                                            tokens::TYPE_CAPTION.font_id(),
                                            pal.secondary,
                                        );
                                        if resp.hovered() {
                                            self.search_selected = i;
                                        }
                                        if resp.clicked() {
                                            open_hit = Some(hit.clone());
                                        }
                                    }
                                });
                        }
                        ui.add_space(tokens::S2); // gap, no rule
                        ui.label(
                            RichText::new(if self.search_pending_query.is_some() {
                                "Searching… · ↑↓ navigate · Enter open · Esc close"
                            } else {
                                "↑↓ navigate · Enter open · Esc close"
                            })
                            .size(tokens::TYPE_CAPTION.size)
                            .color(pal.secondary),
                        );
                    });
            });

        let pressed_outside = ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| !area.response.rect.contains(p))
        });
        if pressed_outside {
            self.search_open = false;
        }
        if let Some(hit) = open_hit {
            self.search_open = false;
            match hit.kind {
                "Note" => self.open_view(TabView::Note(hit.id)),
                "Page" => self.open_view(TabView::Page(hit.id)),
                "View" | "Recent" => {
                    if let Some(view) = tab_from_str(&hit.id) {
                        self.open_view(view);
                    }
                }
                _ => {
                    self.open_view(TabView::Tasks);
                    self.open_card_detail(&hit.id);
                }
            }
        }
    }
}

#[cfg(test)]
mod palette_text_tests {
    use super::{highlight_ranges, palette_hits, strip_markdown};

    #[test]
    fn strip_markdown_removes_syntax_keeps_words() {
        assert_eq!(
            strip_markdown("# Career Map **bold** and *italic*"),
            "Career Map bold and italic"
        );
        assert_eq!(
            strip_markdown("See [the plan](https://example.com/x) and `code`"),
            "See the plan and code"
        );
        assert_eq!(strip_markdown("- [ ] task ~~done~~"), "task done");
        assert_eq!(strip_markdown("> quoted __strong__"), "quoted strong");
        assert_eq!(strip_markdown("![alt text](img.png) caption"), "alt text caption");
        assert_eq!(strip_markdown("1. first <b>item</b>"), "first item");
        // Single underscores are file names, not emphasis.
        assert_eq!(strip_markdown("open my_note_file.md"), "open my_note_file.md");
        assert_eq!(strip_markdown(""), "");
    }

    #[test]
    fn highlight_ranges_case_insensitive_and_bounded() {
        assert_eq!(highlight_ranges("Focus focus FOCUS", "focus"), vec![0..5, 6..11, 12..17]);
        assert_eq!(highlight_ranges("nothing here", "xyz"), Vec::<std::ops::Range<usize>>::new());
        assert_eq!(highlight_ranges("anything", "  "), Vec::<std::ops::Range<usize>>::new());
        // Non-overlapping.
        assert_eq!(highlight_ranges("aaa", "aa"), vec![0..2]);
        // Devanagari: exact match, ranges on char boundaries.
        let text = "नेपाल नेपाल";
        let ranges = highlight_ranges(text, "नेपाल");
        assert_eq!(ranges.len(), 2);
        for r in ranges {
            assert_eq!(&text[r], "नेपाल");
        }
    }
    #[test]
    fn palette_empty_query_recent_first_then_views() {
        use std::collections::{HashMap, HashSet};
        let recents = vec![
            "note:Projects/Billing UI.md".to_string(),
            "note:Gone.md".to_string(),
            "page-1".to_string(),
            "note:Projects/Billing UI.md".to_string(),
        ];
        let exists: HashSet<String> =
            ["Projects/Billing UI.md".to_string()].into_iter().collect();
        let pages: HashMap<String, String> =
            [("page-1".to_string(), "Career".to_string())].into_iter().collect();
        let hits = palette_hits("", &recents, &exists, &pages, &[], &[]);
        let titles: Vec<&str> = hits.iter().map(|h| h.title.as_str()).collect();
        assert_eq!(
            titles,
            vec![
                "Billing UI",
                "Career",
                "Home",
                "To Do",
                "Kanban",
                "Calendar",
                "All notes",
                "Graph"
            ]
        );
        assert_eq!(hits[0].kind, "Recent");
        assert_eq!(hits[2].kind, "View");
    }

    #[test]
    fn palette_query_recent_then_views_notes_todos_no_dupes() {
        use std::collections::{HashMap, HashSet};
        let recents = vec!["note:Billing UI.md".to_string()];
        let exists: HashSet<String> =
            ["Billing UI.md".to_string()].into_iter().collect();
        let pages = HashMap::new();
        let vault = vec![
            ("Billing UI.md".to_string(), "billing line".to_string()),
            ("Billing notes.md".to_string(), "billing".to_string()),
        ];
        let db = vec![(
            "task".to_string(),
            "t1".to_string(),
            "Pay billing".to_string(),
        )];
        let hits = palette_hits("billing", &recents, &exists, &pages, &vault, &db);
        let kinds: Vec<&str> = hits.iter().map(|h| h.kind).collect();
        assert_eq!(kinds, vec!["Recent", "Note", "To-do"]);
        // Views match by name.
        let hits = palette_hits("kanban", &[], &exists, &pages, &[], &[]);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id, "board");
        let hits = palette_hits("all notes", &[], &exists, &pages, &[], &[]);
        assert_eq!(hits[0].id, "all-notes");
        let hits = palette_hits("todo", &[], &exists, &pages, &[], &[]);
        assert_eq!(hits[0].id, "tasks");
    }

}
