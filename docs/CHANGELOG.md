# LifeOS changelog and features

Version history for the native app (pure Rust, egui). A release
goes out only when the owner says "release" and the version tag
is pushed; see `LifeOS-Update-Setup.md`.

## Unreleased — Editor prototype (2027-01-01, local only)

Prototype only, stop-for-approval: not pushed, tagged or
released, no exe sent. The current editor stays default.

- **Prototype editor** behind Settings > Editor >
  "Prototype editor (sample document)" or the QA hook
  `SUTRA_PROTO_EDITOR=1`. A from-scratch egui widget
  (`protoedit.rs`, no `TextEdit`) over a built-in sample
  document only — it never opens or saves a user note.
  cosmic-text 0.19 shapes every block (harfrust shaping,
  fontdb fallback; chosen over parley — see the module
  header), swash rasterizes glyphs into a cached egui
  texture per glyph. Typing, caret arrows/Home/End,
  click-to-place, drag + Shift+arrow selection with tonal
  highlight, heading, bullet list with indent, an inline
  image block the caret moves past, Devanagari conjuncts
  (तत्त्व, हिन्दी, क्षत्रिय) shaped and never split by the
  caret, 1.5px blinking caret at 1.2x font, 1.6 line
  height, 720px centred column.
- Not in the prototype: undo, IME composition, tables,
  links/pills, slash menu, autosave/byte-identical source
  sync, image drag/resize. Those are the full-editor risks
  listed in the prototype report.

## 0.1.12 — No borders, tonal separation (2027-01-01)

Version bumped to 0.1.12 locally; not pushed, tagged or
released — awaiting approval. No exe sent.

- **No borders anywhere:** every border, divider line,
  outline ring and hairline removed app-wide — cards,
  panels, inputs, menus, popups, buttons, sidebar,
  drawers, tables, calendar. Surfaces separate by tone
  alone: a strengthened ladder (well < sidebar < canvas
  < faint < raised < hover < selected, mirrored in
  light), each adjacent step at least ~1.08:1, text at
  least 4.5:1 on every tone, test-pinned. Hover and
  selection change fill tone; keyboard focus is a soft
  layered glow plus fill wash, never a ring. Menu
  dividers are reserved spacing that paints nothing.
  Tables use a filled header and alternating row fills;
  the calendar uses tonal hour bands, checker month
  cells and a today fill/disc. Links are accent text on
  a tinted fill with no underline; checkboxes are filled
  tonal boxes with a tick glyph. No layout shift: the
  space borders occupied stays reserved. Exceptions:
  graph edges (the links themselves), icon/tick glyph
  strokes, strikethrough, filled accent bars/markers,
  and the dev-only layout-debug outlines.
- **No note header box:** cover, icon, title,
  description and body flow directly on the background
  — no enclosing surface below or behind the icon.
  Clicking a note icon (note header, card badge, list
  tile) opens the icon picker directly.
- **No tag pills on gallery cards:** removed from
  All notes cards (card 162→136px, space reclaimed);
  tags remain in list/table views.
- **Tighter outline popover:** 188px wide (was 240),
  4px padding (was 16), 24px rows (was 28), 12px text,
  8px radius, tonal fill.
- QA hooks: SUTRA_QA_VAULT, SUTRA_QA_VIEW,
  SUTRA_QA_OUTLINE; SUTRA_BG_IMAGE now loads;
  SUTRA_THEME wins over the saved appearance.

## 0.1.11 — Transparent cards, edge scrollbar, smaller outline (2027-01-01)

Version bumped to 0.1.11 locally; not pushed, tagged or
released — awaiting approval. No exe sent.

- **More transparent cards:** over a picture (background
  + blur) theme, All-notes cards, Home widget cards and
  note surfaces now paint the blurred crop + the
  backdrop's own dim + a light card tint, instead of the
  menu-alpha tint over the undimmed crop. Card tint alpha
  is the smallest value (floor 72/255, vs the menu's
  186 dark / 192 light) that keeps primary text ≥4.6:1
  over the dimmed extreme pixel; at the default 70% dim
  cards sit at that floor and the picture shows through
  near backdrop strength. At lower dims the alpha rises
  only as far as contrast needs. Menus/submenus keep the
  exact subtlety from 0.1.10. Secondary/muted/meta are
  measured against the card worst case too.
