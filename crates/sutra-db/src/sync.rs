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
            "SELECT device_id, display_name, platform, key_fingerprint, last_sync_at, revoked
             FROM sync_peers ORDER BY paired_at")?;
        let rows = stmt.query_map([], |r| {
            Ok(PeerOut {
                device_id: r.get(0)?, display_name: r.get(1)?, platform: r.get(2)?,
                key_fingerprint: r.get(3)?, last_sync_at: r.get(4)?,
                revoked: r.get::<_, i64>(5)? != 0,
            })
        })?;
        let mut out = Vec::new();
        for row in rows { out.push(row?); }
        Ok(out)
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
            ("task", "update") => {
                let remote_status = payload_str(&payload, "status").unwrap_or_default();
                match Self::relation(tx, "tasks", op)? {
                    Relation::FastForward | Relation::UnknownEntity => {
                        tx.execute(
                            "UPDATE tasks SET status = ?1, updated_at = ?2 WHERE id = ?3 AND deleted_at IS NULL",
                            params![remote_status, op.created_at, op.entity_id])?;
                        if !matches!(Self::relation(tx, "tasks", op)?, Relation::UnknownEntity) {
                            Self::set_last_op(tx, "tasks", &op.entity_id, &op.op_id)?;
                        }
                        Ok(false)
                    }
                    Relation::WeAreAhead => Ok(false),
                    Relation::Concurrent => {
                        let (local_status, local_op) = Self::task_state(tx, &op.entity_id)?;
                        let base = Self::field_base_value(tx, op, "status")?
                            .as_str().unwrap_or("").to_string();
                        if local_status == remote_status {
                            Self::set_last_op(tx, "tasks", &op.entity_id, &op.op_id)?;
                            Ok(false)
                        } else if local_status == base {
                            // Only the remote side changed this field: merge.
                            tx.execute(
                                "UPDATE tasks SET status = ?1, updated_at = ?2 WHERE id = ?3 AND deleted_at IS NULL",
                                params![remote_status, op.created_at, op.entity_id])?;
                            Self::set_last_op(tx, "tasks", &op.entity_id, &op.op_id)?;
                            Ok(false)
                        } else if remote_status == base {
                            Ok(false) // Only we changed it: keep ours.
                        } else {
                            Self::record_conflict(tx, op, Some("status"),
                                &serde_json::json!({ "field": "status", "status": local_status }),
                                &local_op)?;
                            Ok(true)
                        }
                    }
                }
            }
            ("event", "create") => {
                let ws = payload_str(&payload, "workspace_id").unwrap_or_default();
                tx.execute(
                    "INSERT OR IGNORE INTO events (id, workspace_id, title, start_date, end_date, created_at, updated_at, last_op_id)
                     VALUES (?1, ?2, ?3, ?4, ?4, ?5, ?5, ?6)",
                    params![op.entity_id, ws, payload_str(&payload, "title").unwrap_or_default(),
                            payload_str(&payload, "start_date").unwrap_or_default(), op.created_at, op.op_id])?;
                tx.execute(
                    "INSERT OR IGNORE INTO search_index (entity_type, entity_id, title, body)
                     VALUES ('event', ?1, ?2, '')",
                    params![op.entity_id, payload_str(&payload, "title").unwrap_or_default()])?;
                Ok(false)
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
                    return Ok(match field {
                        "title" => serde_json::json!(payload_str(&payload, "title").unwrap_or_default()),
                        "status" => serde_json::json!(payload_str(&payload, "status").unwrap_or_else(|| "todo".into())),
                        "blocks" => serde_json::json!([]),
                        _ => serde_json::Value::Null,
                    });
                }
                if payload_str(&payload, "field").as_deref() == Some(field) {
                    return Ok(match field {
                        "title" => serde_json::json!(payload_str(&payload, "title").unwrap_or_default()),
                        "status" => serde_json::json!(payload_str(&payload, "status").unwrap_or_default()),
                        "blocks" => payload.get("blocks").cloned().unwrap_or(serde_json::json!([])),
                        _ => serde_json::Value::Null,
                    });
                }
                let parents: Vec<String> = serde_json::from_str(&parents_json).unwrap_or_default();
                next.extend(parents);
            }
            if next.is_empty() { break; }
            frontier = next;
        }
        Ok(match field {
            "blocks" => serde_json::json!([]),
            _ => serde_json::json!(""),
        })
    }

    fn task_state(tx: &Connection, task_id: &str) -> Result<(String, String)> {
        let row = tx.query_row(
            "SELECT status, COALESCE(last_op_id, '') FROM tasks WHERE id = ?1",
            params![task_id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)));
        Ok(row.unwrap_or(("todo".into(), String::new())))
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
        let (entity_type, entity_id, _field, local_payload, remote_payload, _local_op, remote_op_id)
            = row.map_err(|_| crate::DbError::NotFound(format!("conflict {conflict_id}")))?;
        let winning: serde_json::Value = serde_json::from_str(
            if keep_remote { &remote_payload } else { &local_payload })
            .unwrap_or(serde_json::json!({}));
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
                if let Some(status) = winning.get("status").and_then(|v| v.as_str()) {
                    tx.execute("UPDATE tasks SET status = ?1, updated_at = ?2 WHERE id = ?3",
                               params![status, now, entity_id])?;
                }
            }
            _ => {}
        }
        // Merge op: parents = [current local last op, the remote op].
        let table = match entity_type.as_str() { "page" => "pages", "task" => "tasks", _ => "pages" };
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
