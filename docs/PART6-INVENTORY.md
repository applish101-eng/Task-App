# Part 6 inventory — add / edit / delete today (before Part 6, HEAD aee8278)

Audited by reading the code paths (vault.rs, allnotes.rs, left.rs, board.rs,
calws.rs, right.rs, syncui.rs, background.rs, pomodoro.rs, sutra-db) at
aee8278. Y = works today, P = partial, N = missing. This is the "before"
table §6 asks for; the proof table after the build is in
docs/PART6-PROOF.md.

| Thing | Add | Edit | Delete | Undo / restore | Gap to fill |
|---|---|---|---|---|---|
| Notes | Y New note | Y rename/move/icon/cover/desc, body | Y confirm → `.trash/` | P Trash restore/delete-forever, no Empty, no Undo toast, no duplicate, no multi-select | duplicate, multi-select move+delete, Empty Trash (confirm), Undo/Ctrl+Z |
| Folders | Y new/subfolder | Y rename, icon | Y confirm → `.trash/` | P restore to root only | duplicate folder, restore to original place |
| Images / attachments | Y paste/drop/slash/upload → `assets/` | N rename/replace (edit link text only) | P delete link text; file stays | N | rename file + rewrite links, replace file, remove to Trash, unused-files list |
| Icon / cover / description | Y add actions | Y change, cover reposition | Y remove in pickers | P re-add manually | mostly done; verify + Undo |
| To-dos | Y many routes | Y drawer every field | Y confirm, tombstone | P Undo toast exists; no Trash view entry, no duplicate, no multi-select | duplicate, Trash restore/delete-forever, multi-select |
| Kanban columns | Y + Add column | Y rename, reorder (menu), collapse | Y ask where cards go | N no Undo, no recolour | recolour, Undo |
| Priorities | N fixed none/low/medium/high/urgent | N | N | N | full CRUD + reorder + delete asks replacement |
| Event categories | N fixed list in editor | N | N | N | full CRUD + reorder + delete asks replacement |
| Calendar events | Y Add event, click slot | Y editor, drag move | Y in editor, tombstone | N no duplicate, no resize handle, no Trash/Undo | duplicate, resize, Trash restore/delete-forever, Undo |
| Pinned | Y pin/unpin | N reorder | Y unpin | N | reorder (up/down + drag alternative), Undo |
| Recent | auto | N | N remove one / clear | N | remove one, clear Recent, Undo |
| Sidebar rows | fixed 5 | N show/hide/reorder/rename | N hide | N | show/hide/reorder/restore default; Home always works (Ctrl+H) |
| Right panels | Y toggle/fold/detach | P reorder middle only (Calendar/Timer zoned) | Y hide via toggle | P re-toggle; no restore-default button | restore default layout button |
| Timer presets | N fixed Focus 25 / Short 5 / Long 15 | N lengths fixed in code | N | N | editable presets: add/edit/delete name+length, defaults restore |
| Vaults | Y open/create/switch | N rename in app (folder name only) | N remove from recent list | N | display-name rename (never renames folder), remove from list (never deletes files) |
| Backgrounds | Y theme/solid/image + presets | Y colour/blur/dim | P switch to Theme | N saved custom list | saved backgrounds add/rename/remove-from-list (file kept) |
| Synced devices | Y pair | N rename | P revoke in DB, UI? check syncui | N | rename + unpair in UI with Undo/confirm |
| Trash (one) | notes/folders only | — | delete-forever per item | restore per item | ONE Trash: notes/files/to-dos/events, Empty only on ask+confirm |
| Keyboard pattern | Ctrl+K/N/H | Enter opens (All notes) | Delete asks (All notes) | Ctrl+Z editor + to-do drawer only | Enter=edit / Delete=delete in lists, Ctrl+Z last action app-wide, visible +New / ... menus |

BS/AD conversion data: not editable anywhere (calendar_data.rs constants) — keep.
DB migrations already backup-first (migrate_with_backup, VACUUM INTO +
integrity check, abort leaves original untouched) — reuse for v5.
