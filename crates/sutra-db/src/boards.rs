//! Kanban boards.
//!
//! Model (from the schema): a board is an ordered set of columns, and a
//! card is the *placement* of a task in a column — never a copy. The
//! task row holds the content (title, description/notes, priority, due
//! date), so the board, the Tasks list and search always show the same
//! work. Board structure tables carry no HLC columns; their mutations
//! still write sync ops (the sync engine logs unknown entity types and
//! skips their effect until it learns them), while task content changes
//! go through the normal per-field task ops.

use rusqlite::params;

use crate::{new_uuid, now_ms, Db, DbError, Result};

#[derive(Debug, Clone)]
pub struct BoardColumn {
    pub id: String,
    pub name: String,
    pub sort_key: String,
}

#[derive(Debug, Clone)]
pub struct BoardCard {
    pub card_id: String,
    pub task_id: String,
    pub column_id: String,
    pub title: String,
    pub description: String,
    pub priority: String,
    pub start_date: Option<String>,
    pub due_date: Option<String>,
    pub status: String,
    pub sort_key: String,
}

/// The columns every new board starts with: a small, ordered workflow.
const DEFAULT_COLUMNS: [&str; 5] = ["Backlog", "To Do", "In Progress", "In Review", "Done"];

fn sort_key(index: usize) -> String {
    format!("{:04}", (index + 1) * 10)
}

impl Db {
    /// The workspace's board, creating it (with the default columns) on
    /// first use.
    pub fn get_or_create_board(&self, workspace_id: &str) -> Result<String> {
        let mut conn = self.conn.lock().expect("db mutex poisoned");
        if let Ok(id) = conn.query_row(
            "SELECT id FROM boards WHERE workspace_id = ?1 AND deleted_at IS NULL
             ORDER BY created_at LIMIT 1",
            params![workspace_id],
            |r| r.get::<_, String>(0),
        ) {
            return Ok(id);
        }
        let device = self.device_id_inner(&conn)?;
        let tx = conn.transaction()?;
        let board_id = new_uuid(&tx)?;
        let now = now_ms();
        tx.execute(
            "INSERT INTO boards (id, workspace_id, name, created_at, updated_at)
             VALUES (?1, ?2, 'Board', ?3, ?3)",
            params![board_id, workspace_id, now],
        )?;
        let payload = serde_json::json!({ "workspace_id": workspace_id, "name": "Board" }).to_string();
        let op_id = Self::write_op(&tx, &device, "board", &board_id, "create", &payload, &[])?;
        tx.execute("UPDATE boards SET last_op_id = ?1 WHERE id = ?2", params![op_id, board_id])?;
        for (i, name) in DEFAULT_COLUMNS.iter().enumerate() {
            let col_id = new_uuid(&tx)?;
            tx.execute(
                "INSERT INTO board_columns (id, board_id, name, sort_key, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
                params![col_id, board_id, name, sort_key(i), now],
            )?;
            let payload = serde_json::json!({
                "board_id": board_id, "name": name, "sort_key": sort_key(i),
            })
            .to_string();
            let op_id = Self::write_op(&tx, &device, "board_column", &col_id, "create", &payload, &[])?;
            tx.execute(
                "UPDATE board_columns SET last_op_id = ?1 WHERE id = ?2",
                params![op_id, col_id],
            )?;
        }
        tx.commit()?;
        Ok(board_id)
    }

