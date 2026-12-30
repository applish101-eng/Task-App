# LifeOS icons — audit and refresh (2026-12-30)

## Audit (before, v0.1.6 / 09a20c8)

| Area | Before | Finding |
| --- | --- | --- |
| Glyph set | 70 Lucide glyphs in `icons.rs` | One family, 24-unit box, one stroke weight, sizes 14/16/18 (`ICON_SM/MD/LG`) — already consistent |
| Path fidelity | 39 exact upstream paths | 31 were simplified/approximate hand paths (pin, palette, quote, play, sparkles, layers, …) |
| Picker catalog | 38 icons, flat grid | Search + Recent + Remove existed; no categories |
| Folder icons | Stored in `.lifeos/widgets.json` | Chooser unreachable (no Folder target was ever constructed) and `paint_folder_icon` had no callers — folder icons showed nowhere |
| Note icons | Sidebar Pinned/Recent, All notes, Ctrl+K, Home Recent | Already showing; verified again after the refresh |
| Non-Lucide chrome glyphs | Manage ↑/↓/✕ text buttons; ✓ text prefixes in Move-to / Colour menus and the vault switcher | Replaced with painted Lucide icons |
| Deliberate text glyphs (kept) | Editor checkbox □/✓ and image ■ placeholders (text surface, `contedit.rs`); ↑↓ in Ctrl+K footer/Help (they name keys); "+ Add …" labels; emoji picker (document icons only) | Not chrome icons; unchanged |
| Licence | `crates/sutra-native/assets/licenses/lucide-ISC.txt` committed | Byte-identical to upstream Lucide `LICENSE` (ISC + Feather MIT note for derived icons); no change needed |

## Refresh

- **81 icons added** (70 → **151** glyphs), paths fetched from the
  upstream Lucide repo (`lucide-icons/lucide`, `icons/*.svg`) and
  embedded as the original inner SVG markup in the same 24-unit
  box. No new dependency, no icon font.
- **31 existing glyphs refreshed** to exact upstream paths
  (play, pause, list-checks, grip, sliders, pin, eye-off, heart,
  bookmark, flag, image, lightbulb, rocket, sparkles, trophy, zap,
  leaf, coffee, globe, map-pin, camera, briefcase, book, layers,
  palette, type, list, list-ordered, quote, link, copy-plus).
  Help now uses upstream `circle-question-mark`. Detach, Trash and
  Music keep their existing Lucide paths (renamed/pruned on
  upstream main; the shipped paths are the Lucide originals).
- **Picker: 38 → 119 icons** with category chips
  (All / Essentials / Work / Life / Media / Symbols), a count line,
  selected-icon ring, warm colours, Recent row, Remove, and search
  that looks in every category (name, label, keywords, category).
  Emoji and Upload tabs unchanged.
- **Folders:** All notes folder chips show the folder's icon
  (14px slot, only when set) and the chip right-click menu gains
  **Change folder icon**, opening the same chooser. Note icons
  keep showing in sidebar Pinned/Recent, All notes, Ctrl+K and
  Home Recent (screenshot-verified).
- **Chrome glyphs:** Manage reorder/dismiss are Lucide
  ArrowUp/ArrowDown/X icon buttons with tooltips; menu check
  marks are the Lucide Check glyph in a reserved slot
  (`components::check_menu_button`).
- Sizes stay 14/16/18, one stroke weight (clamped 1.3–2.0px);
  the 56px note-page icon remains the one deliberate exception.
- **Exe size delta estimate: ~20 KB** (13.6 KB of new path data +
  ~4 KB of labels/keywords + picker/chip code). No release build
  was made; the parent releases.

## Proof (copied QA profile only, Xvfb, 1365×768, dark)

Screenshots in `~/workspace/tmp-downloads/`:

- `icons-picker-categories-1365x768.png` — Icons tab, Life
  category (30 icons), Recent row, Remove icon, Pinned icons.
- `icons-picker-search-1365x768.png` — search "animal" → 2 icons
  in all categories; sidebar Recent icons.
- `icons-allnotes-1365x768.png` — folder chip icons (tree/briefcase),
  note icons, pin marks.
- `icons-home-ctrlk-1365x768.png` — Ctrl+K recents + Home Recent
  notes + sidebar Pinned/Recent, all with icons.

Tests: sutra-core 8, sutra-db 37, sutra-native 165 passed
(2 ignored). New tests pin the counts (151 glyphs, 119 picker
entries), name uniqueness/round-trip, and category coverage.

QA hooks: `SUTRA_ICON_PICKER=icons:<Category>` and
`SUTRA_ICON_PICKER=search:<query>` open the Icons tab seeded.

## Untested

- Real Windows rendering/hover feel (icon buttons, chip slot).
- Clicking through the folder-icon menu by hand (code path is the
  same chooser as notes; chip painting is screenshot-verified
  with seeded folder icons).
- Release exe size (estimate above, not measured).
