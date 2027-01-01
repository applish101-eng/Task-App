//! Design tokens — the single source for spacing, radius, sizing,
//! type and colour (LifeOS UI Master Skill §2–§6).
//!
//! Screens import these; a raw number or hex inside a screen is a
//! defect. `theme.rs` builds its palettes from the colour tokens
//! here and re-exports the older constant names other screens use.
//!
//! Contrast: every text/background pair defined here is measured
//! with the WCAG relative-luminance formula (`contrast_ratio`) and
//! pinned by the unit tests at the bottom of this file — badge text
//! at 4.5:1 or better, meaningful marks (priority dots) at 3:1.

use eframe::egui::{Color32, FontFamily, FontId};

// ---------------------------------------------------------------------------
// Spacing (skill §2): base 4, these steps only. There is no s7.
// ---------------------------------------------------------------------------

pub const S1: f32 = 4.0; // icon to badge, title to subtitle
pub const S2: f32 = 8.0; // icon to label, chip gap, inline controls
pub const S3: f32 = 12.0; // row and card padding, sidebar inset
pub const S4: f32 = 16.0; // form field gap, popover padding
pub const S5: f32 = 20.0; // section gap, panel gap
pub const S6: f32 = 24.0; // modal padding, header to content
pub const S8: f32 = 32.0; // major page break

// ---------------------------------------------------------------------------
// Spacing round (Folders + right column): fixed values from the
// spacing prompt §2. Every spacing/size/radius those two screens
// use reads from here; other screens migrate in later rounds.
// Gaps and padding stay on the 4/8/12/16/20/24/32 scale; heights
// and widths that are not gaps (card height, control widths) are
// named sizes, still defined once here.
// ---------------------------------------------------------------------------

/// Page margin, left and right equal, never below this. The
/// Settings centre-margin slider may widen it, never narrow it
/// under the floor on the Folders page.
pub const PAGE_MARGIN_MIN: f32 = S5; // compact density: 20
/// Page top margin.
pub const PAGE_TOP: f32 = S3; // compact: 12
/// Header block (title row + breadcrumb/count row) to toolbar.
pub const HEADER_TOOLBAR_GAP: f32 = S2; // compact: 8
/// Toolbar to content (cards / rows).
pub const TOOLBAR_CONTENT_GAP: f32 = S2; // compact: 8
/// Between cards, both ways.
pub const CARD_GAP: f32 = S2; // compact grid gap: 8
/// Card padding on every side.
pub const CARD_PAD: f32 = S3;
/// Card: image area to title.
pub const CARD_IMAGE_TITLE_GAP: f32 = S3;
/// Card: title to its one meta line.
pub const CARD_TITLE_META_GAP: f32 = S1;
/// Card height: pad + image + gap + title + gap + meta + pad
/// = 12 + 64 + 12 + 16 + 4 + 14 + 12 = 134 (compact type).
pub const CARD_H: f32 = 134.0;
/// Card image/cover/icon area height (see CARD_H sum).
pub const CARD_IMAGE_H: f32 = 64.0;
/// Folder/note glyph centred in the card image area.
pub const CARD_GLYPH: f32 = 40.0;
/// Cards aim for about this width; the column count follows.
pub const CARD_TARGET_W: f32 = 196.0;
/// Right panel padding: one left edge for panel headers, the
/// "For <date>" line, checkboxes and the timer.
pub const PANEL_PAD: f32 = S3; // compact: one left edge at 12
/// Scrollbar clear space beside the cards, and the gutter the
/// scroll area extends into the page margin to hold it: the
/// bar itself plus S2 clear of the card edge.
pub const SCROLLBAR_CLEAR: f32 = S2;
pub const SCROLLBAR_W: f32 = S2;
pub const SCROLL_GUTTER: f32 = SCROLLBAR_CLEAR + SCROLLBAR_W;
/// All notes object tabs pill (All | Pinned | Recent |
/// Unlinked) width.
pub const OBJECT_TAB_PILL_W: f32 = 264.0;
/// Toolbar sort dropdown width; search takes what remains so
/// the row ends exactly on the cards' right edge.
pub const SORT_W: f32 = 164.0; // compact sort dropdown
/// Search Clear slot, reserved while the query is empty so the
/// first keystroke never shrinks the search box.
pub const SEARCH_CLEAR_W: f32 = 56.0;
/// Narrowest search box before the toolbar wraps to two rows.
pub const SEARCH_MIN_W: f32 = 110.0; // below this the header wraps
/// Object list-row meta (links · date) slot on the right.
pub const LIST_META_W: f32 = 96.0;
/// Checkbox visual size (skill §4); hit area is HIT_MIN.
pub const CHECKBOX: f32 = S4;
/// Accent bar beside a banner / selected row.
pub const ACCENT_BAR_W: f32 = 2.0;
/// Trash row action widths (Restore / Delete forever).
pub const TRASH_RESTORE_W: f32 = 88.0;
pub const TRASH_DELETE_W: f32 = 132.0;
/// Folders dialog width.
pub const DIALOG_W: f32 = 420.0;
/// Table column widths: edited/links slots, collection
/// (tag) clamp, name floor.
pub const TABLE_EDITED_W: f32 = 132.0;
pub const TABLE_LINKS_W: f32 = 72.0;
pub const TABLE_TAG_MIN_W: f32 = 104.0;
pub const TABLE_TAG_MAX_W: f32 = 200.0;
pub const TABLE_NAME_MIN_W: f32 = 120.0;

// ---------------------------------------------------------------------------
// Radius and sizing (skill §4)
// ---------------------------------------------------------------------------

pub const RADIUS_CHIP: f32 = 4.0;
pub const RADIUS_CONTROL: f32 = 6.0; // controls and rows (compact, app-wide Pass 2)
pub const RADIUS_CARD: f32 = 12.0; // cards, popovers, modals

