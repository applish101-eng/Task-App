# Sutra — Architecture & Phase 0 Report

**Product (working name): Sutra** — a *sūtra* is a thread: the thread that ties
pages, tasks and time together. Offline-first personal workspace for notes,
tasks, Kanban boards and a dual Bikram Sambat (BS) / Gregorian (AD) calendar.
No account, no cloud, no telemetry. Data lives in a local SQLite database on
each device and syncs directly between the user's own devices over local Wi-Fi.

Status key: ✅ implemented & tested · 🟡 scaffolded, not yet functional ·
⬜ planned for the phase noted. Nothing below is claimed done unless marked ✅
and backed by a test or command in §14.

---

## 1. Technology stack — final selection (verified 20 Nov 2026)

| Layer | Choice | Version (verified) | Why |
|---|---|---|---|
| Shell | Tauri 2 | 2.12.x (CLI 2.12.6 in this repo; stable since 2 Oct 2024) | One Rust + web codebase for Windows/macOS/Linux/Android/iOS; small binaries; capability-based permission model. |
| Backend | Rust | 1.100 stable (installed here) | All data, sync, calendar and file logic. |
| Frontend | React + TypeScript | React 19.3, TS 7.0 | Ecosystem + TipTap/dnd-kit support. |
| Bundler | Vite | 8.3 | Tauri's recommended dev flow, fixed port 1420. |
| Styling | Tailwind CSS | 4.3 (`@tailwindcss/vite`) + CSS design tokens | Tokens own the theme; Tailwind is layout utility only. |
| Database | SQLite via **rusqlite** (bundled) | rusqlite 0.40, SQLite compiled in | See deviation note below. WAL, FTS5, `VACUUM INTO` backups. |
| Editor | TipTap 3 (ProseMirror) | Phase 2 | Headless, block model maps 1:1 to our `blocks` table. Phase 1 ships a simple block editor on the same block model. |
| Icons | Lucide (`lucide-react`) | 1.77 | Single outline style. |
| Drag & drop | `@dnd-kit` | Phase 3 | Accessible, touch-friendly. Phase 1 board uses native HTML5 DnD + a select-menu fallback for touch. |
| Calendar (JS) | `@inicrea/bikram-sambat-core` | 0.1.3 | Zero-dep TS; table generated from a Rust engine; verified below. |
| Calendar (Rust) | Own table-driven module in `sutra-core` | ✅ | Dataset generated from the same verified table; identical golden tests. |
| Discovery | `mdns-sd` (Rust) + platform Bonjour on iOS | Phase 4 | See §6 — iOS is the exception that forces a split implementation. |
| Sync transport | TCP + TLS 1.3 (`rustls`) with pairing keys | Phase 4 | Established crypto only; keys in OS keychain/keystore. |
| Notifications | `tauri-plugin-notification` | 2.x | Only official plugin verified to support all five platforms. |
| Secure storage | `tauri-plugin-store` for non-secrets; OS keychain via platform APIs for pairing keys | Phase 4/5 | No secrets in SQLite or logs. |

**Deviation from the suggested stack — rusqlite over SQLx.** The brief allowed
either. rusqlite is the standard choice for embedded SQLite in a desktop app:
synchronous (SQLite is in-process; there is no network latency for async to
hide), ~10 crates of dependency tree vs SQLx's async runtime stack, direct
access to WAL/backup APIs, and no compile-time database needed for macro
checks. All DB access is funneled through one mutex-guarded connection in
`sutra-db`, called from Tauri commands via `spawn_blocking`-style discipline,
so the UI thread never blocks on disk. SQLx would be the right choice if Sutra
ever grew a server — it is explicitly not growing one.

**Not used, deliberately:** `tauri-plugin-sql` (would let the frontend run raw
SQL, bypassing the repository/op-log discipline), Electron (no mobile),
any cloud sync SDK, any analytics.

## 2. System architecture

```
┌──────────────────────────── one process per device ───────────────────────────┐
│  WebView UI (React/TS)                                                        │
│    views · components · design tokens · NO business rules, NO raw SQL         │
│         │ typed invoke() commands + events                                    │
│  Tauri 2 shell (src-tauri)                                                    │
│    command handlers · window/notification plugins · capability ACL            │
│         │ direct Rust calls                                                   │
│  sutra-db   — SQLite repository: transactions, migrations, FTS5, backups      │
│  sutra-core — pure logic: BS/AD calendar, HLC, conflict model, domain types   │
│  sync engine (Phase 4) — mDNS/Bonjour discovery, pairing, TLS, op exchange    │
│  files — app-data dir: sutra.db · attachments/ (content-hashed) · backups/    │
└───────────────────────────────────────────────────────────────────────────────┘
```