- **Note scrollbar at the edge:** the note/page scroll
  area spans the full centre width, so the scrollbar
  hugs the rightmost edge of the centre area (the window
  edge when no right panel is open) instead of sitting
  inset by the reading column. The column stays centred
  inside the scroll area; the centre-margin slider now
  applies on the left only for note/page. Split's right
  pane follows the same edge rule.
- **Smaller chapter markers:** outline dashes shrink
  (S6/S4/S3 → S4/S3/S2, 1.5px stroke), only slightly
  visible at rest (secondary at 55%; current section
  full text colour, hover/open secondary), in a slim
  20px rail just left of the scrollbar strip (was a 40px
  gutter). The hover trigger never enters the scrollbar
  strip; the popover still opens 4px beside the dashes.

## 0.1.10 — Home/cards fix round (2026-12-31)

Version bumped to 0.1.10 locally; not pushed, tagged or
released — awaiting approval. No exe sent.

- **Home hero image:** Add/Change/Remove hero image on
  hover (and right-click). The chosen PNG/JPEG is copied
  into the vault `assets/` (never overwrites, same copy
  path as note covers/icons), stored as a vault-relative
  path in ui.layout, cover-fit cropped with a title
  contrast scrim (white title ≥4.5:1 over any pixel).
- **Home order:** Recent notes moved to the top (where
  the vault title + collection cards were) with New note
  / Open To Do on the right of its header; collection
  cards row removed; no dash before Overview / Calendar
  / Upcoming headings.
- **Widget cards:** S3 padding, create button full inner
  width — "Create Habit Tracker" etc. fit whole; empty
  copy wraps instead of truncating.
- **Frosted cards:** All-notes cards, Home widget cards
  and note surfaces use the submenu's subtle frosted
  transparency over a picture background (blurred crop +
  same tint, no live blur, never opaque black); plain/
  solid themes get a tinted surface. Buttons/inputs over
  a custom background are tinted steps of the same
  surface. Text measured ≥4.5:1 over the worst pixel.
- **Tag pills:** greyish neutral warm grey in every
  theme (never theme red/clay), ≥4.5:1.
- **Icon bottom-left:** object icon badge at the card
  cover's bottom-left and overlapping the note cover's
  bottom edge at the title edge; per-object cover shows
  on the card, note header and behind the description
  (contrast scrim).
- **Row ⋮:** middle-column and sidebar note rows show ⋮
  on hover anywhere on the row area (reserved slot, no
  layout shift).

## 0.1.9 — Overhaul Pass 2: app-wide design consistency (2026-12-31)

Version bumped to 0.1.9 locally; not pushed, tagged or
released — awaiting approval. No behaviour or data
changes; every screen now speaks the one compact system
that All notes / the right column proved first.

- **Compact density everywhere:** Home, To Do, Kanban,
  Schedule, List, Calendar, All notes, note, Graph,
  search, settings, drawers, menus and the sidebar use
  28px controls, 12px control text, 8px side padding,
  radius 6, 28px rows, 14-16px icons, page title 20 /
  body 13 / meta 11, page margin 20, top 12, gaps 8,
  sections 12. Note text stays 15/24. The base tokens
  are the compact values; the `*_c` variants are aliases
  of the same metrics — one system, not two. Spacing
  comes from the tokens module only.
- **Vertical ⋮ everywhere:** one shared 28x28 menu
  button in headers, cards and rows (to-do rows, Kanban
  column headers and cards, Schedule/List cards,
  sidebar Pinned/Recent, note header), slot always
  reserved, glyph on hover/selection, grouped menu with
  destructive last, same items as right-click. No
  horizontal "..." anywhere.
- **One card language:** cover on top when present,
  title + ⋮ at the right of the title row, meta below,
  no "Note" type header, border reserved so hover
  changes colour only. Popups/drawers/menus/search/
  settings stay themed/frosted. One left edge per
  column; hover never shifts layout.