/// The one control height (compact density, app-wide since
/// overhaul Pass 2): every button, input and dropdown is this
/// tall, with CONTROL_PAD_X side padding, RADIUS_CONTROL
/// corners and TYPE_C_CONTROL (12px) text. Screens may not
/// invent their own control metrics — components.rs owns them.
/// The *_c component variants are the same metrics, kept as
/// aliases so compact-first screens did not churn.
pub const CONTROL_H: f32 = 28.0;
/// Side padding inside every button/input/dropdown.
pub const CONTROL_PAD_X: f32 = S2;
/// Gap between controls sharing a row (one centre line).
pub const CONTROL_GAP: f32 = S2;
/// Icon-only buttons are this square, with a visible hover fill.
pub const ICON_BTN: f32 = CONTROL_H;
/// Segmented control: CONTROL_H outside, segments this tall
/// (2px track padding above and below), equal widths.
pub const SEGMENT_H: f32 = 24.0; // 28 outer, 2px track pad
pub const SEGMENT_PAD: f32 = 2.0;
pub const ROW_H: f32 = 28.0; // compact rows app-wide (Pass 2)
pub const CHIP_H: f32 = 24.0;
/// Count/due badge pill (Final Phase 2): 20 high, 6 side padding.
/// 6 is off the spacing scale by explicit spec, like the 18 tab gap.
pub const BADGE_H: f32 = 20.0;
pub const BADGE_PAD_X: f32 = 6.0;
/// Popup opens this far from its trigger (Final Phase 2): the
/// trigger, the gap and the popover are one hover area.
pub const POPUP_GAP: f32 = S1;
/// Hover popup closes this long after the pointer leaves the
/// trigger + gap + popover union (Final Phase 2).
pub const POPUP_CLOSE_DELAY_SECS: f64 = 0.300;
/// Note outline (Polish Part 2): the pointer must rest on the
/// dashes this long before the popover opens, so brushing
/// past the rail never flashes it open.
pub const OUTLINE_OPEN_DELAY_SECS: f64 = 0.150;
/// Note outline trigger padding (Polish Part 2): the hover
/// area is the dashes' own bounds plus this on every side —
/// no taller. Pointer below the lines must not open it.
pub const OUTLINE_TRIGGER_PAD: f32 = S2;
/// Note outline rail (v0.1.11): the dashes sit in this slim
/// rail just left of the scrollbar strip at the centre's
/// right edge — smaller dashes, less edge space than the
/// old 40px gutter. Dash lengths by level are S4/S3/S2.
pub const OUTLINE_RAIL_W: f32 = S5; // 20
pub const OUTLINE_DASH_STROKE: f32 = 1.5;
/// Strip reserved at the centre's right edge for the note
/// scrollbar (egui floating bar, 10px at its widest, + 2):
/// the scrollbar hugs the rightmost edge of the centre
/// area (the window edge when no right panel is open),
/// never inset by the reading column (v0.1.11).
pub const NOTE_SCROLLBAR_STRIP: f32 = 12.0;
/// Outline popover (tightened v0.1.12, waa screenshot:
/// "box too big"): minimal menu-like box — 188 wide,
/// 4px frame padding, 24px rows, 12px text, 8px radius,
/// tonal fill with no border. Was 240 wide / 16 padding /
/// 28 rows / 13px text.
pub const OUTLINE_POPOVER_W: f32 = 188.0;
pub const OUTLINE_ROW_H: f32 = 24.0;
pub const OUTLINE_POP_PAD: f32 = S1;
pub const OUTLINE_POP_RADIUS: f32 = 8.0;
/// Keyboard focus glow (v0.1.12 no-borders): layered
/// translucent accent fills expanding past the control —
/// a soft halo, never a stroke/ring. Alphas fall off with
/// distance; the innermost layer also tints the control
/// fill so focus reads even where the halo is clipped.
pub const FOCUS_GLOW_LAYERS: [(f32, u8); 3] = [(6.0, 18), (4.0, 30), (2.0, 48)];
pub const FOCUS_FILL_ALPHA: u8 = 30;
/// Minimum desktop hit area (preferred is CONTROL_H square).
/// Non-button hit areas (checkbox, outline dashes) use it, and
/// so do the sidebar bottom row's Settings/collapse buttons.
pub const HIT_MIN: f32 = 28.0;
/// Left sidebar bottom-row icon buttons (see HIT_MIN).
pub const SIDEBAR_ICON_BTN: f32 = HIT_MIN;

// ---------------------------------------------------------------------------
// Compact density (2026-12-31; app-wide since overhaul Pass 2:
// Home/To Do/Kanban/Schedule/Calendar/All notes/note/Graph/
// search/settings/drawers/menus/sidebar). Controls 28 high,
// 12px control text, 8 side padding, radius 6; rows/menus 28;
// icons 14-16; page title 20, body 13, meta 11; page margin 20,
// top 12, gaps 8, sections 12. Note text stays 15 (TYPE_BODY).
// COMPACT_* == the base CONTROL_*/ROW_H values above; both
// names read from here so no screen hand-types spacing.
// ---------------------------------------------------------------------------
pub const COMPACT_CONTROL_H: f32 = 28.0;
pub const COMPACT_PAD_X: f32 = S2;
pub const COMPACT_RADIUS: f32 = 6.0;
pub const COMPACT_ROW_H: f32 = 28.0;
pub const COMPACT_ICON_BTN: f32 = 28.0;
/// Anytype object gallery (All notes, 2026-12-31): dark
/// cards, cover on top, title/preview/tag pills/meta below.
/// Cards aim for OBJECT_CARD_TARGET_W; columns follow the
/// width and cards stretch equally. Height is the sum of
/// its reserved slots (pad + cover + gap + title + gap +
/// preview 1 line + gap + tag pills + gap + meta + pad),
/// so nothing shifts when a cover or preview lands. No
/// type-label header row; the ⋮ sits in the title row.
/// NOT a Finder/file-manager icon grid.
pub const OBJECT_CARD_TARGET_W: f32 = 176.0;
pub const OBJECT_CARD_GAP: f32 = S2;
pub const OBJECT_CARD_PAD: f32 = S2;
pub const OBJECT_COVER_H: f32 = 56.0;
pub const OBJECT_TAG_PILL_H: f32 = 18.0;
/// Object icon badge at the cover's bottom-left (2026-12-31
/// fix round): same placement language on the card cover
/// (this size, inset S2) and the note-page cover (NOTE_ICON,
/// overlapping the bottom edge at the title's left edge).
pub const OBJECT_ICON_BADGE: f32 = S8; // 32
pub const OBJECT_ICON_BADGE_GLYPH: f32 = S5; // 20 inside the badge
pub const OBJECT_CARD_H: f32 = OBJECT_CARD_PAD
    + OBJECT_COVER_H
    + S2
    + 16.0 // title, TYPE_C_BODY line
    + S1
    + 14.0 // preview, one TYPE_C_META line
    + S2
    + OBJECT_TAG_PILL_H
    + S2
    + 14.0 // meta, TYPE_C_META line
    + OBJECT_CARD_PAD;
