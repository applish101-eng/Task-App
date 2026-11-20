# Sutra — offline-first personal workspace

Notes, tasks, Kanban boards and a dual Bikram Sambat / Gregorian calendar.
One local SQLite database per device; devices sync directly over local Wi-Fi.
No account, no cloud. See **docs/ARCHITECTURE.md** for the full design,
decision log, sync/conflict model and phase roadmap.

## Run the UI (browser dev mode)

```bash
npm install
npm run dev        # http://localhost:1420
```

Browser mode uses a clearly-labelled localStorage adapter so the shell is
testable anywhere; the native builds use SQLite via Rust.

## Run the native app (needs platform deps)

```bash
# Linux: sudo apt install libwebkit2gtk-4.1-dev libappindicator3-dev librsvg2-dev patchelf
# Windows: WebView2 (preinstalled on Windows 11). macOS: Xcode CLT.
# Android: Android SDK + NDK. iOS: macOS + Xcode (only).
npm run tauri dev
```

## Test

```bash
cargo test -p sutra-core -p sutra-db   # calendar (46,022-day round-trip), sync model, DB safety
npm test                               # frontend calendar golden dates (vitest)
npm run build                          # production frontend build
```