- Sidebar rows 28px; centre margin default 20px (app
  views fixed at 20, note/page keep the Settings
  slider); drawer padding 20; Sync window tokenised.

## Unreleased — Overhaul Pass 1: middle column + Home dashboard (2026-12-31)

Not pushed, tagged or released — awaiting approval.
Editor, calendar and graph behaviour unchanged.

- **Middle column:** note/object list between the left
  sidebar and the open note, **closed by default**,
  toggled from the sidebar list button or Ctrl+Shift+L
  and remembered. Compact rows (title, edited date,
  one-line preview, pin mark, reserved ⋮), selected
  highlight, click opens, search/filter inside the
  column, Pinned → Recent → last-edited ordering. At
  narrow widths (800px) it overlays the centre instead
  of squeezing the note; Esc, outside click or opening
  a note dismisses the overlay without forgetting the
  saved choice.
- **Home dashboard (lofi style):** cover hero (custom
  background when set, else a muted warm gradient) with
  a big title, then collection cards — Daily / Planners
  / Personal / Goals when real tagged objects back them,
  otherwise the largest real collections, then Pinned /
  Recent / Unlinked / All objects. Cards use the
  All-notes language (cover, title + ⋮, object/link
  counts, linked objects under the card); click opens
  All notes filtered to that collection. Below:
  Overview (real dated to-dos + quick-add, Overdue and
  Today kept), Calendar + Upcoming (real events and
  due to-dos, next 7 days), and Habit / Meal / Shopping
  / Finance widget cards **only when a real object
  backs them** — otherwise an honest empty card with a
  Create action. No dummy data anywhere.

## Unreleased — Anytype objects: All notes redesign (2026-12-31)

All notes scope only; other screens unchanged. Not
pushed, tagged or released — awaiting approval.

- **No folders, no file-manager grid:** the Finder grid
  and Folders view are gone. Everything is an object
  (note) linked with `[[wikilinks]]`; folders on disk
  are untouched storage and appear only as a small
  collection/tag label. Frontmatter `tags:` win when
  present.
- **Gallery:** tight dark cards (176px target, 194px
  high, 8px gaps/padding) — icon + type header, cover
  on top (real cover, else a muted warm gradient +
  icon), title, one-line preview, tag pills, link
  count · edited date, ⋮ menu. 4 columns at 1365px,
  3 at 800px.
- **List:** Integrations style — icon tile, title,
  one-line muted description, links/date meta, chevron;
  two columns when wide, one when narrow. **Table:**
  name, collection, links, edited.
- **Tabs** All / Pinned / Recent / Unlinked with search,
  sort (incl. links) and view switcher in one compact
  toolbar; count beside the tabs. Click opens the
  object, Ctrl+click multi-selects. ⋮ menu: open/pin,
  Links & backlinks detail, local graph,
  rename/duplicate/export, delete to Trash last.
  Saved folder-era view/layout/sort choices migrate.

## Unreleased — Compact density: Folders / All notes / right column (2026-12-31)

Layout only, no new features, and only those screens — the
rest of the app keeps the 32px control system until this is
approved. Not pushed, tagged or released.

- **Density:** controls/buttons/search/dropdowns 28px high,
  12px text, 8px side padding, radius 6; list/menu/to-do
  rows 28px; icons 14–16px; page title 20, body 13, meta
  11; page margin 20, top 12, gaps 8, sections 12. Note
  text is unchanged.
- **Folders / All notes:** big cards, borders and grey
  thumbnail boxes are gone. Grid is Finder cells 112×100
  with 8px gaps, as many per row as fit: 48px folder/note
  icon (custom emoji/folder icons at 48 too), name centred
  under it on up to two lines (tooltip only when cut),
  count/date small and muted below; hover faint fill,
  selected stronger fill; click selects, double-click or
  Enter opens. One 28px header toolbar row — pill,
  breadcrumb, search, sort, view, New folder, New note, ⋮
  menu — wrapping to two tidy rows when narrow; the count
  sits in small muted text below the items. List/Table
  rows are 28px with 16px icons.