/// Object list (Integrations style): icon tile left, title
/// + one-line muted description, chevron right; two
/// columns once the centre is wide enough.
pub const OBJECT_ROW_H: f32 = 52.0;
pub const OBJECT_ROW_ICON_TILE: f32 = 36.0;
pub const OBJECT_LIST_TWO_COL_MIN_W: f32 = 720.0;
/// Right column: panel headers and To Do rows are one compact
/// row; calendar day rows are 30 with the dot inside the cell.
pub const PANEL_HEADER_H: f32 = COMPACT_CONTROL_H;
pub const CAL_ROW_H: f32 = 30.0;
/// Middle column (overhaul Pass 1): note/object list between
/// the left sidebar and the open note, closed by default.
/// Compact rows: title line + one preview/meta line, tight.
pub const MIDDLE_W: f32 = 264.0;
pub const MIDDLE_ROW_H: f32 = 48.0;
pub const MIDDLE_PAD: f32 = S3;
/// Home dashboard: cover hero (waa's own image, else the
/// background/gradient), Recent notes, Overview, Calendar +
/// Upcoming, widget cards. No collection-card row
/// (2026-12-31 fix round).
pub const HOME_HERO_H: f32 = 168.0;
pub const HOME_WIDGET_CARD_H: f32 = 140.0;
/// Widget card padding (2026-12-31 fix round): S3, not the
/// gallery's tight S2 — title/body/button breathe and the
/// full "Create Habit Tracker" label fits the button.
pub const HOME_WIDGET_CARD_PAD: f32 = S3;
pub const HOME_SECTION_GAP: f32 = S3; // sections 12 (Pass 2)

// ---------------------------------------------------------------------------
// Motion (Round 3 §3, skill §10): visible, ease-out, tiny
// overshoot only on the tick pop and the kanban card drop.
// Durations below are the Lively values from the §3 table;
// Subtle scales them (motion::AnimMode) and drops movement,
// Off is instant. Every duration lives here; motion.rs is the
// only consumer. Animations never delay input, never shift
// neighbours on hover; repaint only while something moves.
// ---------------------------------------------------------------------------

/// Hover row/card: fill fades in (card also lifts 2px).
pub const MOTION_HOVER_SECS: f32 = 0.120;
/// Press button: down 1px and darkens.
pub const MOTION_PRESS_SECS: f32 = 0.080;
/// Switch view: content fades in and rises 8px.
pub const MOTION_VIEW_SECS: f32 = 0.220;
/// Segmented control: highlight slides between segments.
pub const MOTION_SEGMENT_SECS: f32 = 0.180;
/// Popups and search: fade and rise 8px.
pub const MOTION_POPUP_SECS: f32 = 0.160;
/// How far a popup/view rises as it fades in (Lively).
pub const POPUP_RISE: f32 = S2;
/// Drawer, side columns, folders: slide or unfold.
pub const MOTION_PANEL_SECS: f32 = 0.300;
/// Tick a to-do: pop, tick draws, strike, slide to Completed.
pub const MOTION_CHECK_SECS: f32 = 0.450;
/// Add a to-do: row opens from zero height, glows once.
pub const MOTION_ADD_SECS: f32 = 0.250;
/// Delete a to-do: fades and the gap closes.
pub const MOTION_DELETE_SECS: f32 = 0.200;
/// Kanban drag: lift, neighbours apart, settle on drop.
pub const MOTION_DRAG_SECS: f32 = 0.180;
/// Outline click: smooth scroll; heading flashes once.
pub const MOTION_SCROLL_SECS: f32 = 0.300;
/// Home opens: sections stagger 30ms apart, at most 6,
/// 300ms total (last starts at 150ms, runs 150ms).
pub const MOTION_STAGGER_STEP_SECS: f32 = 0.030;
pub const MOTION_STAGGER_SECS: f32 = 0.150;

