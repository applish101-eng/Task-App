# Sutra — Mac + internet sync plan

Decision (user, 2026-12-01): Sutra should exist on macOS identical to the
Windows app, and the two should sync **anywhere over the internet**, not
only on the same Wi-Fi. A visible **Sync** button must exchange all
changes in both directions.

## Recommended route (v1): private overlay network + direct peer sync

Put both devices on a **Tailscale** tailnet (WireGuard-based private
network; free Personal tier covers personal use). Tailscale handles the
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

Alternatives, deliberately not v1:

- **Headscale** (self-hosted Tailscale control server): same clients,
  no third-party account, but needs an always-on server/VPS + domain +
  TLS to run and maintain. Switch to this if a Tailscale account is
  unacceptable.
- **Custom Sutra relay**: a server we build that forwards end-to-end
  encrypted op bundles between paired devices. Most work and most
  security surface (hosting, uptime, abuse, key handling). Only if the
  overlay route proves insufficient.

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

## Open questions

- Is there a Mac available for testing, or should the macOS build run
  through GitHub Actions (repo push is currently blocked on GitHub
  2FA)?
- Is a Tailscale account acceptable, or should Phase 5 use Headscale
  (own small server) instead?
