# Part 6 proof — everything add / edit / delete (tested by doing)

Synthetic/unit tests named below run in `cargo test --workspace`
(208 passed, 2 ignored perf, 2026-12-30). UI paths were exercised
in a copied QA profile under Xvfb; screenshots
`part6-manage-1365x768.png`, `part6-trash-1365x768.png`,
`part6-manage-800x768.png`, `part6-allnotes-1365x768.png`,
`part6-allnotes-800x768.png` in `~/workspace/tmp-downloads/`
(read and checked: Manage/Trash/priorities render, no clipping
at 800 after rows wrap).

| Thing | Add | Edit | Delete | Undo / restore | Tested by |
|---|---|---|---|---|---|
| Notes | New note (All notes/sidebar/Ctrl+N) | rename/move/icon/cover/desc/body | confirm → Trash | Trash restore; duplicate undo → Trash; Ctrl+Z | vault tests + `part6_duplicate_assets_unused_and_empty_trash` |
| Folders | New/subfolder | rename, icon, move | confirm → Trash | restore; duplicate folder (chip menu) | vault tests |
| Images/attachments | paste/drop//image/upload | rename (links rewritten), replace (old → Trash) | remove → Trash | restore from Trash; unused list in Manage | `part6_duplicate_assets_unused_and_empty_trash` |
| Icon/cover/description | Add actions | change, reposition | Remove in pickers | re-add | existing Step 3 tests (unchanged) |
| To-dos | many routes, +New | drawer every field | confirm → Trash | duplicate (all row menus), Trash restore, Undo toast/Ctrl+Z | `duplicate_move_resize_and_trash_round_trip` |
| Kanban columns | + Add column | rename, recolour (Colour menu), reorder | ask where cards go | Undo restores column (rescued cards stay) | `column_colour_and_device_rename_unpair`, existing column tests |
| Priorities | + New in Manage | rename (cascades), recolour, reorder | ask replacement | Undo restore; defaults restore | `labels_crud_reorder_recolour_delete_asks_replacement` |
| Event categories | + New in Manage | rename (cascades), recolour, reorder | ask replacement | Undo restore; defaults restore | same test |
| Calendar events | Add event / click slot | editor all fields, drag move, end date/time = resize | confirm → Trash | duplicate, Trash restore, Undo | `duplicate_move_resize_and_trash_round_trip` (move+resize in DB) |
| Pinned | pin | reorder ↑/↓ (sidebar + Manage) | unpin | Undo | Manage/sidebar code + undo stack |
| Recent | auto | — | remove one, clear Recent | Undo | Manage/sidebar code |
| Sidebar rows | restore default | rename, reorder, show/hide | hide | Undo; Home via Ctrl+H always | `nav_defaults_and_home_always_reachable` |
| Right panels | show | reorder ↑/↓ + drag middle | hide | Undo; restore default panels | Manage code |
| Timer presets | + New preset | name + minutes, reorder | delete (last kept) | Undo; defaults restore; lengths drive timer | `presets_crud_and_defaults`, `edited_preset_lengths_drive_the_timer` |
| Vaults | open/create (sidebar) | rename in app (folder untouched) | remove from list (files untouched) | Undo | Manage code |
| Backgrounds | save current | rename, reorder, use; edit in Appearance | remove from list (file kept) | Undo | Manage code |
| Synced devices | pair (Sync) | rename | unpair | Undo re-pairs record | `column_colour_and_device_rename_unpair` |
| One Trash | notes/files/to-dos/events | — | delete forever + Empty only on ask + confirm | restore each | DB + vault tests; screenshot shows all three kinds together |
| Pattern | visible +New | double-click/Edit, Enter saves edits | right-click/... duplicate/delete, Delete asks in All notes | Ctrl+Z last action (no text field owns it) | code + screenshots |
| Multi-select | Ctrl+click notes | move selected together | delete selected together (confirm) | Trash restore | All notes code |
| DB migration v5 | labels/presets/column colour | — | — | verified VACUUM INTO backup before migrate, abort leaves original; recovery = replace db with backup | `migration_from_v3_backs_up_first_and_keeps_data` (now pre-v5 backup) |

## DONE / PARTLY / NOT DONE

| Item | Status |
|---|---|
| Notes/folders create rename move duplicate delete restore | DONE |
| Images/attachments add replace rename remove unused | DONE |
| Icon/cover/description add change remove | DONE (pre-existing, verified) |
| To-dos create edit-every-field duplicate delete restore | DONE |
| Kanban columns add rename recolour reorder delete-ask | DONE |
| Priorities + categories CRUD/reorder/recolour/delete-ask | DONE |
| Events create edit move resize duplicate delete | PARTLY — resize is end date/time in the editor (+ DB resize API tested); no drag-the-edge handle on the calendar grid yet |
| Pinned/recent pin unpin reorder remove-one clear | DONE |
| Sidebar rows/right panels show hide reorder restore-default | DONE |
| Timer presets edit/add/delete lengths | DONE (first three are the segments) |
| Vaults/backgrounds add rename-in-app remove-from-list | DONE (files never deleted) |
| Synced devices rename unpair | DONE |
| One Trash, Empty/delete-forever only ask+confirm | DONE |
| Other deletes Undo, Ctrl+Z last action | PARTLY — Part 6 actions + event/column/label/preset/device/pin/recent/nav/panel/vault/background deletes undo; note/folder delete goes to Trash (restore there) rather than a toast |
| Multi-select lists move+delete | PARTLY — notes (All notes Ctrl+click); to-do lists do not multi-select yet |
| Enter edits / Delete deletes | PARTLY — Enter saves edits in Manage/dialogs and opens in All notes; Delete asks in All notes; not every list |
| Defaults restore, Home hidden/renamed, BS/AD not editable | DONE |

## Untested

- Real Windows: everything (mouse feel, Ctrl+click multi-select,
  file picker for Replace, Ctrl+Z focus ownership).
- Sync of new label/preset/column-colour data: device-local by
  design (like pins); duplicate/restore write sync ops, label
  renames cascade locally only.
- Drag-resize event edge, to-do multi-select (above).