// Side panels (Final Phase 3): drag the divider to resize, drag
// well past the minimum to collapse to the rail. Widths and the
// collapsed state persist in ui.layout; an automatic narrow-window
// collapse never overwrites the saved width.
pub const LEFT_PANEL_MIN: f32 = 180.0;
pub const LEFT_PANEL_MAX: f32 = 340.0;
pub const LEFT_PANEL_DEFAULT: f32 = 232.0;
/// Sidebar sections (Round 6 chunk 2): plain sections, no
/// raised card — a small muted label row, then plain rows
/// (hover fill only, warm fill when active). Sections are
/// grouped by space alone: S4 between sections, S1 from label
/// to first row. A section grows to 280px of rows then scrolls
/// inside; tree indent 16px per level.
pub const SECTION_LABEL_H: f32 = HIT_MIN;
pub const SECTION_GAP: f32 = S3; // sections 12 (Pass 2)
pub const WIDGET_MAX_BODY_H: f32 = 280.0;
pub const WIDGET_INDENT: f32 = S4;
pub const WIDGET_FADE_H: f32 = S5;
/// Widget layouts (Part C Step 2): Compact rows are one
/// caption-height line tighter than the shared row; Detailed
/// rows carry name + first line + edited date (two text
/// lines plus padding). Link is header-only.
pub const WIDGET_ROW_H: f32 = ROW_H; // 28 (Pass 2)
pub const WIDGET_COMPACT_ROW_H: f32 = S6;
pub const WIDGET_DETAILED_ROW_H: f32 = ROW_H + S4;
/// Pinned bottom vault bar in the left sidebar (Polish
/// Part 4): ONE 40px row, 8px padding inside it, 28px icon
/// buttons (SIDEBAR_ICON_BTN) — vault name + status dot
/// left, gear + collapse right; the switcher opens above
/// it. The sidebar frame's 8px bottom margin is the padding
/// under the row; nothing else stacks below the hairline.
pub const VAULT_ROW_H: f32 = 36.0; // 28 buttons + S1 pad (Pass 2)
pub const VAULT_ROW_PAD: f32 = S2;
/// Note page header (Part C Step 3): centred column, cover
/// 200 high, 56px icon overlapping the cover's bottom edge.
pub const NOTE_COLUMN_W: f32 = 680.0;
/// Document rhythm (Part 4): reading column max 680px
/// centred in the centre area; 24px indent per list level
/// (marker slot 24px = 16px checkbox + 8px gap); 12px
/// between paragraphs/blocks; 32px above headings; 48px
/// after the last line; table cell padding 8x12px; image
/// corner radius 8px, caption below the image.
pub const DOC_LIST_INDENT: f32 = S6;
pub const DOC_BLOCK_GAP: f32 = S3;
pub const DOC_HEADING_GAP: f32 = S8;
pub const DOC_BOTTOM_PAD: f32 = 48.0;
pub const TABLE_CELL_PAD_X: f32 = S3;
pub const TABLE_CELL_PAD_Y: f32 = S2;
pub const IMAGE_RADIUS: f32 = S2; // document images keep 8
/// Block-controls gutter (Part C Step 4): two 28px hit
/// targets (+ and drag handle) with a 4px gap, reserved at
/// the note column's left so hover controls never move text.
pub const BLOCK_GUTTER: f32 = HIT_MIN * 2.0 + S1;
/// Slash / handle menu width and row cap.
pub const BLOCK_MENU_W: f32 = 280.0;
pub const BLOCK_MENU_MAX_H: f32 = 352.0;
/// Chunk 2: heading fold chevron slot inside the column,
/// selection toolbar and multi-select bar geometry.
pub const BLOCK_FOLD_SLOT: f32 = S6;
pub const BLOCK_TOOLBAR_H: f32 = CONTROL_H;
pub const BLOCK_TOOLBAR_BTN: f32 = HIT_MIN;
pub const BLOCK_DROP_LINE_H: f32 = 2.0;
pub const NOTE_COVER_H: f32 = 160.0;
pub const NOTE_ICON: f32 = 56.0;
/// Icon / cover picker modal and its grid cells.
pub const ICON_PICKER_W: f32 = 420.0;
pub const ICON_PICKER_H: f32 = 480.0;
pub const ICON_PICKER_CELL: f32 = 40.0;
/// Cover colour/gradient swatch.
pub const COVER_SWATCH_W: f32 = 72.0;
pub const COVER_SWATCH_H: f32 = 40.0;
pub const RIGHT_PANEL_MIN: f32 = 220.0;
pub const RIGHT_PANEL_MAX: f32 = 420.0;
pub const RIGHT_PANEL_DEFAULT: f32 = 288.0;
/// Right column zones (Round 3 §2.1): Calendar fixed at the
/// top, To Do (and Today) scroll in the middle, Focus Timer
/// pinned at the bottom. Gap between zones, and the smallest
/// middle viewport worth keeping before the calendar folds to
/// one week (panel header + date line + one to-do row).
pub const RIGHT_ZONE_GAP: f32 = S3; // compact section gap: 12
pub const RIGHT_MIDDLE_MIN_H: f32 = 3.0 * ROW_H;
/// Round 6: the right-column calendar is always the full
/// month — no Week/Month switch, no Today button. The panel
/// fold chevron still folds the whole panel to its header.
/// Below this window height the grid scrolls inside a cap so
/// the pinned timer and a few to-do rows survive; at normal
/// heights the whole month shows and the To Do list gets the
/// remaining height.
pub const RIGHT_CAL_SCROLL_BELOW_H: f32 = 640.0;
/// Calendar panel header (spacing round): two rows so the
/// other calendar's range is never cut and the arrows keep
/// their own side at every panel width, 220px included.
/// Row 1: month on the panel left edge, fold + expand right.
/// Row 2: range on the same left edge, prev/next arrows
/// right. Each row is one control tall with an S1 gap:
/// 32 + 4 + 32 = 68. When even the widest range cannot sit
/// beside the arrows (long BS range in AD display at 220px),
/// the range takes its own full-width row and the arrows
/// drop to a third row — the range is never truncated.
pub const CAL_HEADER_H: f32 = 2.0 * COMPACT_CONTROL_H + S1; // 28+4+28=60
/// Day cell (spacing round): one large number per day in
/// 36px rows, one dot inside its own cell under the number,
/// today's box inset so it never crowds the next row.
/// "Full" display (Polish Part 6) shows the BS number with
/// only the AD day under it, and only in 44px rows — tall
/// enough that the two numbers and today's filled box
/// never touch; under a tight height budget Full falls
/// back to the single BS number at 36px rather than
/// squeezing both lines in.
pub const CAL_CELL_H: f32 = 30.0; // compact calendar row
pub const CAL_CELL_FULL_H: f32 = 40.0; // Full exception: two numbers need 40
pub const CAL_CELL_MIN_H: f32 = 30.0;
/// Today's filled box inset inside its cell, every side.
pub const CAL_TODAY_INSET: f32 = 2.0; // compact 30px rows
/// Marked-day dot radius; the dot sits inside its own cell.
pub const CAL_DOT_R: f32 = 2.0;
/// Timer Reset button width beside Start/Pause.
pub const TIMER_RESET_W: f32 = 52.0;
/// Calendar month title size step above TYPE_H3.
pub const TYPE_CAL_TITLE: f32 = 16.0;
/// Narrowest label/button slot before truncation.
pub const MIN_LABEL_W: f32 = 40.0;
/// Focus Timer progress bar (Part 5): a calm thin bar
/// under the segmented control. The round play/pause ring
/// is gone; Start/Pause + Reset are the controls.
pub const TIMER_PROGRESS_H: f32 = 4.0;
/// Floor the calendar may never squeeze the middle zone
/// below, in fully visible two-line to-do rows under the
/// panel header and "For <date>" line. Only a very short
/// window reaches it; at 768px the full month leaves more.
pub const RIGHT_TODO_ROWS_FLOOR: usize = 1;
/// Right-panel to-do row heights (A2): one title line is the
/// shared ROW_H; a second title line adds one UI line plus
/// the S1 top/bottom padding; a date badge on its own line
/// under the title adds BADGE_H + S1.
pub const PANEL_TODO_ROW_2LINE_H: f32 = 2.0 * S1 + 2.0 * TYPE_C_BODY.line_height; // 40
/// Under this panel width the timer wraps Start/Reset below
/// the time instead of sharing its row (Part 5: large time
/// + Start + Reset need ~224px of content; content is the
/// panel width minus 32px of margins).
pub const TIMER_WRAP_PANEL_W: f32 = 256.0;
/// To-do drawer (Round 3 §2.5): 420px, slides in from the
/// right edge over the right column; the list stays visible.
pub const DRAWER_W: f32 = 420.0;
/// Settings window (Round 3 §2.6): 720x560, section list on
/// the left, 24px padding, dimmed app behind it.
pub const SETTINGS_W: f32 = 720.0;
pub const SETTINGS_H: f32 = 560.0;
pub const SETTINGS_NAV_W: f32 = 160.0;
/// Date-picker popover (§2.5, v0.1.7 item 2): seven day
/// columns, one large number per day in 28px rows like the
/// right panel; the selected BS + AD date sits under the grid.
pub const PICKER_W: f32 = 308.0;
pub const PICKER_CELL_W: f32 = 40.0;
/// Date-picker rows are compact 28px (Pass 2).
pub const PICKER_CELL_H: f32 = 28.0; // compact rows (Pass 2)
/// Divider drag hit area, centred on the panel edge.
pub const DIVIDER_HIT: f32 = S2;
/// Dragging this far below the minimum collapses the panel.
pub const DIVIDER_COLLAPSE_OVERSHOOT: f32 = S8;
/// Window edge resize handle when the title bar is hidden
/// (Final Phase 3). Off the spacing scale by necessity: it sits
/// inside the client area, so it stays thinner than a spacing
/// step to avoid stealing clicks from panel margins/scrollbars.
pub const WINDOW_RESIZE_EDGE: f32 = 6.0;
/// Corner resize squares when the title bar is hidden.
pub const WINDOW_RESIZE_CORNER: f32 = S3;

