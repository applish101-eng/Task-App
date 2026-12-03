# Sutra Product Upgrade — Assessment & Plan (2026-12-03)

User spec: "SUTRA — COMPLETE PRODUCT UPGRADE" (auto Tailscale sync +
Skylight-inspired calendar + premium UI). This document is the Phase 1
architecture assessment and the working plan. Phase order follows the
spec's Phase 9.

## Conflicts with earlier user decisions (flagged to the user 2026-12-03)

1. **Accent colour.** The spec says preserve teal #0E7C6B, but on
   2026-12-01 the user explicitly replaced teal with royal blue #4169E1
   (Soft Light / Soft Dark / Liquid Glass). Recommendation: keep royal
   blue (the later, deliberate decision) unless the user says revert.
2. **Platforms.** The spec is framed Windows-only, but the user's second
   machine is a Mac (built + paired 2026-12-01/02). The egui code is
   shared; keep building both. Dropping Mac would strand their setup.
3. **Skylight screenshot.** The spec references an uploaded screenshot;
   none arrived with the message. The text description (spacious week
   grid, time axis, pastel cards) is sufficient to design from; the
   user can still upload it before the calendar phase.

## Existing architecture (verified by inspection)

- **Shell:** crates/sutra-native, eframe/egui 0.29, three panels
  (left nav / centre / right companion), sidebar is the sole
  navigation (tab bar removed 2026-12-01). Themes: theme.rs Palette
  tokens, Appearance {Light, Dark, Glass}, painted line icons.
- **Data:** sutra-db over rusqlite (WAL, FTS5). 27 tables + migration
  0002. Every mutation writes an op into sync_ops in the same
  transaction (UUID op id, per-device gapless seq, HLC, causal
  parents). Field-level merge on apply; conflicts keep both versions
  and surface in the Sync window; tombstone deletes.
- **Events already carry time:** start_minutes/end_minutes (NULL =
  all-day), color, category, location, recurrence_json, entered_as
  AD|BS. But EventOut exposes only id/title/start_date/all_day and the
  native app has no event editor — the calendar phase needs full event
  read/update APIs + sync apply coverage for event fields.
- **Calendar today:** centre month grid (calendar.rs, BS-primary with
  AD beneath, day annotations) + right-panel mini month calendar +
  Schedule board (date columns, not a time timeline). No week time
  grid, no day view, no event CRUD UI.
- **Sync today:** peer-to-peer only — NO server/host exists. Every
  device runs a listener (TCP 47474, TLS 1.3, fingerprint identity,
  6-digit pairing code) and can initiate a bidirectional op-delta
  session to any paired peer. Manual initiation only; the peer's
  address is typed each time (sync_peers has no address column).
  Workspace convergence runs at startup and after applied syncs.

## Sync architecture decision

Build the automatic coordinator **on the existing peer-to-peer
protocol** (spec Phase 1: preserve what works; manual Sync Now stays
as the fallback/troubleshooting action). A designated-host star
(Option B) adds a single point of failure and fits neither the user's
two-device reality nor the existing code. With every device already
listening, "push" = the device that changed initiates a session;
"pull fallback" = periodic attempts. This satisfies both-direction,
offline-queue (the op log IS the queue), and host-unavailable
requirements (peer unreachable → honest status + backoff retry).

Coordinator design (background thread, never touches the UI thread):
- Watches own-origin op-log head every 500 ms; on change, debounce
  750 ms after the last change, then sync all reachable paired peers.
- Sync on startup; periodic attempt every 25 s; per-peer exponential
  backoff on failure (5s → 15s → 60s → 300s cap), reset on success.
- Remembers each paired peer's last-used address (migration 0003:
  sync_peers.last_address) so no typing is needed after pairing.
- Status model (honest, ack-based): Synced only after a session
  completes with the peer's applied cursors covering our head;
  otherwise Saved locally / Syncing / Peer unavailable / Conflict
  (conflicts table non-empty). Pending count per peer = own head seq
  minus that peer's send cursor for our origin.
- UI: sidebar Sync row gains a status dot + short label; the Sync
  window becomes status + devices + activity + settings (auto-sync
  toggle persisted in settings, default on; address book; manual
  Sync Now retained). No fake devices or activity — all values come
  from sync_peers, cursors, and a last-outcome record.

## Calendar plan (after sync phases)

- sutra-db: full EventRow reads (range query), update_event with
  per-field ops, sync apply for event fields (verify/extend sync.rs),
  delete_event op propagation check.
- Centre calendar workspace: header (BS primary date line, AD
  secondary, prev/next/Today, Week/Month/Day selector, Add Event).
  Week = seven-column time grid (hour axis, all-day strip, pastel
  category cards, now-line, click slot to create, drag to move —
  drag updates the real event/task record). Month = existing grid
  upgraded with event previews. Day = timeline + due tasks.
- Tasks with due dates render on the calendar from the same records
  (no duplication); moving one rewrites its due date (Schedule board
  already proves this pattern).
- Reuse sutra-core BS/AD engine (verified 46,022-day round-trip).

## UI polish plan

Within the existing theme system (royal blue unless the user rules
otherwise): type scale discipline, sidebar sections per spec where
they map to real features (no fake nav rows), board card/header
refinement, component consistency pass. No placeholder UI.

## Testing

Per spec Phase 8, run for real on the two-process localhost harness:
both-online auto-appearance both ways, idle-device incoming, offline
queue + restart + reconnect, peer-down status + recovery, concurrent
edit conflict, unauthorised device rejection. Calendar: conversion
golden dates, week/month navigation, boundaries, CRUD, restart,
light/dark screenshots at the standard sizes.
