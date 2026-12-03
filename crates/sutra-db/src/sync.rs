//! Sync engine: op export, idempotent remote apply, and conflict handling.
//!
//! Rules (from ARCHITECTURE.md §5, enforced here, not in the UI):
//! - Ops are self-contained and applied in per-device sequence order.
//! - Applying the same op twice is a no-op (idempotent by op_id).
//! - A remote op fast-forwards when it is based on our latest op for the
//!   entity. If we are ahead of it, its effect is skipped.
//! - If it is CONCURRENT with our latest op and touches the same field with
//!   a different value, nothing is overwritten: a conflict record keeps both
//!   versions and the user decides. Concurrent edits to DIFFERENT fields
//!   merge automatically.
//! - Edit-vs-delete is a whole-entity conflict; the edit stays visible.
//! - Resolving a conflict writes a NEW local op whose parents include the
//!   remote op, merging the causal histories so the conflict cannot recur.

use crate::{extract_text, new_uuid, now_ms, BlockIn, Db, Result};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpRecord {
    pub op_id: String,
    pub device_id: String,
    pub device_seq: i64,
    pub entity_type: String,
    pub entity_id: String,
    pub kind: String,
    pub parents: Vec<String>,
    pub hlc_physical: i64,
    pub hlc_logical: i64,
    pub payload_json: String,
    pub created_at: i64,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct ApplyReport {
    pub applied: usize,
    pub duplicates: usize,
    pub conflicts: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConflictOut {
    pub id: String,
    pub entity_type: String,
    pub entity_id: String,
    pub field: Option<String>,
    pub local_payload_json: String,
    pub remote_payload_json: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PeerOut {
    pub device_id: String,
    pub display_name: String,
    pub platform: String,
    pub key_fingerprint: String,
    pub last_sync_at: Option<i64>,
    pub revoked: bool,
    /// Last address this peer was reached at (or connected from), for
    /// automatic reconnection. None until a session succeeds.
    pub last_address: Option<String>,
}

fn payload_str(payload: &serde_json::Value, key: &str) -> Option<String> {
    payload.get(key).and_then(|v| v.as_str()).map(|s| s.to_string())
}

enum Relation {
    FastForward,   // op builds directly on our latest state
    WeAreAhead,    // op is already in our history; skip its effect
    Concurrent,    // diverged: field comparison decides merge vs conflict
    UnknownEntity, // we don't have the entity at all
}

impl Db {
    /// All ops from one origin device with seq greater than `after_seq`,
    /// in order. This is the only export path — incremental by construction.
    pub fn export_ops(&self, origin_device_id: &str, after_seq: i64) -> Result<Vec<OpRecord>> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        let mut stmt = conn.prepare(
            "SELECT op_id, device_id, device_seq, entity_type, entity_id, kind,
                    parents_json, hlc_physical, hlc_logical, payload_json, created_at
             FROM sync_ops WHERE device_id = ?1 AND device_seq > ?2 ORDER BY device_seq")?;
        let rows = stmt.query_map(params![origin_device_id, after_seq], |r| {
            let parents_json: String = r.get(6)?;
            Ok(OpRecord {
                op_id: r.get(0)?, device_id: r.get(1)?, device_seq: r.get(2)?,
                entity_type: r.get(3)?, entity_id: r.get(4)?, kind: r.get(5)?,
                parents: serde_json::from_str(&parents_json).unwrap_or_default(),
                hlc_physical: r.get(7)?, hlc_logical: r.get(8)?,
                payload_json: r.get(9)?, created_at: r.get(10)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows { out.push(row?); }
        Ok(out)
    }

    /// Highest seq we hold per origin device — what we tell a peer we have.
    pub fn held_cursors(&self) -> Result<HashMap<String, i64>> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        let mut stmt = conn.prepare(
            "SELECT device_id, MAX(device_seq) FROM sync_ops GROUP BY device_id")?;
        let rows = stmt.query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
        })?;
        let mut out = HashMap::new();
        for row in rows { let (k, v) = row?; out.insert(k, v); }
        Ok(out)
    }

    pub fn send_cursor(&self, peer_device_id: &str, origin_device_id: &str) -> Result<i64> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        let v = conn.query_row(
            "SELECT acked_seq FROM sync_cursors WHERE peer_device_id = ?1 AND origin_device_id = ?2",
            params![peer_device_id, origin_device_id], |r| r.get::<_, i64>(0))
            .unwrap_or(0);
        Ok(v)
    }

    /// Highest op seq this device itself has produced — the head of
    /// our own contribution to the op log. The auto-sync coordinator
    /// watches this to notice local changes.
    pub fn own_head_seq(&self) -> Result<i64> {
        let me = self.device_id()?;
        Ok(self.held_cursors()?.get(&me).copied().unwrap_or(0))
    }

    /// Record how a paired peer was last reached, so the coordinator
    /// can reconnect automatically. Ignored for unknown/revoked peers.
    pub fn set_peer_address(&self, device_id: &str, address: &str) -> Result<()> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        conn.execute(
            "UPDATE sync_peers SET last_address = ?2 WHERE device_id = ?1",
            params![device_id, address])?;
        Ok(())
    }

    pub fn set_send_cursor(&self, peer_device_id: &str, origin_device_id: &str, seq: i64) -> Result<()> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        conn.execute(
            "INSERT INTO sync_cursors (peer_device_id, origin_device_id, acked_seq) VALUES (?1, ?2, ?3)
             ON CONFLICT(peer_device_id, origin_device_id) DO UPDATE SET acked_seq = MAX(acked_seq, excluded.acked_seq)",
            params![peer_device_id, origin_device_id, seq])?;
        Ok(())
    }

    pub fn upsert_peer(&self, device_id: &str, name: &str, platform: &str, fingerprint: &str) -> Result<()> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        conn.execute(
            "INSERT INTO sync_peers (device_id, display_name, platform, key_fingerprint, paired_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(device_id) DO UPDATE SET display_name = excluded.display_name,
               platform = excluded.platform, key_fingerprint = excluded.key_fingerprint, revoked = 0",
            params![device_id, name, platform, fingerprint, now_ms()])?;
        Ok(())
    }

    pub fn list_peers(&self) -> Result<Vec<PeerOut>> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        let mut stmt = conn.prepare(
            "SELECT device_id, display_name, platform, key_fingerprint, last_sync_at, revoked,
                    last_address
             FROM sync_peers ORDER BY paired_at")?;
        let rows = stmt.query_map([], |r| {
            Ok(PeerOut {
                device_id: r.get(0)?, display_name: r.get(1)?, platform: r.get(2)?,
                key_fingerprint: r.get(3)?, last_sync_at: r.get(4)?,
                revoked: r.get::<_, i64>(5)? != 0,
                last_address: r.get(6)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows { out.push(row?); }
        Ok(out)
    }

    /// Revoke a paired device: future connections from it are refused
    /// (its fingerprint no longer counts as paired). Re-pairing with the
    /// code restores it (upsert_peer clears the flag).
    pub fn revoke_peer(&self, device_id: &str) -> Result<()> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        conn.execute(
            "UPDATE sync_peers SET revoked = 1 WHERE device_id = ?1",
            params![device_id])?;
        Ok(())
    }

    pub fn mark_peer_synced(&self, device_id: &str) -> Result<()> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        conn.execute(
            "UPDATE sync_peers SET last_sync_at = ?1, last_seen_at = ?1 WHERE device_id = ?2",
            params![now_ms(), device_id])?;
        Ok(())
    }

    /// Apply a batch of remote ops atomically. Ops must arrive grouped by
    /// origin device in ascending device_seq order (the transport does this).
    pub fn apply_remote_ops(&self, ops: &[OpRecord]) -> Result<ApplyReport> {
        let mut conn = self.conn.lock().expect("db mutex poisoned");
        let tx = conn.transaction()?;
        let mut report = ApplyReport::default();
        for op in ops {
            if Self::op_exists(&tx, &op.op_id)? {
                report.duplicates += 1;
                continue;
            }
            // Record the op verbatim first — the log is the source of truth.
            tx.execute(
                "INSERT INTO sync_ops (op_id, device_id, device_seq, entity_type, entity_id,
                                       kind, parents_json, hlc_physical, hlc_logical,
                                       payload_json, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![op.op_id, op.device_id, op.device_seq, op.entity_type, op.entity_id,
                        op.kind, serde_json::to_string(&op.parents).unwrap_or_else(|_| "[]".into()),
                        op.hlc_physical, op.hlc_logical, op.payload_json, op.created_at])?;
            let conflicted = Self::apply_effect(&tx, op)?;
            if conflicted {
                report.conflicts += 1;
            } else {
                report.applied += 1;
            }
        }
        tx.commit()?;
        Ok(report)
    }

    fn op_exists(tx: &Connection, op_id: &str) -> Result<bool> {
        let n: i64 = tx.query_row(
            "SELECT COUNT(*) FROM sync_ops WHERE op_id = ?1", params![op_id], |r| r.get(0))?;
        Ok(n > 0)
    }

    /// Is `ancestor` in the causal history of `descendant`? Bounded walk.
    fn is_ancestor(tx: &Connection, ancestor: &str, descendant: &str) -> Result<bool> {
        let mut frontier = vec![descendant.to_string()];
        for _ in 0..512 {
            let mut next = Vec::new();
            for id in &frontier {
                if id == ancestor {
                    return Ok(true);
                }
                let parents_json: Option<String> = tx.query_row(
                    "SELECT parents_json FROM sync_ops WHERE op_id = ?1", params![id],
                    |r| r.get(0)).ok();
                if let Some(pj) = parents_json {
                    let parents: Vec<String> = serde_json::from_str(&pj).unwrap_or_default();
                    next.extend(parents);
                }
            }
            if next.is_empty() {
                return Ok(false);
            }
            frontier = next;
        }
        Ok(false)
    }

    fn relation(tx: &Connection, table: &str, op: &OpRecord) -> Result<Relation> {
        let local_last: Option<String> = tx.query_row(
            &format!("SELECT last_op_id FROM {table} WHERE id = ?1"),
            params![op.entity_id], |r| r.get::<_, Option<String>>(0)).ok().flatten();
        let Some(local_last) = local_last else {
            return Ok(Relation::UnknownEntity);
        };
        if op.parents.iter().any(|p| p == &local_last) {
            return Ok(Relation::FastForward);
        }
        if Self::is_ancestor(tx, &op.op_id, &local_last)? {
            return Ok(Relation::WeAreAhead);
        }
        Ok(Relation::Concurrent)
    }

    fn set_last_op(tx: &Connection, table: &str, entity_id: &str, op_id: &str) -> Result<()> {
        tx.execute(
            &format!("UPDATE {table} SET last_op_id = ?1 WHERE id = ?2"),
            params![op_id, entity_id])?;
        Ok(())
    }

    fn record_conflict(
        tx: &Connection, op: &OpRecord, field: Option<&str>,
        local_payload: &serde_json::Value, local_op_id: &str,
    ) -> Result<()> {
        let id = new_uuid(tx)?;
        tx.execute(
            "INSERT INTO conflicts (id, entity_type, entity_id, field, local_op_id,
                                    remote_op_id, local_payload_json, remote_payload_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![id, op.entity_type, op.entity_id, field, local_op_id, op.op_id,
                    local_payload.to_string(), op.payload_json, now_ms()])?;
        Ok(())
    }

    /// Apply one op's effect. Returns true when a conflict was recorded
    /// (effect deliberately NOT applied).
    fn apply_effect(tx: &Connection, op: &OpRecord) -> Result<bool> {
        let payload: serde_json::Value =
            serde_json::from_str(&op.payload_json).unwrap_or(serde_json::json!({}));
        match (op.entity_type.as_str(), op.kind.as_str()) {
            ("workspace", "create") => {
                tx.execute(
                    "INSERT OR IGNORE INTO workspaces (id, name, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?3)",
                    params![op.entity_id, payload_str(&payload, "name").unwrap_or_else(|| "Synced workspace".into()),
                            op.created_at])?;
                Ok(false)
            }
            ("page", "create") => {
                let ws = payload_str(&payload, "workspace_id").unwrap_or_default();
                tx.execute(
                    "INSERT OR IGNORE INTO pages (id, workspace_id, parent_id, title, created_at, updated_at, last_op_id)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?5, ?6)",
                    params![op.entity_id, ws, payload_str(&payload, "parent_id"),
                            payload_str(&payload, "title").unwrap_or_default(), op.created_at, op.op_id])?;
                tx.execute(
                    "INSERT OR IGNORE INTO search_index (entity_type, entity_id, title, body)
                     VALUES ('page', ?1, ?2, '')",
                    params![op.entity_id, payload_str(&payload, "title").unwrap_or_default()])?;
                Ok(false)
            }
            ("page", "update") => Self::apply_page_update(tx, op, &payload),
            ("page", "delete") => Self::apply_delete(tx, op, "pages", "page"),
            ("task", "create") => {
                let ws = payload_str(&payload, "workspace_id").unwrap_or_default();
                tx.execute(
                    "INSERT OR IGNORE INTO tasks (id, workspace_id, title, status, created_at, updated_at, last_op_id)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?5, ?6)",
                    params![op.entity_id, ws, payload_str(&payload, "title").unwrap_or_default(),
                            payload_str(&payload, "status").unwrap_or_else(|| "todo".into()),
                            op.created_at, op.op_id])?;
                tx.execute(
                    "INSERT OR IGNORE INTO search_index (entity_type, entity_id, title, body)
                     VALUES ('task', ?1, ?2, '')",
                    params![op.entity_id, payload_str(&payload, "title").unwrap_or_default()])?;
                Ok(false)
            }
            ("task", "update") => Self::apply_task_update(tx, op, &payload),
            ("task", "delete") => {
                let conflicted = Self::apply_delete(tx, op, "tasks", "task")?;
                if !conflicted {
                    // Mirror local delete_task: placements go with it.
                    tx.execute(
                        "UPDATE board_cards SET deleted_at = ?1, updated_at = ?1
                         WHERE task_id = ?2 AND deleted_at IS NULL",
                        params![op.created_at, op.entity_id])?;
                }
                Ok(conflicted)
            }
            ("board", "create") => {
                tx.execute(
                    "INSERT OR IGNORE INTO boards (id, workspace_id, name, created_at, updated_at, last_op_id)
                     VALUES (?1, ?2, ?3, ?4, ?4, ?5)",
                    params![op.entity_id, payload_str(&payload, "workspace_id").unwrap_or_default(),
                            payload_str(&payload, "name").unwrap_or_else(|| "Board".into()),
                            op.created_at, op.op_id])?;
                Ok(false)
            }
            ("board_column", "create") => {
                tx.execute(
                    "INSERT OR IGNORE INTO board_columns (id, board_id, name, sort_key, created_at, updated_at, last_op_id)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?5, ?6)",
                    params![op.entity_id, payload_str(&payload, "board_id").unwrap_or_default(),
                            payload_str(&payload, "name").unwrap_or_default(),
                            payload_str(&payload, "sort_key").unwrap_or_default(),
                            op.created_at, op.op_id])?;
                Ok(false)
            }
            ("board_column", "update") => {
                Self::apply_board_column_update(tx, op, &payload)
            }
            ("board_column", "delete") => {
                Self::apply_delete(tx, op, "board_columns", "board_column")
            }
            ("board_card", "create") => {
                tx.execute(
                    "INSERT OR IGNORE INTO board_cards (id, board_id, column_id, task_id, sort_key, created_at, updated_at, last_op_id)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6, ?7)",
                    params![op.entity_id, payload_str(&payload, "board_id").unwrap_or_default(),
                            payload_str(&payload, "column_id").unwrap_or_default(),
                            payload_str(&payload, "task_id"),
                            payload_str(&payload, "sort_key").unwrap_or_default(),
                            op.created_at, op.op_id])?;
                Ok(false)
            }
            ("board_card", "update") => {
                Self::apply_board_card_update(tx, op, &payload)
            }
            ("board_card", "delete") => {
                Self::apply_delete(tx, op, "board_cards", "board_card")
            }
            ("event", "create") => {
                let ws = payload_str(&payload, "workspace_id").unwrap_or_default();
                let start = payload_str(&payload, "start_date").unwrap_or_default();
                // Older creates carried only title/start_date; newer
                // ones carry every field. Default end = start.
                let end = payload_str(&payload, "end_date").unwrap_or_else(|| start.clone());
                tx.execute(
                    "INSERT OR IGNORE INTO events (id, workspace_id, title, description, start_date, end_date,
                                                   start_minutes, end_minutes, category, color, location,
                                                   created_at, updated_at, last_op_id)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?12, ?13)",
                    params![op.entity_id, ws,
                            payload_str(&payload, "title").unwrap_or_default(),
                            payload_str(&payload, "description").unwrap_or_default(),
                            start, end,
                            payload.get("start_minutes").and_then(|v| v.as_i64()),
                            payload.get("end_minutes").and_then(|v| v.as_i64()),
                            payload_str(&payload, "category").unwrap_or_else(|| "personal".into()),
                            payload_str(&payload, "color"),
                            payload_str(&payload, "location"),
                            op.created_at, op.op_id])?;
                tx.execute(
                    "INSERT OR IGNORE INTO search_index (entity_type, entity_id, title, body)
                     VALUES ('event', ?1, ?2, ?3)",
                    params![op.entity_id, payload_str(&payload, "title").unwrap_or_default(),
                            payload_str(&payload, "description").unwrap_or_default()])?;
                Ok(false)
            }
            ("event", "update") => {
                Self::apply_event_update(tx, op, &payload)
            }
            ("event", "delete") => {
                Self::apply_delete(tx, op, "events", "event")
            }
            _ => Ok(false), // Unknown entity/kind: op is logged; effect skipped.
        }
    }

    /// The value of `field` in the state the remote op was BASED on (the
    /// state at its parent op). Walks the op's ancestry for the most recent
    /// op that set the field (creates set title/status; blocks start empty).
    /// This is what distinguishes "both sides changed it" (conflict) from
    /// "only the remote side changed it" (clean merge) when the local last
    /// op touched a DIFFERENT field.
    fn field_base_value(tx: &Connection, op: &OpRecord, field: &str) -> Result<serde_json::Value> {
        let mut frontier: Vec<String> = op.parents.clone();
        let mut visited: Vec<String> = Vec::new();
        for _ in 0..512 {
            let mut next = Vec::new();
            for id in &frontier {
                if visited.contains(id) { continue; }
                visited.push(id.clone());
                let row = tx.query_row(
                    "SELECT kind, parents_json, payload_json FROM sync_ops WHERE op_id = ?1",
                    params![id],
                    |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)));
                let Ok((kind, parents_json, payload_json)) = row else { continue };
                let payload: serde_json::Value =
                    serde_json::from_str(&payload_json).unwrap_or(serde_json::json!({}));
                if kind == "create" {
                    // Creates carry their initial field values directly;
                    // every syncable field name is also its payload key.
                    return Ok(match field {
                        "blocks" => serde_json::json!([]),
                        _ => payload
                            .get(field)
                            .cloned()
                            .unwrap_or_else(|| Self::field_default(field)),
                    });
                }
                if payload_str(&payload, "field").as_deref() == Some(field) {
                    return Ok(payload.get(field).cloned().unwrap_or(serde_json::Value::Null));
                }
                let parents: Vec<String> = serde_json::from_str(&parents_json).unwrap_or_default();
                next.extend(parents);
            }
            if next.is_empty() { break; }
            frontier = next;
        }
        Ok(Self::field_default(field))
    }

    /// The value a syncable field holds when no op ever set it (the
    /// column default), used as the merge base for unset fields.
    fn field_default(field: &str) -> serde_json::Value {
        match field {
            "blocks" => serde_json::json!([]),
            // Task dates are nullable. (Event dates are required, but
            // their base always comes from the create payload, which
            // carries them; this default is only a last resort.)
            "start_date" | "due_date" => serde_json::Value::Null,
            "start_minutes" | "end_minutes" | "color" | "location" => serde_json::Value::Null,
            "priority" => serde_json::json!("none"),
            "status" => serde_json::json!("todo"),
            "category" => serde_json::json!("personal"),
            _ => serde_json::json!(""),
        }
    }

    fn page_title(tx: &Connection, page_id: &str) -> Result<(String, String)> {
        let row = tx.query_row(
            "SELECT title, COALESCE(last_op_id, '') FROM pages WHERE id = ?1",
            params![page_id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)));
        Ok(row.unwrap_or((String::new(), String::new())))
    }

    fn apply_page_update(tx: &Connection, op: &OpRecord, payload: &serde_json::Value) -> Result<bool> {
        let field = payload_str(payload, "field").unwrap_or_default();
        match Self::relation(tx, "pages", op)? {
            Relation::FastForward => {
                Self::apply_page_field(tx, op, payload)?;
                Self::set_last_op(tx, "pages", &op.entity_id, &op.op_id)?;
                Ok(false)
            }
            Relation::WeAreAhead | Relation::UnknownEntity => Ok(false),
            Relation::Concurrent => {
                match field.as_str() {
                    "title" => {
                        let remote = payload_str(payload, "title").unwrap_or_default();
                        let (local, local_op) = Self::page_title(tx, &op.entity_id)?;
                        let base = Self::field_base_value(tx, op, "title")?
                            .as_str().unwrap_or("").to_string();
                        if local == remote {
                            Self::set_last_op(tx, "pages", &op.entity_id, &op.op_id)?;
                            Ok(false)
                        } else if local == base {
                            // Only the remote side changed the title: merge.
                            Self::apply_page_field(tx, op, payload)?;
                            Self::set_last_op(tx, "pages", &op.entity_id, &op.op_id)?;
                            Ok(false)
                        } else if remote == base {
                            Ok(false) // Only we changed it: keep ours.
                        } else {
                            Self::record_conflict(tx, op, Some("title"),
                                &serde_json::json!({ "field": "title", "title": local }), &local_op)?;
                            Ok(true)
                        }
                    }
                    "blocks" => {
                        let local_blocks = Self::blocks_json(tx, &op.entity_id)?;
                        let remote_blocks = payload.get("blocks").cloned().unwrap_or(serde_json::json!([]));
                        let base_blocks = Self::field_base_value(tx, op, "blocks")?;
                        if local_blocks == remote_blocks {
                            Self::set_last_op(tx, "pages", &op.entity_id, &op.op_id)?;
                            Ok(false)
                        } else if local_blocks == base_blocks {
                            // Only the remote side changed the blocks: merge.
                            Self::apply_page_field(tx, op, payload)?;
                            Self::set_last_op(tx, "pages", &op.entity_id, &op.op_id)?;
                            Ok(false)
                        } else if remote_blocks == base_blocks {
                            Ok(false) // Only we changed them: keep ours.
                        } else {
                            let (_, local_op) = Self::page_title(tx, &op.entity_id)?;
                            Self::record_conflict(tx, op, Some("blocks"),
                                &serde_json::json!({ "field": "blocks", "blocks": local_blocks }), &local_op)?;
                            Ok(true)
                        }
                    }
                    _ => Ok(false),
                }
            }
        }
    }

    /// Current value of one syncable task field, as JSON (dates may be
    /// null). `field` is only ever a literal from this module.
    fn task_field_value(tx: &Connection, task_id: &str, field: &str) -> Result<serde_json::Value> {
        let v = match field {
            "title" | "description" | "priority" | "status" => {
                let s: String = tx.query_row(
                    &format!("SELECT {field} FROM tasks WHERE id = ?1"),
                    params![task_id], |r| r.get(0)).unwrap_or_default();
                serde_json::json!(s)
            }
            "start_date" | "due_date" => {
                let s: Option<String> = tx.query_row(
                    &format!("SELECT {field} FROM tasks WHERE id = ?1"),
                    params![task_id], |r| r.get(0)).ok().flatten();
                match s {
                    Some(s) => serde_json::json!(s),
                    None => serde_json::Value::Null,
                }
            }
            _ => serde_json::Value::Null,
        };
        Ok(v)
    }

    /// Write one task field unconditionally + refresh FTS where relevant.
    /// Used by fast-forward applies and by conflict resolution.
    fn apply_task_field(tx: &Connection, op: &OpRecord, payload: &serde_json::Value) -> Result<()> {
        let field = payload_str(payload, "field").unwrap_or_default();
        let value = payload.get(&field);
        match field.as_str() {
            "title" => {
                let title = payload_str(payload, "title").unwrap_or_default();
                tx.execute(
                    "UPDATE tasks SET title = ?1, updated_at = ?2 WHERE id = ?3 AND deleted_at IS NULL",
                    params![title, op.created_at, op.entity_id])?;
                tx.execute(
                    "UPDATE search_index SET title = ?1 WHERE entity_type = 'task' AND entity_id = ?2",
                    params![title, op.entity_id])?;
            }
            "description" => {
                let desc = payload_str(payload, "description").unwrap_or_default();
                tx.execute(
                    "UPDATE tasks SET description = ?1, updated_at = ?2 WHERE id = ?3 AND deleted_at IS NULL",
                    params![desc, op.created_at, op.entity_id])?;
                tx.execute(
                    "UPDATE search_index SET body = ?1 WHERE entity_type = 'task' AND entity_id = ?2",
                    params![desc, op.entity_id])?;
            }
            "priority" => {
                tx.execute(
                    "UPDATE tasks SET priority = ?1, updated_at = ?2 WHERE id = ?3 AND deleted_at IS NULL",
                    params![payload_str(payload, "priority").unwrap_or_else(|| "none".into()),
                            op.created_at, op.entity_id])?;
            }
            "status" => {
                let status = payload_str(payload, "status").unwrap_or_else(|| "todo".into());
                let completed = if status == "done" { Some(op.created_at) } else { None };
                tx.execute(
                    "UPDATE tasks SET status = ?1, completed_at = ?2, updated_at = ?3
                     WHERE id = ?4 AND deleted_at IS NULL",
                    params![status, completed, op.created_at, op.entity_id])?;
            }
            "start_date" | "due_date" => {
                let date = value.and_then(|v| v.as_str());
                tx.execute(
                    &format!("UPDATE tasks SET {field} = ?1, updated_at = ?2 WHERE id = ?3 AND deleted_at IS NULL"),
                    params![date, op.created_at, op.entity_id])?;
            }
            _ => {}
        }
        Ok(())
    }

    /// Task field updates: same fast-forward / base-value merge /
    /// conflict pattern as page updates, for every syncable field
    /// (title, description, priority, start_date, due_date, status).
    fn apply_task_update(tx: &Connection, op: &OpRecord, payload: &serde_json::Value) -> Result<bool> {
        let field = payload_str(payload, "field").unwrap_or_default();
        match Self::relation(tx, "tasks", op)? {
            Relation::FastForward => {
                Self::apply_task_field(tx, op, payload)?;
                Self::set_last_op(tx, "tasks", &op.entity_id, &op.op_id)?;
                Ok(false)
            }
            Relation::WeAreAhead | Relation::UnknownEntity => Ok(false),
            Relation::Concurrent => {
                let remote = payload.get(&field).cloned().unwrap_or(serde_json::Value::Null);
                let local = Self::task_field_value(tx, &op.entity_id, &field)?;
                let base = Self::field_base_value(tx, op, &field)?;
                if local == remote {
                    Self::set_last_op(tx, "tasks", &op.entity_id, &op.op_id)?;
                    Ok(false)
                } else if local == base {
                    Self::apply_task_field(tx, op, payload)?;
                    Self::set_last_op(tx, "tasks", &op.entity_id, &op.op_id)?;
                    Ok(false)
                } else if remote == base {
                    Ok(false) // Only we changed it: keep ours.
                } else {
                    let local_op: String = tx.query_row(
                        "SELECT COALESCE(last_op_id, '') FROM tasks WHERE id = ?1",
                        params![op.entity_id], |r| r.get(0)).unwrap_or_default();
                    let mut local_payload = serde_json::json!({ "field": field });
                    local_payload[field.as_str()] = local;
                    Self::record_conflict(tx, op, Some(&field), &local_payload, &local_op)?;
                    Ok(true)
                }
            }
        }
    }

    fn event_field_value(tx: &Connection, event_id: &str, field: &str) -> Result<serde_json::Value> {
        let v = match field {
            "title" | "description" | "start_date" | "end_date" | "category" => {
                let s: String = tx.query_row(
                    &format!("SELECT {field} FROM events WHERE id = ?1"),
                    params![event_id], |r| r.get(0)).unwrap_or_default();
                serde_json::json!(s)
            }
            "start_minutes" | "end_minutes" => {
                let n: Option<i64> = tx.query_row(
                    &format!("SELECT {field} FROM events WHERE id = ?1"),
                    params![event_id], |r| r.get(0)).ok().flatten();
                match n {
                    Some(n) => serde_json::json!(n),
                    None => serde_json::Value::Null,
                }
            }
            "color" | "location" => {
                let s: Option<String> = tx.query_row(
                    &format!("SELECT {field} FROM events WHERE id = ?1"),
                    params![event_id], |r| r.get(0)).ok().flatten();
                match s {
                    Some(s) => serde_json::json!(s),
                    None => serde_json::Value::Null,
                }
            }
            _ => serde_json::Value::Null,
        };
        Ok(v)
    }

    /// Write one event field unconditionally + refresh FTS where
    /// relevant. Used by fast-forward applies and conflict resolution.
    fn apply_event_field(tx: &Connection, op: &OpRecord, payload: &serde_json::Value) -> Result<()> {
        let field = payload_str(payload, "field").unwrap_or_default();
        let value = payload.get(&field);
        match field.as_str() {
            "title" => {
                let title = payload_str(payload, "title").unwrap_or_default();
                tx.execute(
                    "UPDATE events SET title = ?1, updated_at = ?2 WHERE id = ?3 AND deleted_at IS NULL",
                    params![title, op.created_at, op.entity_id])?;
                tx.execute(
                    "UPDATE search_index SET title = ?1 WHERE entity_type = 'event' AND entity_id = ?2",
                    params![title, op.entity_id])?;
            }
            "description" => {
                let desc = payload_str(payload, "description").unwrap_or_default();
                tx.execute(
                    "UPDATE events SET description = ?1, updated_at = ?2 WHERE id = ?3 AND deleted_at IS NULL",
                    params![desc, op.created_at, op.entity_id])?;
                tx.execute(
                    "UPDATE search_index SET body = ?1 WHERE entity_type = 'event' AND entity_id = ?2",
                    params![desc, op.entity_id])?;
            }
            "start_date" | "end_date" | "category" => {
                if let Some(s) = value.and_then(|v| v.as_str()) {
                    tx.execute(
                        &format!("UPDATE events SET {field} = ?1, updated_at = ?2 WHERE id = ?3 AND deleted_at IS NULL"),
                        params![s, op.created_at, op.entity_id])?;
                }
            }
            "start_minutes" | "end_minutes" => {
                let n = value.and_then(|v| v.as_i64());
                tx.execute(
                    &format!("UPDATE events SET {field} = ?1, updated_at = ?2 WHERE id = ?3 AND deleted_at IS NULL"),
                    params![n, op.created_at, op.entity_id])?;
            }
            "color" | "location" => {
                let s = value.and_then(|v| v.as_str());
                tx.execute(
                    &format!("UPDATE events SET {field} = ?1, updated_at = ?2 WHERE id = ?3 AND deleted_at IS NULL"),
                    params![s, op.created_at, op.entity_id])?;
            }
            _ => {}
        }
        Ok(())
    }

    /// Event field updates: the same fast-forward / base-value merge /
    /// conflict pattern as task updates, over the events table.
    fn apply_event_update(tx: &Connection, op: &OpRecord, payload: &serde_json::Value) -> Result<bool> {
        let field = payload_str(payload, "field").unwrap_or_default();
        match Self::relation(tx, "events", op)? {
            Relation::FastForward => {
                Self::apply_event_field(tx, op, payload)?;
                Self::set_last_op(tx, "events", &op.entity_id, &op.op_id)?;
                Ok(false)
            }
            Relation::WeAreAhead | Relation::UnknownEntity => Ok(false),
            Relation::Concurrent => {
                let remote = payload.get(&field).cloned().unwrap_or(serde_json::Value::Null);
                let local = Self::event_field_value(tx, &op.entity_id, &field)?;
                let base = Self::field_base_value(tx, op, &field)?;
                if local == remote {
                    Self::set_last_op(tx, "events", &op.entity_id, &op.op_id)?;
                    Ok(false)
                } else if local == base {
                    Self::apply_event_field(tx, op, payload)?;
                    Self::set_last_op(tx, "events", &op.entity_id, &op.op_id)?;
                    Ok(false)
                } else if remote == base {
                    Ok(false) // Only we changed it: keep ours.
                } else {
                    let local_op: String = tx.query_row(
                        "SELECT COALESCE(last_op_id, '') FROM events WHERE id = ?1",
                        params![op.entity_id], |r| r.get(0)).unwrap_or_default();
                    let mut local_payload = serde_json::json!({ "field": field });
                    local_payload[field.as_str()] = local;
                    Self::record_conflict(tx, op, Some(&field), &local_payload, &local_op)?;
                    Ok(true)
                }
            }
        }
    }

    fn board_column_value(tx: &Connection, column_id: &str, field: &str) -> Result<serde_json::Value> {
        let s: String = tx.query_row(
            &format!("SELECT {field} FROM board_columns WHERE id = ?1"),
            params![column_id], |r| r.get(0)).unwrap_or_default();
        Ok(serde_json::json!(s))
    }

    fn set_board_column_field(tx: &Connection, column_id: &str, payload: &serde_json::Value, ts: i64) -> Result<()> {
        let field = payload_str(payload, "field").unwrap_or_default();
        match field.as_str() {
            "name" | "sort_key" => {
                tx.execute(
                    &format!("UPDATE board_columns SET {field} = ?1, updated_at = ?2 WHERE id = ?3 AND deleted_at IS NULL"),
                    params![payload_str(payload, &field).unwrap_or_default(), ts, column_id])?;
            }
            _ => {}
        }
        Ok(())
    }

    /// Board column updates (name, sort_key): same merge pattern as
    /// tasks, over the board_columns table.
    fn apply_board_column_update(tx: &Connection, op: &OpRecord, payload: &serde_json::Value) -> Result<bool> {
        let field = payload_str(payload, "field").unwrap_or_default();
        match Self::relation(tx, "board_columns", op)? {
            Relation::FastForward => {
                Self::set_board_column_field(tx, &op.entity_id, payload, op.created_at)?;
                Self::set_last_op(tx, "board_columns", &op.entity_id, &op.op_id)?;
                Ok(false)
            }
            Relation::WeAreAhead | Relation::UnknownEntity => Ok(false),
            Relation::Concurrent => {
                let remote = payload.get(&field).cloned().unwrap_or(serde_json::Value::Null);
                let local = Self::board_column_value(tx, &op.entity_id, &field)?;
                let base = Self::field_base_value(tx, op, &field)?;
                if local == remote {
                    Self::set_last_op(tx, "board_columns", &op.entity_id, &op.op_id)?;
                    Ok(false)
                } else if local == base {
                    Self::set_board_column_field(tx, &op.entity_id, payload, op.created_at)?;
                    Self::set_last_op(tx, "board_columns", &op.entity_id, &op.op_id)?;
                    Ok(false)
                } else if remote == base {
                    Ok(false)
                } else {
                    let local_op: String = tx.query_row(
                        "SELECT COALESCE(last_op_id, '') FROM board_columns WHERE id = ?1",
                        params![op.entity_id], |r| r.get(0)).unwrap_or_default();
                    let mut local_payload = serde_json::json!({ "field": field });
                    local_payload[field.as_str()] = local;
                    Self::record_conflict(tx, op, Some(&field), &local_payload, &local_op)?;
                    Ok(true)
                }
            }
        }
    }

    /// The placement (column + sort key) a board_card op was based on:
    /// walk its ancestry for the newest placement-bearing op.
    fn base_placement(tx: &Connection, op: &OpRecord) -> Result<serde_json::Value> {
        let mut frontier: Vec<String> = op.parents.clone();
        let mut visited: Vec<String> = Vec::new();
        for _ in 0..512 {
            let mut next = Vec::new();
            for id in &frontier {
                if visited.contains(id) { continue; }
                visited.push(id.clone());
                let row = tx.query_row(
                    "SELECT kind, parents_json, payload_json FROM sync_ops WHERE op_id = ?1",
                    params![id],
                    |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)));
                let Ok((kind, parents_json, payload_json)) = row else { continue };
                let payload: serde_json::Value =
                    serde_json::from_str(&payload_json).unwrap_or(serde_json::json!({}));
                let f = payload_str(&payload, "field");
                if kind == "create" || f.as_deref() == Some("placement") || f.as_deref() == Some("column_id") {
                    return Ok(serde_json::json!({
                        "column_id": payload_str(&payload, "column_id").unwrap_or_default(),
                        "sort_key": payload_str(&payload, "sort_key").unwrap_or_default(),
                    }));
                }
                let parents: Vec<String> = serde_json::from_str(&parents_json).unwrap_or_default();
                next.extend(parents);
            }
            if next.is_empty() { break; }
            frontier = next;
        }
        Ok(serde_json::json!({ "column_id": "", "sort_key": "" }))
    }

    fn set_card_placement(tx: &Connection, card_id: &str, pair: &serde_json::Value, ts: i64) -> Result<()> {
        tx.execute(
            "UPDATE board_cards SET column_id = ?1, sort_key = ?2, updated_at = ?3
             WHERE id = ?4 AND deleted_at IS NULL",
            params![payload_str(pair, "column_id").unwrap_or_default(),
                    payload_str(pair, "sort_key").unwrap_or_default(), ts, card_id])?;
        Ok(())
    }

    /// Card placement updates: column_id + sort_key move as one unit,
    /// merged with the same base-value pattern.
    fn apply_board_card_update(tx: &Connection, op: &OpRecord, payload: &serde_json::Value) -> Result<bool> {
        let remote = serde_json::json!({
            "column_id": payload_str(payload, "column_id").unwrap_or_default(),
            "sort_key": payload_str(payload, "sort_key").unwrap_or_default(),
        });
        match Self::relation(tx, "board_cards", op)? {
            Relation::FastForward => {
                Self::set_card_placement(tx, &op.entity_id, &remote, op.created_at)?;
                Self::set_last_op(tx, "board_cards", &op.entity_id, &op.op_id)?;
                Ok(false)
            }
            Relation::WeAreAhead | Relation::UnknownEntity => Ok(false),
            Relation::Concurrent => {
                let (col, key): (String, String) = tx.query_row(
                    "SELECT column_id, sort_key FROM board_cards WHERE id = ?1",
                    params![op.entity_id], |r| Ok((r.get(0)?, r.get(1)?)))
                    .unwrap_or_default();
                let local = serde_json::json!({ "column_id": col, "sort_key": key });
                let base = Self::base_placement(tx, op)?;
                if local == remote {
                    Self::set_last_op(tx, "board_cards", &op.entity_id, &op.op_id)?;
                    Ok(false)
                } else if local == base {
                    Self::set_card_placement(tx, &op.entity_id, &remote, op.created_at)?;
                    Self::set_last_op(tx, "board_cards", &op.entity_id, &op.op_id)?;
                    Ok(false)
                } else if remote == base {
                    Ok(false)
                } else {
                    let local_op: String = tx.query_row(
                        "SELECT COALESCE(last_op_id, '') FROM board_cards WHERE id = ?1",
                        params![op.entity_id], |r| r.get(0)).unwrap_or_default();
                    let mut local_payload = serde_json::json!({ "field": "placement" });
                    local_payload["column_id"] = local["column_id"].clone();
                    local_payload["sort_key"] = local["sort_key"].clone();
                    Self::record_conflict(tx, op, Some("placement"), &local_payload, &local_op)?;
                    Ok(true)
                }
            }
        }
    }

    fn blocks_json(tx: &Connection, page_id: &str) -> Result<serde_json::Value> {
        let mut stmt = tx.prepare(
            "SELECT id, type, content_json, sort_key FROM blocks
             WHERE page_id = ?1 AND deleted_at IS NULL ORDER BY sort_key")?;
        let rows = stmt.query_map(params![page_id], |r| {
            Ok(serde_json::json!({
                "id": r.get::<_, String>(0)?, "type": r.get::<_, String>(1)?,
                "content_json": r.get::<_, String>(2)?, "sort_key": r.get::<_, String>(3)?,
            }))
        })?;
        let mut out = Vec::new();
        for row in rows { out.push(row?); }
        Ok(serde_json::Value::Array(out))
    }

    /// Write a page field (title or blocks) unconditionally + refresh FTS.
    /// Used by fast-forward applies and by conflict resolution.
    fn apply_page_field(tx: &Connection, op: &OpRecord, payload: &serde_json::Value) -> Result<()> {
        let field = payload_str(payload, "field").unwrap_or_default();
        match field.as_str() {
            "title" => {
                let title = payload_str(payload, "title").unwrap_or_default();
                tx.execute(
                    "UPDATE pages SET title = ?1, updated_at = ?2 WHERE id = ?3 AND deleted_at IS NULL",
                    params![title, op.created_at, op.entity_id])?;
                tx.execute(
                    "UPDATE search_index SET title = ?1 WHERE entity_type = 'page' AND entity_id = ?2",
                    params![title, op.entity_id])?;
            }
            "blocks" => {
                let blocks = payload.get("blocks").and_then(|b| b.as_array()).cloned().unwrap_or_default();
                let keep: Vec<String> = blocks.iter()
                    .filter_map(|b| b.get("id").and_then(|v| v.as_str()).map(|s| s.to_string()))
                    .collect();
                {
                    let mut stmt = tx.prepare(
                        "SELECT id FROM blocks WHERE page_id = ?1 AND deleted_at IS NULL")?;
                    let existing: Vec<String> = stmt
                        .query_map(params![op.entity_id], |r| r.get::<_, String>(0))?
                        .collect::<std::result::Result<_, _>>()?;
                    drop(stmt);
                    for old in existing {
                        if !keep.contains(&old) {
                            tx.execute(
                                "UPDATE blocks SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2",
                                params![op.created_at, old])?;
                        }
                    }
                }
                let mut body = String::new();
                for b in &blocks {
                    let block = BlockIn {
                        id: b.get("id").and_then(|v| v.as_str()).unwrap_or_default().to_string(),
                        block_type: b.get("type").and_then(|v| v.as_str()).unwrap_or_default().to_string(),
                        content_json: b.get("content_json").and_then(|v| v.as_str()).unwrap_or_default().to_string(),
                        sort_key: b.get("sort_key").and_then(|v| v.as_str()).unwrap_or_default().to_string(),
                    };
                    tx.execute(
                        "INSERT INTO blocks (id, page_id, type, content_json, sort_key, created_at, updated_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)
                         ON CONFLICT(id) DO UPDATE SET type = excluded.type,
                           content_json = excluded.content_json, sort_key = excluded.sort_key,
                           updated_at = excluded.updated_at, deleted_at = NULL",
                        params![block.id, op.entity_id, block.block_type, block.content_json, block.sort_key, op.created_at])?;
                    let text = extract_text(&block.content_json);
                    if !text.is_empty() {
                        if !body.is_empty() { body.push('\n'); }
                        body.push_str(&text);
                    }
                }
                tx.execute(
                    "UPDATE search_index SET body = ?1 WHERE entity_type = 'page' AND entity_id = ?2",
                    params![body, op.entity_id])?;
            }
            _ => {}
        }
        Ok(())
    }

    fn apply_delete(tx: &Connection, op: &OpRecord, table: &str, entity_type: &str) -> Result<bool> {
        match Self::relation(tx, table, op)? {
            Relation::FastForward => {
                tx.execute(
                    &format!("UPDATE {table} SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2"),
                    params![op.created_at, op.entity_id])?;
                Self::set_last_op(tx, table, &op.entity_id, &op.op_id)?;
                tx.execute(
                    "DELETE FROM search_index WHERE entity_type = ?1 AND entity_id = ?2",
                    params![entity_type, op.entity_id])?;
                Ok(false)
            }
            Relation::WeAreAhead | Relation::UnknownEntity => Ok(false),
            Relation::Concurrent => {
                // Edit-vs-delete: keep the entity visible, record the conflict.
                let local_op: String = tx.query_row(
                    &format!("SELECT COALESCE(last_op_id, '') FROM {table} WHERE id = ?1"),
                    params![op.entity_id], |r| r.get(0)).unwrap_or_default();
                Self::record_conflict(tx, op, None,
                    &serde_json::json!({ "state": "exists" }), &local_op)?;
                Ok(true)
            }
        }
    }

    pub fn list_conflicts(&self) -> Result<Vec<ConflictOut>> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        let mut stmt = conn.prepare(
            "SELECT id, entity_type, entity_id, field, local_payload_json, remote_payload_json, created_at
             FROM conflicts WHERE resolved_at IS NULL ORDER BY created_at")?;
        let rows = stmt.query_map([], |r| {
            Ok(ConflictOut {
                id: r.get(0)?, entity_type: r.get(1)?, entity_id: r.get(2)?, field: r.get(3)?,
                local_payload_json: r.get(4)?, remote_payload_json: r.get(5)?, created_at: r.get(6)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows { out.push(row?); }
        Ok(out)
    }

    /// Resolve a conflict. Either way a NEW local op is written whose parents
    /// include the remote op, so both histories merge and the same conflict
    /// can never reappear on the next sync.
    pub fn resolve_conflict(&self, conflict_id: &str, keep_remote: bool) -> Result<()> {
        let mut conn = self.conn.lock().expect("db mutex poisoned");
        let device = self.device_id_inner(&conn)?;
        let tx = conn.transaction()?;
        let row = tx.query_row(
            "SELECT entity_type, entity_id, field, local_payload_json, remote_payload_json,
                    local_op_id, remote_op_id
             FROM conflicts WHERE id = ?1 AND resolved_at IS NULL",
            params![conflict_id],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?,
                    r.get::<_, String>(3)?, r.get::<_, String>(4)?, r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?)));
        let (entity_type, entity_id, field, local_payload, remote_payload, _local_op, remote_op_id)
            = row.map_err(|_| crate::DbError::NotFound(format!("conflict {conflict_id}")))?;
        let mut winning: serde_json::Value = serde_json::from_str(
            if keep_remote { &remote_payload } else { &local_payload })
            .unwrap_or(serde_json::json!({}));
        // Edit-vs-delete conflicts carry no field and the delete op's
        // payload is empty: "keep remote" must mean the deletion wins.
        if field.is_none() && keep_remote {
            let remote_kind: Option<String> = tx.query_row(
                "SELECT kind FROM sync_ops WHERE op_id = ?1",
                params![remote_op_id], |r| r.get(0)).ok();
            if remote_kind.as_deref() == Some("delete") {
                winning = serde_json::json!({ "state": "deleted" });
            }
        }
        let now = now_ms();
        let mut kind = "update".to_string();
        // Apply the winning version.
        match entity_type.as_str() {
            "page" => {
                if winning.get("state").and_then(|v| v.as_str()) == Some("deleted") {
                    tx.execute("UPDATE pages SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2",
                               params![now, entity_id])?;
                    tx.execute("DELETE FROM search_index WHERE entity_type = 'page' AND entity_id = ?1",
                               params![entity_id])?;
                    kind = "delete".to_string();
                } else if winning.get("state").and_then(|v| v.as_str()) == Some("exists") {
                    // Keeping local against a remote delete: nothing to change.
                } else {
                    let pseudo = OpRecord {
                        op_id: remote_op_id.clone(), device_id: device.clone(), device_seq: 0,
                        entity_type: entity_type.clone(), entity_id: entity_id.clone(),
                        kind: "update".into(), parents: vec![], hlc_physical: now, hlc_logical: 0,
                        payload_json: winning.to_string(), created_at: now,
                    };
                    Self::apply_page_field(&tx, &pseudo, &winning)?;
                }
            }
            "task" => {
                if winning.get("state").and_then(|v| v.as_str()) == Some("deleted") {
                    tx.execute("UPDATE tasks SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2",
                               params![now, entity_id])?;
                    tx.execute("UPDATE board_cards SET deleted_at = ?1, updated_at = ?1 WHERE task_id = ?2",
                               params![now, entity_id])?;
                    tx.execute("DELETE FROM search_index WHERE entity_type = 'task' AND entity_id = ?1",
                               params![entity_id])?;
                    kind = "delete".to_string();
                } else if winning.get("state").and_then(|v| v.as_str()) == Some("exists") {
                    // Keeping local against a remote delete: nothing to change.
                } else {
                    let pseudo = OpRecord {
                        op_id: remote_op_id.clone(), device_id: device.clone(), device_seq: 0,
                        entity_type: entity_type.clone(), entity_id: entity_id.clone(),
                        kind: "update".into(), parents: vec![], hlc_physical: now, hlc_logical: 0,
                        payload_json: winning.to_string(), created_at: now,
                    };
                    Self::apply_task_field(&tx, &pseudo, &winning)?;
                }
            }
            "event" => {
                if winning.get("state").and_then(|v| v.as_str()) == Some("deleted") {
                    tx.execute("UPDATE events SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2",
                               params![now, entity_id])?;
                    tx.execute("DELETE FROM search_index WHERE entity_type = 'event' AND entity_id = ?1",
                               params![entity_id])?;
                    kind = "delete".to_string();
                } else if winning.get("state").and_then(|v| v.as_str()) == Some("exists") {
                    // Keeping local against a remote delete: nothing to change.
                } else {
                    let pseudo = OpRecord {
                        op_id: remote_op_id.clone(), device_id: device.clone(), device_seq: 0,
                        entity_type: entity_type.clone(), entity_id: entity_id.clone(),
                        kind: "update".into(), parents: vec![], hlc_physical: now, hlc_logical: 0,
                        payload_json: winning.to_string(), created_at: now,
                    };
                    Self::apply_event_field(&tx, &pseudo, &winning)?;
                }
            }
            "board_column" => {
                if winning.get("state").and_then(|v| v.as_str()) == Some("deleted") {
                    tx.execute("UPDATE board_columns SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2",
                               params![now, entity_id])?;
                    kind = "delete".to_string();
                } else if winning.get("state").and_then(|v| v.as_str()) != Some("exists") {
                    Self::set_board_column_field(&tx, &entity_id, &winning, now)?;
                }
            }
            "board_card" => {
                if winning.get("state").and_then(|v| v.as_str()) == Some("deleted") {
                    tx.execute("UPDATE board_cards SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2",
                               params![now, entity_id])?;
                    kind = "delete".to_string();
                } else if winning.get("state").and_then(|v| v.as_str()) != Some("exists") {
                    Self::set_card_placement(&tx, &entity_id, &winning, now)?;
                }
            }
            _ => {}
        }
        // Merge op: parents = [current local last op, the remote op].
        let table = match entity_type.as_str() {
            "page" => "pages",
            "task" => "tasks",
            "event" => "events",
            "board_column" => "board_columns",
            "board_card" => "board_cards",
            _ => "pages",
        };
        let local_last = Self::last_op_of(&tx, table, &entity_id);
        let mut parents: Vec<String> = local_last.into_iter().collect();
        if !parents.contains(&remote_op_id) {
            parents.push(remote_op_id.clone());
        }
        let new_op = Self::write_op(&tx, &device, &entity_type, &entity_id, &kind,
                                    &winning.to_string(), &parents)?;
        Self::set_last_op(&tx, table, &entity_id, &new_op)?;
        tx.execute(
            "UPDATE conflicts SET resolved_at = ?1, resolution = ?2 WHERE id = ?3",
            params![now, if keep_remote { "kept_remote" } else { "kept_local" }, conflict_id])?;
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BlockIn;

    fn pair() -> (Db, Db) {
        (Db::open_in_memory().unwrap(), Db::open_in_memory().unwrap())
    }

    /// Full bidirectional sync helper: exchange everything both ways.
    fn sync_both(a: &Db, b: &Db) -> (ApplyReport, ApplyReport) {
        let a_id = a.device_id().unwrap();
        let b_id = b.device_id().unwrap();
        let a_ops = a.export_ops(&a_id, b.held_cursors().unwrap().get(&a_id).copied().unwrap_or(0)).unwrap();
        let b_ops = b.export_ops(&b_id, a.held_cursors().unwrap().get(&b_id).copied().unwrap_or(0)).unwrap();
        let rb = b.apply_remote_ops(&a_ops).unwrap();
        let ra = a.apply_remote_ops(&b_ops).unwrap();
        (ra, rb)
    }

    fn setup_shared_page() -> (Db, Db, String, String) {
        let (a, b) = pair();
        let ws = a.create_workspace("Personal").unwrap();
        let page = a.create_page(&ws, None, "Shared").unwrap();
        sync_both(&a, &b);
        (a, b, ws, page)
    }

    #[test]
    fn two_devices_converge_and_reapply_is_idempotent() {
        let (a, b) = pair();
        let ws = a.create_workspace("Personal").unwrap();
        let page = a.create_page(&ws, None, "Trip नेपाल").unwrap();
        a.save_page_blocks(&page, &[BlockIn {
            id: "blk1".into(), block_type: "paragraph".into(),
            content_json: "{\"type\":\"paragraph\",\"content\":[{\"type\":\"text\",\"text\":\"Pokhara notes\"}]}".into(),
            sort_key: "a0".into(),
        }]).unwrap();
        let task = a.create_task(&ws, "Book bus").unwrap();
        a.create_event(&ws, "Flight", "2026-12-01").unwrap();

        let (_ra, rb) = sync_both(&a, &b);
        assert_eq!(rb.conflicts, 0);
        // B rebuilt everything from the op log alone.
        let b_pages = b.list_pages(&ws).unwrap();
        assert_eq!(b_pages.len(), 1);
        assert_eq!(b_pages[0].2, "Trip नेपाल");
        assert_eq!(b.get_page_blocks(&page).unwrap().len(), 1);
        assert_eq!(b.search("Pokhara").unwrap().len(), 1);
        assert_eq!(b.list_tasks(&ws).unwrap().len(), 1);
        assert_eq!(b.list_tasks(&ws).unwrap()[0].id, task);
        assert_eq!(b.list_events(&ws).unwrap().len(), 1);
        // Re-applying the same ops changes nothing.
        let a_id = a.device_id().unwrap();
        let ops = a.export_ops(&a_id, 0).unwrap();
        let again = b.apply_remote_ops(&ops).unwrap();
        assert_eq!(again.applied, 0);
        assert_eq!(again.duplicates, ops.len());
        assert_eq!(b.list_pages(&ws).unwrap().len(), 1);
    }

    #[test]
    fn concurrent_same_field_edits_conflict_and_preserve_both() {
        let (a, b, _ws, page) = setup_shared_page();
        a.update_page_title(&page, "Title from A").unwrap();
        b.update_page_title(&page, "Title from B").unwrap();
        let (_ra, rb) = sync_both(&a, &b);
        assert_eq!(rb.conflicts, 1);
        // B's local value was NOT overwritten.
        let conflicts = b.list_conflicts().unwrap();
        assert_eq!(conflicts.len(), 1);
        assert!(conflicts[0].local_payload_json.contains("Title from B"));
        assert!(conflicts[0].remote_payload_json.contains("Title from A"));
        // Resolve on B by keeping the remote (A) version.
        b.resolve_conflict(&conflicts[0].id, true).unwrap();
        assert!(b.list_conflicts().unwrap().is_empty());
        let pages = b.list_pages(&_ws).unwrap();
        assert_eq!(pages[0].2, "Title from A");
        // The resolution itself syncs back to A without a new conflict.
        let (ra2, _rb2) = sync_both(&a, &b);
        assert_eq!(ra2.conflicts, 0);
        assert_eq!(a.list_pages(&_ws).unwrap()[0].2, "Title from A");
    }

    #[test]
    fn concurrent_different_fields_merge_without_conflict() {
        let (a, b, ws, page) = setup_shared_page();
        a.update_page_title(&page, "A renamed it").unwrap();
        b.save_page_blocks(&page, &[BlockIn {
            id: "bb1".into(), block_type: "paragraph".into(),
            content_json: "{\"type\":\"paragraph\",\"content\":[{\"type\":\"text\",\"text\":\"B wrote this\"}]}".into(),
            sort_key: "a0".into(),
        }]).unwrap();
        let (ra, rb) = sync_both(&a, &b);
        assert_eq!(ra.conflicts + rb.conflicts, 0);
        for db in [&a, &b] {
            assert_eq!(db.list_pages(&ws).unwrap()[0].2, "A renamed it");
            assert_eq!(db.get_page_blocks(&page).unwrap().len(), 1);
        }
    }

    fn setup_shared_task() -> (Db, Db, String, String) {
        let (a, b) = pair();
        let ws = a.create_workspace("Personal").unwrap();
        let task = a.create_task(&ws, "Shared task").unwrap();
        sync_both(&a, &b);
        (a, b, ws, task)
    }

    #[test]
    fn task_details_sync_all_fields() {
        let (a, b, ws, task) = setup_shared_task();
        a.update_task_details(&task, "Renamed", "Field notes", "high",
                              Some("2026-12-03"), Some("2026-12-05")).unwrap();
        let (_ra, rb) = sync_both(&a, &b);
        assert_eq!(rb.conflicts, 0);
        let bt = &b.list_tasks(&ws).unwrap()[0];
        assert_eq!(bt.title, "Renamed");
        assert_eq!(bt.description, "Field notes");
        assert_eq!(bt.priority, "high");
        assert_eq!(bt.start_date.as_deref(), Some("2026-12-03"));
        assert_eq!(bt.due_date.as_deref(), Some("2026-12-05"));
        // Clearing a date and completing also travel.
        a.set_task_due_date(&task, None).unwrap();
        a.set_task_status(&task, "done").unwrap();
        sync_both(&a, &b);
        let bt = &b.list_tasks(&ws).unwrap()[0];
        assert_eq!(bt.due_date, None);
        assert_eq!(bt.status, "done");
    }

    #[test]
    fn task_delete_syncs() {
        let (a, b, ws, task) = setup_shared_task();
        a.delete_task(&task).unwrap();
        sync_both(&a, &b);
        assert!(b.list_tasks(&ws).unwrap().is_empty());
    }

    #[test]
    fn event_full_fields_update_and_delete_sync() {
        let (a, b) = pair();
        let ws = a.create_workspace("Personal").unwrap();
        let ev = a.create_event_full(
            &ws, "Dentist", "Bring x-ray", "2026-12-10", "2026-12-10",
            Some(570), Some(630), "health", Some("mint".into()), Some("Clinic"),
        ).unwrap();
        let (_ra, rb) = sync_both(&a, &b);
        assert_eq!(rb.conflicts, 0);
        let be = &b.list_events_range(&ws, "2026-12-01", "2026-12-31").unwrap()[0];
        assert_eq!(be.id, ev);
        assert_eq!(be.title, "Dentist");
        assert_eq!(be.description, "Bring x-ray");
        assert_eq!(be.start_minutes, Some(570));
        assert_eq!(be.end_minutes, Some(630));
        assert_eq!(be.category, "health");
        assert_eq!(be.color.as_deref(), Some("mint"));
        assert_eq!(be.location.as_deref(), Some("Clinic"));
        // Field updates travel: retime + move day + clear the location.
        a.update_event(&ev, "Dentist", "Bring x-ray", "2026-12-11", "2026-12-11",
                       Some(600), Some(660), "health", Some("mint".into()), None).unwrap();
        let (_ra, rb) = sync_both(&a, &b);
        assert_eq!(rb.conflicts, 0);
        let be = &b.list_events_range(&ws, "2026-12-01", "2026-12-31").unwrap()[0];
        assert_eq!(be.start_date, "2026-12-11");
        assert_eq!(be.start_minutes, Some(600));
        assert_eq!(be.location, None);
        // Delete propagates as a tombstone.
        a.delete_event(&ev).unwrap();
        sync_both(&a, &b);
        assert!(b.list_events_range(&ws, "2026-12-01", "2026-12-31").unwrap().is_empty());
    }

    #[test]
    fn concurrent_event_title_edits_conflict() {
        let (a, b) = pair();
        let ws = a.create_workspace("Personal").unwrap();
        let ev = a.create_event_full(
            &ws, "Meet", "", "2026-12-10", "2026-12-10",
            Some(540), Some(600), "work", None, None,
        ).unwrap();
        sync_both(&a, &b);
        a.update_event(&ev, "Meet (A)", "", "2026-12-10", "2026-12-10",
                       Some(540), Some(600), "work", None, None).unwrap();
        b.update_event(&ev, "Meet (B)", "", "2026-12-10", "2026-12-10",
                       Some(540), Some(600), "work", None, None).unwrap();
        let (_ra, rb) = sync_both(&a, &b);
        assert_eq!(rb.conflicts, 1);
        let be = &b.list_events_range(&ws, "2026-12-01", "2026-12-31").unwrap()[0];
        assert_eq!(be.title, "Meet (B)"); // B's local value preserved.
    }

    #[test]
    fn concurrent_task_different_fields_merge() {
        let (a, b, ws, task) = setup_shared_task();
        a.update_task_details(&task, "Renamed by A", "", "none", None, None).unwrap();
        b.set_task_status(&task, "done").unwrap();
        let (ra, rb) = sync_both(&a, &b);
        assert_eq!(ra.conflicts + rb.conflicts, 0);
        for db in [&a, &b] {
            let t = &db.list_tasks(&ws).unwrap()[0];
            assert_eq!(t.title, "Renamed by A");
            assert_eq!(t.status, "done");
        }
    }

    #[test]
    fn concurrent_task_same_field_conflicts_and_resolves() {
        let (a, b, ws, task) = setup_shared_task();
        a.update_task_details(&task, "Title A", "", "none", None, None).unwrap();
        b.update_task_details(&task, "Title B", "", "none", None, None).unwrap();
        let (_ra, rb) = sync_both(&a, &b);
        assert_eq!(rb.conflicts, 1);
        assert_eq!(b.list_tasks(&ws).unwrap()[0].title, "Title B");
        let conflicts = b.list_conflicts().unwrap();
        assert_eq!(conflicts.len(), 1);
        b.resolve_conflict(&conflicts[0].id, true).unwrap();
        assert_eq!(b.list_tasks(&ws).unwrap()[0].title, "Title A");
        let (ra2, _rb2) = sync_both(&a, &b);
        assert_eq!(ra2.conflicts, 0);
        assert_eq!(a.list_tasks(&ws).unwrap()[0].title, "Title A");
    }

    #[test]
    fn board_structure_and_cards_sync() {
        let (a, b) = pair();
        let ws = a.create_workspace("Personal").unwrap();
        sync_both(&a, &b);
        let board = a.get_or_create_board(&ws).unwrap();
        sync_both(&a, &b);
        let a_cols = a.list_board_columns(&board).unwrap();
        assert_eq!(b.list_board_columns(&board).unwrap().len(), a_cols.len());

        let task = a.add_card(&board, &a_cols[0].id, &ws, "Card one").unwrap();
        a.rename_board_column(&a_cols[1].id, "Doing").unwrap();
        let qa = a.add_board_column(&board, "QA").unwrap();
        let card_id = a.list_board_cards(&board).unwrap()[0].card_id.clone();
        a.move_card(&card_id, &a_cols[1].id, 0).unwrap();
        a.move_board_column(&qa, -1).unwrap();
        a.delete_board_column(&a_cols[4].id).unwrap();
        let (_ra, rb) = sync_both(&a, &b);
        assert_eq!(rb.conflicts, 0);

        let ac = a.list_board_columns(&board).unwrap();
        let bc = b.list_board_columns(&board).unwrap();
        let names = |cols: &[crate::BoardColumn]| cols.iter().map(|c| c.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(&bc), names(&ac));
        assert!(names(&bc).contains(&"Doing".to_string()));
        assert!(!names(&bc).contains(&"Done".to_string()));
        let b_cards = b.list_board_cards(&board).unwrap();
        assert_eq!(b_cards.len(), 1);
        assert_eq!(b_cards[0].task_id, task);
        assert_eq!(b_cards[0].column_id, a_cols[1].id);
    }

    #[test]
    fn board_column_rename_conflict_and_resolve() {
        let (a, b) = pair();
        let ws = a.create_workspace("Personal").unwrap();
        sync_both(&a, &b);
        let board = a.get_or_create_board(&ws).unwrap();
        sync_both(&a, &b);
        let col = a.list_board_columns(&board).unwrap()[0].id.clone();
        a.rename_board_column(&col, "Alpha").unwrap();
        b.rename_board_column(&col, "Beta").unwrap();
        let (_ra, rb) = sync_both(&a, &b);
        assert_eq!(rb.conflicts, 1);
        assert_eq!(b.list_board_columns(&board).unwrap()[0].name, "Beta");
        let conflicts = b.list_conflicts().unwrap();
        b.resolve_conflict(&conflicts[0].id, true).unwrap();
        assert_eq!(b.list_board_columns(&board).unwrap()[0].name, "Alpha");
        let (ra2, _rb2) = sync_both(&a, &b);
        assert_eq!(ra2.conflicts, 0);
        assert_eq!(a.list_board_columns(&board).unwrap()[0].name, "Alpha");
    }

    #[test]
    fn edit_vs_delete_is_a_conflict_and_page_survives() {
        let (a, b, ws, page) = setup_shared_page();
        a.delete_page(&page).unwrap();
        b.save_page_blocks(&page, &[BlockIn {
            id: "bb9".into(), block_type: "paragraph".into(),
            content_json: "{\"type\":\"paragraph\",\"content\":[{\"type\":\"text\",\"text\":\"still writing\"}]}".into(),
            sort_key: "a0".into(),
        }]).unwrap();
        let (_ra, rb) = sync_both(&a, &b);
        assert_eq!(rb.conflicts, 1);
        // B's page is still there and visible.
        assert_eq!(b.list_pages(&ws).unwrap().len(), 1);
        assert_eq!(b.get_page_blocks(&page).unwrap().len(), 1);
    }
}