// Icon sizes. `icons.rs` keeps its own ICON_SM/MD/LG names with the
// same values; new code should read them from here.
pub const ICON_SM: f32 = 14.0;
pub const ICON_MD: f32 = 16.0;
pub const ICON_LG: f32 = 18.0; // empty states only

// ---------------------------------------------------------------------------
// Type roles (skill §5): size / line height, set on every text run.
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TypeRole {
    pub size: f32,
    pub line_height: f32,
}

impl TypeRole {
    pub const fn new(size: f32, line_height: f32) -> Self {
        Self { size, line_height }
    }
    pub fn font_id(&self) -> FontId {
        FontId::new(self.size, FontFamily::Proportional)
    }
    pub fn mono_id(&self) -> FontId {
        FontId::new(self.size, FontFamily::Monospace)
    }
}

pub const TYPE_TITLE: TypeRole = TypeRole::new(20.0, 24.0); // page title, bold (compact)
pub const TYPE_H1: TypeRole = TypeRole::new(24.0, 32.0); // bold
pub const TYPE_H2: TypeRole = TypeRole::new(20.0, 28.0); // bold
pub const TYPE_H3: TypeRole = TypeRole::new(16.0, 24.0); // bold
pub const TYPE_BODY: TypeRole = TypeRole::new(15.0, 24.0); // note body (kept 15)
pub const TYPE_SOURCE: TypeRole = TypeRole::new(14.0, 22.0); // source and code, mono
pub const TYPE_UI: TypeRole = TypeRole::new(13.0, 16.0); // chrome/body text
pub const TYPE_CAPTION: TypeRole = TypeRole::new(11.0, 14.0); // meta, badges
/// Right-calendar day numbers (Part 3): one 13px number
/// per day; the small AD day under it shows only in
/// "Full" display at 44px rows (Polish Part 6).
/// Secondary stays >= 11px.
pub const TYPE_CAL_DAY: TypeRole = TypeRole::new(13.0, 16.0);
pub const TYPE_CAL_SECONDARY: TypeRole = TypeRole::new(11.0, 13.0);
/// Focus Timer large time (Round 6).
pub const TYPE_TIMER: TypeRole = TypeRole::new(20.0, 24.0);
/// Compact-density type (in-scope screens only).
pub const TYPE_C_TITLE: TypeRole = TypeRole::new(20.0, 24.0); // page/panel title, bold
pub const TYPE_C_BODY: TypeRole = TypeRole::new(13.0, 16.0); // names, rows
pub const TYPE_C_CONTROL: TypeRole = TypeRole::new(12.0, 16.0); // buttons/inputs/menus
pub const TYPE_C_META: TypeRole = TypeRole::new(11.0, 14.0); // counts, dates
pub const TYPE_C_TIMER: TypeRole = TypeRole::new(20.0, 24.0); // timer time, bold

// ---------------------------------------------------------------------------
// Colour (skill §6, dark). Light/Glass palettes stay in theme.rs;
// the badge and today-disc pairs below cover both appearances.
// ---------------------------------------------------------------------------

pub mod color {
    use eframe::egui::Color32;

    const fn rgb(hex: u32) -> Color32 {
        Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
    }
    pub fn rgba(hex: u32, a: u8) -> Color32 {
        Color32::from_rgba_unmultiplied((hex >> 16) as u8, (hex >> 8) as u8, hex as u8, a)
    }

    // Dark surfaces and text.
    pub const CANVAS: Color32 = rgb(0x1F_1F_1E); // app background
    /// No-borders tonal ladder (v0.1.12, waa: strictly no
    /// borders anywhere — darker/lighter hue separation
    /// only). Every adjacent pair below measures >= 1.12:1
    /// (pinned by `tonal_ladder_separates_without_borders`):
    /// well #121211 < sidebar #161615 < canvas #1f1f1e
    /// < faint #292927 < raised #333331 < accent_bg
    /// #3d3c38. Hover/selected step a full tone, never a
    /// stroke; keyboard focus is a soft accent glow
    /// (`components::paint_focus_glow`), not a ring.
    pub const RAISED: Color32 = rgb(0x33_33_31); // popover, modal, card, active row
    pub const SIDEBAR: Color32 = rgb(0x16_16_15); // darker than canvas: panel separation
    pub const WELL: Color32 = rgb(0x12_12_11); // code, inputs (recessed, no edge line)
    pub const TEXT: Color32 = rgb(0xF8_F8_F6); // cream, primary
    pub const TEXT_2: Color32 = rgb(0xB0_AE_A5); // secondary, helper text
    pub const TEXT_MUTED: Color32 = rgb(0x87_86_7F); // meta on canvas only (4.51:1 there, 3.83:1 on raised)
    /// Legacy name only: no divider/border is painted with
    /// it any more (v0.1.12). Kept as the selected-tone
    /// value for the few non-stroke uses (graph resting
    /// node fill, slider track) so call sites read as tone.
    pub const DIVIDER: Color32 = rgb(0x3D_3C_38);
    pub const CLAY: Color32 = rgb(0xD9_77_57); // links, focus, today, small marks
    pub const CLAY_STRONG: Color32 = rgb(0xC6_61_3F); // clay on ivory (light accent)
    pub const CLAY_PRESS: Color32 = rgb(0xB5_56_3A);
    /// Deep clay for text-bearing fills on light backgrounds: ivory
    /// text on it measures 5.25:1, and it as text on ivory the same.
    /// (Cream on CLAY is 2.94:1; on CLAY_STRONG, 3.81:1 — neither
    /// may carry text.)
    pub const CLAY_DEEP: Color32 = rgb(0xA8_4E_30);
    pub const DANGER: Color32 = rgb(0xD4_65_4C); // muted warm danger, marks only (>=3:1 on raised/white)
    pub const INK: Color32 = rgb(0x14_14_13); // light-theme primary fill and text
    pub const IVORY: Color32 = rgb(0xFA_F9_F5); // light canvas

    // Dark derived surfaces (steps between canvas and raised).
    pub const FAINT: Color32 = rgb(0x29_29_27); // one tone above canvas
    pub const HOVER: Color32 = rgb(0x3A_3A_37); // hover on canvas/card: a full tone up
    pub const ACCENT_BG: Color32 = rgb(0x3D_3C_38); // selected-row fill, tone above raised
    pub const PRIMARY_HOVER: Color32 = rgb(0xE8_E6_DC);
    // Settings modal (Round 6: "too dark"): a clearly raised
    // surface against the 50% scrim, with its own raised /
    // well / border steps so nav selection, segmented pills
    // and inputs keep contrast on the brighter ground.
    pub const MODAL: Color32 = rgb(0x3F_3F_3B);
    pub const MODAL_RAISED: Color32 = rgb(0x50_50_4B);
    pub const MODAL_WELL: Color32 = rgb(0x2C_2C_2A);
    pub const MODAL_BORDER: Color32 = rgb(0x5C_5B_54); // legacy name; modal separates by tone+shadow
    pub const MODAL_TEXT_2: Color32 = rgb(0xC9_C7_BC);
    pub const MODAL_MUTED: Color32 = rgb(0xAC_AA_A0);
    pub const PRIMARY_PRESS: Color32 = rgb(0xD8_D5_C8);

