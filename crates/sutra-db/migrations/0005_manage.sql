-- Part 6 (everything add/edit/delete): column colour, user-editable
-- priorities + event categories (labels), editable timer presets.
-- Additive only: one nullable column + two new tables, no data moves.
-- Db::open takes a verified VACUUM INTO backup beside the database
-- before applying this (migrate_with_backup); recovery = replace the
-- database file with that backup and reopen.
ALTER TABLE board_columns ADD COLUMN color TEXT;

CREATE TABLE IF NOT EXISTS labels (
  id         TEXT PRIMARY KEY,
  kind       TEXT NOT NULL,              -- priority | category
  name       TEXT NOT NULL,              -- the value stored on tasks/events
  color      TEXT,                       -- #rrggbb, NULL = theme default
  sort_key   TEXT NOT NULL DEFAULT '',
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL,
  deleted_at INTEGER
);
CREATE INDEX IF NOT EXISTS idx_labels_kind ON labels(kind, sort_key);

CREATE TABLE IF NOT EXISTS timer_presets (
  id         TEXT PRIMARY KEY,
  name       TEXT NOT NULL,
  minutes    INTEGER NOT NULL,
  sort_key   TEXT NOT NULL DEFAULT '',
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL,
  deleted_at INTEGER
);
