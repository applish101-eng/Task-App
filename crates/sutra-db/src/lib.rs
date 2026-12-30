//! Sutra persistence layer.
//!
//! Rules enforced here (docs/ARCHITECTURE.md §4):
//! - One SQLite file per device. WAL mode, foreign keys ON, busy timeout set.
//! - Every mutation runs in a transaction together with its `sync_ops` row
//!   and its FTS index update. All three commit, or none do.
//! - Deletes are tombstones. Nothing in this layer hard-deletes user content.
//! - IDs are UUIDs generated locally (via SQLite randomblob), never rowids.
//! - No `unwrap()` on database operations in production paths: errors are
//!   returned as `DbError` and surfaced to the UI honestly.

use rusqlite::{params, Connection};
use std::path::Path;
use std::sync::Mutex;

pub mod boards;
pub mod manage;
pub mod sync;
pub use boards::{BoardCard, BoardColumn, ColumnDisposition};
pub use manage::{Label, TimerPreset, TrashDbItem};
pub use sync::{ApplyReport, ConflictOut, OpRecord, PeerOut};
use std::time::{SystemTime, UNIX_EPOCH};

pub const MIGRATION_0001: &str = include_str!("../migrations/0001_init.sql");
pub const MIGRATION_0002: &str = include_str!("../migrations/0002_board_last_op.sql");
pub const MIGRATION_0003: &str = include_str!("../migrations/0003_peer_address.sql");
pub const MIGRATION_0004: &str = include_str!("../migrations/0004_card_prev_column.sql");
pub const MIGRATION_0005: &str = include_str!("../migrations/0005_manage.sql");

/// Highest schema version this build knows how to migrate to.
pub const SCHEMA_VERSION: i64 = 5;

#[derive(Debug)]
pub enum DbError {
    Sqlite(rusqlite::Error),
    Migration(String),
    NotFound(String),
}
impl std::fmt::Display for DbError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DbError::Sqlite(e) => write!(f, "sqlite error: {e}"),
            DbError::Migration(m) => write!(f, "migration error: {m}"),
            DbError::NotFound(what) => write!(f, "not found: {what}"),
        }
    }
}
impl std::error::Error for DbError {}
impl From<rusqlite::Error> for DbError {
    fn from(e: rusqlite::Error) -> Self { DbError::Sqlite(e) }
}
pub type Result<T> = std::result::Result<T, DbError>;

pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// UUIDv4 string generated from SQLite's CSPRNG-backed randomblob.
fn new_uuid(conn: &Connection) -> Result<String> {
    let hex: String = conn.query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))?;
    Ok(format!(
        "{}-{}-4{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[13..16],
        {
            let v = u8::from_str_radix(&hex[16..18], 16).unwrap_or(0);
            format!("{:02x}", (v & 0x3f) | 0x80)
        },
        &hex[20..32]
    ))
}

#[derive(Debug, Clone)]
pub struct BlockIn {
    pub id: String,
    pub block_type: String,
    pub content_json: String,
    pub sort_key: String,
}

#[derive(Debug, Clone)]
pub struct BlockOut {
    pub id: String,
    pub block_type: String,
    pub content_json: String,
    pub sort_key: String,
}

#[derive(Debug, Clone)]
pub struct PageRow {
    pub id: String,
    pub parent_id: Option<String>,
    pub title: String,
    pub sort_key: String,
    pub icon: Option<String>,
}

#[derive(Debug, Clone)]
pub struct TaskOut {
    pub id: String,
    pub title: String,
    pub description: String,
    pub status: String,
    pub priority: String,
    pub start_date: Option<String>,
    pub due_date: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone)]
pub struct EventOut {
    pub id: String,
    pub title: String,
    pub start_date: String,
    pub all_day: bool,
}

/// Full event row for the calendar workspace: dates are civil AD
/// (YYYY-MM-DD); minutes are local minutes after midnight, None for
/// all-day events.
#[derive(Debug, Clone)]
pub struct EventRow {
    pub id: String,
    pub title: String,
    pub description: String,
    pub start_date: String,
    pub end_date: String,
    pub start_minutes: Option<i64>,
    pub end_minutes: Option<i64>,
    pub category: String,
    pub color: Option<String>,
    pub location: Option<String>,
}

/// Recursively collect human-readable text from a block's JSON content.
/// Works for both the simple {"text": "..."} shape and full ProseMirror
/// node JSON ({"type":"paragraph","content":[{"type":"text","text":"..."}]}).
pub fn extract_text(content_json: &str) -> String {
    fn walk(v: &serde_json::Value, out: &mut Vec<String>) {
        match v {
            serde_json::Value::Object(map) => {
                if let Some(serde_json::Value::String(t)) = map.get("text") {
                    out.push(t.clone());
                }
                for (k, val) in map {
                    if k != "text" {
                        walk(val, out);
                    }
                }
            }
            serde_json::Value::Array(items) => {
                for item in items {
                    walk(item, out);
                }
            }
            _ => {}
        }
    }
    let parsed: std::result::Result<serde_json::Value, _> = serde_json::from_str(content_json);
    match parsed {
        Ok(v) => {
            let mut parts = Vec::new();
            walk(&v, &mut parts);
            parts.join(" ")
        }
        Err(_) => content_json.to_string(),
    }
}

pub struct Db {
    conn: Mutex<Connection>,
}

impl Db {
    pub fn open(path: &Path) -> Result<Db> {
        let conn = Connection::open(path)?;
        Self::configure(&conn)?;
        let db = Db { conn: Mutex::new(conn) };
        db.migrate_with_backup(path)?;
        Ok(db)
    }

