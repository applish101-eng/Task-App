# Sutra — Three-Panel Workspace Redesign: Phase 1 Plan

*Phase 1 deliverable: repository audit + GitHub research + design system + phased build plan.*
*Stack is unchanged and non-negotiable: Rust + egui/eframe (glow), SQLite via rusqlite, Windows x64 only. No Tauri, no WebView, no JavaScript/HTML/CSS.*

---

## 1. Repository audit (verified 2026-11-23)

### What exists

| Crate | Size | Contents |
|---|---|---|
| `sutra-core` | 546 lines | BS↔AD calendar engine (BS 1975–2100, verified 46,022-day round-trip), HLC + sync conflict model |
| `sutra-db` | 1,566 lines | SQLite layer: migrations, transactional op-log, FTS5, backups, sync engine (`sync.rs`) |
| `sutra-native` | 609 lines | egui shell v1: 3 tabs (Pages/Tasks/Calendar), plain-text block editor with debounced autosave, embedded Noto Sans Devanagari |

### The schema is already redesign-ready

The existing migration already contains every table the redesign needs — this is mostly a UI + API build, not a data-model rebuild:

- **pages**: `parent_id` (nesting), `icon`, `cover_path`, `sort_key` (ordering), `deleted_at` (archive/trash), HLC + version columns for sync.
- **blocks**: `parent_block_id` (nested blocks/toggles), `type`, JSON content, `sort_key`.
- **projects**: name, description, color. **boards / board_columns / board_cards** all exist.
- **tasks**: `project_id`, `page_id`, `parent_task_id` (subtasks), status, priority, due dates, `completed_at`, `recurrence_json`.
- **events**: civil date + local minutes + `entered_as` (AD|BS), links to page/task.
- **page_links** (for @-mentions/backlinks), **tags / tag_links**, **reminders**, **attachments**, **settings** (key/value — layout preferences go here), **sync_ops / sync_peers / conflicts** (sync, untouched).

### Gaps to close (in phase order)

