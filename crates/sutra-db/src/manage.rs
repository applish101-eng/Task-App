//! Part 6: everything can be added, edited and deleted.
//!
//! Data-layer half: user-editable priorities / event categories
//! (labels), timer presets, column colour, duplicate for to-dos and
//! events, event move/resize, the database side of the one Trash
//! (tombstoned to-dos/events: list, restore, delete forever, empty),
//! and synced-device rename/unpair. Notes/files live in the vault
//! (`.trash/`); the UI merges both into one Trash view.
//!
//! Deletes here are tombstones (Undo = clear the tombstone) except
//! delete-forever / empty-trash, which the UI only calls after an
//! explicit ask + confirmation. Labels/presets are device-local
//! organisation (like pins); renaming a label cascades to the rows
//! that store its name so nothing is orphaned.

use rusqlite::params;

use crate::{new_uuid, now_ms, Db, DbError, Result};

#[derive(Debug, Clone, PartialEq)]
pub struct Label {
    pub id: String,
    pub kind: String, // "priority" | "category"
    pub name: String,
    pub color: Option<String>,
    pub sort_key: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TimerPreset {
    pub id: String,
    pub name: String,
    pub minutes: i64,
    pub sort_key: String,
}

/// One row of the database side of Trash.
#[derive(Debug, Clone, PartialEq)]
pub struct TrashDbItem {
    pub kind: String, // "todo" | "event"
    pub id: String,
    pub title: String,
    pub deleted_at: i64,
}

pub const DEFAULT_PRIORITIES: [(&str, &str); 5] = [
    ("none", "#87867f"),
    ("low", "#7d9b76"),
    ("medium", "#c9a227"),
    ("high", "#d97757"),
    ("urgent", "#c0392b"),
];
pub const DEFAULT_CATEGORIES: [(&str, &str); 5] = [
    ("personal", "#d97757"),
    ("meeting", "#7d9b76"),
    ("birthday", "#c9a227"),
    ("holiday", "#8e7cc3"),
    ("reminder", "#5b8a72"),
];
pub const DEFAULT_PRESETS: [(&str, i64); 3] =
    [("Focus", 25), ("Short break", 5), ("Long break", 15)];

fn key(i: usize) -> String {
    format!("{:04}", (i + 1) * 10)
}

impl Db {
    // ---- labels (priorities + event categories) ----