Clean-architecture boundaries: UI → commands → repository/core. `sutra-core`
has **zero dependencies and no I/O**, so the calendar and conflict logic test
identically on every platform with plain `cargo test`. Platform-specific code
(notifications scheduling quirks, Bonjour on iOS, Android local-network
permission) is isolated behind small per-platform modules in the shell.

## 3. Data model & schema

Full DDL: `crates/sutra-db/migrations/0001_init.sql` (27 tables incl. FTS5
virtual table). Principles:

- Every syncable row has a **UUID primary key** (never a rowid), `created_at`,
  `updated_at`, HLC fields, `last_op_id`, `version`, and `deleted_at`
  (tombstone). Deletes are soft until every paired peer has acked the
  tombstone and a retention window passes.
- Entities: `workspaces, devices, pages, blocks, projects, tasks, boards,
  board_columns, board_cards, events, reminders, tags, tag_links, page_links,
  attachments, sync_ops, sync_peers, sync_cursors, conflicts, settings,
  app_meta, search_index (FTS5)`.
- A board card is a **placement** of a task/page (`board_cards.task_id`),
  never a copy — one task, many views, no divergence.
- Page content is **blocks** (one row per block, ProseMirror JSON in
  `content_json`). Block granularity is what makes safe sync merging possible.
- Dates: instants are UTC ms; **civil dates are stored as AD `YYYY-MM-DD`
  text + local minutes + `entered_as` ('AD'|'BS')**. All-day events never pass
  through UTC, so they cannot shift a day. Default timezone Asia/Kathmandu,
  per-workspace configurable.
- Attachments are files in an app-managed directory, referenced by row with
  `sha256` (dedupes identical files); bytes never live in SQLite rows.

## 4. Offline-first & database safety ✅ (foundation)

- WAL mode, `foreign_keys = ON`, `synchronous = NORMAL`, 5 s busy timeout —
  set in `sutra-db::configure`.
- **Every mutation = one transaction** containing the row change, its
  `sync_ops` append, and its FTS update. Verified by test: an FK-violating
  write leaves zero partial state.
- Migrations are versioned (`schema_migrations`), transactional, idempotent.
  A failed migration rolls back; the app reports and stops — it never resets
  the database. Destructive future migrations must first take a verified
  backup (hook point documented in `sutra-db`).