    pub fn list_board_columns(&self, board_id: &str) -> Result<Vec<BoardColumn>> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        let mut stmt = conn.prepare(
            "SELECT id, name, sort_key FROM board_columns
             WHERE board_id = ?1 AND deleted_at IS NULL ORDER BY sort_key, created_at",
        )?;
        let rows = stmt.query_map(params![board_id], |r| {
            Ok(BoardColumn { id: r.get(0)?, name: r.get(1)?, sort_key: r.get(2)? })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// All live cards on the board, joined with their task content.
    pub fn list_board_cards(&self, board_id: &str) -> Result<Vec<BoardCard>> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        let mut stmt = conn.prepare(
            "SELECT c.id, c.task_id, c.column_id, t.title, t.description, t.priority,
                    t.start_date, t.due_date, t.status, c.sort_key
             FROM board_cards c JOIN tasks t ON t.id = c.task_id
             WHERE c.board_id = ?1 AND c.deleted_at IS NULL AND t.deleted_at IS NULL
             ORDER BY c.column_id, c.sort_key, c.created_at",
        )?;
        let rows = stmt.query_map(params![board_id], |r| {
            Ok(BoardCard {
                card_id: r.get(0)?,
                task_id: r.get(1)?,
                column_id: r.get(2)?,
                title: r.get(3)?,
                description: r.get(4)?,
                priority: r.get(5)?,
                start_date: r.get(6)?,
                due_date: r.get(7)?,
                status: r.get(8)?,
                sort_key: r.get(9)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn add_board_column(&self, board_id: &str, name: &str) -> Result<String> {
        let mut conn = self.conn.lock().expect("db mutex poisoned");
        let device = self.device_id_inner(&conn)?;
        let tx = conn.transaction()?;
        let count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM board_columns WHERE board_id = ?1 AND deleted_at IS NULL",
            params![board_id],
            |r| r.get(0),
        )?;
        let id = new_uuid(&tx)?;
        let now = now_ms();
        tx.execute(
            "INSERT INTO board_columns (id, board_id, name, sort_key, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
            params![id, board_id, name, sort_key(count as usize), now],
        )?;
        let payload = serde_json::json!({
            "board_id": board_id, "name": name, "sort_key": sort_key(count as usize),
        })
        .to_string();
        let op_id = Self::write_op(&tx, &device, "board_column", &id, "create", &payload, &[])?;
        tx.execute("UPDATE board_columns SET last_op_id = ?1 WHERE id = ?2", params![op_id, id])?;
        tx.commit()?;
        Ok(id)
    }

    pub fn rename_board_column(&self, column_id: &str, name: &str) -> Result<()> {
        let mut conn = self.conn.lock().expect("db mutex poisoned");
        let device = self.device_id_inner(&conn)?;
        let tx = conn.transaction()?;
        let now = now_ms();
        let n = tx.execute(
            "UPDATE board_columns SET name = ?1, updated_at = ?2
             WHERE id = ?3 AND deleted_at IS NULL",
            params![name, now, column_id],
        )?;
        if n == 0 {
            return Err(DbError::NotFound(format!("board column {column_id}")));
        }
        let payload = serde_json::json!({ "field": "name", "name": name }).to_string();
        let parent = Self::last_op_of(&tx, "board_columns", column_id);
        let op_id = Self::write_op(
            &tx, &device, "board_column", column_id, "update", &payload,
            &parent.into_iter().collect::<Vec<_>>(),
        )?;
        tx.execute(
            "UPDATE board_columns SET last_op_id = ?1 WHERE id = ?2",
            params![op_id, column_id],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Create a task and place it at the end of a column. Returns the
    /// task id (the card's content identity).
    pub fn add_card(&self, board_id: &str, column_id: &str, workspace_id: &str, title: &str) -> Result<String> {
        let mut conn = self.conn.lock().expect("db mutex poisoned");
        let device = self.device_id_inner(&conn)?;
        let tx = conn.transaction()?;
        let now = now_ms();
        // Task (content) — same shape as create_task.
        let task_id = new_uuid(&tx)?;
        tx.execute(
            "INSERT INTO tasks (id, workspace_id, title, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?4)",
            params![task_id, workspace_id, title, now],
        )?;
        let payload = serde_json::json!({
            "workspace_id": workspace_id, "title": title, "status": "todo",
        })
        .to_string();
        let task_op = Self::write_op(&tx, &device, "task", &task_id, "create", &payload, &[])?;
        tx.execute("UPDATE tasks SET last_op_id = ?1 WHERE id = ?2", params![task_op, task_id])?;
        tx.execute(
            "INSERT INTO search_index (entity_type, entity_id, title, body)
             VALUES ('task', ?1, ?2, '')",
            params![task_id, title],
        )?;
        // Placement at the end of the column.
        let count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM board_cards
             WHERE board_id = ?1 AND column_id = ?2 AND deleted_at IS NULL",
            params![board_id, column_id],
            |r| r.get(0),
        )?;
        let card_id = new_uuid(&tx)?;
        tx.execute(
            "INSERT INTO board_cards (id, board_id, column_id, task_id, sort_key, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
            params![card_id, board_id, column_id, task_id, sort_key(count as usize), now],
        )?;
        let payload = serde_json::json!({
            "board_id": board_id, "column_id": column_id, "task_id": task_id,
            "sort_key": sort_key(count as usize),
        })
        .to_string();
        let card_op = Self::write_op(&tx, &device, "board_card", &card_id, "create", &payload, &[])?;
        tx.execute(
            "UPDATE board_cards SET last_op_id = ?1 WHERE id = ?2",
            params![card_op, card_id],
        )?;
        tx.commit()?;
        Ok(task_id)
    }

    /// Move a card to `target_index` within the target column (index into
    /// that column's card order, excluding the moving card). Rewrites the
    /// sort keys of both affected columns in one transaction.
    pub fn move_card(&self, card_id: &str, target_column_id: &str, target_index: usize) -> Result<()> {
        let mut conn = self.conn.lock().expect("db mutex poisoned");
        let device = self.device_id_inner(&conn)?;
        let tx = conn.transaction()?;
        let now = now_ms();
        let (board_id, source_column_id): (String, String) = tx.query_row(
            "SELECT board_id, column_id FROM board_cards WHERE id = ?1 AND deleted_at IS NULL",
            params![card_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let column_cards = |tx: &rusqlite::Connection, column_id: &str| -> Result<Vec<String>> {
            let mut stmt = tx.prepare(
                "SELECT id FROM board_cards
                 WHERE board_id = ?1 AND column_id = ?2 AND deleted_at IS NULL
                 ORDER BY sort_key, created_at",
            )?;
            let rows = stmt.query_map(params![board_id, column_id], |r| r.get::<_, String>(0))?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            Ok(out)
        };
        let mut target: Vec<String> = column_cards(&tx, target_column_id)?
            .into_iter()
            .filter(|id| id != card_id)
            .collect();
        let idx = target_index.min(target.len());
        target.insert(idx, card_id.to_string());
        // Old placement of every affected card, so sync ops are written
        // exactly for the cards whose placement changed — a peer applying
        // those ops reconstructs this arrangement precisely.
        let old_placement = |tx: &rusqlite::Connection, id: &str| -> Result<(String, String)> {
            Ok(tx.query_row(
                "SELECT column_id, sort_key FROM board_cards WHERE id = ?1",
                params![id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?)
        };
        let mut changed: Vec<(String, String, String)> = Vec::new(); // (id, column_id, sort_key)
        for (i, id) in target.iter().enumerate() {
            let new_key = sort_key(i);
            if old_placement(&tx, id)? != (target_column_id.to_string(), new_key.clone()) {
                changed.push((id.clone(), target_column_id.to_string(), new_key));
            }
            tx.execute(
                "UPDATE board_cards SET column_id = ?1, sort_key = ?2, updated_at = ?3 WHERE id = ?4",
                params![target_column_id, sort_key(i), now, id],
            )?;
        }
        if source_column_id != target_column_id {
            let source = column_cards(&tx, &source_column_id)?;
            for (i, id) in source.iter().enumerate() {
                let new_key = sort_key(i);
                if old_placement(&tx, id)? != (source_column_id.clone(), new_key.clone()) {
                    changed.push((id.clone(), source_column_id.clone(), new_key));
                }
                tx.execute(
                    "UPDATE board_cards SET sort_key = ?1, updated_at = ?2 WHERE id = ?3",
                    params![sort_key(i), now, id],
                )?;
            }
        }
        for (id, column_id, key) in &changed {
            let payload = serde_json::json!({
                "field": "placement", "column_id": column_id, "sort_key": key,
            })
            .to_string();
            let parent = Self::last_op_of(&tx, "board_cards", id);
            let op_id = Self::write_op(
                &tx, &device, "board_card", id, "update", &payload,
                &parent.into_iter().collect::<Vec<_>>(),
            )?;
            tx.execute(
                "UPDATE board_cards SET last_op_id = ?1 WHERE id = ?2",
                params![op_id, id],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Delete a column. Its cards are moved to the first remaining
    /// column (never deleted); if no column remains, the cards are
    /// tombstoned with it. The column itself is tombstoned.
    pub fn delete_board_column(&self, column_id: &str) -> Result<()> {
        let mut conn = self.conn.lock().expect("db mutex poisoned");
        let device = self.device_id_inner(&conn)?;
        let tx = conn.transaction()?;
        let now = now_ms();
        let board_id: String = tx.query_row(
            "SELECT board_id FROM board_columns WHERE id = ?1 AND deleted_at IS NULL",
            params![column_id],
            |r| r.get(0),
        )?;
        let target: Option<String> = tx
            .query_row(
                "SELECT id FROM board_columns
                 WHERE board_id = ?1 AND id != ?2 AND deleted_at IS NULL
                 ORDER BY sort_key, created_at LIMIT 1",
                params![board_id, column_id],
                |r| r.get::<_, String>(0),
            )
            .ok();
        if let Some(target) = &target {
            // Append the orphaned cards at the end of the target column.
            let count: i64 = tx.query_row(
                "SELECT COUNT(*) FROM board_cards WHERE column_id = ?1 AND deleted_at IS NULL",
                params![target],
                |r| r.get(0),
            )?;
            let mut stmt = tx.prepare(
                "SELECT id FROM board_cards WHERE column_id = ?1 AND deleted_at IS NULL
                 ORDER BY sort_key, created_at",
            )?;
            let ids: Vec<String> = stmt
                .query_map(params![column_id], |r| r.get::<_, String>(0))?
                .collect::<std::result::Result<_, _>>()?;
            drop(stmt);
            for (i, card_id) in ids.iter().enumerate() {
                let key = sort_key(count as usize + i);
                tx.execute(
                    "UPDATE board_cards SET column_id = ?1, sort_key = ?2, updated_at = ?3 WHERE id = ?4",
                    params![target, key, now, card_id],
                )?;
                // The move is part of the sync stream, so a peer moves
                // the same cards before it applies the column delete.
                let payload = serde_json::json!({
                    "field": "placement", "column_id": target, "sort_key": key,
                })
                .to_string();
                let parent = Self::last_op_of(&tx, "board_cards", card_id);
                let op_id = Self::write_op(
                    &tx, &device, "board_card", card_id, "update", &payload,
                    &parent.into_iter().collect::<Vec<_>>(),
                )?;
                tx.execute(
                    "UPDATE board_cards SET last_op_id = ?1 WHERE id = ?2",
                    params![op_id, card_id],
                )?;
            }
        } else {
            let mut stmt = tx.prepare(
                "SELECT id FROM board_cards WHERE column_id = ?1 AND deleted_at IS NULL",
            )?;
            let ids: Vec<String> = stmt
                .query_map(params![column_id], |r| r.get::<_, String>(0))?
                .collect::<std::result::Result<_, _>>()?;
            drop(stmt);
            for card_id in &ids {
                let parent = Self::last_op_of(&tx, "board_cards", card_id);
                Self::write_op(
                    &tx, &device, "board_card", card_id, "delete", "{}",
                    &parent.into_iter().collect::<Vec<_>>(),
                )?;
            }
            tx.execute(
                "UPDATE board_cards SET deleted_at = ?1, updated_at = ?1
                 WHERE column_id = ?2 AND deleted_at IS NULL",
                params![now, column_id],
            )?;
        }
        tx.execute(
            "UPDATE board_columns SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2",
            params![now, column_id],
        )?;
        let parent = Self::last_op_of(&tx, "board_columns", column_id);
        Self::write_op(
            &tx, &device, "board_column", column_id, "delete", "{}",
            &parent.into_iter().collect::<Vec<_>>(),
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Swap a column with its neighbour (-1 = left, +1 = right).
    pub fn move_board_column(&self, column_id: &str, dir: i32) -> Result<()> {
        let mut conn = self.conn.lock().expect("db mutex poisoned");
        let device = self.device_id_inner(&conn)?;
        let tx = conn.transaction()?;
        let now = now_ms();
        let board_id: String = tx.query_row(
            "SELECT board_id FROM board_columns WHERE id = ?1 AND deleted_at IS NULL",
            params![column_id],
            |r| r.get(0),
        )?;
        let mut stmt = tx.prepare(
            "SELECT id, sort_key FROM board_columns
             WHERE board_id = ?1 AND deleted_at IS NULL ORDER BY sort_key, created_at",
        )?;
        let cols: Vec<(String, String)> = stmt
            .query_map(params![board_id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<std::result::Result<_, _>>()?;
        drop(stmt);
        let pos = cols.iter().position(|(id, _)| id == column_id);
        let Some(pos) = pos else {
            return Err(DbError::NotFound(format!("board column {column_id}")));
        };
        let swap = pos as i32 + dir;
        if swap < 0 || swap as usize >= cols.len() {
            return Ok(()); // Already at the edge: no-op.
        }
        let (a_id, a_key) = cols[pos].clone();
        let (b_id, b_key) = cols[swap as usize].clone();
        tx.execute(
            "UPDATE board_columns SET sort_key = ?1, updated_at = ?2 WHERE id = ?3",
            params![b_key, now, a_id],
        )?;
        tx.execute(
            "UPDATE board_columns SET sort_key = ?1, updated_at = ?2 WHERE id = ?3",
            params![a_key, now, b_id],
        )?;
        // Both columns' new keys go into the stream; a peer applying
        // only one side would be left with a duplicate sort key.
        for (id, key) in [(&a_id, &b_key), (&b_id, &a_key)] {
            let payload = serde_json::json!({ "field": "sort_key", "sort_key": key }).to_string();
            let parent = Self::last_op_of(&tx, "board_columns", id);
            let op_id = Self::write_op(
                &tx, &device, "board_column", id, "update", &payload,
                &parent.into_iter().collect::<Vec<_>>(),
            )?;
            tx.execute(
                "UPDATE board_columns SET last_op_id = ?1 WHERE id = ?2",
                params![op_id, id],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Place an existing task on the board (used when a task edited from
    /// the calendar/schedule gets a board column). If the task already
    /// has a live placement it is moved to the end of the target column.
    pub fn place_task_on_board(&self, board_id: &str, task_id: &str, column_id: &str) -> Result<String> {
        let mut conn = self.conn.lock().expect("db mutex poisoned");
        let device = self.device_id_inner(&conn)?;
        let tx = conn.transaction()?;
        let now = now_ms();
        let count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM board_cards
             WHERE board_id = ?1 AND column_id = ?2 AND deleted_at IS NULL",
            params![board_id, column_id],
            |r| r.get(0),
        )?;
        if let Ok(existing) = tx.query_row(
            "SELECT id FROM board_cards
             WHERE board_id = ?1 AND task_id = ?2 AND deleted_at IS NULL",
            params![board_id, task_id],
            |r| r.get::<_, String>(0),
        ) {
            let key = sort_key(count as usize);
            tx.execute(
                "UPDATE board_cards SET column_id = ?1, sort_key = ?2, updated_at = ?3 WHERE id = ?4",
                params![column_id, key, now, existing],
            )?;
            let payload = serde_json::json!({
                "field": "placement", "column_id": column_id, "sort_key": key,
            })
            .to_string();
            let parent = Self::last_op_of(&tx, "board_cards", &existing);
            let op_id = Self::write_op(
                &tx, &device, "board_card", &existing, "update", &payload,
                &parent.into_iter().collect::<Vec<_>>(),
            )?;
            tx.execute(
                "UPDATE board_cards SET last_op_id = ?1 WHERE id = ?2",
                params![op_id, existing],
            )?;
            tx.commit()?;
            return Ok(existing);
        }
        let card_id = new_uuid(&tx)?;
        tx.execute(
            "INSERT INTO board_cards (id, board_id, column_id, task_id, sort_key, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
            params![card_id, board_id, column_id, task_id, sort_key(count as usize), now],
        )?;
        let payload = serde_json::json!({
            "board_id": board_id, "column_id": column_id, "task_id": task_id,
            "sort_key": sort_key(count as usize),
        })
        .to_string();
        let card_op = Self::write_op(&tx, &device, "board_card", &card_id, "create", &payload, &[])?;
        tx.execute(
            "UPDATE board_cards SET last_op_id = ?1 WHERE id = ?2",
            params![card_op, card_id],
        )?;
        tx.commit()?;
        Ok(card_id)
    }

    /// Edit a task's content fields (used by the card detail editor and
    /// valid for any task). Writes one field-level op per changed field,
    /// in a single transaction, and refreshes the search index.
    pub fn update_task_details(
        &self,
        task_id: &str,
        title: &str,
        description: &str,
        priority: &str,
        start_date: Option<&str>,
        due_date: Option<&str>,
    ) -> Result<()> {
        let mut conn = self.conn.lock().expect("db mutex poisoned");
        let device = self.device_id_inner(&conn)?;
        let tx = conn.transaction()?;
        let (old_title, old_desc, old_priority, old_start, old_due): (
            String,
            String,
            String,
            Option<String>,
            Option<String>,
        ) = tx.query_row(
            "SELECT title, description, priority, start_date, due_date FROM tasks
             WHERE id = ?1 AND deleted_at IS NULL",
            params![task_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )?;
        let now = now_ms();
        tx.execute(
            "UPDATE tasks SET title = ?1, description = ?2, priority = ?3, start_date = ?4,
                    due_date = ?5, updated_at = ?6, version = version + 1
             WHERE id = ?7",
            params![title, description, priority, start_date, due_date, now, task_id],
        )?;
        let mut parent = Self::last_op_of(&tx, "tasks", task_id);
        let mut field_op = |tx: &rusqlite::Connection,
                            parent: &mut Option<String>,
                            payload: serde_json::Value|
         -> Result<()> {
            let op_id = Self::write_op(
                tx,
                &device,
                "task",
                task_id,
                "update",
                &payload.to_string(),
                &parent.clone().into_iter().collect::<Vec<_>>(),
            )?;
            *parent = Some(op_id);
            Ok(())
        };
        if title != old_title {
            field_op(&tx, &mut parent, serde_json::json!({ "field": "title", "title": title }))?;
        }
        if description != old_desc {
            field_op(&tx, &mut parent, serde_json::json!({ "field": "description", "description": description }))?;
        }
        if priority != old_priority {
            field_op(&tx, &mut parent, serde_json::json!({ "field": "priority", "priority": priority }))?;
        }
        if start_date != old_start.as_deref() {
            field_op(&tx, &mut parent, serde_json::json!({ "field": "start_date", "start_date": start_date }))?;
        }
        if due_date != old_due.as_deref() {
            field_op(&tx, &mut parent, serde_json::json!({ "field": "due_date", "due_date": due_date }))?;
        }
        if let Some(op_id) = &parent {
            tx.execute("UPDATE tasks SET last_op_id = ?1 WHERE id = ?2", params![op_id, task_id])?;
        }
        tx.execute(
            "DELETE FROM search_index WHERE entity_type = 'task' AND entity_id = ?1",
            params![task_id],
        )?;
        tx.execute(
            "INSERT INTO search_index (entity_type, entity_id, title, body)
             VALUES ('task', ?1, ?2, ?3)",
            params![task_id, title, description],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Tombstone a task and any board placements of it.
    pub fn delete_task(&self, task_id: &str) -> Result<()> {
        let mut conn = self.conn.lock().expect("db mutex poisoned");
        let device = self.device_id_inner(&conn)?;
        let tx = conn.transaction()?;
        let now = now_ms();
        let n = tx.execute(
            "UPDATE tasks SET deleted_at = ?1, updated_at = ?1, version = version + 1
             WHERE id = ?2 AND deleted_at IS NULL",
            params![now, task_id],
        )?;
        if n == 0 {
            return Err(DbError::NotFound(format!("task {task_id}")));
        }
        let parent = Self::last_op_of(&tx, "tasks", task_id);
        Self::write_op(
            &tx,
            &device,
            "task",
            task_id,
            "delete",
            "{}",
            &parent.into_iter().collect::<Vec<_>>(),
        )?;
        tx.execute(
            "UPDATE board_cards SET deleted_at = ?1, updated_at = ?1
             WHERE task_id = ?2 AND deleted_at IS NULL",
            params![now, task_id],
        )?;
        tx.execute(
            "DELETE FROM search_index WHERE entity_type = 'task' AND entity_id = ?1",
            params![task_id],
        )?;
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (Db, String) {
        let db = Db::open_in_memory().expect("open in-memory db");
        let ws = db.get_or_create_default_workspace("Personal").expect("workspace");
        (db, ws)
    }

    #[test]
    fn board_seeds_default_columns_once() {
        let (db, ws) = setup();
        let board = db.get_or_create_board(&ws).unwrap();
        let again = db.get_or_create_board(&ws).unwrap();
        assert_eq!(board, again);
        let cols = db.list_board_columns(&board).unwrap();
        let names: Vec<&str> = cols.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["Backlog", "To Do", "In Progress", "In Review", "Done"]);
    }

    #[test]
    fn card_lifecycle_notes_move_and_delete() {
        let (db, ws) = setup();
        let board = db.get_or_create_board(&ws).unwrap();
        let cols = db.list_board_columns(&board).unwrap();
        let task = db.add_card(&board, &cols[1].id, &ws, "Write launch notes").unwrap();
        db.add_card(&board, &cols[1].id, &ws, "Second card").unwrap();

        // Notes + fields round-trip through the task.
        db.update_task_details(&task, "Write launch notes", "Draft the announcement.", "high", None, Some("2026-12-01"))
            .unwrap();
        let cards = db.list_board_cards(&board).unwrap();
        assert_eq!(cards.len(), 2);
        let first = cards.iter().find(|c| c.task_id == task).unwrap();
        assert_eq!(first.description, "Draft the announcement.");
        assert_eq!(first.priority, "high");
        assert_eq!(first.due_date.as_deref(), Some("2026-12-01"));
        // The Tasks list sees the same task with its notes.
        let tasks = db.list_tasks(&ws).unwrap();
        assert!(tasks.iter().any(|t| t.id == task && t.description == "Draft the announcement."));

        // Move to Done (index 0), then delete: gone from board and tasks.
        db.move_card(&first.card_id, &cols[4].id, 0).unwrap();
        let cards = db.list_board_cards(&board).unwrap();
        let moved = cards.iter().find(|c| c.task_id == task).unwrap();
        assert_eq!(moved.column_id, cols[4].id);
        db.delete_task(&task).unwrap();
        assert_eq!(db.list_board_cards(&board).unwrap().len(), 1);
        assert!(db.list_tasks(&ws).unwrap().iter().all(|t| t.id != task));
    }

    #[test]
    fn column_delete_reorder_and_place() {
        let (db, ws) = setup();
        let board = db.get_or_create_board(&ws).unwrap();
        let cols = db.list_board_columns(&board).unwrap();
        let task = db.add_card(&board, &cols[1].id, &ws, "Orphan-to-be").unwrap();

        // Reorder: swap "To Do" right → order becomes Backlog, In Progress, To Do, ...
        db.move_board_column(&cols[1].id, 1).unwrap();
        let names: Vec<String> = db
            .list_board_columns(&board)
            .unwrap()
            .iter()
            .map(|c| c.name.clone())
            .collect();
        assert_eq!(names[1], "In Progress");
        assert_eq!(names[2], "To Do");

        // Delete "To Do": its card lands in the first remaining column.
        db.delete_board_column(&cols[1].id).unwrap();
        let cards = db.list_board_cards(&board).unwrap();
        assert_eq!(cards.len(), 1);
        let first_col = db.list_board_columns(&board).unwrap()[0].clone();
        assert_eq!(cards[0].column_id, first_col.id);

        // Place a plain task (created outside the board) onto the board.
        let plain = db.create_task(&ws, "From the calendar").unwrap();
        db.place_task_on_board(&board, &plain, &first_col.id).unwrap();
        let cards = db.list_board_cards(&board).unwrap();
        assert!(cards.iter().any(|c| c.task_id == plain));
        let _ = task;
    }

    #[test]
    fn move_within_column_reorders() {
        let (db, ws) = setup();
        let board = db.get_or_create_board(&ws).unwrap();
        let cols = db.list_board_columns(&board).unwrap();
        let a = db.add_card(&board, &cols[0].id, &ws, "A").unwrap();
        let b = db.add_card(&board, &cols[0].id, &ws, "B").unwrap();
        let cards = db.list_board_cards(&board).unwrap();
        let b_card = cards.iter().find(|c| c.task_id == b).unwrap().card_id.clone();
        db.move_card(&b_card, &cols[0].id, 0).unwrap();
        let cards = db.list_board_cards(&board).unwrap();
        let order: Vec<&str> = cards.iter().map(|c| c.title.as_str()).collect();
        assert_eq!(order, ["B", "A"]);
        let _ = a;
    }
}