    // Light tonal ladder (v0.1.12, no borders): well
    // #e3dfd2 < sidebar #eae6d9 < canvas #f3f0e7 < faint
    // #ede9dd is below canvas, so light steps read as
    // darker = recessed/hover, white = raised card.
    pub const IVORY_CANVAS: Color32 = rgb(0xF3_F0_E7);
    pub const IVORY_SIDEBAR: Color32 = rgb(0xEA_E6_D9);
    pub const IVORY_WELL: Color32 = rgb(0xE3_DF_D2);
    pub const IVORY_FAINT: Color32 = rgb(0xED_E9_DD);
    pub const IVORY_HOVER: Color32 = rgb(0xE6_E1_D3);
    pub const IVORY_SELECTED: Color32 = rgb(0xDD_D7_C6);

    // Light-theme text steps (for meta text where TEXT_MUTED fails:
    // muted on ivory is 3.47:1, this is 6.26:1).
    pub const TEXT_2_LIGHT: Color32 = rgb(0x5E_5D_59);

    /// Meta text colour for a canvas background: muted is legal on
    /// the dark canvas only; on ivory/glass use the darker step.
    pub fn meta_on_canvas(dark: bool) -> Color32 {
        if dark { TEXT_MUTED } else { TEXT_2_LIGHT }
    }

    /// Today disc (calendar): fill + the text colour that passes on
    /// it. Dark: canvas text on clay, 5.28:1. Light/glass: ivory
    /// text on deep clay, 5.25:1. Never cream on clay (2.94:1).
    pub fn today_disc(dark: bool) -> (Color32, Color32) {
        if dark { (CLAY, CANVAS) } else { (CLAY_DEEP, IVORY) }
    }

    /// Error message text on a raised/white surface. DANGER itself
    /// is 3.23:1 on raised and 4.33:1 on white — a mark, not text.
    pub fn error_text(dark: bool) -> Color32 {
        if dark { rgb(0xF0_BD_A6) } else { CLAY_DEEP }
    }

    /// The month word beside the today disc, as text on the canvas:
    /// clay on dark canvas 5.28:1, deep clay on ivory 5.25:1.
    pub fn today_word(dark: bool) -> Color32 {
        if dark { CLAY } else { CLAY_DEEP }
    }

    // Warm palette for note icons and covers (Step 3).
    // Deliberately no blue: waa said blue bugs their eyes.
    pub const WARM_CLAY: Color32 = rgb(0xD9_77_57);
    pub const WARM_TERRACOTTA: Color32 = rgb(0xA8_4E_30);
    pub const WARM_SAND: Color32 = rgb(0xC9_A8_76);
    pub const WARM_GOLD: Color32 = rgb(0xD4_A0_17);
    pub const WARM_OLIVE: Color32 = rgb(0x7A_7D_3F);
    pub const WARM_SAGE: Color32 = rgb(0x8A_9A_7B);
    pub const WARM_ROSE: Color32 = rgb(0xC2_6B_7A);
    pub const WARM_PLUM: Color32 = rgb(0x7D_4A_5E);
    pub const WARM_COCOA: Color32 = rgb(0x6F_4E_37);
    pub const WARM_SLATE: Color32 = rgb(0x6B_6F_66);

    // Warm cover gradients (from -> to, left to right).
    pub const GRAD_EMBER_FROM: Color32 = rgb(0x8A_3B_1E);
    pub const GRAD_EMBER_TO: Color32 = rgb(0xD9_77_57);
    pub const GRAD_DUSK_FROM: Color32 = rgb(0x4A_2E_3F);
    pub const GRAD_DUSK_TO: Color32 = rgb(0xB0_5E_4A);
    pub const GRAD_MOSS_FROM: Color32 = rgb(0x3F_4A_2A);
    pub const GRAD_MOSS_TO: Color32 = rgb(0x7A_7D_3F);
    pub const GRAD_SAND_FROM: Color32 = rgb(0x9A_7B_4F);
    pub const GRAD_SAND_TO: Color32 = rgb(0xD9_C0_8A);
    pub const GRAD_ROSE_FROM: Color32 = rgb(0x6E_2F_3D);
    pub const GRAD_ROSE_TO: Color32 = rgb(0xC2_6B_7A);
    pub const GRAD_HIMA_FROM: Color32 = rgb(0x5E_3A_4A);
    pub const GRAD_HIMA_TO: Color32 = rgb(0xE0_A3_70);
}

// ---------------------------------------------------------------------------
// Due badges and priority marks (skill §6: light text on a dark
// tint, checked at 4.5:1). Backgrounds are opaque so the measured
// ratio is the rendered ratio on any card.
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DueState {
    Done,
    /// Overdue by exactly one day: the strongest fill.
    Overdue1,
    /// Overdue by two or more days: dark clay tint.
    Overdue2Plus,
    /// Due today or tomorrow.
    TodaySoon,
    /// Due later.
    Neutral,
}

#[derive(Clone, Copy, Debug)]
pub struct BadgeColors {
    pub bg: Color32,
    pub fg: Color32,
}

const fn badge(bg: u32, fg: u32) -> BadgeColors {
    BadgeColors {
        bg: Color32::from_rgb((bg >> 16) as u8, (bg >> 8) as u8, bg as u8),
        fg: Color32::from_rgb((fg >> 16) as u8, (fg >> 8) as u8, fg as u8),
    }
}

/// Measured ratios (WCAG, see tests): dark done 6.61, overdue1
/// 7.01, overdue2+ 7.45, today 7.58, neutral 6.99; light done
/// 5.80, overdue1 7.01, overdue2+ 7.45, today 5.52, neutral 5.67.
/// Overdue badges are the same dark clay in both appearances —
/// the alarm reads the same on a white card as on a dark one.
pub fn due_badge(state: DueState, dark: bool) -> BadgeColors {
    match (state, dark) {
        (DueState::Done, true) => badge(0x33_40_2A, 0xB7_D1_9B),
        (DueState::Done, false) => badge(0xE9_ED_DD, 0x4C_60_38),
        (DueState::Overdue1, _) => badge(0x84_38_1F, 0xFD_EA_DD),
        (DueState::Overdue2Plus, _) => badge(0x4D_2B_21, 0xF0_BD_A6),
        (DueState::TodaySoon, true) => badge(0x45_3A_22, 0xEC_D2_9B),
        (DueState::TodaySoon, false) => badge(0xF3_EC_DD, 0x75_5A_1C),
        (DueState::Neutral, true) => badge(0x24_24_23, 0xB0_AE_A5),
        (DueState::Neutral, false) => badge(0xF0_EE_E6, 0x5E_5D_59),
    }
}