- Backups use `VACUUM INTO` (SQLite's own machinery), never a raw copy of a
  live WAL file; a backup is only "good" after the restored copy passes
  `integrity_check` + `foreign_key_check` — both implemented and tested.
- No `unwrap()` on DB paths; errors return as `DbError` and surface in the UI.
  The UI shows "Saved" only after the write resolves.

## 5. Synchronization design (Phase 4 — model ✅, transport ⬜)

**Model (implemented & tested in `sutra-core::sync_model`):**

- Append-only **operation log**: each op has a UUIDv7 `op_id`, origin
  `device_id`, a gapless per-device `device_seq`, entity ref, kind,
  `parents` (op IDs for that entity the author had seen), an **HLC**
  (hybrid logical clock) timestamp, and a field-level payload.
- **Incremental**: peers exchange `sync_cursors` — "I have all of device D's
  ops up to seq N" — and send only the missing tail. Reconnecting after a
  month costs the delta, not the database.
- **Idempotent**: re-applying an op is a no-op (keyed by `op_id`); interrupted
  sync resumes from cursors; incoming ops apply transactionally per batch.
- **Conflicts — never silent, never timestamp-decided:**
  - Ops are *concurrent* when neither causally precedes the other
    (parent-set test, implemented + tested).
  - Concurrent updates touching **different fields** (task title vs due date)
    or **different blocks** of a page merge automatically.
  - Concurrent updates to the **same field/block** create a `conflicts` row
    keeping **both** payloads; the UI shows both versions and the user picks
    or hand-merges. Nothing is overwritten.
  - Edit-vs-delete: the edit wins visibility, the delete becomes a conflict —
    data is never destroyed by sync.
  - HLC orders displays and breaks no ties by itself; it is evidence, not a judge.
- **Attachments** transfer separately, chunked and resumable, verified by
  SHA-256; the source copy is deleted only after the receiver confirms.
- **No CRDT library**: block/field-level op merging above covers the actual
  conflict shapes of a single-user multi-device app with far less risk than a
  hand-rolled CRDT. If collaborative multi-user editing ever appears, Yrs
  (the maintained Rust Yjs port) is the pre-selected candidate for block text.

**Discovery (three independent paths — mDNS is never the only one):**
1. mDNS/DNS-SD via `mdns-sd` on Windows/macOS/Linux/Android (service
   `_sutra._tcp`). Research finding: the existing `tauri-plugin-mdns`
   explicitly does **not** support iOS — so on iOS we advertise/browse via
   Apple's Bonjour (`NWBrowser`/NSBonjourServices) in a small Swift plugin
   module. Android 17+ additionally requires the `ACCESS_LOCAL_NETWORK`
   runtime permission; the app requests it with an explanation before browsing.
2. **QR pairing**: desktop shows a QR encoding `{device_id, IP, port,
   one-time pairing token, key fingerprint}`; phone scans (barcode-scanner
   plugin, mobile-only), desktop confirms.
3. **Manual** IP + port entry as the always-available fallback.

**Pairing & security:** only paired devices may connect. Pairing exchanges
long-term Ed25519 device keys (fingerprint shown on both devices for visual
confirmation); sessions run TLS 1.3 via `rustls` with those keys pinned.
Pairing secrets live in the OS keychain/keystore, never in SQLite. The sync
listener binds to the LAN interface only, refuses non-paired peers, and is
off until the user enables sync. Removing a peer revokes its key and deletes
nothing on either device.

**Honest mobile limits:** iOS/Android can suspend background work; Sutra
syncs on app-open, on demand, and while foregrounded — it will never promise
unattended background sync the OS cannot guarantee.

## 6. Calendar engine ✅

- BS months are irregular (29–32 days, no formula) → **table-driven only**.
- Dataset: month lengths for **BS 1975–2100** (AD 1918-04-13 – 2044-04-12),
  generated into `crates/sutra-core/src/calendar_data.rs` from
  `@inicrea/bikram-sambat-core`, whose table is itself generated from the
  Yorion Rust engine. **Independently re-verified here: all 46,022 days
  round-trip AD→BS→AD with 0 mismatches**, and the Rust engine repeats the
  full round-trip in its test suite. Golden dates cross-checked against two
  other independent libraries' published examples (nepdate, adtobs).
- Out-of-range dates return an error — never an extrapolated guess. The UI
  states the supported range. Years beyond the officially published Nepali
  calendar are projections in *every* available dataset; the dataset file is
  data, not code, so updating it is a drop-in replacement + test re-run.
- Presentation: BS/AD toggle, both dates on every cell, Nepali month/weekday
  names, optional Nepali numerals (implemented), Sunday week start default.
- Recurrence keeps `entered_as`: a BS monthly event recurs on its BS
  day-of-month; internally it is expanded against canonical AD civil dates.
- **Holidays layer:** ships as an empty, toggleable dataset
  (`src/lib/holidays.json`, schema documented) — dates will only ever be
  loaded from a verified Nepal Government / Nepal Rastra Bank published list.
  No festival dates are invented, and lunar (tithi-based) festivals are never
  approximated with fixed Gregorian dates.

## 7. Features — breakdown by phase

- **Phase 0 ✅** — this document; environment verified (Node 24, SQLite 3.45,
  Rust 1.100 installed during this phase; Tauri CLI 2.12.6).
- **Phase 1 ✅ (this delivery)** — Tauri 2 + React/TS/Vite/Tailwind shell,
  design tokens + light/dark/system themes, SQLite schema + migration runner,
  repository with transactional op-log writes, FTS5 search, backup +
  integrity check, device ID, calendar engine, sync *model*, app shell with
  sidebar/bottom-nav, Home dashboard (real BS/AD today, tasks, events,
  recents), block-based page editor (simple, pre-TipTap), tasks, board,
  dual calendar, search, sync status screen, settings. Browser dev mode runs
  the same UI on a clearly-labelled localStorage adapter so the shell is
  testable without the native toolchain.
- **Phase 2 ⬜** — TipTap editor (slash menu, toggles, tables, code, callouts),
  page templates, backlinks UI, attachments, search highlighting, autosave
  recovery journal.
- **Phase 3 ⬜** — task recurrence + reminders scheduling, projects, dnd-kit
  boards, calendar week/day/agenda views, daily planner templates.
- **Phase 4 ⬜** — discovery + pairing + TLS transport + op exchange +
  conflict UI + attachment transfer; two-device test matrix (§8 of brief).
- **Phase 5 ⬜** — scheduled backups + rotation, restore flow, keychain
  storage, permission explanations.
- **Phase 6 ⬜** — polish: command palette completion, resizable panels,
  accessibility pass, virtualized lists, mobile gesture tuning.
- **Phase 7 ⬜** — release checklists per platform, signing, installers.

Future-proofing kept cheap by the schema (tags/links/attachments/projects
already modeled): habits, journal, goals, reviews, import/export, Markdown —
all are new views over existing entities, not new foundations.

## 8. Visual identity

- **Name:** Sutra (alternatives considered: *Lekhā* — writing; *Sangālo* — a
  keeping-together; Sutra won for pronounceability outside Nepal too).
- **Mark:** three nodes on a rising thread (pages · tasks · time) — geometric,
  works in monochrome and at 16 px; drawn as inline SVG in the app, to be
  exported to the full icon set in Phase 7.
- **Accent:** deep teal `#0E7C6B` (light) / `#3CB49E` (dark) — distinctive,
  calm, prints well, and is nobody else's brand color here.
- **Neutrals:** near-white `#FAFAFA` / light-gray surfaces (light);
  deep charcoal `#1E201F` / `#2A2C2A` (dark — designed, not inverted).
- **Type:** Inter for Latin, **Noto Sans Devanagari** for Nepali (correct
  shaping/matras verified in calendar labels), system fallbacks offline.
- **Rules:** one accent, subtle borders over shadows, no gradients, no
  glassmorphism, no cartoon illustration, Lucide outline icons only,
  8-pt spacing rhythm, restrained motion.

## 9. Project structure

```
sutra-workspace/
  docs/ARCHITECTURE.md          ← this file (decision log lives here)
  crates/
    sutra-core/                 ← zero-dep pure logic (calendar, sync model)
      src/calendar.rs  calendar_data.rs  sync_model.rs
    sutra-db/                   ← SQLite repository (rusqlite, WAL, FTS5)
      migrations/0001_init.sql  src/lib.rs
  src-tauri/                    ← Tauri 2 shell: commands, capabilities, plugins
    src/lib.rs  tauri.conf.json  capabilities/default.json
  src/                          ← React frontend (no business logic)
    App.tsx  components/CalendarView.tsx
    lib/calendar.ts  lib/store.ts  lib/holidays.json
  package.json  vite.config.ts  Cargo.toml (workspace)
```

## 10. Risks & platform limitations (honest list)

1. **Tauri mobile is younger than desktop.** Plugin support is uneven
   (updater is desktop-only; window-state desktop-only). Every plugin in §1
   was checked against the official plugin matrix for all five platforms;
   anything mobile-untested is behind a platform module, not assumed.
2. **iOS builds require a Mac + Xcode** — impossible from this Linux
   workspace; iOS is code-complete-by-design here, build-verified later on
   macOS. Android needs the SDK/NDK installed for device builds.
3. **Tauri shell not yet compiled in this environment**: it needs WebKitGTK
   4.1 dev libraries (Linux) which are not installed here. `sutra-core` and
   `sutra-db` compile and test cleanly; the shell is standard Tauri 2 wiring
   and its first compile is step 1 of the next work session on a machine with
   the platform deps (or after installing them here).
4. **mDNS is unreliable on some routers/AP-isolation networks** — hence QR +
   manual fallbacks are first-class, not afterthoughts.
5. **BS dataset ends at BS 2100 / AD 2044** and post-publication years are
   projections in all sources; mitigated by data-only updates + full
   round-trip tests.
6. **Single-writer SQLite**: the mutex repository serializes writes. Fine for
   a personal app; read-heavy screens can add a read connection later without
   schema change.
7. **Notifications** depend on OS permission and, on mobile, on the OS
   allowing scheduled delivery; the UI only claims "scheduled" after the OS
   accepts the request (Phase 3/5).

## 11. Test evidence (actually run, 20 Nov 2026)

- `cargo test -p sutra-core -p sutra-db` → **13 passed, 0 failed**: calendar
  golden dates (3 independent sources), full 46,022-day round-trip + weekday
  agreement, month/year/leap boundaries, out-of-range errors, HLC
  monotonicity, concurrency detection, field-conflict detection, migration
  idempotency, transactional rollback on FK failure, tombstone delete,
  EN + Nepali FTS search, backup→restore integrity.
- Node verification of the source dataset: 46,022 days, 0 mismatches.
- Migration applied standalone via `sqlite3` CLI: `integrity_check = ok`,
  27 tables created.
- Frontend: `npm run build` and `npm test` (vitest, same golden dates) —
  results reported in the delivery message for this phase.

---

## 12. Audit addendum (20 Nov 2026) — doc vs implementation, native verification

A full audit compared this document against the code before the native build.
**Issues found and fixed (not optional polish):**

1. 🔴 **The frontend never called Rust.** `invoke()` appeared nowhere in the
   React code; the UI showed "SQLite" in native mode while actually using
   localStorage. Fixed: `src/lib/native.ts` adapter + App branches on
   `isTauri` once; in native mode localStorage is not even *read*
   (state initializer skips it), all reads/writes go through commands.
2. 🔴 **Tombstoned pages stayed in search results** (FTS row never removed).
   Fixed in the same transaction as the delete; regression test added.
3. 🔴 **Op-log parents were always `[]`** — causality chains didn't exist, so
   Phase 4 conflict detection would have had nothing to work with. Update ops
   now record the entity's previous `last_op_id` as parent (pages, tasks;
   verified in the live DB: update ops carry real parent UUIDs).
