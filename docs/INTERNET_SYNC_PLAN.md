# Sutra — Mac + internet sync plan

Decision (user, 2026-12-01): Sutra should exist on macOS identical to the
Windows app, and the two should sync **anywhere over the internet**, not
only on the same Wi-Fi. A visible **Sync** button must exchange all
changes in both directions.

## Chosen route (v1): private overlay network + direct peer sync

Confirmed by the user 2026-12-01: **no self-hosting** — the route must
be free and secure without running any server. That settles it:

Put both devices on a **Tailscale** tailnet (WireGuard-based private
network; the hosted free Personal tier covers personal use — up to
6 users, unlimited user devices, $0). Tailscale handles the
hard internet problems — NAT traversal, changing IPs, relay fallback
(DERP) when a direct path is impossible, stable device names via
MagicDNS — while Sutra devices talk **directly to each other** over that
private network using Sutra's own sync protocol.

- No Sutra cloud server, no central copy of user data. Relays, when
  used, carry only encrypted traffic and store nothing.
- Sutra keeps its own pairing (6-digit code + pinned certificate
  fingerprint) and TLS on top of the overlay — the overlay gets a
  device *reachable*, it does not get it *trusted*.
- The same transport also works on a LAN address, so local sync keeps
  working with no Tailscale involved.

Alternatives, rejected:

- **Headscale** (self-hosted Tailscale control server) and a **custom
  Sutra relay** both require running an always-on server. The user
  cannot self-host, so both are out. (A custom relay would also be the
  most work and the most security surface: hosting, uptime, abuse,
  key handling.)

Non-goals for v1: no cloud storage of the database, no silent cloud
fallback, no unattended background sync promises (sync runs while the
app is open: on demand via the button, on app open, and periodically
while a peer is reachable).

## Work phases

1. **Mac build of the current app.** Same `sutra-native` codebase
   (Rust/egui/SQLite — no rewrite). Build on a Mac or a macOS runner,
   package a `.app`, verify data directory
   (`~/Library/Application Support/Sutra/sutra.db`), fonts, keyboard
   and window behaviour. Apple Silicon first; universal binary is a
   packaging choice. Signing/notarisation not needed for personal use.
2. **Sync engine completion (`sutra-db`).** The existing engine
   (op log, cursors, base-value field merge, conflict preservation)
   must learn everything the native app now writes: full task field
   ops (title, description/notes, priority, start date, due date,
   status, delete) and board entities (boards, columns, cards:
   create/rename/move/delete/sort, card placement). Two-database tests:
   clean merge, offline concurrent edits of the same field (conflict,
   both versions kept), board drag on one side appearing on the other.
3. **Native transport (`sutra-native`).** New module in the native app
   (the old transport lived in the retired Tauri shell): TCP listener +
   client, TLS 1.3 with per-device self-signed certs, fingerprint
   identity, pairing code with failed-attempt lockout, manual peer
   address entry (LAN IP, Tailscale IP or MagicDNS name). mDNS
   discovery stays LAN-only (it does not cross the internet).
4. **Sync UI.** Sync button with honest status (never shows "Synced"
   before the exchange and apply succeed), last-synced time, paired
   device list with revoke, Add device flow, conflict resolution list.
5. **Internet verification.** Windows on one network, Mac on another
   (e.g. phone hotspot): pair over the tailnet, edit on both sides,
   sync, verify convergence; go offline on one side, edit, reconnect,
   verify queued ops move and conflicts surface instead of overwriting.
6. **Optional auto-sync.** On app open + every few minutes while a
   peer is reachable; the button stays for on-demand sync.

## Status (2026-12-01)

- Phase 1 (Mac build): prepared — `scripts/package-mac.sh` and a
  macOS job in `.github/workflows/build-native.yml`. Producing the
  actual .app still needs a Mac or the Actions runner (push blocked
  on GitHub 2FA).
- Phase 2 (sync engine completion): DONE — full task fields + board
  entities apply with merge/conflict semantics; 24 db tests pass.
- Phase 3 (native transport): DONE — syncnet.rs (TCP+TLS, pairing,
  manual address entry incl. Tailscale IP / MagicDNS name).
- Phase 4 (Sync UI): DONE — Sync window with pairing code, status,
  paired-device list + revoke, conflict resolution.
- Phase 5 (internet verification): localhost two-process verification
  PASSED (pair + converge + re-sync without code). Cross-network
  verification over Tailscale still needs the user's real devices.
- Phase 6 (optional auto-sync): not started.

## Open questions

- Is there a Mac available for testing, or should the macOS build run
  through GitHub Actions (repo push is currently blocked on GitHub
  2FA)?