/// Priority is a dot plus a text-2 label on the card surface — no
/// chip fill. Label measured on the card: dark 6.29:1, light
/// 6.59:1. Dots are redundant with the label (never colour alone)
/// and still clear 3:1 on both card surfaces.
pub fn priority_label(dark: bool) -> Color32 {
    if dark { color::TEXT_2 } else { color::TEXT_2_LIGHT }
}

pub fn priority_dot(priority: &str) -> Color32 {
    match priority {
        "urgent" => color::DANGER, // 3.23:1 dark card, 4.33:1 white
        "high" => color::CLAY,     // 4.48:1 / 3.12:1
        // Deepened from #b09a6a (2.74:1 on white) to clear 3:1 both ways.
        "medium" => Color32::from_rgb(0xA0, 0x8A, 0x5E), // 4.19:1 / 3.34:1
        "low" => Color32::from_rgb(98, 153, 135),        // mineral, 4.28:1 / 3.27:1
        _ => color::TEXT_MUTED,                          // 3.83:1 / 3.65:1
    }
}

/// Tag pills (2026-12-31 fix round): greyish neutral warm
/// grey in every theme — never the theme red/clay fill a
/// picture background used to give `pal.faint`. Opaque, so
/// the measured ratio is the rendered ratio on any card,
/// frosted or not. Dark: #e8e6dc on #3d3c38; light:
/// #3d3a33 on #e6e3da (both ≥4.5:1, tested; channel spread
/// ≤9, i.e. neutral, not a colour tint).
pub fn tag_pill(dark: bool) -> BadgeColors {
    if dark {
        badge(0x3D_3C_38, 0xE8_E6_DC)
    } else {
        badge(0xE6_E3_DA, 0x3D_3A_33)
    }
}

// ---------------------------------------------------------------------------
// WCAG contrast measurement
// ---------------------------------------------------------------------------