4. 🟠 **No update path existed at all** (no title edit, no block persistence,
   no task list/status, no events in the DB layer). Added with tests.
5. 🟠 **Op payload JSON was built with Rust `{:?}` formatting** (not JSON
   escaping). Now `serde_json`.
6. 🟠 **No app icons** — bundling would have failed. Generated the full
   Tauri icon set from the Sutra mark.
7. 🟡 Schema count clarified: the migration creates 27 tables (incl. FTS5
   shadow tables); a live database has **28** (`schema_migrations` is created
   by the runner at first open).
8. 🟡 DB commands were synchronous on the command thread; they are now
   `async` (blocking pool) per §2's stated discipline.
9. 🟡 Smoke self-test built into the app (`SUTRA_SMOKE=1`): runs the real
   command-path operations (workspace bootstrap, page create/edit, block
   save, FTS search, task status, backup + integrity verify) inside the app
   process against the real DB file, and can assert restart persistence
   (`SUTRA_SMOKE_EXPECT_MIN`).

**Native verification (this machine, Xvfb, 20 Nov 2026):** WebKitGTK 4.1
deps installed (one environment workaround: the VM's custom `libzstd1
+hatch1` build blocks the stock `libzstd-dev`; resolved by installing the
real headers with a relaxed version pin — the system library was NOT
downgraded). `tauri build --debug --no-bundle` produced
`target/debug/sutra-app`. Two consecutive smoke runs passed (run 2 found
run 1's page: restart persistence proven); a normal launch stayed alive
14 s+ with zero panics; the resulting `sutra.db` passed `integrity_check`,
held the Nepali-titled pages, chained op parents, and answered an FTS
`MATCH 'नेपाल'` query. Backup files were created and re-opened verified.

## 13. Phase 4 record (22 Nov 2026) — local-network sync, as built

Implemented and verified end-to-end between two real app processes:

- **Op payloads are self-contained** (page creates carry workspace/parent/
  title; block saves carry the full block set; every update names its
  `field`). A peer rebuilds state from the log alone — no side channels.
- **Engine** (`crates/sutra-db/src/sync.rs`): incremental export by
  per-origin cursors; idempotent apply; fast-forward when a remote op builds
  on our latest; **base-value comparison** distinguishes "only they changed
  it" (clean merge) from "both changed it" (conflict) even when the local
  last op touched a different field; conflicts preserve both versions;
  edit-vs-delete is a whole-entity conflict; resolution writes a merge op
  whose parents include the remote op, so conflicts cannot recur.
- **Transport** (`src-tauri/src/sync_net.rs`): mDNS/DNS-SD discovery
  (`_sutra._tcp`), TCP + TLS 1.3 (rustls/ring), per-device self-signed
  certificates; the SHA-256 cert fingerprint is the device identity.
  Pairing: the receiving device displays a 6-digit code (derived from its
  TLS private key material, stable across restarts); the owner types it on
  the connecting device; both then pin each other's fingerprint. 5 failed
  attempts lock pairing for 60 s. One connection exchanges deltas in both
  directions; send cursors update from the peer's applied-hello.
- **Two bugs found by live verification, not by reading code:** (1) a rustls
  server configured `with_no_client_auth` never requests a client
  certificate, so the server could not identify the connecting device —
  fixed with an accept-any client-cert verifier (identity is checked at the
  application layer against pairing records); (2) a client could sync with
  itself when its own server won a port race — the client now refuses a
  peer whose device id equals its own.
- **Verified**: two instances (separate HOME dirs) on localhost — pairing
  with the code, seed page + blocks replicated, both sides recorded the
  peer with the correct fingerprint, second sync with no code moved 0 ops
  (converged). Engine convergence/conflict behaviour is covered by unit
  tests with two in-memory databases.
- Multi-workspace note: synced workspaces keep their original ids; the UI
  reads across all local workspaces and creates new content in the primary
  one. A workspace switcher is future UI work.
- Still open in Phase 4 scope: iOS Bonjour entitlement/native module
  (manual address + pairing works without it), background sync triggers
  (sync is user-initiated via Sync now / Connect), and third-device op
  forwarding is carried by the protocol but not yet exercised live.

**Phase 2 editor decision (recorded here per the no-silent-redesign rule):**
TipTap's document is NOT a separate storage model. Each top-level
ProseMirror node is one row in the existing `blocks` table; its JSON —
including the stable id minted by `@tiptap/extension-unique-id` — is stored
verbatim in `content_json`. Lists are single blocks (merge granularity =
top-level node). No schema migration was needed; Phase 1 rows written by the
smoke test use the same JSON shape. Frontend bundle is now ~224 kB gzip
(ProseMirror); code-splitting the editor is a Phase 6 task.

## §14 Native pivot + three-panel redesign (2026-11-23)

The Tauri build failed on the user's Windows laptop (WebView2 error page; runtime present, proxy-bypass launcher ineffective). At the user's direction the desktop shell was replaced with **sutra-native**: pure-Rust eframe/egui (glow), Windows-only, reusing sutra-core + sutra-db unchanged. src-tauri is retired reference code. Full redesign spec + research: docs/REDESIGN_PLAN.md (Phase 1: audit + 7-repo GitHub research; gpui-notion is the editor-architecture reference, patterns only).

Phase 2 (three-panel workspace) shipped in sutra-native: left sidebar (nav + pages + New page/note) and right sidebar (Today: compact BS/AD calendar, date-filtered to-do with quick-add due dates, wall-clock Pomodoro) — both resizable, independently collapsible to rails (Ctrl+B / Ctrl+Shift+B), auto-railed on narrow windows, state persisted in the `settings` table (scope 'device'). Centre: tab model (Home + closable view tabs, dedupe on open, per-tab editor binding), recents persisted. sutra-db gained get_setting/set_setting and set_task_due_date (field-level op). Inter embedded alongside Noto Sans Devanagari; accent #0E7C6B; light/dark themes in theme.rs.

Phase 3 (navigation & pages) shipped: nested page tree in the left sidebar (expand/collapse persisted), page context menus (open, rename inline, add subpage, duplicate with block copy, move up/down via sibling sort-key renumbering, Move to… via set_page_parent, favorite, archive, delete with confirmation modal; delete is the existing tombstone, subpages surface at top level). Favorites/archived/collapsed/open-tabs are device-local state in the settings table (ui.favorites, ui.archived, ui.tree_collapsed, ui.tabs) and tabs restore on launch. sutra-db gained PageRow/list_pages_full, set_page_parent, set_page_sort_key (all field-level ops); db tests 14/14.

UI redesign (visual refinement, same stack): centralized design system in theme.rs (spec palette for light/dark, text styles, spacing, widget visuals), components.rs (nav rows, action rows, icon buttons, primary/secondary buttons, custom tabs, task rows, section cards, progress bar, centered document canvas ~860px) and icons.rs (painted line icons — no emoji nav icons, no new dependencies). Left sidebar: logo mark + wordmark header, icon nav rows, Notion-style tree rows. Centre: custom tab bar, document canvas, styled Tasks screen (BS due-date labels). Right: sections are collapsible surface cards; compact calendar cells are custom-painted with dot indicators; timer has a segmented mode control, tabular digits and a progress bar. Verified visually via Xvfb screenshots at 1365x767 in both themes; egui is 0.29.1 (Rounding API, not CornerRadius).

Major UI redesign (composition, not just theme): the centre calendar was rebuilt as a full-width month grid — exactly 7 equal columns computed from the available width, hairline grid lines, toolbar (chevrons, BS month + AD range, Today), BS day large with AD date small beneath, today as an accent disc, selected day tinted, and real event/due-task titles as annotation pills via SutraApp::day_annotations; clicking a day selects it (shared with the right panel). The right sidebar dropped its bordered section cards for unboxed sections with hairline dividers on the panel background (components::section). Tabs became Linear-style text tabs with a 2px accent underline. Tasks gained a real All/Active/Completed filter (app.task_filter) and counts; Home gained a Today agenda section (due tasks + events); page view gained a breadcrumb and icon tile; the page tree gained a hover "+ subpage" action; the palette gained an elevated surface (#292C29 dark) used for menus/popovers and segmented-control pills. Tooltip audit: neither Sutra nor egui 0.29.1 contains a "Close" hover text (the only one in the app's history was the Phase-3 tab "Close tab" tooltip, removed when tabs became custom-painted).

736px overflow fix: the centre calendar's height math missed the parent layout's 6px vertical item spacing between week rows (~30px over a month) — the grid now zeroes that spacing and budgets exactly the 22px weekday header, with row height clamped to >=52px. Right-panel section divider spacing tightened (10->7px) and compact calendar cells are 24px, so the Focus Timer's digits are visible at 736px. Verified on true 1365x736 viewports (dark+light): all 5 rows fit; re-verified 1365x768.

Consistent content insets (user request, principles adapted from ui-skills.com's design-engineering catalog — the catalog itself is web/CSS tooling, not usable in egui): side panels previously had NO frame margin, so labels and rows touched the panel edges. Now: left panel frame inner margin 12px horizontal / 8px vertical, right panel 14/8, centre panel 24px horizontal. Panel width persistence compensates for the margin (max_rect is inside the frame), so stored widths remain full panel widths. Verified by screenshot at 1365x768 and 1365x736; the 736 calendar fit is unchanged.

Kanban board (redesign Phase 6, core): new sutra-db `boards` module — get_or_create_board seeds Backlog/To Do/In Progress/Done; a card is a placement of a task (board_cards.task_id), so title/notes/priority/due live on the task and stay consistent with the Tasks list and search. add_card creates task+placement in one transaction; move_card rewrites both columns' sort keys; update_task_details writes one field-op per changed field and refreshes FTS; delete_task tombstones task + placements. Board-structure tables have no HLC columns — their ops are written anyway (sync apply logs and skips unknown types until it learns them). Native UI: Board tab + sidebar entry, drag-and-drop via egui dnd (payload = card id, drop index from card rects), right-click "Move to" menu, click a card for the detail editor (title, column picker, priority, AD due date with BS reading, notes). Column rename by double-clicking the header; columns can be added. Not yet: column delete/reorder, WIP limits, multiple boards/projects.

Royal-blue redesign + Schedule board (2026-12-01): teal accent retired for royal blue #4169E1. theme.rs now exposes Appearance {Light, Dark, Glass} with one Palette token set (bg/sidebar/workspace/surface/elevated/text/secondary/muted/border/accent/accent_bg/hover/faint + six pastel tints); persisted as ui.layout.appearance (old "dark" bool still honoured), switched from the sidebar header icon (click cycles, right-click picks). Liquid Glass is a native approximation — egui/glow has no backdrop blur: a banded gradient + colour fields are painted on the background layer and panel fills carry alpha; NOTE egui 0.29 ScrollArea paints visuals.extreme_bg_color, which must stay translucent in glass mode or scroll regions go opaque white. Board workspace gained a view selector over one data set: Board (columns with pastel identities, counts, collapse, context-menu rename/move/delete — delete moves cards to the first column; new boards seed Backlog/To Do/In Progress/In Review/Done), Schedule (date-first week board: Unscheduled column + 7 day columns with AD+BS headers, Saturday tinted as Nepal's weekend, today in accent; dragging a task card rewrites tasks.due_date via set_task_due_date; overdue strip; per-day quick add), List (columns as grouped rows with completion checkboxes). Card detail editor now also serves create mode and any unplaced task (calendar/schedule), with start_date (tasks.start_date, surfaced via update_task_details field-op + TaskOut/BoardCard), a Mark-complete toggle, and place_task_on_board for tasks that gain a column. AD day arithmetic for the schedule uses civil-from-days algorithms in schedule.rs (no new deps). Not yet built: projects overview/timeline/milestones, calendar Week/Day/Agenda modes. Multi-size QA completed 2026-12-01 on the same Linux twin (target/release/sutra-native, commit 01d1b3b): 1440x900 light board PASS (timer + Start fully visible); 1280x800 light+dark PASS (dark contrast good, timer digits half-cut at the fold but the right panel is a vertical ScrollArea, same as the accepted 1365x736 behaviour); 1024x768 board + schedule PASS except one nit — the board header inputs squeeze to unusable widths at this width ('Search ca…', 'New column name' shows 'Nev'), header row does not wrap/scroll; schedule view at 1024x768 verified (Unscheduled + day columns, overdue strip, week nav, headers aligned). Screenshots in goals/.../files/ (board-1440x900-light, board-1280x800-light/dark, board-1024x768-light, schedule-1024x768-light).
1024px header fix (user chose the collapse option, 2026-12-01): the board's new-column TextEdit no longer sits permanently in the header — it is collapsed behind the "Add column" button and expands in place (input + Add/Cancel, Enter commits, Esc cancels, auto-focused via SutraApp.adding_column_focus). In the same pass, the header drops its "N cards · M columns" subtitle when the centre is narrower than 640px so the search field keeps a usable width; the header stays on one row at every size. Verified by screenshot at 1024x768 (search hint fully readable, selector row uncluttered) and 1365x768 (desktop layout unchanged).
Tab bar removed (user request, 2026-12-01): the centre no longer renders the Home/Page/Tasks/Board tab strip or its hairline; the sidebar is the only navigation. SutraApp's tab list still exists internally as the active-view state and is still persisted/restored, but it has no visual tab bar and no close-tab affordance. The page editor's save state ("Unsaved changes…" / status), which used to sit at the right end of the tab bar, now renders at the top-right of the page view. components::tab/TabClick were removed with the bar.

Internet sync scope (user decision, 2026-12-01): the user chose "sync anywhere over internet" over LAN-only sync, together with an identical macOS build of sutra-native. Recorded plan: docs/INTERNET_SYNC_PLAN.md. Route for v1: Tailscale overlay for reachability (NAT traversal, MagicDNS names, DERP relay fallback) with Sutra's own pairing/fingerprint/TLS protocol on top and direct device-to-device op exchange — no Sutra cloud copy of user data. Before any transport work, the sync engine must be completed for full task field ops and board entities (see plan Phase 2); the current engine's task-update apply handles status only and board ops are logged but not applied.
Route settled (user, 2026-12-01): no self-hosting — Headscale and a custom relay are ruled out. Internet reachability will use Tailscale's hosted free Personal tier; Sutra sync stays direct device-to-device over the tailnet with its own pairing/fingerprint/TLS. Plan doc updated accordingly.

Internet sync IMPLEMENTED (2026-12-01, plan Phases 2–4): (1) Engine — migration 0002 adds last_op_id to boards/board_columns/board_cards; board mutations now write causal ops (per-card placement ops on move/delete-column/reorder, parents everywhere); create_task/create_event now set last_op_id (their absence made the first post-create field op classify as concurrent — root cause of three failing tests); apply handles all task fields (title/description/priority/start_date/due_date/status) with base-value merge, task deletes (which also tombstone the task's cards), and board/board_column/board_card create/update/delete with placement merged as one (column_id, sort_key) unit; resolve_conflict generalized to tasks and board entities, and keeping the remote side of an edit-vs-delete conflict now actually deletes. sutra-db tests: 24 passing (6 new two-database sync tests). (2) Transport — crates/sutra-native/src/syncnet.rs ports the Phase 4 protocol to blocking std threads (TCP + TLS 1.3 rustls/ring, self-signed per-device certs in <data>/Sutra/tls, fingerprint identity, 6-digit pairing code with 5-fail/60s lockout, bidirectional op-delta exchange, manual address entry: LAN IP, Tailscale IP or MagicDNS name; no mDNS in the native shell). Db is now held as Arc<Db> so the listener thread shares it. (3) UI — sidebar Sync row (+ rail icon) opens the Sync window (syncui.rs): own pairing code, address+code form, honest status, paired devices with revoke (new Db::revoke_peer), conflict list with Keep mine/Keep theirs. Verified live 2026-12-01: two app processes on localhost paired via code and converged (17 ops held by both, 0 conflicts; second run without a code synced 0/0 — already paired). NOT yet verified: cross-network sync via Tailscale on the user's real Windows (+ future Mac) machines, and the macOS build itself (prepared: scripts/package-mac.sh + build-native.yml Actions workflow; repo push still blocked on GitHub 2FA). Known scope note: each device keeps its own default workspace; synced workspaces arrive with their original ids — content syncs fully, but the app still opens its own primary workspace by default (workspace adoption/merge is a future decision).

**Sync robustness + workspace convergence (2026-12-02, from the user's first real-device test).** The user's Mac↔Windows test surfaced three defects: (1) a sync could end with rustls's "peer closed connection without sending TLS close_notify" — the protocol had no agreed teardown and abrupt closes surfaced as failures; (2) when the two devices' pairing records diverged (one side paired, the other not), the server silently dropped the connection and the client died on that close; (3) synced content was invisible because each device displayed only its own workspace. Fixes in syncnet.rs: read errors that are a bare close (Ok(0), UnexpectedEof, close_notify) are normalised to one PEER_CLOSED value; the client sends a terminal "bye" after the final exchange and tolerates a close in place of the final "applied" (the peer applies ops before replying, so the data has landed — only the resend-optimisation cursors are skipped); a server that holds no pairing record for a peer that believes it is paired replies "need_pair" and re-pairs on the same connection (client returns needs_pairing when it has no code). Fixes in sutra-db/app: `converge_workspaces()` deterministically merges all workspaces into the one with the most live content (ties: oldest, then smallest id) by reassigning content rows — a pure function of synced data, so both devices compute it identically with no ops of their own; the app runs it at startup and after any applied sync, then reloads views from the canonical workspace. Verified live between two processes on localhost: fresh pair+sync converged 18/18 ops with both pages landing in one workspace on both sides; diverged-pairing recovery synced with a code and returned needs_pairing without one.

**Complete Product Upgrade (2026-12-03, spec in docs/UPGRADE_PLAN.md).** (1) Automatic background sync: migration 0003 adds sync_peers.last_address; successful sessions record the peer's address (typed address on the client, source IP on the server), and a coordinator thread (crates/sutra-native/src/autosync.rs) syncs all reachable paired peers on startup, ~750 ms after the last local op-log change, every 25 s as fallback, and on demand via poke — with per-device exponential backoff (5s→300s) and an honest ack-based status (pending = own head − best peer send-cursor; zero when no device is paired). The op log is the offline queue; nothing is dropped. Sync window gained an Automatic sync section + toggle (setting sync.auto, default on); the sidebar Sync row shows syncing/waiting/peer-offline only when true. Verified live between two processes: outgoing auto-sync, incoming to an idle device, and offline-queue recovery all passed. (2) Calendar workspace (calws.rs): Week time grid is the signature view (BS primary + AD secondary headers, all-day strip, lane-packed pastel category cards, now-line, click-to-create, drag-to-reschedule with 30-min/day snapping), Month (existing grid, annotations from full event rows incl. multi-day spans), Day; the event editor edits AD and BS fields against each other and covers title/notes/dates/times/category/location with two-step delete. Events gained full DB support: EventRow + list_events_range, create_event_full, per-field update_event ops, delete_event, and sync apply/merge/conflict/resolve for all event fields (26 sutra-db tests, incl. two new event sync tests). Royal blue kept (the spec's teal line conflicted with the user's 2026-12-01 decision; flagged to the user). QA screenshots at 1365×768 / 1440×900 / 1024×768 in light/dark/glass in the goal files (qa-calendar-*); two narrow-width header defects found and fixed during QA.
