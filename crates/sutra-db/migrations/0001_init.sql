-- Sutra schema v1. All syncable entities use UUID (TEXT) primary keys.
-- Every table that syncs carries: created_at, updated_at (UTC ms),
-- hlc_physical, hlc_logical, last_op_id, version, deleted_at (tombstone).
-- Deletes are soft (tombstones) until every paired peer has acked them.

PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS app_meta (
  key   TEXT PRIMARY KEY,
  value TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS devices (
  device_id    TEXT PRIMARY KEY,          -- UUID, generated once at first run
  display_name TEXT NOT NULL,
  platform     TEXT NOT NULL,             -- windows|macos|linux|android|ios
  is_self      INTEGER NOT NULL DEFAULT 0,
  created_at   INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS workspaces (
  id         TEXT PRIMARY KEY,
  name       TEXT NOT NULL,
  icon       TEXT,
  timezone   TEXT NOT NULL DEFAULT 'Asia/Kathmandu',
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL,
  deleted_at INTEGER
);

CREATE TABLE IF NOT EXISTS pages (
  id           TEXT PRIMARY KEY,
  workspace_id TEXT NOT NULL REFERENCES workspaces(id),
  parent_id    TEXT REFERENCES pages(id),
  title        TEXT NOT NULL DEFAULT '',
  icon         TEXT,
  cover_path   TEXT,
  sort_key     TEXT NOT NULL DEFAULT '',   -- fractional-index style ordering key
  is_favorite  INTEGER NOT NULL DEFAULT 0,
  is_template  INTEGER NOT NULL DEFAULT 0,
  created_at   INTEGER NOT NULL,
  updated_at   INTEGER NOT NULL,
  hlc_physical INTEGER NOT NULL DEFAULT 0,
  hlc_logical  INTEGER NOT NULL DEFAULT 0,
  last_op_id   TEXT,
  version      INTEGER NOT NULL DEFAULT 1,
  deleted_at   INTEGER
);
CREATE INDEX IF NOT EXISTS idx_pages_parent ON pages(parent_id, sort_key);
CREATE INDEX IF NOT EXISTS idx_pages_workspace ON pages(workspace_id);

-- Rich-text content is stored as ordered blocks (TipTap/ProseMirror JSON per
-- block). Block-level granularity is what makes conflict merging possible:
-- concurrent edits to *different* blocks merge; same block -> conflict record.
CREATE TABLE IF NOT EXISTS blocks (
  id         TEXT PRIMARY KEY,
  page_id    TEXT NOT NULL REFERENCES pages(id),
  parent_block_id TEXT REFERENCES blocks(id),
  type       TEXT NOT NULL,               -- paragraph|heading1|...|todo|code|...
  content_json TEXT NOT NULL DEFAULT '{}',-- ProseMirror node JSON for this block
  sort_key   TEXT NOT NULL DEFAULT '',
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL,
  hlc_physical INTEGER NOT NULL DEFAULT 0,
  hlc_logical  INTEGER NOT NULL DEFAULT 0,
  last_op_id   TEXT,
  version      INTEGER NOT NULL DEFAULT 1,
  deleted_at   INTEGER
);
CREATE INDEX IF NOT EXISTS idx_blocks_page ON blocks(page_id, sort_key);

CREATE TABLE IF NOT EXISTS projects (
  id           TEXT PRIMARY KEY,
  workspace_id TEXT NOT NULL REFERENCES workspaces(id),
  name         TEXT NOT NULL,
  description  TEXT NOT NULL DEFAULT '',
  color        TEXT,
  created_at   INTEGER NOT NULL,
  updated_at   INTEGER NOT NULL,
  deleted_at   INTEGER
);

CREATE TABLE IF NOT EXISTS tasks (
  id            TEXT PRIMARY KEY,
  workspace_id  TEXT NOT NULL REFERENCES workspaces(id),
  project_id    TEXT REFERENCES projects(id),
  page_id       TEXT REFERENCES pages(id),
  parent_task_id TEXT REFERENCES tasks(id),
  title         TEXT NOT NULL,
  description   TEXT NOT NULL DEFAULT '',
  status        TEXT NOT NULL DEFAULT 'todo',   -- inbox|todo|in_progress|done|cancelled
  priority      TEXT NOT NULL DEFAULT 'none',   -- none|low|medium|high|urgent
  due_date      TEXT,                            -- civil AD date YYYY-MM-DD (never a UTC instant)
  due_time      INTEGER,                         -- minutes after midnight, local; NULL = date only
  start_date    TEXT,
  completed_at  INTEGER,
  recurrence_json TEXT,                          -- RRULE-like JSON; keeps entered_as system
  entered_as    TEXT NOT NULL DEFAULT 'AD',      -- AD|BS — system the user typed the date in
  sort_key      TEXT NOT NULL DEFAULT '',
  created_at    INTEGER NOT NULL,
  updated_at    INTEGER NOT NULL,
  hlc_physical  INTEGER NOT NULL DEFAULT 0,
  hlc_logical   INTEGER NOT NULL DEFAULT 0,
  last_op_id    TEXT,
  version       INTEGER NOT NULL DEFAULT 1,
  deleted_at    INTEGER
);
CREATE INDEX IF NOT EXISTS idx_tasks_status ON tasks(status, due_date);
CREATE INDEX IF NOT EXISTS idx_tasks_project ON tasks(project_id);

CREATE TABLE IF NOT EXISTS boards (
  id           TEXT PRIMARY KEY,
  workspace_id TEXT NOT NULL REFERENCES workspaces(id),
  project_id   TEXT REFERENCES projects(id),
  name         TEXT NOT NULL,
  created_at   INTEGER NOT NULL,
  updated_at   INTEGER NOT NULL,
  deleted_at   INTEGER
);

CREATE TABLE IF NOT EXISTS board_columns (
  id       TEXT PRIMARY KEY,
  board_id TEXT NOT NULL REFERENCES boards(id),
  name     TEXT NOT NULL,
  sort_key TEXT NOT NULL DEFAULT '',
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL,
  deleted_at INTEGER
);
CREATE INDEX IF NOT EXISTS idx_columns_board ON board_columns(board_id, sort_key);

-- A card is a *placement* of a task (or page) on a board — never a copy.
CREATE TABLE IF NOT EXISTS board_cards (
  id        TEXT PRIMARY KEY,
  board_id  TEXT NOT NULL REFERENCES boards(id),
  column_id TEXT NOT NULL REFERENCES board_columns(id),
  task_id   TEXT REFERENCES tasks(id),
  page_id   TEXT REFERENCES pages(id),
  sort_key  TEXT NOT NULL DEFAULT '',
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL,
  deleted_at INTEGER,
  CHECK (task_id IS NOT NULL OR page_id IS NOT NULL)
);
CREATE INDEX IF NOT EXISTS idx_cards_column ON board_cards(column_id, sort_key);

CREATE TABLE IF NOT EXISTS events (
  id            TEXT PRIMARY KEY,
  workspace_id  TEXT NOT NULL REFERENCES workspaces(id),
  title         TEXT NOT NULL,
  description   TEXT NOT NULL DEFAULT '',
  -- Canonical: civil AD dates + local minutes. All-day events use dates only,
  -- so a UTC conversion can never shift them a day.
  start_date    TEXT NOT NULL,             -- YYYY-MM-DD (AD)
  end_date      TEXT NOT NULL,
  start_minutes INTEGER,                   -- NULL = all-day
  end_minutes   INTEGER,
  timezone      TEXT NOT NULL DEFAULT 'Asia/Kathmandu',
  entered_as    TEXT NOT NULL DEFAULT 'AD',-- AD|BS — preserved for recurrence/editing
  location      TEXT,
  color         TEXT,
  category      TEXT NOT NULL DEFAULT 'personal', -- personal|meeting|birthday|holiday|reminder
  recurrence_json TEXT,
  page_id       TEXT REFERENCES pages(id),
  task_id       TEXT REFERENCES tasks(id),
  created_at    INTEGER NOT NULL,
  updated_at    INTEGER NOT NULL,
  hlc_physical  INTEGER NOT NULL DEFAULT 0,
  hlc_logical   INTEGER NOT NULL DEFAULT 0,
  last_op_id    TEXT,
  version       INTEGER NOT NULL DEFAULT 1,
  deleted_at    INTEGER
);
CREATE INDEX IF NOT EXISTS idx_events_range ON events(start_date, end_date);

CREATE TABLE IF NOT EXISTS reminders (
  id          TEXT PRIMARY KEY,
  entity_type TEXT NOT NULL,               -- task|event
  entity_id   TEXT NOT NULL,
  remind_at_ms INTEGER NOT NULL,           -- UTC ms instant to fire
  offset_minutes INTEGER,                  -- e.g. 15 = 15 min before start
  delivered_at INTEGER,
  os_schedule_id TEXT,                     -- id returned by the OS notification scheduler
  created_at  INTEGER NOT NULL,
  deleted_at  INTEGER
);
CREATE INDEX IF NOT EXISTS idx_reminders_due ON reminders(remind_at_ms);

CREATE TABLE IF NOT EXISTS tags (
  id           TEXT PRIMARY KEY,
  workspace_id TEXT NOT NULL REFERENCES workspaces(id),
  name         TEXT NOT NULL,
  color        TEXT,
  created_at   INTEGER NOT NULL,
  deleted_at   INTEGER,
  UNIQUE (workspace_id, name)
);

CREATE TABLE IF NOT EXISTS tag_links (
  tag_id      TEXT NOT NULL REFERENCES tags(id),
  entity_type TEXT NOT NULL,
  entity_id   TEXT NOT NULL,
  PRIMARY KEY (tag_id, entity_type, entity_id)
);

CREATE TABLE IF NOT EXISTS page_links (   -- backlinks / linked references
  from_page_id TEXT NOT NULL REFERENCES pages(id),
  to_page_id   TEXT NOT NULL REFERENCES pages(id),
  from_block_id TEXT REFERENCES blocks(id),
  PRIMARY KEY (from_page_id, to_page_id, from_block_id)
);

CREATE TABLE IF NOT EXISTS attachments (
  id           TEXT PRIMARY KEY,
  workspace_id TEXT NOT NULL REFERENCES workspaces(id),
  entity_type  TEXT NOT NULL,
  entity_id    TEXT NOT NULL,
  file_name    TEXT NOT NULL,
  mime_type    TEXT NOT NULL,
  size_bytes   INTEGER NOT NULL,
  sha256       TEXT NOT NULL,              -- content hash; dedupes identical files
  rel_path     TEXT NOT NULL,              -- path inside app-managed attachments dir
  created_at   INTEGER NOT NULL,
  deleted_at   INTEGER
);
CREATE INDEX IF NOT EXISTS idx_attachments_hash ON attachments(sha256);
CREATE INDEX IF NOT EXISTS idx_attachments_entity ON attachments(entity_type, entity_id);

-- Append-only operation log. A row is written in the SAME transaction as the
-- mutation it describes. Ops are never updated or deleted (except by the
-- documented GC after all peers ack + retention window).
CREATE TABLE IF NOT EXISTS sync_ops (
  op_id       TEXT PRIMARY KEY,            -- UUIDv7
  device_id   TEXT NOT NULL,
  device_seq  INTEGER NOT NULL,            -- per-device monotonic, gapless
  entity_type TEXT NOT NULL,
  entity_id   TEXT NOT NULL,
  kind        TEXT NOT NULL,               -- create|update|delete
  parents_json TEXT NOT NULL DEFAULT '[]',
  hlc_physical INTEGER NOT NULL,
  hlc_logical  INTEGER NOT NULL,
  payload_json TEXT NOT NULL DEFAULT '{}',
  created_at  INTEGER NOT NULL,
  UNIQUE (device_id, device_seq)
);
CREATE INDEX IF NOT EXISTS idx_ops_entity ON sync_ops(entity_type, entity_id);

CREATE TABLE IF NOT EXISTS sync_peers (
  device_id     TEXT PRIMARY KEY,
  display_name  TEXT NOT NULL,
  platform      TEXT NOT NULL,
  -- Pairing secret material lives in the OS keychain/keystore, NOT here.
  -- Only a non-secret fingerprint is stored for display/verification.
  key_fingerprint TEXT NOT NULL,
  last_seen_at  INTEGER,
  last_sync_at  INTEGER,
  paired_at     INTEGER NOT NULL,
  revoked       INTEGER NOT NULL DEFAULT 0
);

-- What each peer has acknowledged, per origin device: "peer P has all ops
-- from device D up to seq N". Drives incremental sync + tombstone GC.
CREATE TABLE IF NOT EXISTS sync_cursors (
  peer_device_id   TEXT NOT NULL,
  origin_device_id TEXT NOT NULL,
  acked_seq        INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (peer_device_id, origin_device_id)
);

CREATE TABLE IF NOT EXISTS conflicts (
  id           TEXT PRIMARY KEY,
  entity_type  TEXT NOT NULL,
  entity_id    TEXT NOT NULL,
  field        TEXT,                       -- NULL = whole-entity conflict
  local_op_id  TEXT NOT NULL,
  remote_op_id TEXT NOT NULL,
  local_payload_json  TEXT NOT NULL,
  remote_payload_json TEXT NOT NULL,
  created_at   INTEGER NOT NULL,
  resolved_at  INTEGER,
  resolution   TEXT                        -- kept_local|kept_remote|merged_manual
);
CREATE INDEX IF NOT EXISTS idx_conflicts_open ON conflicts(resolved_at);

CREATE TABLE IF NOT EXISTS settings (
  key        TEXT PRIMARY KEY,
  value_json TEXT NOT NULL,
  scope      TEXT NOT NULL DEFAULT 'device'  -- device (never syncs) | workspace (syncs)
);

-- FTS5 index over user text. Kept in sync by the repository layer inside the
-- same transaction as the content write.
CREATE VIRTUAL TABLE IF NOT EXISTS search_index USING fts5(
  entity_type, entity_id, title, body, tokenize = 'unicode61'
);
