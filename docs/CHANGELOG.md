# LifeOS changelog and features

Version history for the native app (pure Rust, egui). A release
goes out only when the owner says "release" and the version tag
is pushed; see `LifeOS-Update-Setup.md`.

## 0.1.4 — Round 6 (2026-12-29)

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
- Notes as plain `.md` files in a vault you own; block live
  preview editing, Source/Split views, autosave with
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