1. **DB API surface**: `sutra-db` exposes 25 public functions — pages/tasks/events/workspaces/search/backup are covered, but there are **no projects/boards API functions yet**, no page move/reorder/favorite functions, and no settings get/set helpers. Each phase adds the small API it needs; no schema rewrite.
2. **Layout**: current shell is a single tab bar + panels per tab. No left/right sidebars, no tab system for open pages, no persisted layout state.
3. **Editor**: blocks are stored as simple `{"text": ...}` lines. The rich block model (types, marks, slash commands) is Phase 4; the storage shape (one row per block, JSON content) already matches and stays.
4. **Missing small schema items** (additive migrations only, when their phase arrives): a `time_entries` table for focus/time tracking (Phase 5/7), a `favorites` marker (can ride on `settings` or a `tag_links` system tag — decide in Phase 3; no migration needed if we use a reserved tag).
5. **Inter font** is not yet embedded (egui's bundled font is the current UI font). Phase 2 embeds Inter alongside Noto Sans Devanagari, per the design system.

### Hard constraints carried into every phase

- Never reset or delete the user's database; migrations are additive, with a `VACUUM INTO` backup before any risky change.
- "Saved" is only shown after the write succeeds; autosave stays debounced + transactional with the op-log.
- Timers use wall-clock instants, never frame counts.
- No UI-thread blocking: heavy work (search indexing, sync later) stays off the frame loop.

---

## 2. GitHub research (all 7 references inspected 2026-11-23)

*Method: each repo was cloned and read directly — README, license file, source tree, last-commit date. (The GitHub API was rate-limited from this network; clones were used instead.)*

| Repo | What it is | License | Status | Verdict for Sutra |
|---|---|---|---|---|
| **orthory/gpui-notion** | Notion-like block editor in **Rust** (GPUI framework) | MIT | Active (commits 2026) | **Primary editor reference — patterns only** |
| **clawnify/OpenDocs** | Notion alternative: nested pages, block editor, slash commands (Preact + Hono + SQLite) | MIT | Active (2026-11) | **Feature/sidebar checklist reference** |
| **kjk/notionapi** | Go library + docs for Notion's private API; structured page retrieval | BSD-2 | Maintained (2026-10) | **Data-model confirmation** |
| **benborgers/potion** | Hosted reverse-engineered Notion API | MIT | **Dead** (2022; author directs users to the official API) | Cautionary: private-API dependence is a dead end |
| **notion-hacks/notion-api** | 2019 proof-of-concept CLI for Notion's private API | **None** | Abandoned (2019) | Historical only; no license = nothing reusable |
| **konstantinruge/notion-clone** | React Notion clone (block editing interactions) | **None** | Abandoned (2021) | Behavior reference only; no license = nothing reusable |
| **alexgaoth/awesome-reverse-engineered** | Curated index of reverse-engineered projects | MIT | Actively refreshed | Discovery index; nothing to import |

### What we actually take from the research

**From gpui-notion (the important one).** Its editor architecture is the blueprint for our Phase 4, translated from GPUI to egui:
- *One entity owns the document*; the document is a `Vec<Block>`; each block carries `ty: BlockType + attrs` (heading level, checked state, code language…). This maps 1:1 onto our existing `blocks` table (type + JSON content + sort key).
- Editor concerns are separate modules: `slash.rs` (command menu), `input_rules.rs` (markdown shortcuts like `# ` → H1), `history.rs` (undo/redo), `selection.rs`, `gutter.rs` (hover `+`, drag grip, block menu). Sutra's editor will use the same module split inside `sutra-native`.
- One keyboard contract for `/` commands and `@` mentions: a single filterable menu component, reused.
- Block set confirmed: paragraph, H1–H3, bullet/numbered/to-do (nested), quote, code, divider, image, callout, toggle, table.
- **We do not adopt GPUI itself** — Sutra stays on egui/eframe as specified. Only architecture and interaction patterns transfer; no code is copied (its license would allow it with attribution, but the frameworks are incompatible anyway).

**From OpenDocs.** A validation checklist for Phase 3: sidebar tree with search + favorites + expand/collapse state, page icons per page, grip-handle block drag, autosave as a single state hook. Its `schema.sql` (pages + blocks in SQLite) independently confirms our storage shape. Web stack — patterns only, no code.

**From kjk/notionapi + potion + notion-hacks.** These document Notion's internal model: a page *is* a block; content is an ordered list of child block IDs; properties live on the block record. Sutra's schema already embodies this (pages table + blocks with parent/sort keys + page_links), so no model change is needed. Their other lesson is negative and binding: **Sutra never depends on Notion's private API** — potion's abandonment is what that dependence leads to.

**Licensing rule adopted:** MIT/BSD references may inform design freely; the two no-license repos are treated as read-only behavior references — nothing copied, not even structure text.

---

## 3. Design system

**Brand**: Sutra teal accent **#0E7C6B**, used sparingly (active states, primary actions, today highlight — replacing the current ad-hoc blue). Neutral, calm, Notion-like surfaces; subtle borders; minimal shadows; no gradients, no oversized cards.

**Typography**: Inter (UI text) + Noto Sans Devanagari (Nepali) — both embedded in the binary in Phase 2. Base UI size ~13–14 px, page titles ~28 px, restrained heading scale in the editor.

**Semantic colors** (egui `Visuals` themes built in code):
- Light: background #F7F7F5 (sidebars) / #FFFFFF (centre surface), text #1F1F1F, muted #6B6B6B, border #E3E3E0, success #2E7D32, warning #B26A00, error #C62828, priority colors only on task indicators.
- Dark: background #191919 (sidebars) / #202020 (centre), text #ECECEC, muted #9B9B9B, border #2F2F2F — layered charcoals, not an inversion of light.

**Layout metrics**: left sidebar default 255 px (range 200–380), right sidebar default 295 px (range 240–420), collapsed rail 48 px. Splitters are egui panel resize handles; widths + collapse states persist in the `settings` table. Keyboard: Ctrl+B toggles left sidebar; Ctrl+Shift+B toggles right. Below ~900 px window width, sidebars auto-collapse to rails (centre always keeps a usable width).

**Interaction rules**: every control does something real; hover/active states on all nav items; context menus via egui's `context_menu`; tooltips on rail icons; save states shown as Saving… / Saved / Save failed (never optimistic).

---

## 4. Architecture for the three-panel workspace

- **Panels**: `egui::SidePanel::left/right` with `resizable(true)`; collapse swaps the panel for a fixed 48 px rail panel with icon buttons + expand control. Centre is `CentralPanel` — it expands automatically, satisfying the core layout requirement with native egui primitives (no custom framework).
- **Centre tabs**: app-owned tab model — `Vec<OpenTab>` where each tab is a view reference (Page(id) / Home / Board(id) / Project(id) / Calendar / Settings…) plus its own view state (scroll offset, editor focus block, board filter). Opening an already-open page activates its tab. Closing a tab never touches data. Tab bar supports close buttons, middle-click close, context menu (Close others), and horizontal scroll on overflow. Open tabs + active tab persist in `settings` and restore on launch.
- **Left sidebar**: header (Sutra mark, workspace name/switcher), GENERAL (Home, Search, Inbox), PRODUCTIVITY shortcuts, PRIVATE page tree (built from `pages.parent_id` + `sort_key`, expand/collapse state in memory + persisted), PROJECTS section, Favorites/Recents (recents = last-opened tab history), **+ New page** and **+ New note** buttons that create + open immediately. Page context menu: Open in new tab, Rename, Add subpage, Duplicate, Favorite, Archive (sets `deleted_at` via the existing tombstone path), Delete (with confirmation).
- **Right sidebar** (global companion, independent of centre tab): header "Today" + AD/BS date; **compact calendar** (mini month grid from `calendar.rs`, event/task dots, click sets selected date); **To-do** (tasks filtered by selected date's due date, quick-add bound to that date, checkbox toggles); **Focus timer** (Pomodoro 25/5/15 with wall-clock `Instant` math, keeps running while collapsed; scheduled Focus Timer section arrives in Phase 5 with `time_entries`). Sections individually collapsible (`CollapsingHeader`), states persisted.
- **Editor (Phase 4 shape, decided now)**: `editor/` module split mirroring the research — `document.rs` (owns `Vec<Block>`), `block.rs`, `slash.rs`, `input_rules.rs`, `history.rs`, `gutter.rs`. Rich text stored as spans in the block's JSON content (`[{t:"…", b:true}]`), still readable by the existing `extract_text`. Undo/redo is an in-memory history of document snapshots per open tab (bounded), persisted state is always the blocks table.

---

## 5. Phased build plan

- **Phase 2 — Three-panel interface** *(next)*: panels + rails + splitters + persisted layout, centre tab bar + tab model, Inter embedding, theme system (light/dark + #0E7C6B), left sidebar skeleton (nav sections + flat page list for now), right sidebar with compact calendar + today's tasks + timer placeholder replaced by a working Pomodoro. Existing Pages/Tasks/Calendar views move into centre tabs unchanged in behavior.
- **Phase 3 — Navigation & pages**: full nested page tree (expand/collapse, subpage creation, rename inline, archive/delete with confirmation, favorites, recents), New note action, page context menus, tab restoration. DB additions: page move/reorder/favorite helpers.
- **Phase 4 — Block editor**: structured blocks (paragraph, H1–H3, lists, to-do, toggle, quote, callout, divider, code), rich-text marks, slash menu, markdown input rules, gutter with drag reorder, @ page links (writes `page_links`), undo/redo, autosave states.
- **Phase 5 — Right panel completion**: date-driven to-do, quick add with due date, full Pomodoro + scheduled Focus Timer (AD/BS), `time_entries` migration, section collapse/order persistence.
- **Phase 6 — Projects & boards**: projects API + project overview tab, task views sharing one task store, Kanban with custom columns and egui drag-and-drop, card details.
- **Phase 7 — Planning**: timeline (Gantt-style custom painting), milestones, full calendar views (week/day/agenda), daily planner, time-tracking views.
- **Phase 8 — Selected extras**: goals, habits, journal, templates, inbox capture, backlinks panel — picked by usefulness at the time.
- **Phase 9 — QA**: restart persistence, DB compatibility with v1 data, Nepali rendering, timer accuracy while minimized, release build + size check.

Each phase ends the same way as before: build the Windows .exe, smoke-test what can be tested here, deliver it in chat with an honest list of what works and what doesn't.

---

## 6. Risks & open decisions

1. **egui text editing** is the biggest Phase 4 risk: egui's `TextEdit` is single-buffer; a multi-block editor means one `TextEdit` per focused block (the gpui-notion pattern — each block owns its input). Prototyping this early in Phase 4 is essential; if per-block focus handling fights us, the fallback is a hybrid (blocks rendered rich, edited one at a time) — still fully native.
2. **Drag-and-drop** in egui is manual (pointer tracking + drop targets). Page-tree drag and Kanban drag are both Phase 3/6 work items with time budgeted; context-menu "Move to" ships first as the guaranteed path.
3. **Favorites storage**: reserved system tag vs a column — decided in Phase 3; the tag approach needs no migration.
4. **Icons**: egui has no icon font built in. We will use text glyphs (✓, 📅…) sparingly in v1 of the redesign, or embed a small icon font later if the look needs it. No emoji-dependence for core nav if avoidable.