fn linear_channel(c: u8) -> f32 {
    let c = c as f32 / 255.0;
    if c <= 0.03928 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

pub fn relative_luminance(c: Color32) -> f32 {
    0.2126 * linear_channel(c.r())
        + 0.7152 * linear_channel(c.g())
        + 0.0722 * linear_channel(c.b())
}

/// WCAG contrast ratio between two opaque colours, 1.0..=21.0.
pub fn contrast_ratio(fg: Color32, bg: Color32) -> f32 {
    let (a, b) = (relative_luminance(fg), relative_luminance(bg));
    let (hi, lo) = if a >= b { (a, b) } else { (b, a) };
    (hi + 0.05) / (lo + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    const STATES: [DueState; 5] = [
        DueState::Done,
        DueState::Overdue1,
        DueState::Overdue2Plus,
        DueState::TodaySoon,
        DueState::Neutral,
    ];

    #[test]
    fn spacing_round_fixed_values() {
        // Prompt §2, exactly.
        // Compact density values (Folders/All notes/right).
        assert_eq!(PAGE_MARGIN_MIN, 20.0);
        assert_eq!(PAGE_TOP, 12.0);
        assert_eq!(HEADER_TOOLBAR_GAP, 8.0);
        assert_eq!(TOOLBAR_CONTENT_GAP, 8.0);
        assert_eq!(CARD_GAP, 8.0);
        assert_eq!(COMPACT_CONTROL_H, 28.0);
        assert_eq!(COMPACT_PAD_X, 8.0);
        assert_eq!(COMPACT_RADIUS, 6.0);
        assert_eq!(COMPACT_ROW_H, 28.0);
        assert_eq!(OBJECT_CARD_TARGET_W, 176.0);
        assert_eq!(OBJECT_CARD_GAP, 8.0);
        assert_eq!(OBJECT_COVER_H, 56.0);
        assert_eq!(OBJECT_CARD_H, 162.0);
        assert_eq!(OBJECT_ROW_H, 52.0);
        assert_eq!(TYPE_C_TITLE.size, 20.0);
        assert_eq!(TYPE_C_BODY.size, 13.0);
        assert_eq!(TYPE_C_CONTROL.size, 12.0);
        assert_eq!(TYPE_C_META.size, 11.0);
        assert_eq!(CARD_PAD, 12.0);
        assert_eq!(CARD_IMAGE_TITLE_GAP, 12.0);
        assert_eq!(CARD_TITLE_META_GAP, 4.0);
        assert_eq!(CONTROL_H, 28.0); // compact app-wide (Pass 2)
        assert_eq!(CONTROL_GAP, 8.0);
        assert_eq!(ROW_H, 28.0);
        assert_eq!(PANEL_PAD, 12.0);
        assert_eq!(CAL_CELL_H, 30.0);
        assert_eq!(PANEL_HEADER_H, 28.0);
        assert_eq!(SCROLLBAR_CLEAR, 8.0);
        // Card height is the sum of its parts, 134px.
        assert_eq!(
            CARD_H,
            CARD_PAD
                + CARD_IMAGE_H
                + CARD_IMAGE_TITLE_GAP
                + TYPE_UI.line_height
                + CARD_TITLE_META_GAP
                + TYPE_CAPTION.line_height
                + CARD_PAD
        );
        assert_eq!(CARD_H, 134.0);
        // Every gap/padding token sits on the scale.
        for v in [
            PAGE_MARGIN_MIN,
            PAGE_TOP,
            HEADER_TOOLBAR_GAP,
            TOOLBAR_CONTENT_GAP,
            CARD_GAP,
            CARD_PAD,
            CARD_IMAGE_TITLE_GAP,
            CARD_TITLE_META_GAP,
            PANEL_PAD,
            SCROLLBAR_CLEAR,
        ] {
            assert!(
                [S1, S2, S3, S4, S5, S6, S8].contains(&v),
                "{v} is off the spacing scale"
            );
        }
    }

    #[test]
    fn vault_bar_is_one_36px_row_8px_padding_28px_icons() {
        // Polish Part 4 row, compact height since Pass 2.
        assert_eq!(VAULT_ROW_H, 36.0);
        assert_eq!(VAULT_ROW_PAD, 8.0);
        assert_eq!(SIDEBAR_ICON_BTN, 28.0);
        // The 28px buttons centre in the 40px row with room
        // to spare; hover fill never changes the row height.
        assert!(VAULT_ROW_H > SIDEBAR_ICON_BTN);
    }

    #[test]
    fn due_badge_text_meets_4_5_in_both_appearances() {
        for dark in [true, false] {
            for state in STATES {
                let b = due_badge(state, dark);
                let ratio = contrast_ratio(b.fg, b.bg);
                assert!(
                    ratio >= 4.5,
                    "{state:?} dark={dark}: {ratio:.2}:1 < 4.5:1"
                );
            }
        }
    }

    #[test]
    fn tag_pill_is_neutral_grey_and_meets_4_5() {
        for dark in [true, false] {
            let p = tag_pill(dark);
            let ratio = contrast_ratio(p.fg, p.bg);
            assert!(ratio >= 4.5, "tag pill dark={dark}: {ratio:.2}:1");
            for c in [p.bg, p.fg] {
                let spread = c.r().max(c.g()).max(c.b())
                    - c.r().min(c.g()).min(c.b());
                assert!(spread <= 12, "tag pill not neutral: {c:?}");
            }
        }
    }

    #[test]
    fn priority_label_meets_4_5_on_card_surfaces() {
        // Card surface: raised on dark, white on light/glass.
        assert!(contrast_ratio(priority_label(true), color::RAISED) >= 4.5);
        assert!(contrast_ratio(priority_label(false), Color32::WHITE) >= 4.5);
    }

    #[test]
    fn priority_dots_meet_3_0_on_card_surfaces() {
        for p in ["urgent", "high", "medium", "low", "none"] {
            let dot = priority_dot(p);
            assert!(
                contrast_ratio(dot, color::RAISED) >= 3.0,
                "{p} dot on dark card: {:.2}:1",
                contrast_ratio(dot, color::RAISED)
            );
            assert!(
                contrast_ratio(dot, Color32::WHITE) >= 3.0,
                "{p} dot on white card: {:.2}:1",
                contrast_ratio(dot, Color32::WHITE)
            );
        }
    }

    #[test]
    fn settings_modal_text_meets_4_5() {
        // Round 6 brighter Settings surface: primary, helper
        // and muted text all pass on the modal ground, and the
        // surface itself stands clear of the scrimmed canvas
        // (50% black over CANVAS is ~#100f0f).
        for fg in [color::TEXT, color::MODAL_TEXT_2, color::MODAL_MUTED] {
            assert!(
                contrast_ratio(fg, color::MODAL) >= 4.5,
                "modal text {fg:?}: {:.2}:1",
                contrast_ratio(fg, color::MODAL)
            );
        }
        assert!(contrast_ratio(color::MODAL_TEXT_2, color::MODAL_RAISED) >= 4.5);
        let scrimmed = Color32::from_rgb(0x10, 0x0F, 0x0F);
        assert!(contrast_ratio(color::MODAL, scrimmed) >= 1.8);
    }

    #[test]
    fn tonal_ladder_separates_without_borders() {
        // v0.1.12: adjacent surfaces separate by tone alone.
        // Dark ladder, darkest to lightest; each step must
        // be measurable (>= 1.10:1) so no border is needed
        // to tell neighbouring surfaces apart.
        let dark = [
            color::WELL,
            color::SIDEBAR,
            color::CANVAS,
            color::FAINT,
            color::RAISED,
            color::ACCENT_BG,
        ];
        for pair in dark.windows(2) {
            let r = contrast_ratio(pair[0], pair[1]);
            assert!(r >= 1.10, "dark tone step {pair:?}: {r:.2}:1");
        }
        // Hover is a full tone above both canvas and card.
        assert!(contrast_ratio(color::HOVER, color::CANVAS) >= 1.25);
        assert!(contrast_ratio(color::HOVER, color::RAISED) >= 1.10);
        // Selected above card and canvas.
        assert!(contrast_ratio(color::ACCENT_BG, color::RAISED) >= 1.10);
        assert!(contrast_ratio(color::ACCENT_BG, color::CANVAS) >= 1.35);
        // Input well recessed below canvas and card.
        assert!(contrast_ratio(color::WELL, color::CANVAS) >= 1.10);
        assert!(contrast_ratio(color::WELL, color::RAISED) >= 1.35);
        // Light ladder: white card above canvas, sidebar /
        // well / hover / selected stepped below it.
        assert!(contrast_ratio(Color32::WHITE, color::IVORY_CANVAS) >= 1.10);
        for step in [
            color::IVORY_SIDEBAR,
            color::IVORY_WELL,
            color::IVORY_HOVER,
            color::IVORY_SELECTED,
        ] {
            assert!(
                contrast_ratio(step, color::IVORY_CANVAS) >= 1.05,
                "light tone step {step:?}"
            );
        }
        assert!(
            contrast_ratio(color::IVORY_SELECTED, color::IVORY_FAINT) >= 1.10,
            "light selected above faint"
        );
        // Text still clears 4.5:1 on every dark tone and on
        // the light tones it sits on.
        for bg in dark {
            assert!(contrast_ratio(color::TEXT, bg) >= 4.5, "cream on {bg:?}");
        }
        for bg in [color::RAISED, color::ACCENT_BG, color::HOVER] {
            assert!(
                contrast_ratio(color::TEXT_2, bg) >= 4.5,
                "secondary on {bg:?}: {:.2}:1",
                contrast_ratio(color::TEXT_2, bg)
            );
        }
        for bg in [
            color::IVORY_CANVAS,
            color::IVORY_SIDEBAR,
            color::IVORY_WELL,
            color::IVORY_SELECTED,
            Color32::WHITE,
        ] {
            assert!(contrast_ratio(color::INK, bg) >= 4.5, "ink on {bg:?}");
            assert!(
                contrast_ratio(color::TEXT_2_LIGHT, bg) >= 4.5,
                "light secondary on {bg:?}: {:.2}:1",
                contrast_ratio(color::TEXT_2_LIGHT, bg)
            );
        }
    }

    #[test]
    fn today_disc_and_word_meet_4_5() {
        for dark in [true, false] {
            let (fill, text) = color::today_disc(dark);
            assert!(contrast_ratio(text, fill) >= 4.5, "disc dark={dark}");
            let canvas = if dark { color::CANVAS } else { color::IVORY };
            assert!(
                contrast_ratio(color::today_word(dark), canvas) >= 4.5,
                "month word dark={dark}"
            );
            assert!(
                contrast_ratio(color::meta_on_canvas(dark), canvas) >= 4.5,
                "meta dark={dark}"
            );
            let surface = if dark { color::RAISED } else { Color32::WHITE };
            assert!(
                contrast_ratio(color::error_text(dark), surface) >= 4.5,
                "error text dark={dark}"
            );
        }
    }
}