- **Menu button:** vertical ⋮, one shared 28×28 button in
  the header, grid cells and rows, opening beside the
  button inside the window; same menu as right-click.
- **Right column:** panel headers 28px, To Do rows 28px,
  calendar rows 30px with the dot inside the cell (Full
  display keeps 40px two-number rows), one left edge at
  12px padding. More to-do rows fit at 768px than before.
- **Layout debug:** Ctrl+Shift+D still outlines the boxes
  with pixel labels.

## Unreleased — Spacing round: Folders + right column (2026-12-31)

Layout only, no new features. Fixed spacing values live in
`tokens.rs`; other screens keep their spacing until their
round. Not pushed, tagged or released.

- **Folders:** cards are 140px with title then one meta line
  ("3 notes · Yesterday"); pill left, "New folder" + "New
  note" + "..." together right; breadcrumb on the same left
  edge as search and cards with no back arrow at the root;
  search/sort/view one 32px row ending on the cards' right
  edge; tooltips only for cut-off text or icon buttons;
  scrollbar 8px clear of the card edge. Page margin equal
  both sides (32px floor), top 24, header→toolbar 16,
  toolbar→content 16.
- **Right column:** panel padding 16 with one left edge for
  panel headers, the "For <date>" line, checkboxes and the
  timer; calendar range on its own row beside the arrows,
  never cut at any panel width down to 220px; calendar rows
  36px with the dot inside its cell and today's box inset;
  the To Do fade starts below the last whole row, never
  through its text.
- **Layout debug:** Ctrl+Shift+D outlines the Folders and
  right-column boxes with padding/gaps in pixels (hidden,
  not persisted).

## 0.1.8 — Polish Parts 1–7 + Graph (2026-12-31)

Version bumped to 0.1.8 locally; not pushed, tagged or
released until the owner says "release". Parts 1, 5 and
Graph are detailed in the sections below.

- **Part 2 — outline timing:** the note outline opens only
  when the pointer is on the dashes themselves (their own
  bounds + 8px), after a 150ms rest; closes ~300ms after
  leaving; the gap to the popup still counts once open.
  Hovering below the dashes no longer opens it.
- **Part 3 — themed popups and menus:** Settings, drawers,
  menus, search, pickers and confirmations follow the
  chosen background — frosted from the already blurred
  background image plus a theme tint (plain colour themes
  get a tinted surface), soft border, shadow, 12px radius,
  dim behind dialogs, text at 4.5:1, no live blur per
  frame. Menus have an icon on every item, grouped with
  dividers (open/pin; edit/move/duplicate; destructive
  last in warning colour), no box around each item.
- **Part 4 — vault bar:** bottom-left is one 40px row,
  8px padding, 28px icons.
- **Part 6 — right column:** Calendar "Full" shows only
  the AD day under each BS number ("16", not "16/12") in
  44px rows so numbers and today's box never touch; the
  selected-day date line under the grid is removed. Panel
  headers lose the "..." menu and "Close panel" — one
  fixed-box icon instead: expand detaches, compress docks
  back, with a tooltip; panels show/hide from top icons.
- **Part 7 — skill:** ui-ux-master gains a "Layout
  stability" section (no layout shift; reserve space;
  colour-only hover/focus; fixed-box chevrons; frame-by-
  frame fold/hover/menu checks) plus the themed-popup and
  grouped-menu rules; lifeos-ui-master updated to match.

### Polish Part 5 (in 0.1.8): All notes, two views (2026-12-31)

- All notes gets a pill switch at the top left:
  **Folders | All notes**, remembered. The folder chips
  are gone.
- **Folders:** folders are items with recursive note
  counts; open one to see its subfolders and notes, with
  a breadcrumb path (and Back) to return. New folder/note,
  rename, move (menu or drag onto a folder / path
  segment) and delete all live here; clashes are refused,
  never overwritten.
- **All notes:** every note in one place.
- Both views offer **Grid** (cover or icon, title, first
  lines), **List** (title, preview, date) and **Table**
  (name, folder, edited; header sorts). Search and sort
  (name, edited, created, folder — either direction) sit
  in one toolbar with the layout switch; view, layout and
  sort choices are remembered. Search in Folders covers
  the open folder and its subfolders and can jump to a
  folder by name.