    /// Migrate, but never migrate an existing database unbacked
    /// (Final Phase 4 rule: any migration needs a backup and a
    /// recovery path). When the file already holds a schema older
    /// than this build's, a verified `VACUUM INTO` copy is written
    /// beside it as `<name>.pre-v<N>-backup-<unix-ms>.db` BEFORE any
    /// migration runs; if the backup cannot be written or fails its
    /// integrity check, opening fails and the original file is left
    /// untouched. Recovery: close the app, replace the database
    /// file with that backup copy, reopen (the older schema is
    /// exactly as it was). Fresh files (no schema yet) need no
    /// backup — there is no user data to lose.
    fn migrate_with_backup(&self, path: &Path) -> Result<()> {
        let applied = {
            let conn = self.conn.lock().expect("db mutex poisoned");
            let has_table: bool = conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master
                     WHERE type = 'table' AND name = 'schema_migrations'",
                    [],
                    |r| r.get::<_, i64>(0),
                )
                .map(|n| n > 0)
                .unwrap_or(false);
            if has_table {
                conn.query_row(
                    "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
                    [],
                    |r| r.get::<_, i64>(0),
                )?
            } else {
                0
            }
        };
        if applied > 0 && applied < SCHEMA_VERSION {
            let stamp = now_ms();
            let backup = path.with_file_name(format!(
                "{}.pre-v{}-backup-{}.db",
                path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "sutra.db".into()),
                SCHEMA_VERSION,
                stamp
            ));
            self.backup_to(&backup).map_err(|e| {
                DbError::Migration(format!(
                    "pre-migration backup to {} failed ({e}); database left untouched",
                    backup.display()
                ))
            })?;
            // Verify the backup actually opens and is intact before
            // touching the original — an unverified backup is no
            // recovery path.
            let check = Connection::open(&backup).and_then(|c| {
                c.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))
            });
            match check {
                Ok(ref s) if s == "ok" => {}
                other => {
                    return Err(DbError::Migration(format!(
                        "pre-migration backup {} failed verification ({other:?}); \
                         database left untouched",
                        backup.display()
                    )));
                }
            }
        }
        self.migrate()
    }

    pub fn open_in_memory() -> Result<Db> {
        let conn = Connection::open_in_memory()?;
        Self::configure(&conn)?;
        let db = Db { conn: Mutex::new(conn) };
        db.migrate()?;
        Ok(db)
    }

    fn configure(conn: &Connection) -> Result<()> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        Ok(())
    }

    /// Transactional, versioned migrations. A failed migration rolls back and
    /// leaves the previous schema untouched; the app must stop and report,
    /// never reset the database. (Pre-migration backup hook lives in the
    /// Tauri layer, which knows the backup directory.)
    pub fn migrate(&self) -> Result<()> {
        let mut conn = self.conn.lock().expect("db mutex poisoned");
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS schema_migrations (
               version INTEGER PRIMARY KEY, applied_at INTEGER NOT NULL);",
        )?;
        let applied: i64 = conn.query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_migrations", [], |r| r.get(0))?;
        if applied < 1 {
            let tx = conn.transaction()?;
            tx.execute_batch(MIGRATION_0001)?;
            tx.execute(
                "INSERT INTO schema_migrations (version, applied_at) VALUES (1, ?1)",
                params![now_ms()],
            )?;
            tx.commit()?;
        }
        if applied < 2 {
            let tx = conn.transaction()?;
            tx.execute_batch(MIGRATION_0002)?;
            tx.execute(
                "INSERT INTO schema_migrations (version, applied_at) VALUES (2, ?1)",
                params![now_ms()],
            )?;
            tx.commit()?;
        }
        if applied < 3 {
            let tx = conn.transaction()?;
            tx.execute_batch(MIGRATION_0003)?;
            tx.execute(
                "INSERT INTO schema_migrations (version, applied_at) VALUES (3, ?1)",
                params![now_ms()],
            )?;
            tx.commit()?;
        }
        if applied < 4 {
            let tx = conn.transaction()?;
            tx.execute_batch(MIGRATION_0004)?;
            tx.execute(
                "INSERT INTO schema_migrations (version, applied_at) VALUES (4, ?1)",
                params![now_ms()],
            )?;
            tx.commit()?;
        }
        if applied < 5 {
            let tx = conn.transaction()?;
            tx.execute_batch(MIGRATION_0005)?;
            tx.execute(
                "INSERT INTO schema_migrations (version, applied_at) VALUES (5, ?1)",
                params![now_ms()],
            )?;
            tx.commit()?;
        }
        Ok(())
    }

    pub fn schema_version(&self) -> Result<i64> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        Ok(conn.query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_migrations", [], |r| r.get(0))?)
    }

    /// This device's stable UUID, created once on first run.
    pub fn device_id(&self) -> Result<String> {
        let mut conn = self.conn.lock().expect("db mutex poisoned");
        if let Ok(id) = conn.query_row(
            "SELECT value FROM app_meta WHERE key = 'device_id'", [], |r| r.get::<_, String>(0))
        {
            return Ok(id);
        }
        let tx = conn.transaction()?;
        let id = new_uuid(&tx)?;
        tx.execute(
            "INSERT INTO app_meta (key, value) VALUES ('device_id', ?1)", params![id])?;
        tx.execute(
            "INSERT INTO devices (device_id, display_name, platform, is_self, created_at)
             VALUES (?1, 'This device', ?2, 1, ?3)",
            params![id, std::env::consts::OS, now_ms()],
        )?;
        tx.commit()?;
        Ok(id)
    }

    fn next_seq(tx: &Connection, device_id: &str) -> Result<i64> {
        Ok(tx.query_row(
            "SELECT COALESCE(MAX(device_seq), 0) + 1 FROM sync_ops WHERE device_id = ?1",
            params![device_id], |r| r.get(0))?)
    }

    fn write_op(
        tx: &Connection, device_id: &str, entity_type: &str, entity_id: &str,
        kind: &str, payload_json: &str, parents: &[String],
    ) -> Result<String> {
        let op_id = new_uuid(tx)?;
        let seq = Self::next_seq(tx, device_id)?;
        let now = now_ms();
        let parents_json = serde_json::to_string(parents).unwrap_or_else(|_| "[]".into());
        tx.execute(
            "INSERT INTO sync_ops (op_id, device_id, device_seq, entity_type, entity_id,
                                   kind, parents_json, hlc_physical, hlc_logical,
                                   payload_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0, ?9, ?8)",
            params![op_id, device_id, seq, entity_type, entity_id, kind, parents_json, now, payload_json],
        )?;
        Ok(op_id)
    }

    /// The entity's current last_op_id — the causal parent of its next op.
    fn last_op_of(tx: &Connection, table: &str, entity_id: &str) -> Option<String> {
        // `table` is only ever a hardcoded literal from this module.
        tx.query_row(
            &format!("SELECT last_op_id FROM {table} WHERE id = ?1"),
            params![entity_id], |r| r.get::<_, Option<String>>(0),
        )
        .ok()
        .flatten()
    }

    pub fn create_workspace(&self, name: &str) -> Result<String> {
        let mut conn = self.conn.lock().expect("db mutex poisoned");
        let device = self.device_id_inner(&conn)?;
        let tx = conn.transaction()?;
        let id = new_uuid(&tx)?;
        let now = now_ms();
        tx.execute(
            "INSERT INTO workspaces (id, name, created_at, updated_at) VALUES (?1, ?2, ?3, ?3)",
            params![id, name, now],
        )?;
        let payload = serde_json::json!({ "name": name }).to_string();
        Self::write_op(&tx, &device, "workspace", &id, "create", &payload, &[])?;
        tx.commit()?;
        Ok(id)
    }

    /// All workspaces on this device, including ones that arrived via sync.
    /// The UI reads across all of them (a synced workspace keeps its own id);
    /// new content is created in the primary workspace.
    pub fn list_workspaces(&self) -> Result<Vec<(String, String)>> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        let mut stmt = conn.prepare(
            "SELECT id, name FROM workspaces WHERE deleted_at IS NULL ORDER BY created_at")?;
        let rows = stmt.query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;
        let mut out = Vec::new();
        for row in rows { out.push(row?); }
        Ok(out)
    }

    /// First-run bootstrap: returns the default workspace, creating it if the
    /// user has none. Called by the Tauri layer at startup.
    pub fn get_or_create_default_workspace(&self, name: &str) -> Result<String> {
        {
            let conn = self.conn.lock().expect("db mutex poisoned");
            if let Ok(id) = conn.query_row(
                "SELECT id FROM workspaces WHERE deleted_at IS NULL ORDER BY created_at LIMIT 1",
                [], |r| r.get::<_, String>(0))
            {
                return Ok(id);
            }
        }
        self.create_workspace(name)
    }

    /// Workspace convergence for device-to-device sync. After a sync,
    /// every device holds every workspace, but the user has one body of
    /// work — so merge all workspaces into one canonical workspace:
    /// the one holding the most live content (ties: oldest first, then
    /// smallest id). Content rows are reassigned to the canonical
    /// workspace; the emptied workspace rows themselves are left in
    /// place. The rule is a pure function of the synced data, so every
    /// device computes the same result and the merge needs no sync ops
    /// of its own. Returns the canonical workspace id, or None when
    /// there are no workspaces yet.
    pub fn converge_workspaces(&self) -> Result<Option<String>> {
        let mut conn = self.conn.lock().expect("db mutex poisoned");
        let tx = conn.transaction()?;
        let workspaces: Vec<(String, i64)> = {
            let mut stmt = tx.prepare(
                "SELECT id, created_at FROM workspaces WHERE deleted_at IS NULL")?;
            let rows = stmt.query_map([], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
            })?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            out
        };
        if workspaces.len() <= 1 {
            return Ok(workspaces.first().map(|w| w.0.clone()));
        }
        let mut best: Option<(String, i64, i64)> = None; // (id, score, created_at)
        for (id, created) in &workspaces {
            let score: i64 = tx.query_row(
                "SELECT (SELECT COUNT(*) FROM pages WHERE workspace_id = ?1 AND deleted_at IS NULL)
                      + (SELECT COUNT(*) FROM tasks WHERE workspace_id = ?1 AND deleted_at IS NULL)
                      + (SELECT COUNT(*) FROM events WHERE workspace_id = ?1 AND deleted_at IS NULL)
                      + (SELECT COUNT(*) FROM boards WHERE workspace_id = ?1 AND deleted_at IS NULL)
                      + (SELECT COUNT(*) FROM projects WHERE workspace_id = ?1 AND deleted_at IS NULL)",
                params![id], |r| r.get(0))?;
            let better = match &best {
                None => true,
                Some((bid, bscore, bcreated)) => {
                    score > *bscore
                        || (score == *bscore
                            && (*created < *bcreated
                                || (*created == *bcreated && id < bid)))
                }
            };
            if better {
                best = Some((id.clone(), score, *created));
            }
        }
        let canonical = best.expect("at least one workspace").0;
        for (id, _) in &workspaces {
            if *id == canonical {
                continue;
            }
            for table in ["pages", "projects", "tasks", "boards", "events", "attachments"] {
                tx.execute(
                    &format!("UPDATE {table} SET workspace_id = ?1 WHERE workspace_id = ?2"),
                    params![canonical, id])?;
            }
            // Tags are UNIQUE(workspace_id, name): keep the canonical
            // workspace's tag when both sides have one with that name.
            tx.execute(
                "UPDATE OR IGNORE tags SET workspace_id = ?1 WHERE workspace_id = ?2",
                params![canonical, id])?;
        }
        tx.commit()?;
        Ok(Some(canonical))
    }

    fn device_id_inner(&self, conn: &Connection) -> Result<String> {
        // Self-initializing: the device id is created on first use, whichever
        // entry point comes first (callers invoke this before opening their
        // transaction, so the insert is safe).
        if let Ok(id) = conn.query_row(
            "SELECT value FROM app_meta WHERE key = 'device_id'", [], |r| r.get::<_, String>(0))
        {
            return Ok(id);
        }
        let id = new_uuid(conn)?;
        conn.execute(
            "INSERT INTO app_meta (key, value) VALUES ('device_id', ?1)", params![id])?;
        conn.execute(
            "INSERT INTO devices (device_id, display_name, platform, is_self, created_at)
             VALUES (?1, 'This device', ?2, 1, ?3)",
            params![id, std::env::consts::OS, now_ms()])?;
        Ok(id)
    }

    /// Create a page + its sync op + its FTS row in ONE transaction.
    pub fn create_page(&self, workspace_id: &str, parent_id: Option<&str>, title: &str) -> Result<String> {
        let mut conn = self.conn.lock().expect("db mutex poisoned");
        let device = self.device_id_inner(&conn)?;
        let tx = conn.transaction()?;
        let id = new_uuid(&tx)?;
        let now = now_ms();
        tx.execute(
            "INSERT INTO pages (id, workspace_id, parent_id, title, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
            params![id, workspace_id, parent_id, title, now],
        )?;
        // Payloads are SELF-CONTAINED: a peer must be able to rebuild the
        // entity from the op log alone, without asking us anything else.
        let payload = serde_json::json!({
            "workspace_id": workspace_id, "parent_id": parent_id, "title": title,
        }).to_string();
        let op_id = Self::write_op(&tx, &device, "page", &id, "create", &payload, &[])?;
        tx.execute(
            "UPDATE pages SET last_op_id = ?1 WHERE id = ?2", params![op_id, id])?;
        tx.execute(
            "INSERT INTO search_index (entity_type, entity_id, title, body)
             VALUES ('page', ?1, ?2, '')",
            params![id, title],
        )?;
        tx.commit()?;
        Ok(id)
    }

    /// Soft delete: sets the tombstone and logs a delete op. Never hard-deletes.
    pub fn delete_page(&self, page_id: &str) -> Result<()> {
        let mut conn = self.conn.lock().expect("db mutex poisoned");
        let device = self.device_id_inner(&conn)?;
        let tx = conn.transaction()?;
        let now = now_ms();
        let n = tx.execute(
            "UPDATE pages SET deleted_at = ?1, updated_at = ?1, version = version + 1
             WHERE id = ?2 AND deleted_at IS NULL",
            params![now, page_id],
        )?;
        if n == 0 {
            return Err(DbError::NotFound(format!("page {page_id}")));
        }
        let parent = Self::last_op_of(&tx, "pages", page_id);
        Self::write_op(&tx, &device, "page", page_id, "delete", "{}",
                       &parent.into_iter().collect::<Vec<_>>())?;
        // A tombstoned page must disappear from search in the same transaction.
        tx.execute(
            "DELETE FROM search_index WHERE entity_type = 'page' AND entity_id = ?1",
            params![page_id])?;
        tx.commit()?;
        Ok(())
    }

    pub fn update_page_title(&self, page_id: &str, title: &str) -> Result<()> {
        let mut conn = self.conn.lock().expect("db mutex poisoned");
        let device = self.device_id_inner(&conn)?;
        let tx = conn.transaction()?;
        let now = now_ms();
        let parent = Self::last_op_of(&tx, "pages", page_id);
        let n = tx.execute(
            "UPDATE pages SET title = ?1, updated_at = ?2, version = version + 1
             WHERE id = ?3 AND deleted_at IS NULL",
            params![title, now, page_id])?;
        if n == 0 {
            return Err(DbError::NotFound(format!("page {page_id}")));
        }
        let payload = serde_json::json!({ "field": "title", "title": title }).to_string();
        let op_id = Self::write_op(&tx, &device, "page", page_id, "update", &payload,
                                   &parent.into_iter().collect::<Vec<_>>())?;
        tx.execute("UPDATE pages SET last_op_id = ?1 WHERE id = ?2", params![op_id, page_id])?;
        tx.execute(
            "UPDATE search_index SET title = ?1 WHERE entity_type = 'page' AND entity_id = ?2",
            params![title, page_id])?;
        tx.commit()?;
        Ok(())
    }

    /// Replace a page's block set atomically: upserts the given blocks,
    /// tombstones blocks that vanished, refreshes the FTS body from the
    /// blocks' extracted text, and appends ONE update op whose parents point
    /// at the page's previous op. Block IDs are caller-owned and stable —
    /// the editor (TipTap UniqueId) mints them, this layer never rewrites them.
    pub fn save_page_blocks(&self, page_id: &str, blocks: &[BlockIn]) -> Result<()> {
        let mut conn = self.conn.lock().expect("db mutex poisoned");
        let device = self.device_id_inner(&conn)?;
        let tx = conn.transaction()?;
        let now = now_ms();
        // Tombstone blocks that are no longer present.
        let keep: Vec<String> = blocks.iter().map(|b| b.id.clone()).collect();
        {
            let mut stmt = tx.prepare(
                "SELECT id FROM blocks WHERE page_id = ?1 AND deleted_at IS NULL")?;
            let existing: Vec<String> = stmt
                .query_map(params![page_id], |r| r.get::<_, String>(0))?
                .collect::<std::result::Result<_, _>>()?;
            drop(stmt);
            for old in existing {
                if !keep.contains(&old) {
                    tx.execute(
                        "UPDATE blocks SET deleted_at = ?1, updated_at = ?1, version = version + 1 WHERE id = ?2",
                        params![now, old])?;
                }
            }
        }
        let mut body = String::new();
        for b in blocks {
            tx.execute(
                "INSERT INTO blocks (id, page_id, type, content_json, sort_key, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)
                 ON CONFLICT(id) DO UPDATE SET type = excluded.type,
                   content_json = excluded.content_json, sort_key = excluded.sort_key,
                   updated_at = excluded.updated_at, deleted_at = NULL, version = version + 1",
                params![b.id, page_id, b.block_type, b.content_json, b.sort_key, now])?;
            let text = extract_text(&b.content_json);
            if !text.is_empty() {
                if !body.is_empty() { body.push('\n'); }
                body.push_str(&text);
            }
        }
        let parent = Self::last_op_of(&tx, "pages", page_id);
        // Full block set in the payload — peers rebuild page content from
        // this op alone. "field" marks which field the op touches, which is
        // what field-level conflict detection keys on.
        let payload = serde_json::json!({
            "field": "blocks",
            "blocks": blocks.iter().map(|b| serde_json::json!({
                "id": b.id, "type": b.block_type,
                "content_json": b.content_json, "sort_key": b.sort_key,
            })).collect::<Vec<_>>(),
        }).to_string();
        let op_id = Self::write_op(&tx, &device, "page", page_id, "update", &payload,
                                   &parent.into_iter().collect::<Vec<_>>())?;
        tx.execute(
            "UPDATE pages SET updated_at = ?1, last_op_id = ?2, version = version + 1 WHERE id = ?3",
            params![now, op_id, page_id])?;
        tx.execute(
            "UPDATE search_index SET body = ?1 WHERE entity_type = 'page' AND entity_id = ?2",
            params![body, page_id])?;
        tx.commit()?;
        Ok(())
    }

    pub fn get_page_blocks(&self, page_id: &str) -> Result<Vec<BlockOut>> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        let mut stmt = conn.prepare(
            "SELECT id, type, content_json, sort_key FROM blocks
             WHERE page_id = ?1 AND deleted_at IS NULL ORDER BY sort_key")?;
        let rows = stmt.query_map(params![page_id], |r| {
            Ok(BlockOut {
                id: r.get(0)?, block_type: r.get(1)?,
                content_json: r.get(2)?, sort_key: r.get(3)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows { out.push(row?); }
        Ok(out)
    }

    pub fn list_pages(&self, workspace_id: &str) -> Result<Vec<(String, Option<String>, String)>> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        let mut stmt = conn.prepare(
            "SELECT id, parent_id, title FROM pages
             WHERE workspace_id = ?1 AND deleted_at IS NULL ORDER BY sort_key, created_at")?;
        let rows = stmt.query_map(params![workspace_id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, String>(2)?))
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Full page row for tree UIs (adds sort_key + icon to list_pages).
    pub fn list_pages_full(&self, workspace_id: &str) -> Result<Vec<PageRow>> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        let mut stmt = conn.prepare(
            "SELECT id, parent_id, title, sort_key, icon FROM pages
             WHERE workspace_id = ?1 AND deleted_at IS NULL ORDER BY sort_key, created_at")?;
        let rows = stmt.query_map(params![workspace_id], |r| {
            Ok(PageRow {
                id: r.get(0)?,
                parent_id: r.get(1)?,
                title: r.get(2)?,
                sort_key: r.get(3)?,
                icon: r.get(4)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Move a page under a new parent (or to the top level with None).
    /// Field-level op, mirroring set_task_due_date.
    pub fn set_page_parent(&self, page_id: &str, parent_id: Option<&str>) -> Result<()> {
        let mut conn = self.conn.lock().expect("db mutex poisoned");
        let device = self.device_id_inner(&conn)?;
        let tx = conn.transaction()?;
        let now = now_ms();
        let n = tx.execute(
            "UPDATE pages SET parent_id = ?1, updated_at = ?2, version = version + 1
             WHERE id = ?3 AND deleted_at IS NULL",
            params![parent_id, now, page_id])?;
        if n == 0 {
            return Err(DbError::NotFound(format!("page {page_id}")));
        }
        let payload = serde_json::json!({ "field": "parent_id", "parent_id": parent_id }).to_string();
        let parent = Self::last_op_of(&tx, "pages", page_id);
        let op_id = Self::write_op(&tx, &device, "page", page_id, "update", &payload,
                                   &parent.into_iter().collect::<Vec<_>>())?;
        tx.execute("UPDATE pages SET last_op_id = ?1 WHERE id = ?2", params![op_id, page_id])?;
        tx.commit()?;
        Ok(())
    }

    /// Set a page's sibling ordering key. Field-level op.
    pub fn set_page_sort_key(&self, page_id: &str, sort_key: &str) -> Result<()> {
        let mut conn = self.conn.lock().expect("db mutex poisoned");
        let device = self.device_id_inner(&conn)?;
        let tx = conn.transaction()?;
        let now = now_ms();
        let n = tx.execute(
            "UPDATE pages SET sort_key = ?1, updated_at = ?2, version = version + 1
             WHERE id = ?3 AND deleted_at IS NULL",
            params![sort_key, now, page_id])?;
        if n == 0 {
            return Err(DbError::NotFound(format!("page {page_id}")));
        }
        let payload = serde_json::json!({ "field": "sort_key", "sort_key": sort_key }).to_string();
        let parent = Self::last_op_of(&tx, "pages", page_id);
        let op_id = Self::write_op(&tx, &device, "page", page_id, "update", &payload,
                                   &parent.into_iter().collect::<Vec<_>>())?;
        tx.execute("UPDATE pages SET last_op_id = ?1 WHERE id = ?2", params![op_id, page_id])?;
        tx.commit()?;
        Ok(())
    }

    pub fn create_task(&self, workspace_id: &str, title: &str) -> Result<String> {
        self.create_todo(workspace_id, title, None)
    }

    /// Create a to-do and place it on the Kanban in ONE transaction
    /// (Final Phase 4: one record, many views — never a copy, and
    /// never a to-do that exists in the list but not the Kanban).
    /// New to-dos land in the "To Do" column; `due_date` is the
    /// civil AD date the creating view was showing (Schedule day,
    /// Calendar day, right-panel date, Today), or None for Anytime.
    /// Every creation path in the app goes through here or
    /// `add_card` (created inside a chosen column).
    pub fn create_todo(
        &self,
        workspace_id: &str,
        title: &str,
        due_date: Option<&str>,
    ) -> Result<String> {
        let mut conn = self.conn.lock().expect("db mutex poisoned");
        let device = self.device_id_inner(&conn)?;
        let tx = conn.transaction()?;
        let id = new_uuid(&tx)?;
        let now = now_ms();
        tx.execute(
            "INSERT INTO tasks (id, workspace_id, title, due_date, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
            params![id, workspace_id, title, due_date, now],
        )?;
        let payload = serde_json::json!({
            "workspace_id": workspace_id, "title": title, "status": "todo",
            "due_date": due_date,
        }).to_string();
        let op_id = Self::write_op(&tx, &device, "task", &id, "create", &payload, &[])?;
        tx.execute("UPDATE tasks SET last_op_id = ?1 WHERE id = ?2", params![op_id, id])?;
        tx.execute(
            "INSERT INTO search_index (entity_type, entity_id, title, body)
             VALUES ('task', ?1, ?2, '')",
            params![id, title],
        )?;
        // Placement in the default open column, same transaction.
        let board_id = Self::ensure_board_tx(&tx, &device, workspace_id)?;
        if let Some(column_id) = Self::default_column_tx(&tx, &board_id, false) {
            let key = Self::append_key_tx(&tx, &column_id)?;
            Self::write_placement_tx(&tx, &device, &board_id, &id, &column_id, &key, None)?;
        }
        tx.commit()?;
        Ok(id)
    }

    pub fn list_tasks(&self, workspace_id: &str) -> Result<Vec<TaskOut>> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        let mut stmt = conn.prepare(
            "SELECT id, title, description, status, priority, start_date, due_date, created_at, updated_at FROM tasks
             WHERE workspace_id = ?1 AND deleted_at IS NULL ORDER BY created_at")?;
        let rows = stmt.query_map(params![workspace_id], |r| {
            Ok(TaskOut {
                id: r.get(0)?, title: r.get(1)?, description: r.get(2)?, status: r.get(3)?,
                priority: r.get(4)?, start_date: r.get(5)?, due_date: r.get(6)?,
                created_at: r.get(7)?, updated_at: r.get(8)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows { out.push(row?); }
        Ok(out)
    }

    /// Tick / untick a to-do (Final Phase 4): status and Kanban
    /// column change together, in one transaction, whichever view
    /// the tick came from. Ticking moves the card to Done and
    /// remembers its column; unticking returns it to that column
    /// (falling back to "To Do" if the remembered column is gone).
    /// With no Done column the status still changes and the card
    /// stays where it is.
    pub fn set_task_status(&self, task_id: &str, status: &str) -> Result<()> {
        let mut conn = self.conn.lock().expect("db mutex poisoned");
        let device = self.device_id_inner(&conn)?;
        let tx = conn.transaction()?;
        let workspace_id: String = tx.query_row(
            "SELECT workspace_id FROM tasks WHERE id = ?1 AND deleted_at IS NULL",
            params![task_id],
            |r| r.get(0),
        )?;
        Self::set_status_tx(&tx, &device, task_id, status)?;
        let board_id = Self::ensure_board_tx(&tx, &device, &workspace_id)?;
        let placement = Self::placement_tx(&tx, &board_id, task_id);
        if status == "done" {
            if let Some(done_col) = Self::column_by_name_tx(&tx, &board_id, boards::DONE_COLUMN) {
                match &placement {
                    Some((_, col, _)) if *col == done_col => {}
                    Some((_, col, _)) => {
                        let key = Self::append_key_tx(&tx, &done_col)?;
                        Self::write_placement_tx(
                            &tx, &device, &board_id, task_id, &done_col, &key,
                            Some(Some(col.as_str())),
                        )?;
                    }
                    None => {
                        let prev = Self::default_column_tx(&tx, &board_id, false)
                            .filter(|id| id != &done_col);
                        let key = Self::append_key_tx(&tx, &done_col)?;
                        Self::write_placement_tx(
                            &tx, &device, &board_id, task_id, &done_col, &key,
                            Some(prev.as_deref()),
                        )?;
                    }
                }
            } else if placement.is_none() {
                // No Done column: still guarantee a placement.
                if let Some(col) = Self::default_column_tx(&tx, &board_id, true) {
                    let key = Self::append_key_tx(&tx, &col)?;
                    Self::write_placement_tx(
                        &tx, &device, &board_id, task_id, &col, &key, None,
                    )?;
                }
            }
        } else {
            match &placement {
                Some((_, col, prev))
                    if Self::column_name_tx(&tx, col).as_deref()
                        == Some(boards::DONE_COLUMN) =>
                {
                    let target = prev
                        .clone()
                        .filter(|id| {
                            Self::column_name_tx(&tx, id)
                                .is_some_and(|n| n != boards::DONE_COLUMN)
                        })
                        .or_else(|| Self::default_column_tx(&tx, &board_id, false));
                    if let Some(target) = target {
                        if target != *col {
                            let key = Self::append_key_tx(&tx, &target)?;
                            Self::write_placement_tx(
                                &tx, &device, &board_id, task_id, &target, &key,
                                Some(None),
                            )?;
                        }
                    }
                }
                Some(_) => {}
                None => {
                    if let Some(col) = Self::default_column_tx(&tx, &board_id, false) {
                        let key = Self::append_key_tx(&tx, &col)?;
                        Self::write_placement_tx(
                            &tx, &device, &board_id, task_id, &col, &key, None,
                        )?;
                    }
                }
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Set or clear a task's due date (AD, "YYYY-MM-DD"). Field-level op,
    /// mirroring set_task_status, so the change syncs and merges per-field.
    pub fn set_task_due_date(&self, task_id: &str, due_date: Option<&str>) -> Result<()> {
        let mut conn = self.conn.lock().expect("db mutex poisoned");
        let device = self.device_id_inner(&conn)?;
        let tx = conn.transaction()?;
        let now = now_ms();
        let n = tx.execute(
            "UPDATE tasks SET due_date = ?1, updated_at = ?2, version = version + 1
             WHERE id = ?3 AND deleted_at IS NULL",
            params![due_date, now, task_id])?;
        if n == 0 {
            return Err(DbError::NotFound(format!("task {task_id}")));
        }
        let payload = serde_json::json!({ "field": "due_date", "due_date": due_date }).to_string();
        let parent = Self::last_op_of(&tx, "tasks", task_id);
        let op_id = Self::write_op(&tx, &device, "task", task_id, "update", &payload,
                                   &parent.into_iter().collect::<Vec<_>>())?;
        tx.execute("UPDATE tasks SET last_op_id = ?1 WHERE id = ?2", params![op_id, task_id])?;
        tx.commit()?;
        Ok(())
    }

    /// Device-local settings (scope 'device', never synced): UI layout,
    /// theme and other per-machine preferences. Plain upsert — the settings
    /// table carries no HLC/op columns by design.
    pub fn get_setting(&self, key: &str) -> Result<Option<String>> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        let v = conn.query_row(
            "SELECT value_json FROM settings WHERE key = ?1",
            params![key], |r| r.get::<_, String>(0)).ok();
        Ok(v)
    }

    pub fn set_setting(&self, key: &str, value_json: &str) -> Result<()> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        conn.execute(
            "INSERT INTO settings (key, value_json, scope) VALUES (?1, ?2, 'device')
             ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json",
            params![key, value_json])?;
        Ok(())
    }

    pub fn create_event(&self, workspace_id: &str, title: &str, start_date: &str) -> Result<String> {
        let mut conn = self.conn.lock().expect("db mutex poisoned");
        let device = self.device_id_inner(&conn)?;
        let tx = conn.transaction()?;
        let id = new_uuid(&tx)?;
        let now = now_ms();
        tx.execute(
            "INSERT INTO events (id, workspace_id, title, start_date, end_date, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?4, ?5, ?5)",
            params![id, workspace_id, title, start_date, now])?;
        let payload = serde_json::json!({
            "workspace_id": workspace_id, "title": title, "start_date": start_date,
        }).to_string();
        let op_id = Self::write_op(&tx, &device, "event", &id, "create", &payload, &[])?;
        tx.execute("UPDATE events SET last_op_id = ?1 WHERE id = ?2", params![op_id, id])?;
        tx.execute(
            "INSERT INTO search_index (entity_type, entity_id, title, body)
             VALUES ('event', ?1, ?2, '')",
            params![id, title])?;
        tx.commit()?;
        Ok(id)
    }

    pub fn list_events(&self, workspace_id: &str) -> Result<Vec<EventOut>> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        let mut stmt = conn.prepare(
            "SELECT id, title, start_date, start_minutes FROM events
             WHERE workspace_id = ?1 AND deleted_at IS NULL ORDER BY start_date")?;
        let rows = stmt.query_map(params![workspace_id], |r| {
            Ok(EventOut {
                id: r.get(0)?, title: r.get(1)?, start_date: r.get(2)?,
                all_day: r.get::<_, Option<i64>>(3)?.is_none(),
            })
        })?;
        let mut out = Vec::new();
        for row in rows { out.push(row?); }
        Ok(out)
    }

    /// Full event rows overlapping an AD date range (inclusive) — the
    /// calendar workspace's read path.
    pub fn list_events_range(
        &self, workspace_id: &str, from_ad: &str, to_ad: &str,
    ) -> Result<Vec<EventRow>> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        let mut stmt = conn.prepare(
            "SELECT id, title, description, start_date, end_date, start_minutes,
                    end_minutes, category, color, location
             FROM events
             WHERE workspace_id = ?1 AND deleted_at IS NULL
               AND start_date <= ?3 AND end_date >= ?2
             ORDER BY start_date, COALESCE(start_minutes, -1)")?;
        let rows = stmt.query_map(params![workspace_id, from_ad, to_ad], |r| {
            Ok(EventRow {
                id: r.get(0)?, title: r.get(1)?, description: r.get(2)?,
                start_date: r.get(3)?, end_date: r.get(4)?,
                start_minutes: r.get(5)?, end_minutes: r.get(6)?,
                category: r.get(7)?, color: r.get(8)?, location: r.get(9)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows { out.push(row?); }
        Ok(out)
    }

    /// Create an event with full calendar fields. The create op's
    /// payload carries every field (payload key = field name) so peers
    /// reconstruct the event exactly and later field ops have a base.
    #[allow(clippy::too_many_arguments)]
    pub fn create_event_full(
        &self,
        workspace_id: &str,
        title: &str,
        description: &str,
        start_date: &str,
        end_date: &str,
        start_minutes: Option<i64>,
        end_minutes: Option<i64>,
        category: &str,
        color: Option<&str>,
        location: Option<&str>,
    ) -> Result<String> {
        let mut conn = self.conn.lock().expect("db mutex poisoned");
        let device = self.device_id_inner(&conn)?;
        let tx = conn.transaction()?;
        let id = new_uuid(&tx)?;
        let now = now_ms();
        tx.execute(
            "INSERT INTO events (id, workspace_id, title, description, start_date, end_date,
                                 start_minutes, end_minutes, category, color, location,
                                 created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?12)",
            params![id, workspace_id, title, description, start_date, end_date,
                    start_minutes, end_minutes, category, color, location, now])?;
        let payload = serde_json::json!({
            "workspace_id": workspace_id, "title": title, "description": description,
            "start_date": start_date, "end_date": end_date,
            "start_minutes": start_minutes, "end_minutes": end_minutes,
            "category": category, "color": color, "location": location,
        }).to_string();
        let op_id = Self::write_op(&tx, &device, "event", &id, "create", &payload, &[])?;
        tx.execute("UPDATE events SET last_op_id = ?1 WHERE id = ?2", params![op_id, id])?;
        tx.execute(
            "INSERT INTO search_index (entity_type, entity_id, title, body)
             VALUES ('event', ?1, ?2, ?3)",
            params![id, title, description])?;
        tx.commit()?;
        Ok(id)
    }

    /// Update an event's calendar fields: one field op per changed
    /// field (the update_task_details pattern), so peers merge
    /// per-field and conflicts preserve both versions.
    #[allow(clippy::too_many_arguments)]
    pub fn update_event(
        &self,
        event_id: &str,
        title: &str,
        description: &str,
        start_date: &str,
        end_date: &str,
        start_minutes: Option<i64>,
        end_minutes: Option<i64>,
        category: &str,
        color: Option<&str>,
        location: Option<&str>,
    ) -> Result<()> {
        let mut conn = self.conn.lock().expect("db mutex poisoned");
        let device = self.device_id_inner(&conn)?;
        let tx = conn.transaction()?;
        let old: (String, String, String, String, Option<i64>, Option<i64>, String, Option<String>, Option<String>) =
            tx.query_row(
                "SELECT title, description, start_date, end_date, start_minutes, end_minutes,
                        category, color, location
                 FROM events WHERE id = ?1 AND deleted_at IS NULL",
                params![event_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?,
                        r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?)),
            )?;
        let now = now_ms();
        tx.execute(
            "UPDATE events SET title = ?1, description = ?2, start_date = ?3, end_date = ?4,
                    start_minutes = ?5, end_minutes = ?6, category = ?7, color = ?8,
                    location = ?9, updated_at = ?10, version = version + 1
             WHERE id = ?11",
            params![title, description, start_date, end_date, start_minutes, end_minutes,
                    category, color, location, now, event_id])?;
        let mut parent = Self::last_op_of(&tx, "events", event_id);
        let mut field_op = |tx: &Connection, parent: &mut Option<String>,
                            payload: serde_json::Value| -> Result<()> {
            let op_id = Self::write_op(
                tx, &device, "event", event_id, "update", &payload.to_string(),
                &parent.clone().into_iter().collect::<Vec<_>>())?;
            *parent = Some(op_id);
            Ok(())
        };
        if title != old.0 {
            field_op(&tx, &mut parent, serde_json::json!({ "field": "title", "title": title }))?;
            tx.execute(
                "UPDATE search_index SET title = ?1 WHERE entity_type = 'event' AND entity_id = ?2",
                params![title, event_id])?;
        }
        if description != old.1 {
            field_op(&tx, &mut parent, serde_json::json!({ "field": "description", "description": description }))?;
            tx.execute(
                "UPDATE search_index SET body = ?1 WHERE entity_type = 'event' AND entity_id = ?2",
                params![description, event_id])?;
        }
        if start_date != old.2 {
            field_op(&tx, &mut parent, serde_json::json!({ "field": "start_date", "start_date": start_date }))?;
        }
        if end_date != old.3 {
            field_op(&tx, &mut parent, serde_json::json!({ "field": "end_date", "end_date": end_date }))?;
        }
        if start_minutes != old.4 {
            field_op(&tx, &mut parent, serde_json::json!({ "field": "start_minutes", "start_minutes": start_minutes }))?;
        }
        if end_minutes != old.5 {
            field_op(&tx, &mut parent, serde_json::json!({ "field": "end_minutes", "end_minutes": end_minutes }))?;
        }
        if category != old.6 {
            field_op(&tx, &mut parent, serde_json::json!({ "field": "category", "category": category }))?;
        }
        if color != old.7.as_deref() {
            field_op(&tx, &mut parent, serde_json::json!({ "field": "color", "color": color }))?;
        }
        if location != old.8.as_deref() {
            field_op(&tx, &mut parent, serde_json::json!({ "field": "location", "location": location }))?;
        }
        if let Some(op_id) = &parent {
            tx.execute("UPDATE events SET last_op_id = ?1 WHERE id = ?2", params![op_id, event_id])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Tombstone an event and log the delete op (the delete_task
    /// pattern); peers apply the same tombstone.
    pub fn delete_event(&self, event_id: &str) -> Result<()> {
        let mut conn = self.conn.lock().expect("db mutex poisoned");
        let device = self.device_id_inner(&conn)?;
        let tx = conn.transaction()?;
        let now = now_ms();
        let n = tx.execute(
            "UPDATE events SET deleted_at = ?1, updated_at = ?1, version = version + 1
             WHERE id = ?2 AND deleted_at IS NULL",
            params![now, event_id])?;
        if n == 0 {
            return Err(DbError::NotFound(format!("event {event_id}")));
        }
        let parent = Self::last_op_of(&tx, "events", event_id);
        let op_id = Self::write_op(
            &tx, &device, "event", event_id, "delete", "{}",
            &parent.into_iter().collect::<Vec<_>>())?;
        tx.execute("UPDATE events SET last_op_id = ?1 WHERE id = ?2", params![op_id, event_id])?;
        tx.execute(
            "DELETE FROM search_index WHERE entity_type = 'event' AND entity_id = ?1",
            params![event_id])?;
        tx.commit()?;
        Ok(())
    }

    pub fn pending_op_count(&self) -> Result<i64> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        Ok(conn.query_row("SELECT COUNT(*) FROM sync_ops", [], |r| r.get(0))?)
    }

    /// FTS5 search across pages/tasks/events (unicode61 handles Devanagari).
    pub fn search(&self, query: &str) -> Result<Vec<(String, String, String)>> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        let mut stmt = conn.prepare(
            "SELECT entity_type, entity_id, title FROM search_index
             WHERE search_index MATCH ?1 ORDER BY rank LIMIT 50")?;
        let rows = stmt.query_map(params![query], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn integrity_check(&self) -> Result<bool> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        let result: String = conn.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
        let fk_violations: i64 = conn.query_row(
            "SELECT COUNT(*) FROM pragma_foreign_key_check", [], |r| r.get(0))?;
        Ok(result == "ok" && fk_violations == 0)
    }

    /// Verified backup using SQLite's own machinery (VACUUM INTO), never a raw
    /// file copy of a live WAL database. Caller verifies by opening the backup
    /// and running integrity_check on it.
    pub fn backup_to(&self, dest: &Path) -> Result<()> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        let dest_str = dest.to_string_lossy().replace('\'', "''");
        conn.execute_batch(&format!("VACUUM INTO '{dest_str}'"))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh() -> Db {
        let db = Db::open_in_memory().unwrap();
        db.device_id().unwrap();
        db
    }

    #[test]
    fn page_parent_sort_and_settings_roundtrip() {
        let db = fresh();
        let ws = db.create_workspace("Personal").unwrap();
        let a = db.create_page(&ws, None, "A").unwrap();
        let b = db.create_page(&ws, None, "B").unwrap();
        db.set_page_parent(&b, Some(&a)).unwrap();
        db.set_page_sort_key(&a, "0001").unwrap();
        let rows = db.list_pages_full(&ws).unwrap();
        let rb = rows.iter().find(|r| r.id == b).unwrap();
        assert_eq!(rb.parent_id.as_deref(), Some(a.as_str()));
        let ra = rows.iter().find(|r| r.id == a).unwrap();
        assert_eq!(ra.sort_key, "0001");
        // settings: device-local key/value roundtrip + overwrite
        assert_eq!(db.get_setting("ui.layout").unwrap(), None);
        db.set_setting("ui.layout", "{\"dark\":true}").unwrap();
        assert_eq!(db.get_setting("ui.layout").unwrap().as_deref(), Some("{\"dark\":true}"));
        db.set_setting("ui.layout", "{\"dark\":false}").unwrap();
        assert_eq!(db.get_setting("ui.layout").unwrap().as_deref(), Some("{\"dark\":false}"));
        // task due date field op
        let t = db.create_task(&ws, "Dated").unwrap();
        db.set_task_due_date(&t, Some("2026-11-24")).unwrap();
        let tasks = db.list_tasks(&ws).unwrap();
        assert_eq!(tasks[0].due_date.as_deref(), Some("2026-11-24"));
    }

    #[test]
    fn migration_is_idempotent_and_versioned() {
        let db = fresh();
        assert_eq!(db.schema_version().unwrap(), SCHEMA_VERSION);
        db.migrate().unwrap();
        assert_eq!(db.schema_version().unwrap(), SCHEMA_VERSION);
        assert!(db.integrity_check().unwrap());
    }

    #[test]
    fn migration_from_v3_backs_up_first_and_keeps_data() {
        // Craft a v3 database exactly as the previous build left
        // it, with user data, then open it with this build.
        let dir = std::env::temp_dir().join(format!(
            "lifeos-phase4-migration-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("sutra.db");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(MIGRATION_0001).unwrap();
            conn.execute_batch(MIGRATION_0002).unwrap();
            conn.execute_batch(MIGRATION_0003).unwrap();
            conn.execute_batch(
                "CREATE TABLE schema_migrations (
                   version INTEGER PRIMARY KEY, applied_at INTEGER NOT NULL);
                 INSERT INTO schema_migrations VALUES (1, 1), (2, 2), (3, 3);
                 INSERT INTO workspaces (id, name, created_at, updated_at)
                   VALUES ('ws-1', 'Personal', 1, 1);
                 INSERT INTO tasks (id, workspace_id, title, status, created_at, updated_at)
                   VALUES ('t-1', 'ws-1', 'Keep me', 'todo', 1, 1);",
            )
            .unwrap();
        }
        let db = Db::open(&path).unwrap();
        assert_eq!(db.schema_version().unwrap(), SCHEMA_VERSION);
        // Data intact, and the legacy to-do can be placed.
        let tasks = db.list_tasks("ws-1").unwrap();
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].title, "Keep me");
        db.place_unplaced_tasks("ws-1").unwrap();
        let board = db.get_or_create_board("ws-1").unwrap();
        assert_eq!(db.list_board_cards(&board).unwrap().len(), 1);
        drop(db);
        // Exactly one verified pre-migration backup beside the db,
        // still at v3 (the recovery path).
        let backups: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .map(|n| n.to_string_lossy().contains(".pre-v5-backup-"))
                    .unwrap_or(false)
            })
            .collect();
        assert_eq!(backups.len(), 1, "backups: {backups:?}");
        let backup = Connection::open(&backups[0]).unwrap();
        let v: i64 = backup
            .query_row("SELECT MAX(version) FROM schema_migrations", [], |r| r.get(0))
            .unwrap();
        assert_eq!(v, 3);
        let title: String = backup
            .query_row("SELECT title FROM tasks WHERE id = 't-1'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(title, "Keep me");
        drop(backup);
        // Reopening the migrated db makes no second backup.
        let db = Db::open(&path).unwrap();
        drop(db);
        let count = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains(".pre-v5-backup-"))
            .count();
        assert_eq!(count, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn page_create_writes_op_and_is_searchable() {
        let db = fresh();
        let ws = db.create_workspace("Personal").unwrap();
        let page = db.create_page(&ws, None, "मेरो नोटहरू").unwrap();
        let child = db.create_page(&ws, Some(&page), "Meeting notes").unwrap();
        let pages = db.list_pages(&ws).unwrap();
        assert_eq!(pages.len(), 2);
        assert_eq!(pages[1].0, child);
        // 1 workspace op + 2 page ops, all in the log
        assert_eq!(db.pending_op_count().unwrap(), 3);
        // FTS finds both English and Nepali titles
        assert_eq!(db.search("Meeting").unwrap().len(), 1);
        assert_eq!(db.search("नोटहरू").unwrap().len(), 1);
    }

    #[test]
    fn failed_write_rolls_back_completely() {
        let db = fresh();
        // FK violation: page in a workspace that does not exist.
        let before = db.pending_op_count().unwrap();
        let res = db.create_page("no-such-workspace", None, "Ghost");
        assert!(res.is_err());
        // No partial state: op count unchanged, nothing searchable.
        assert_eq!(db.pending_op_count().unwrap(), before);
        assert!(db.search("Ghost").unwrap().is_empty());
    }

    #[test]
    fn delete_is_a_tombstone_not_a_hard_delete() {
        let db = fresh();
        let ws = db.create_workspace("W").unwrap();
        let page = db.create_page(&ws, None, "To delete").unwrap();
        db.delete_page(&page).unwrap();
        assert!(db.list_pages(&ws).unwrap().is_empty());
        // The delete was recorded as an op; the row still exists as a tombstone.
        assert_eq!(db.pending_op_count().unwrap(), 3);
    }

    #[test]
    fn deleted_page_disappears_from_search() {
        // Audit regression test: tombstoned pages must not stay searchable.
        let db = fresh();
        let ws = db.create_workspace("W").unwrap();
        let page = db.create_page(&ws, None, "Vanishing page").unwrap();
        assert_eq!(db.search("Vanishing").unwrap().len(), 1);
        db.delete_page(&page).unwrap();
        assert!(db.search("Vanishing").unwrap().is_empty());
    }

    #[test]
    fn update_ops_chain_parents_to_previous_op() {
        // Audit regression test: causal parents must be recorded, or
        // concurrency detection in Phase 4 has nothing to work with.
        let db = fresh();
        let ws = db.create_workspace("W").unwrap();
        let page = db.create_page(&ws, None, "Chain").unwrap();
        db.update_page_title(&page, "Chain v2").unwrap();
        let (parents, title) = {
            let conn = db.conn.lock().unwrap();
            let parents: String = conn.query_row(
                "SELECT parents_json FROM sync_ops WHERE entity_id = ?1 AND kind = 'update'",
                params![page], |r| r.get(0)).unwrap();
            let title: String = conn.query_row(
                "SELECT title FROM pages WHERE id = ?1", params![page], |r| r.get(0)).unwrap();
            (parents, title)
        }; // lock released before calling back into the Db API
        assert_ne!(parents, "[]", "update op must record its parent op");
        assert_eq!(title, "Chain v2");
        assert_eq!(db.search("Chain").unwrap().len(), 1);
    }

    #[test]
    fn page_blocks_round_trip_and_feed_search() {
        let db = fresh();
        let ws = db.create_workspace("W").unwrap();
        let page = db.create_page(&ws, None, "Doc").unwrap();
        let blocks = vec![
            BlockIn { id: "b1".into(), block_type: "heading1".into(),
                      content_json: "{\"type\":\"heading\",\"content\":[{\"type\":\"text\",\"text\":\"नेपाल नोट\"}]}".into(),
                      sort_key: "a0".into() },
            BlockIn { id: "b2".into(), block_type: "paragraph".into(),
                      content_json: "{\"type\":\"paragraph\",\"content\":[{\"type\":\"text\",\"text\":\"Body text here\"}]}".into(),
                      sort_key: "a1".into() },
        ];
        db.save_page_blocks(&page, &blocks).unwrap();
        let got = db.get_page_blocks(&page).unwrap();
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].id, "b1");
        // Block body text is searchable (English + Nepali).
        assert_eq!(db.search("Body").unwrap().len(), 1);
        assert_eq!(db.search("नेपाल").unwrap().len(), 1);
        // Removing a block tombstones it; it leaves the page and search body.
        db.save_page_blocks(&page, &blocks[..1]).unwrap();
        assert_eq!(db.get_page_blocks(&page).unwrap().len(), 1);
        assert!(db.search("Body").unwrap().is_empty());
    }

    #[test]
    fn tasks_and_events_round_trip() {
        let db = fresh();
        let ws = db.create_workspace("W").unwrap();
        let task = db.create_task(&ws, "Do it").unwrap();
        db.set_task_status(&task, "done").unwrap();
        let tasks = db.list_tasks(&ws).unwrap();
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].status, "done");
        let ev = db.create_event(&ws, "Meeting", "2026-11-21").unwrap();
        let events = db.list_events(&ws).unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].id, ev);
        assert!(events[0].all_day);
    }

    #[test]
    fn backup_produces_a_valid_database() {
        let dir = std::env::temp_dir().join(format!("sutra-test-{}", now_ms()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("main.db");
        let db = Db::open(&db_path).unwrap();
        db.device_id().unwrap();
        let ws = db.create_workspace("Backup test").unwrap();
        db.create_page(&ws, None, "Important page").unwrap();
        let backup_path = dir.join("backup.db");
        db.backup_to(&backup_path).unwrap();
        let restored = Db::open(&backup_path).unwrap();
        assert!(restored.integrity_check().unwrap());
        assert_eq!(restored.list_pages(&ws).unwrap().len(), 1);
        std::fs::remove_dir_all(&dir).ok();
    }
}