    fn ensure_labels(&self, kind: &str) -> Result<()> {
        let mut conn = self.conn.lock().expect("db mutex poisoned");
        let n: i64 = conn.query_row(
            "SELECT COUNT(*) FROM labels WHERE kind = ?1",
            params![kind],
            |r| r.get(0),
        )?;
        if n > 0 {
            return Ok(());
        }
        let defaults: &[(&str, &str)] = if kind == "priority" {
            &DEFAULT_PRIORITIES
        } else {
            &DEFAULT_CATEGORIES
        };
        let tx = conn.transaction()?;
        let now = now_ms();
        for (i, (name, color)) in defaults.iter().enumerate() {
            let id = new_uuid(&tx)?;
            tx.execute(
                "INSERT INTO labels (id, kind, name, color, sort_key, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
                params![id, kind, name, color, key(i), now],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn list_labels(&self, kind: &str) -> Result<Vec<Label>> {
        self.ensure_labels(kind)?;
        let conn = self.conn.lock().expect("db mutex poisoned");
        let mut stmt = conn.prepare(
            "SELECT id, kind, name, color, sort_key FROM labels
             WHERE kind = ?1 AND deleted_at IS NULL ORDER BY sort_key, created_at",
        )?;
        let rows = stmt.query_map(params![kind], |r| {
            Ok(Label {
                id: r.get(0)?,
                kind: r.get(1)?,
                name: r.get(2)?,
                color: r.get(3)?,
                sort_key: r.get(4)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn add_label(&self, kind: &str, name: &str, color: Option<&str>) -> Result<String> {
        let name = name.trim();
        if name.is_empty() {
            return Err(DbError::NotFound("label name is empty".into()));
        }
        if self.list_labels(kind)?.iter().any(|l| l.name.eq_ignore_ascii_case(name)) {
            return Err(DbError::NotFound(format!("{kind} '{name}' already exists")));
        }
        let conn = self.conn.lock().expect("db mutex poisoned");
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM labels WHERE kind = ?1 AND deleted_at IS NULL",
            params![kind],
            |r| r.get(0),
        )?;
        let id = new_uuid(&conn)?;
        let now = now_ms();
        conn.execute(
            "INSERT INTO labels (id, kind, name, color, sort_key, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
            params![id, kind, name, color, key(count as usize), now],
        )?;
        Ok(id)
    }

    /// Rename cascades: to-dos/events storing the old name follow.
    pub fn rename_label(&self, id: &str, new_name: &str) -> Result<()> {
        let new_name = new_name.trim();
        if new_name.is_empty() {
            return Err(DbError::NotFound("label name is empty".into()));
        }
        let mut conn = self.conn.lock().expect("db mutex poisoned");
        let (kind, old): (String, String) = conn.query_row(
            "SELECT kind, name FROM labels WHERE id = ?1 AND deleted_at IS NULL",
            params![id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let clash: i64 = conn.query_row(
            "SELECT COUNT(*) FROM labels WHERE kind = ?1 AND deleted_at IS NULL
             AND id != ?2 AND lower(name) = lower(?3)",
            params![kind, id, new_name],
            |r| r.get(0),
        )?;
        if clash > 0 {
            return Err(DbError::NotFound(format!("{kind} '{new_name}' already exists")));
        }
        let tx = conn.transaction()?;
        tx.execute(
            "UPDATE labels SET name = ?1, updated_at = ?2 WHERE id = ?3",
            params![new_name, now_ms(), id],
        )?;
        if kind == "priority" {
            tx.execute(
                "UPDATE tasks SET priority = ?1 WHERE priority = ?2",
                params![new_name, old],
            )?;
        } else {
            tx.execute(
                "UPDATE events SET category = ?1 WHERE category = ?2",
                params![new_name, old],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn recolour_label(&self, id: &str, color: Option<&str>) -> Result<()> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        let n = conn.execute(
            "UPDATE labels SET color = ?1, updated_at = ?2 WHERE id = ?3 AND deleted_at IS NULL",
            params![color, now_ms(), id],
        )?;
        if n == 0 {
            return Err(DbError::NotFound(format!("label {id}")));
        }
        Ok(())
    }

    /// Move one step up (-1) or down (+1) among its kind.
    pub fn move_label(&self, id: &str, dir: i32) -> Result<()> {
        let kind: String = {
            let conn = self.conn.lock().expect("db mutex poisoned");
            conn.query_row(
                "SELECT kind FROM labels WHERE id = ?1 AND deleted_at IS NULL",
                params![id],
                |r| r.get(0),
            )?
        };
        let mut items = self.list_labels(&kind)?;
        let pos = items
            .iter()
            .position(|l| l.id == id)
            .ok_or_else(|| DbError::NotFound(format!("label {id}")))?;
        let target = pos as i32 + dir.signum();
        if target < 0 || target as usize >= items.len() {
            return Ok(());
        }
        items.swap(pos, target as usize);
        let mut conn = self.conn.lock().expect("db mutex poisoned");
        let tx = conn.transaction()?;
        for (i, l) in items.iter().enumerate() {
            tx.execute(
                "UPDATE labels SET sort_key = ?1 WHERE id = ?2",
                params![key(i), l.id],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Delete (tombstone, so Undo can restore) after the user picks
    /// what replaces it on existing rows. `replacement` is a label
    /// name of the same kind; None falls back to none/personal.
    pub fn delete_label(&self, id: &str, replacement: Option<&str>) -> Result<()> {
        let mut conn = self.conn.lock().expect("db mutex poisoned");
        let (kind, old): (String, String) = conn.query_row(
            "SELECT kind, name FROM labels WHERE id = ?1 AND deleted_at IS NULL",
            params![id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let fallback = if kind == "priority" { "none" } else { "personal" };
        let replacement = replacement.unwrap_or(fallback);
        if replacement == old {
            return Err(DbError::NotFound(
                "replacement must be a different label".into(),
            ));
        }
        let tx = conn.transaction()?;
        if kind == "priority" {
            tx.execute(
                "UPDATE tasks SET priority = ?1 WHERE priority = ?2",
                params![replacement, old],
            )?;
        } else {
            tx.execute(
                "UPDATE events SET category = ?1 WHERE category = ?2",
                params![replacement, old],
            )?;
        }
        tx.execute(
            "UPDATE labels SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2",
            params![now_ms(), id],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Undo for delete_label (rows already reassigned stay put).
    pub fn restore_label(&self, id: &str) -> Result<()> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        conn.execute(
            "UPDATE labels SET deleted_at = NULL, updated_at = ?1 WHERE id = ?2",
            params![now_ms(), id],
        )?;
        Ok(())
    }

    pub fn restore_default_labels(&self, kind: &str) -> Result<()> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        conn.execute("DELETE FROM labels WHERE kind = ?1", params![kind])?;
        drop(conn);
        self.ensure_labels(kind)
    }

    // ---- timer presets ----

    fn ensure_presets(&self) -> Result<()> {
        let mut conn = self.conn.lock().expect("db mutex poisoned");
        let n: i64 =
            conn.query_row("SELECT COUNT(*) FROM timer_presets", [], |r| r.get(0))?;
        if n > 0 {
            return Ok(());
        }
        let tx = conn.transaction()?;
        let now = now_ms();
        for (i, (name, minutes)) in DEFAULT_PRESETS.iter().enumerate() {
            let id = new_uuid(&tx)?;
            tx.execute(
                "INSERT INTO timer_presets (id, name, minutes, sort_key, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
                params![id, name, minutes, key(i), now],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn list_timer_presets(&self) -> Result<Vec<TimerPreset>> {
        self.ensure_presets()?;
        let conn = self.conn.lock().expect("db mutex poisoned");
        let mut stmt = conn.prepare(
            "SELECT id, name, minutes, sort_key FROM timer_presets
             WHERE deleted_at IS NULL ORDER BY sort_key, created_at",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(TimerPreset {
                id: r.get(0)?,
                name: r.get(1)?,
                minutes: r.get(2)?,
                sort_key: r.get(3)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn add_timer_preset(&self, name: &str, minutes: i64) -> Result<String> {
        let name = name.trim();
        if name.is_empty() || !(1..=24 * 60).contains(&minutes) {
            return Err(DbError::NotFound("preset needs a name and 1..1440 minutes".into()));
        }
        self.ensure_presets()?;
        let conn = self.conn.lock().expect("db mutex poisoned");
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM timer_presets WHERE deleted_at IS NULL",
            [],
            |r| r.get(0),
        )?;
        let id = new_uuid(&conn)?;
        let now = now_ms();
        conn.execute(
            "INSERT INTO timer_presets (id, name, minutes, sort_key, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
            params![id, name, minutes, key(count as usize), now],
        )?;
        Ok(id)
    }

    pub fn edit_timer_preset(&self, id: &str, name: &str, minutes: i64) -> Result<()> {
        let name = name.trim();
        if name.is_empty() || !(1..=24 * 60).contains(&minutes) {
            return Err(DbError::NotFound("preset needs a name and 1..1440 minutes".into()));
        }
        let conn = self.conn.lock().expect("db mutex poisoned");
        let n = conn.execute(
            "UPDATE timer_presets SET name = ?1, minutes = ?2, updated_at = ?3
             WHERE id = ?4 AND deleted_at IS NULL",
            params![name, minutes, now_ms(), id],
        )?;
        if n == 0 {
            return Err(DbError::NotFound(format!("timer preset {id}")));
        }
        Ok(())
    }

    pub fn move_timer_preset(&self, id: &str, dir: i32) -> Result<()> {
        let mut items = self.list_timer_presets()?;
        let pos = items
            .iter()
            .position(|p| p.id == id)
            .ok_or_else(|| DbError::NotFound(format!("timer preset {id}")))?;
        let target = pos as i32 + dir.signum();
        if target < 0 || target as usize >= items.len() {
            return Ok(());
        }
        items.swap(pos, target as usize);
        let mut conn = self.conn.lock().expect("db mutex poisoned");
        let tx = conn.transaction()?;
        for (i, p) in items.iter().enumerate() {
            tx.execute(
                "UPDATE timer_presets SET sort_key = ?1 WHERE id = ?2",
                params![key(i), p.id],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Tombstone delete; the last preset cannot be deleted (the
    /// timer must always have something to run).
    pub fn delete_timer_preset(&self, id: &str) -> Result<()> {
        if self.list_timer_presets()?.len() <= 1 {
            return Err(DbError::NotFound(
                "keep at least one timer preset".into(),
            ));
        }
        let conn = self.conn.lock().expect("db mutex poisoned");
        conn.execute(
            "UPDATE timer_presets SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2",
            params![now_ms(), id],
        )?;
        Ok(())
    }

    pub fn restore_timer_preset(&self, id: &str) -> Result<()> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        conn.execute(
            "UPDATE timer_presets SET deleted_at = NULL, updated_at = ?1 WHERE id = ?2",
            params![now_ms(), id],
        )?;
        Ok(())
    }

    pub fn restore_default_presets(&self) -> Result<()> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        conn.execute("DELETE FROM timer_presets", [])?;
        drop(conn);
        self.ensure_presets()
    }

    // ---- kanban column colour + undo ----

    pub fn set_board_column_color(&self, column_id: &str, color: Option<&str>) -> Result<()> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        let n = conn.execute(
            "UPDATE board_columns SET color = ?1, updated_at = ?2
             WHERE id = ?3 AND deleted_at IS NULL",
            params![color, now_ms(), column_id],
        )?;
        if n == 0 {
            return Err(DbError::NotFound(format!("board column {column_id}")));
        }
        Ok(())
    }

    /// Undo a column delete: the column comes back (cards that were
    /// rescued into another column stay there — moving them back
    /// silently would be a second surprise).
    pub fn restore_board_column(&self, column_id: &str) -> Result<()> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        conn.execute(
            "UPDATE board_columns SET deleted_at = NULL, updated_at = ?1 WHERE id = ?2",
            params![now_ms(), column_id],
        )?;
        Ok(())
    }

    // ---- duplicate ----

    /// Duplicate a to-do: same fields, " copy" title, placed after
    /// the original in the same column. One new record.
    pub fn duplicate_task(&self, task_id: &str) -> Result<String> {
        let mut conn = self.conn.lock().expect("db mutex poisoned");
        let device = self.device_id_inner(&conn)?;
        let tx = conn.transaction()?;
        let now = now_ms();
        let new_id = new_uuid(&tx)?;
        let n = tx.execute(
            "INSERT INTO tasks (id, workspace_id, project_id, page_id, parent_task_id,
                                title, description, status, priority, due_date, due_time,
                                start_date, recurrence_json, entered_as, sort_key,
                                created_at, updated_at)
             SELECT ?1, workspace_id, project_id, page_id, parent_task_id,
                    title || ' copy', description, status, priority, due_date, due_time,
                    start_date, recurrence_json, entered_as, sort_key, ?2, ?2
             FROM tasks WHERE id = ?3 AND deleted_at IS NULL",
            params![new_id, now, task_id],
        )?;
        if n == 0 {
            return Err(DbError::NotFound(format!("to-do {task_id}")));
        }
        let title: String =
            tx.query_row("SELECT title FROM tasks WHERE id = ?1", params![new_id], |r| {
                r.get(0)
            })?;
        let payload =
            serde_json::json!({ "title": title, "duplicated_from": task_id }).to_string();
        let op_id = Self::write_op(&tx, &device, "task", &new_id, "create", &payload, &[])?;
        tx.execute("UPDATE tasks SET last_op_id = ?1 WHERE id = ?2", params![op_id, new_id])?;
        tx.execute(
            "INSERT INTO search_index (entity_type, entity_id, title, body)
             VALUES ('task', ?1, ?2, '')",
            params![new_id, title],
        )?;
        // Placement: same board/column as the original, appended.
        let placement: Option<(String, String)> = tx
            .query_row(
                "SELECT board_id, column_id FROM board_cards
                 WHERE task_id = ?1 AND deleted_at IS NULL LIMIT 1",
                params![task_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .ok();
        if let Some((board_id, column_id)) = placement {
            let card_id = new_uuid(&tx)?;
            let sort: String = tx.query_row(
                "SELECT COALESCE(MAX(sort_key), '0000') FROM board_cards
                 WHERE column_id = ?1 AND deleted_at IS NULL",
                params![column_id],
                |r| r.get(0),
            )?;
            let next = format!("{:04}", sort.parse::<i64>().unwrap_or(0) + 10);
            tx.execute(
                "INSERT INTO board_cards (id, board_id, column_id, task_id, sort_key,
                                          created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
                params![card_id, board_id, column_id, new_id, next, now],
            )?;
        }
        tx.commit()?;
        Ok(new_id)
    }

    pub fn duplicate_event(&self, event_id: &str) -> Result<String> {
        let mut conn = self.conn.lock().expect("db mutex poisoned");
        let device = self.device_id_inner(&conn)?;
        let tx = conn.transaction()?;
        let now = now_ms();
        let new_id = new_uuid(&tx)?;
        let n = tx.execute(
            "INSERT INTO events (id, workspace_id, title, description, start_date, end_date,
                                 start_minutes, end_minutes, timezone, entered_as, location,
                                 color, category, recurrence_json, page_id, task_id,
                                 created_at, updated_at)
             SELECT ?1, workspace_id, title || ' copy', description, start_date, end_date,
                    start_minutes, end_minutes, timezone, entered_as, location,
                    color, category, recurrence_json, page_id, task_id, ?2, ?2
             FROM events WHERE id = ?3 AND deleted_at IS NULL",
            params![new_id, now, event_id],
        )?;
        if n == 0 {
            return Err(DbError::NotFound(format!("event {event_id}")));
        }
        let payload =
            serde_json::json!({ "duplicated_from": event_id }).to_string();
        let op_id = Self::write_op(&tx, &device, "event", &new_id, "create", &payload, &[])?;
        tx.execute("UPDATE events SET last_op_id = ?1 WHERE id = ?2", params![op_id, new_id])?;
        tx.commit()?;
        Ok(new_id)
    }

    /// Move an event by whole days and/or minutes (drag). Dates are
    /// civil AD strings; day shift uses SQLite date arithmetic.
    pub fn move_event(&self, event_id: &str, day_delta: i64, minute_delta: i64) -> Result<()> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        let n = conn.execute(
            "UPDATE events SET
               start_date = date(start_date, ?1),
               end_date = date(end_date, ?1),
               start_minutes = CASE WHEN start_minutes IS NULL THEN NULL
                                    ELSE MAX(0, MIN(1439, start_minutes + ?2)) END,
               end_minutes = CASE WHEN end_minutes IS NULL THEN NULL
                                  ELSE MAX(0, MIN(1440, end_minutes + ?2)) END,
               updated_at = ?3
             WHERE id = ?4 AND deleted_at IS NULL",
            params![format!("{day_delta:+} days"), minute_delta, now_ms(), event_id],
        )?;
        if n == 0 {
            return Err(DbError::NotFound(format!("event {event_id}")));
        }
        Ok(())
    }

    /// Resize: set the end (date and/or minutes). End before start
    /// is clamped to the start, never stored inverted.
    pub fn resize_event(
        &self,
        event_id: &str,
        end_date: &str,
        end_minutes: Option<i64>,
    ) -> Result<()> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        let (start_date, start_minutes): (String, Option<i64>) = conn.query_row(
            "SELECT start_date, start_minutes FROM events
             WHERE id = ?1 AND deleted_at IS NULL",
            params![event_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let end_date = if end_date < start_date.as_str() { &start_date } else { end_date };
        let end_minutes = match (start_minutes, end_minutes) {
            (Some(s), Some(e)) if end_date == start_date && e < s => Some(s),
            (_, e) => e.map(|m| m.clamp(0, 1440)),
        };
        conn.execute(
            "UPDATE events SET end_date = ?1, end_minutes = ?2, updated_at = ?3 WHERE id = ?4",
            params![end_date, end_minutes, now_ms(), event_id],
        )?;
        Ok(())
    }

    // ---- one Trash (database side) ----

    pub fn list_trash_db(&self) -> Result<Vec<TrashDbItem>> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        let mut out = Vec::new();
        for (kind, table) in [("todo", "tasks"), ("event", "events")] {
            let mut stmt = conn.prepare(&format!(
                "SELECT id, title, deleted_at FROM {table}
                 WHERE deleted_at IS NOT NULL ORDER BY deleted_at DESC"
            ))?;
            let rows = stmt.query_map([], |r| {
                Ok(TrashDbItem {
                    kind: kind.to_string(),
                    id: r.get(0)?,
                    title: r.get(1)?,
                    deleted_at: r.get(2)?,
                })
            })?;
            for row in rows {
                out.push(row?);
            }
        }
        out.sort_by(|a, b| b.deleted_at.cmp(&a.deleted_at));
        Ok(out)
    }

    /// Restore from Trash (also the Undo for a to-do/event delete).
    pub fn restore_trash_db(&self, kind: &str, id: &str) -> Result<()> {
        let table = match kind {
            "todo" => "tasks",
            "event" => "events",
            _ => return Err(DbError::NotFound(format!("trash kind {kind}"))),
        };
        let mut conn = self.conn.lock().expect("db mutex poisoned");
        let device = self.device_id_inner(&conn)?;
        let tx = conn.transaction()?;
        let n = tx.execute(
            &format!(
                "UPDATE {table} SET deleted_at = NULL, updated_at = ?1
                 WHERE id = ?2 AND deleted_at IS NOT NULL"
            ),
            params![now_ms(), id],
        )?;
        if n == 0 {
            return Err(DbError::NotFound(format!("{kind} {id} in trash")));
        }
        if kind == "todo" {
            // Its card was tombstoned with it; bring the placement back.
            tx.execute(
                "UPDATE board_cards SET deleted_at = NULL, updated_at = ?1
                 WHERE task_id = ?2 AND deleted_at IS NOT NULL",
                params![now_ms(), id],
            )?;
            let title: String = tx.query_row(
                "SELECT title FROM tasks WHERE id = ?1",
                params![id],
                |r| r.get(0),
            )?;
            tx.execute(
                "INSERT INTO search_index (entity_type, entity_id, title, body)
                 VALUES ('task', ?1, ?2, '')",
                params![id, title],
            )?;
        }
        let entity = if kind == "todo" { "task" } else { "event" };
        Self::write_op(&tx, &device, entity, id, "update", "{\"restored\":true}", &[])?;
        tx.commit()?;
        Ok(())
    }

    /// Permanent. UI calls this only after ask + confirmation.
    pub fn delete_trash_db_forever(&self, kind: &str, id: &str) -> Result<()> {
        let mut conn = self.conn.lock().expect("db mutex poisoned");
        let tx = conn.transaction()?;
        match kind {
            "todo" => {
                tx.execute("DELETE FROM board_cards WHERE task_id = ?1", params![id])?;
                tx.execute(
                    "DELETE FROM search_index WHERE entity_type = 'task' AND entity_id = ?1",
                    params![id],
                )?;
                let n = tx.execute(
                    "DELETE FROM tasks WHERE id = ?1 AND deleted_at IS NOT NULL",
                    params![id],
                )?;
                if n == 0 {
                    return Err(DbError::NotFound(format!("to-do {id} in trash")));
                }
            }
            "event" => {
                let n = tx.execute(
                    "DELETE FROM events WHERE id = ?1 AND deleted_at IS NOT NULL",
                    params![id],
                )?;
                if n == 0 {
                    return Err(DbError::NotFound(format!("event {id} in trash")));
                }
            }
            _ => return Err(DbError::NotFound(format!("trash kind {kind}"))),
        }
        tx.commit()?;
        Ok(())
    }

    /// Permanent, everything tombstoned. UI: only on ask + confirm.
    pub fn empty_trash_db(&self) -> Result<usize> {
        let items = self.list_trash_db()?;
        let mut n = 0;
        for item in &items {
            self.delete_trash_db_forever(&item.kind, &item.id)?;
            n += 1;
        }
        Ok(n)
    }

    // ---- synced devices ----

    pub fn rename_peer(&self, device_id: &str, name: &str) -> Result<()> {
        let name = name.trim();
        if name.is_empty() {
            return Err(DbError::NotFound("device name is empty".into()));
        }
        let conn = self.conn.lock().expect("db mutex poisoned");
        let n = conn.execute(
            "UPDATE sync_peers SET display_name = ?1 WHERE device_id = ?2",
            params![name, device_id],
        )?;
        if n == 0 {
            return Err(DbError::NotFound(format!("device {device_id}")));
        }
        Ok(())
    }

    /// Unpair = revoke (existing rule); Undo re-pairs the record.
    pub fn unpair_peer(&self, device_id: &str) -> Result<()> {
        self.revoke_peer(device_id)
    }

    pub fn restore_peer(&self, device_id: &str) -> Result<()> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        conn.execute(
            "UPDATE sync_peers SET revoked = 0 WHERE device_id = ?1",
            params![device_id],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db_with_todo_event() -> (Db, String, String, String) {
        let db = Db::open_in_memory().unwrap();
        let ws = db.get_or_create_default_workspace("W").unwrap();
        let board = db.get_or_create_board(&ws).unwrap();
        let cols = db.list_board_columns(&board).unwrap();
        let todo = db.add_card(&board, &cols[1].id, &ws, "Write report").unwrap();
        let ev = db
            .create_event_full(
                &ws, "Dentist", "", "2026-12-31", "2026-12-31",
                Some(600), Some(660), "personal", None, None,
            )
            .unwrap();
        (db, ws, todo, ev)
    }

    #[test]
    fn labels_crud_reorder_recolour_delete_asks_replacement() {
        let (db, _ws, todo, ev) = db_with_todo_event();
        // defaults seeded
        let pri = db.list_labels("priority").unwrap();
        assert_eq!(pri.len(), 5);
        assert_eq!(pri[0].name, "none");
        // add + rename cascades
        let id = db.add_label("priority", "someday", Some("#123456")).unwrap();
        db.update_task_details(&todo, "Write report", "", "someday", None, None).unwrap();
        db.rename_label(&id, "later").unwrap();
        assert_eq!(db.list_tasks(&_ws).unwrap().iter().find(|t| t.id == todo).unwrap().priority.clone(), "later");
        // recolour + reorder
        db.recolour_label(&id, Some("#abcdef")).unwrap();
        db.move_label(&id, -1).unwrap();
        let names: Vec<_> = db.list_labels("priority").unwrap().iter().map(|l| l.name.clone()).collect();
        assert_eq!(names[names.len() - 2], "later");
        // delete asks replacement: rows move, label tombstoned, undo restores
        db.delete_label(&id, Some("low")).unwrap();
        assert_eq!(db.list_tasks(&_ws).unwrap().iter().find(|t| t.id == todo).unwrap().priority.clone(), "low");
        assert!(!db.list_labels("priority").unwrap().iter().any(|l| l.id == id));
        db.restore_label(&id).unwrap();
        assert!(db.list_labels("priority").unwrap().iter().any(|l| l.id == id));
        // categories likewise
        let cat = db.add_label("category", "health", None).unwrap();
        db.rename_label(&cat, "medical").unwrap();
        db.delete_label(&cat, Some("personal")).unwrap();
        let _ = ev;
        // defaults restore
        db.restore_default_labels("priority").unwrap();
        assert_eq!(db.list_labels("priority").unwrap().len(), 5);
        // clash refused
        assert!(db.add_label("priority", "LOW", None).is_err());
    }

    #[test]
    fn presets_crud_and_defaults() {
        let db = Db::open_in_memory().unwrap();
        let presets = db.list_timer_presets().unwrap();
        assert_eq!(presets.len(), 3);
        assert_eq!((presets[0].name.as_str(), presets[0].minutes), ("Focus", 25));
        let id = db.add_timer_preset("Deep work", 50).unwrap();
        db.edit_timer_preset(&id, "Deep work", 45).unwrap();
        db.move_timer_preset(&id, -1).unwrap();
        assert_eq!(db.list_timer_presets().unwrap()[2].name, "Deep work");
        db.delete_timer_preset(&id).unwrap();
        assert_eq!(db.list_timer_presets().unwrap().len(), 3);
        db.restore_timer_preset(&id).unwrap();
        assert_eq!(db.list_timer_presets().unwrap().len(), 4);
        db.restore_default_presets().unwrap();
        assert_eq!(db.list_timer_presets().unwrap().len(), 3);
        assert!(db.add_timer_preset("Bad", 0).is_err());
    }

    #[test]
    fn duplicate_move_resize_and_trash_round_trip() {
        let (db, ws, todo, ev) = db_with_todo_event();
        let copy = db.duplicate_task(&todo).unwrap();
        let tasks = db.list_tasks(&ws).unwrap();
        assert!(tasks.iter().any(|t| t.id == copy && t.title == "Write report copy"));
        let ev_copy = db.duplicate_event(&ev).unwrap();
        db.move_event(&ev_copy, 1, 30).unwrap();
        db.resize_event(&ev_copy, "2027-01-01", Some(720)).unwrap();
        let rows = db.list_events_range(&ws, "2027-01-01", "2027-01-01").unwrap();
        let moved = rows.iter().find(|e| e.id == ev_copy).unwrap();
        assert_eq!(moved.start_minutes, Some(630));
        assert_eq!(moved.end_minutes, Some(720));
        // delete -> one Trash -> restore -> delete -> forever
        db.delete_task(&todo).unwrap();
        db.delete_event(&ev).unwrap();
        let trash = db.list_trash_db().unwrap();
        assert_eq!(trash.len(), 2);
        db.restore_trash_db("todo", &todo).unwrap();
        assert!(db.list_tasks(&ws).unwrap().iter().any(|t| t.id == todo));
        db.delete_trash_db_forever("event", &ev).unwrap();
        assert_eq!(db.list_trash_db().unwrap().len(), 0);
        // empty trash only via explicit call
        db.delete_task(&copy).unwrap();
        assert_eq!(db.empty_trash_db().unwrap(), 1);
        assert!(db.list_trash_db().unwrap().is_empty());
    }

    #[test]
    fn column_colour_and_device_rename_unpair() {
        let (db, ws, _todo, _ev) = db_with_todo_event();
        let board = db.get_or_create_board(&ws).unwrap();
        let cols = db.list_board_columns(&board).unwrap();
        db.set_board_column_color(&cols[0].id, Some("#d97757")).unwrap();
        let cols = db.list_board_columns(&board).unwrap();
        assert_eq!(cols[0].color.as_deref(), Some("#d97757"));
        db.upsert_peer("dev-1", "Phone", "android", "fp").unwrap();
        db.rename_peer("dev-1", "My phone").unwrap();
        assert_eq!(db.list_peers().unwrap()[0].display_name, "My phone");
        db.unpair_peer("dev-1").unwrap();
        assert!(db.list_peers().unwrap()[0].revoked);
        db.restore_peer("dev-1").unwrap();
        assert!(!db.list_peers().unwrap()[0].revoked);
    }
}