- Keyboard arrows (grid-aware), Enter, Delete, Backspace
  up a folder, Ctrl+click multi-select and drag-to-move
  keep working in every layout. All layouts are
  virtualised and previews/covers load only for visible
  items, so 2,000 notes stay fast. Hover/selection change
  colour only; cover, pin, date and Clear slots are
  reserved so nothing shifts.

### Graph view (in 0.1.8) (2026-12-31)

- New Graph destination (sidebar, Ctrl+K): one dot per
  note, lines for [[wikilinks]] and Markdown .md links,
  dot size by link count, colour by top-level folder,
  missing linked notes faded with a click-to-create offer.
- Force-directed layout that settles and stops (no redraw
  when settled; Animations Off settles instantly). Drag
  dots, pan, scroll/pinch zoom, Reset view; hover lights
  neighbours and fades the rest; click a dot to open it;
  names by zoom/hover. Keyboard arrows pan, +/- zoom,
  0 resets.
- Hideable controls: search, folder filter, show-unlinked
  toggle, spacing / link strength / dot size sliders,
  Reset layout, Refresh. Local graph (1-3 steps) from the
  header toggle or a note's right-click menu.
- Scanning runs off-thread and only visible dots/lines
  paint (tested at 2,000 notes). Zoom, filters and dot
  positions persist per vault in `.lifeos/graph.json`;
  rescans merge by note, so updates never reshuffle.

### Polish Part 1 (in 0.1.8): stable typing, no symbols (2026-12-31)

- **Bullet-add shake fixed.** Cause: the TextEdit mutated
  its buffer before our layouter ran, so every keystroke
  drew one frame with a plain layout (list indent, block
  gaps and image heights dropped; measured +11px content
  jump and −14px following-paragraph jump at 30fps), then
  the correct layout next frame. Typing/paste/Enter/
  Backspace/Delete are now applied to the Markdown source
  before the TextEdit sees them, so the buffer always
  equals the display and no wrong-layout frame exists.
- Markdown symbols are never shown in the normal view,
  even on the cursor line: headings, bullets, checkboxes,
  quotes, bold/italic/strike/code, links and images stay
  formatted while editing. Backspace at a heading/bullet/
  checkbox/quote/number start turns it back into text.
  Source view still shows raw Markdown; notes stay plain
  .md, untouched lines byte-identical. (A table row being
  edited still shows its raw cells.)
- Links are pills (icon + name, bare URLs show the host
  only); click for Open / Edit / Copy link / Remove link,
  Ctrl+click opens directly.
- Images show only the picture, on the cursor line too;
  corner resize + Left/Centre/Right/Full save as
  `![caption|center|400](path)` (embeds keep `![[…]]`).
- Text cursor 1.5px, 1.2× the font at the cursor, never
  stretched by an image row.
- "Export a copy as .md" in note right-click menus
  (sidebar and All notes).
- Layout stability: calendar header reserves the widest
  month title and the unfolded arrow group, so chevron
  month-stepping and folding never shift the title;
  editor fold chevrons rotate in a fixed box, hover is
  colour only.

## Unreleased — v0.1.7 Parts B + C: visible bugs, motion, consistency (2026-12-30)

- Long note titles wrap; Add icon/cover/description hover
  row has a reserved 32px row (fully visible, no layout
  shift, with or without cover/icon).
- Kanban "Add a card…" never covers the last card (gap +
  fade); column rename field clipped to its column.
- "..." menus stay inside the window (timer menu included).
- Below 860px the left sidebar auto-rails without
  overwriting the saved choice; Kanban keeps ≥2 columns
  at 800px.
- Right To Do list fades at the bottom when more is below.
- Outline lists headings only. Missing image says
  "Image missing" once loading ends.
- Manage Recent/Pinned stale entries (deleted notes) are
  removed. Manage split into Trash / Lists / Layout /
  Files and devices, buttons aligned in columns;
  priorities, categories and timer presets marked
  "This device only".
- Shortcuts page updated (Ctrl+Z, Delete, Ctrl+click).
- Folds: 300ms ease-in-out, panel content clipped at full
  width (no squeezed titles), fold height capped at the
  visible height so tall scroll bodies glide instead of
  vanishing. Tick: draw, strike, then row slides.
- One Undo toast wording everywhere.
- To Do: arrows + Enter, Delete asks, Ctrl+click
  multi-select with bulk Move/Delete/Clear (reserved bar,
  no row shift), Ctrl+A selects visible.
- Proof: partB-*/partC-* screenshots and
  partC-collapse-tick-30fps.mp4 + partD-editor-30fps.mp4
  in ~/workspace/tmp-downloads. Heading fold in the
  editor is still instant (known limit).

## Unreleased — v0.1.7 editor: image resize/align, cursor (2026-12-30)

- Whole-line images are selectable: corner handles resize
  with proportions kept, max column width, width shown
  while dragging ("300 px"), double-click a handle back
  to original/column width. Alignment toolbar on its own
  line above the image: Left / Centre / Right / Full /
  Replace / Delete; the caption follows the alignment.
- Saved in Obsidian format `![caption|center|400](path)`;
  only the image line is rewritten, other lines stay
  byte-identical. `![[image]]` embeds render too and keep
  their form (`![[path|caption|right|300]]`).
- Text cursor is 1.5px wide and 1.2x the font size,
  centred vertically — in headings, lists, tables, code
  and beside inline images, never image-row tall. Gentle
  fade blink, solid while typing.
- Fixed reserve-height paint artifacts: inline-code
  backgrounds no longer stretch into tall black blocks
  and link underlines sit under the link text on lines
  whose raw form wraps taller.

## Unreleased — v0.1.7 Part A: calendar fixes (2026-12-30)

- Right Calendar header: month left, arrows + "..." right
  with at least 8px clear at every width from the 220px
  panel minimum; when one row cannot hold fold + month +
  arrows, the header takes two rows (month + "...", then
  the other calendar's range + arrows) instead of the
  month running into the left arrow.
- Date picker: one large number per day like the right
  panel (no stacked BS/AD numbers colliding); the
  selected date in BS and AD sits in one line under the
  grid.
- Week all-day row: narrow columns show one count chip
  per day ("4 to-dos") opening a popup with full titles;
  full title in tooltips; "+N more" is clickable too.
- Week and Day open with the current time about one
  third down, including when returning to Calendar.
- Month: pills use the full cell width, as many rows as
  fit, AD date beside the BS number, "+N more" popup
  with everything that day.
- Event editor: calendar buttons open the date picker
  for start/end, clock buttons open a half-hour time
  list; typing dates/times stays possible.
- Timed events resize by dragging the lower edge
  (15-minute snap, live preview, persisted, Undo toast).
- Update check verifies GitHub's certificate with the
  platform store (Windows certificate store on Windows)
  instead of only bundled Mozilla roots, so TLS
  interception the OS trusts no longer fails the check;
  minisign + SHA-256 still gate the download.
- Saturday tint unchanged. Proof: partA-*.png
  screenshots (1365x768, 800x768, 220px right panel,
  popups, pickers, resize before/after).

## Unreleased — Icon refresh (2026-12-30)

- Lucide set expanded 70 → 151 glyphs (81 added, 31 refreshed to
  exact upstream paths; ISC licence already committed, verified
  byte-identical to upstream). One stroke weight, 14/16/18.
- Icon picker: 38 → 119 icons with category chips (Essentials /
  Work / Life / Media / Symbols), search across all categories,
  Recent, Remove, selected ring. Emoji/Upload tabs unchanged.
- Folder icons now show on All notes folder chips and are set
  from the chip menu (Change folder icon); note icons keep
  showing in sidebar Pinned/Recent, All notes, Ctrl+K, Home.
- Manage ↑/↓/✕ and menu ✓ text glyphs replaced with Lucide
  icons. Audit/proof: docs/ICONS.md.

## Unreleased — Part 6: everything can be added, edited and deleted (2026-12-30)

- Settings → Manage: one Trash (notes, files, to-dos, events;
  Restore, Delete forever and Empty Trash only on ask +
  confirmation), priorities and event categories (add, rename
  with cascade, recolour, reorder, delete asks what replaces
  it, restore defaults), timer presets (name + minutes; the
  first three are the timer segments), sidebar rows (show,
  hide, reorder, rename, restore default; Home always works
  via Ctrl+H), right panels (show/hide/reorder/restore
  default), pinned/recent (reorder, unpin, remove one, clear
  Recent), vaults (rename in the app, remove from list —
  files never deleted), saved backgrounds, attachments
  (rename with link rewrite, replace, remove, unused list),
  synced devices (rename, unpair).
- Duplicate everywhere it was missing: notes, folders,
  to-dos (every row menu), events. Kanban columns recolour
  from their menu. All notes: Ctrl+click multi-select with
  move/delete together; its Trash is the same one Trash.
- Other deletes offer Undo (toast + Ctrl+Z for the last
  action when no text field owns it). BS/AD data stays
  uneditable. Database migration v5 (labels, timer presets,
  column colour) backs up first and aborts untouched if the
  backup cannot be verified.
- Inventory before / proof after: docs/PART6-INVENTORY.md,
  docs/PART6-PROOF.md.

## Unreleased — Sidebar Parts 3+4+5: calendar, document, timer (2026-12-30)

- Calendar panel: one large 13px day number per cell in
  32px rows (BS by default, AD per Settings > Calendar
  dates), one dot under the number for days with items,
  today filled, selected day's BS + AD date in one line
  under the grid. "Full" shows both dates only in 40px
  rows with clear space; under height pressure it falls
  back to the single BS number to protect to-do rows
  (at 1365x768 with To Do + Timer open: 4 two-line /
  6 single-line to-do rows in a five-week month, 3 / 5
  in a six-week month). Header: month on one line, the
  other calendar's range small below, arrows right with
  8px gaps. Full month and fold-to-header kept.
- Document: reading column max 680px centred in the
  centre area. Tables are a real grid in the normal text
  font — clear cell borders, 8x12px cell padding, header
  row lightly filled, columns aligned exactly, long
  cells wrap; editing a row shows its raw Markdown and
  leaves untouched rows byte-identical. Bullets/numbers
  indent 24px per level; checkboxes are the shared 16px
  box, clickable, 8px gap. Whole-line images render at
  max column width with 8px radius and the caption below
  the image; small inline images sit in a 40px segment
  so they do not stretch the line badly. 12px between
  paragraphs/blocks, 32px above headings, 48px after
  the last line.
- Timer: the round play button is gone. Segmented
  Focus/Short/Long, a calm thin progress bar, large
  time, Start/Pause and Reset.

## Unreleased — Sidebar Part 2: All notes page (2026-12-30)

- All notes is a full page: title, count, New note; search
  titles and text with the matching line under each result;
  folder filter chips from the real folders including
  subfolders ("All" first, then Vault root; chips wrap with
  More/Less; a folder chip includes its subfolders and its
  count matches the list).
- Columns icon+name / folder / last edited (BS date, AD in
  the tooltip); click a header to sort, choice remembered
  in `ui.layout`. Arrows/PageUp/PageDown/Home/End move,
  Enter opens, Delete asks first.
- Manage folders here: new (including subfolders), rename,
  delete (to `.trash/`); drag a note onto a chip to move it
  — a name clash is refused, never overwritten. Right-click
  a note for Open / Pin / Rename / Move to… / Delete….
- Trash view from "...": list, Restore (to the vault root,
  clash refused), Delete forever with confirmation. Part 6
  unifies Trash app-wide later.
- Empty, folder-empty and no-result states say what to do
  next. Fast with 2,000 notes: cached index, off-thread
  debounced search, virtualised rows.
- Ctrl+K everywhere: notes, to-dos and the five views,
  recent items first (stale recents dropped); palette
  search is off-thread and debounced too.

## 0.1.4 — Round 6 (2026-12-29)

### Continuous editor (replaces block controls)
- The note body is one Obsidian-style continuous text
  surface: formatted everywhere, Markdown symbols only on
  the cursor line, no hover +, drag handles, multi-select
  or block gaps. Plain Markdown storage; untouched lines
  stay byte-identical; autosave stays atomic with the
  changed-on-disk guard; IME composing suppresses sync.
- `/` menu: New note (same folder + link), Link to note,
  Web link, Image (`assets/`), Basics (text, H1-H3,
  bullet, numbered, checkbox, quote, code, divider,
  table, toggle); filter, arrows/Enter/Esc; never in code
  blocks or URLs.
- `[[wikilinks]]`: search existing + create new (never
  overwrites), missing links distinct with a create offer
  on click, rename/move rewrites links across the vault.
- Kept: list continuation, Tab/Shift+Tab, clickable
  checkboxes, selection toolbar, undo/redo, paste + image
  paste/drop to `assets/`, heading/toggle folding,
  title/icon/cover/description, Source, Split (right pane
  continuous), outline.
- Honest limits: whole-line images render in a fixed
  168px row, images inside a paragraph stay a `■ alt`
  placeholder; tables are monospace rows, not a grid.


### Chunk 2: left sidebar plain sections
- No raised rounded widget blocks. The left sidebar is plain
  sections: a small muted section label (subtle fold chevron at
  its left, **+** and **...** on hover), plain icon+name rows,
  hover fill only, warm fill on the active note, clay dot on a
  folded section holding the open note.
- Kept: fold (gliding), layouts (Tree / Compact / Detailed /
  Link), item limits + Show all, right-click menus, drag a
  file/folder onto a section or folder row to move it (never
  overwrites), empty states, edit-mode grip drag-reorder with
  eye show/hide and Layout/Limit menus (edit rows are plain
  too). At 1365x768 five sections show in full, a sixth
  partly.
- One top icon row: **Edit widgets** (sliders icon) at the
  top-left, then Home / Kanban / To Do / Calendar, with
  **Search** and **New note** at the right end. Compact 28px
  icon buttons so seven actions share one row at the default
  232px sidebar; below ~220px Search / New note wrap to a
  second row instead of clipping. The old full-width
  Edit widgets button is gone.
- Vault + Settings are pinned to a bottom row: vault name +
  status dot on the left, collapse + Settings gear on the
  right, hairline above. The vault switcher opens directly
  **above** the row (4px gap, one hover area, click pins,
  Esc / outside click closes). The old top vault card is gone.
- Smooth panel collapse and section fold glides unchanged;
  no black gap while resizing.

### Chunk 1: right calendar, timer, Settings
- Full-month right calendar, focus timer ring, brighter
  Settings (commit `615a7a1`).

## Earlier
- 0.1.3 — Round 5: smooth collapsing with rotating chevrons
  and no black gap, one navigation row, denser sidebar, note
  page starts higher, toolbar/table/to-do row floors, vault
  card and calendar header overlap fixes.
- 0.1.2 — first in-app update release (signed updates from
  Settings > Updates).
- 0.1.1 — baked-in update signing key, update setup doc.
- Part C — sidebar widgets with layouts/limits/edit mode,
  note icon/cover/description header, block controls (slash
  menu, drag reorder, nest, multi-select, selection toolbar,
  folding headings, image drop/paste).
- Round 3 — right column zones (Calendar top, To Do middle,
  Focus Timer pinned), Kanban/Schedule/Home/to-do drawer/
  Settings layouts, Off/Subtle/Lively motion.

## Features (current)
- Notes as plain `.md` files in a vault you own; continuous
  live-preview editing (symbols only on the cursor line,
  `/` insert menu, `[[wikilinks]]`), Source/Split views,
  autosave with
  external-edit conflict guard, frontmatter icon/cover/
  description, search (Ctrl+K), outline.
- One to-do dataset across Kanban, To Do, Schedule, Calendar
  and the right panel; complete <-> Done both ways.
- Dual Bikram Sambat / Gregorian calendar, BS first.
- Sidebar sections per folder (auto-created), Pinned, Recent,
  Notes, Trash; drag-move with no-overwrite rule.
- Focus timer, themes (warm dark default), animations
  Off/Subtle/Lively, hide-title-bar mode.
- Direct device sync over Tailscale; signed in-app updates
  (Windows first).
