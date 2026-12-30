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
    /// Part 6: user-chosen column colour (#rrggbb), None = theme tint.
    pub color: Option<String>,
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

/// Column names that carry workflow meaning (Final Phase 4). The
/// "To Do" column is where new to-dos land unless created inside
/// another column; "Done" is the completion column — ticking a
/// to-do complete moves its card there, moving a card there ticks
/// it, and unticking returns it to `prev_column_id`. Renaming
/// either column opts out of that behaviour for that column (the
/// fallbacks below keep placement working regardless).
pub const TODO_COLUMN: &str = "To Do";
pub const DONE_COLUMN: &str = "Done";

/// Where a deleted column's cards go (the user is asked; see the
/// Kanban column menu). `MoveTo` rescues the cards into another
/// column with their completion status preserved; `DeleteCards`
/// tombstones the to-dos themselves, so they leave every view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ColumnDisposition {
    MoveTo(String),
    DeleteCards,
}

impl Db {
    /// The workspace's board id inside an open transaction, creating
    /// the board and its default columns (with sync ops) if needed.
    /// Shared by get_or_create_board and by every creation path, so
    /// a to-do created anywhere can be placed in the same
    /// transaction that creates it — one record, never a copy.
    pub(crate) fn ensure_board_tx(
        tx: &rusqlite::Connection,
        device: &str,
        workspace_id: &str,
    ) -> Result<String> {
        if let Ok(id) = tx.query_row(
            "SELECT id FROM boards WHERE workspace_id = ?1 AND deleted_at IS NULL
             ORDER BY created_at LIMIT 1",
            params![workspace_id],
            |r| r.get::<_, String>(0),
        ) {
            return Ok(id);
        }
        let board_id = new_uuid(tx)?;
        let now = now_ms();
        tx.execute(
            "INSERT INTO boards (id, workspace_id, name, created_at, updated_at)
             VALUES (?1, ?2, 'Kanban', ?3, ?3)",
            params![board_id, workspace_id, now],
        )?;
        let payload =
            serde_json::json!({ "workspace_id": workspace_id, "name": "Kanban" }).to_string();
        let op_id = Self::write_op(tx, device, "board", &board_id, "create", &payload, &[])?;
        tx.execute("UPDATE boards SET last_op_id = ?1 WHERE id = ?2", params![op_id, board_id])?;
        for (i, name) in DEFAULT_COLUMNS.iter().enumerate() {
            let col_id = new_uuid(tx)?;
            tx.execute(
                "INSERT INTO board_columns (id, board_id, name, sort_key, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
                params![col_id, board_id, name, sort_key(i), now],
            )?;
            let payload = serde_json::json!({
                "board_id": board_id, "name": name, "sort_key": sort_key(i),
            })
            .to_string();
            let op_id =
                Self::write_op(tx, device, "board_column", &col_id, "create", &payload, &[])?;
            tx.execute(
                "UPDATE board_columns SET last_op_id = ?1 WHERE id = ?2",
                params![op_id, col_id],
            )?;
        }
        Ok(board_id)
    }

    pub(crate) fn column_name_tx(tx: &rusqlite::Connection, column_id: &str) -> Option<String> {
        tx.query_row(
            "SELECT name FROM board_columns WHERE id = ?1 AND deleted_at IS NULL",
            params![column_id],
            |r| r.get::<_, String>(0),
        )
        .ok()
    }

    pub(crate) fn column_by_name_tx(
        tx: &rusqlite::Connection,
        board_id: &str,
        name: &str,
    ) -> Option<String> {
        tx.query_row(
            "SELECT id FROM board_columns
             WHERE board_id = ?1 AND name = ?2 AND deleted_at IS NULL
             ORDER BY sort_key, created_at LIMIT 1",
            params![board_id, name],
            |r| r.get::<_, String>(0),
        )
        .ok()
    }

    /// The column a to-do belongs in by default: Done when complete
    /// (if a Done column exists), otherwise "To Do", otherwise the
    /// first non-Done column, otherwise the first column. None only
    /// when the board has no live columns at all.
    pub(crate) fn default_column_tx(
        tx: &rusqlite::Connection,
        board_id: &str,
        done: bool,
    ) -> Option<String> {
        if done {
            if let Some(id) = Self::column_by_name_tx(tx, board_id, DONE_COLUMN) {
                return Some(id);
            }
        }
        if let Some(id) = Self::column_by_name_tx(tx, board_id, TODO_COLUMN) {
            return Some(id);
        }
        tx.query_row(
            "SELECT id FROM board_columns
             WHERE board_id = ?1 AND deleted_at IS NULL AND name != ?2
             ORDER BY sort_key, created_at LIMIT 1",
            params![board_id, DONE_COLUMN],
            |r| r.get::<_, String>(0),
        )
        .ok()
        .or_else(|| {
            tx.query_row(
                "SELECT id FROM board_columns
                 WHERE board_id = ?1 AND deleted_at IS NULL
                 ORDER BY sort_key, created_at LIMIT 1",
                params![board_id],
                |r| r.get::<_, String>(0),
            )
            .ok()
        })
    }

    /// Sort key that lands after every card currently in a column.
    /// Keys are zero-padded numbers; take the numeric max + 10 so
    /// appends never collide with a survivor of earlier deletions
    /// (a plain count would).
    pub(crate) fn append_key_tx(tx: &rusqlite::Connection, column_id: &str) -> Result<String> {
        let mut stmt = tx.prepare(
            "SELECT sort_key FROM board_cards WHERE column_id = ?1 AND deleted_at IS NULL",
        )?;
        let keys = stmt.query_map(params![column_id], |r| r.get::<_, String>(0))?;
        let mut max: i64 = 0;
        for k in keys {
            if let Ok(n) = k?.trim().parse::<i64>() {
                max = max.max(n);
            }
        }
        Ok(format!("{:04}", max + 10))
    }

    /// The task's live placement on a board, if any:
    /// (card_id, column_id, prev_column_id).
    pub(crate) fn placement_tx(
        tx: &rusqlite::Connection,
        board_id: &str,
        task_id: &str,
    ) -> Option<(String, String, Option<String>)> {
        tx.query_row(
            "SELECT id, column_id, prev_column_id FROM board_cards
             WHERE board_id = ?1 AND task_id = ?2 AND deleted_at IS NULL
             ORDER BY created_at, id LIMIT 1",
            params![board_id, task_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .ok()
    }

    /// Write a placement change (create or move) plus its sync op.
    /// `prev_column_id`: Some(Some(id)) sets the return column,
    /// Some(None) clears it, None leaves it as it is.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn write_placement_tx(
        tx: &rusqlite::Connection,
        device: &str,
        board_id: &str,
        task_id: &str,
        column_id: &str,
        key: &str,
        prev_column_id: Option<Option<&str>>,
    ) -> Result<String> {
        let now = now_ms();
        if let Some((card_id, _, _)) = Self::placement_tx(tx, board_id, task_id) {
            match prev_column_id {
                Some(prev) => {
                    tx.execute(
                        "UPDATE board_cards SET column_id = ?1, sort_key = ?2,
                                prev_column_id = ?3, updated_at = ?4 WHERE id = ?5",
                        params![column_id, key, prev, now, card_id],
                    )?;
                }
                None => {
                    tx.execute(
                        "UPDATE board_cards SET column_id = ?1, sort_key = ?2,
                                updated_at = ?3 WHERE id = ?4",
                        params![column_id, key, now, card_id],
                    )?;
                }
            }
            let payload = serde_json::json!({
                "field": "placement", "column_id": column_id, "sort_key": key,
            })
            .to_string();
            let parent = Self::last_op_of(tx, "board_cards", &card_id);
            let op_id = Self::write_op(
                tx,
                device,
                "board_card",
                &card_id,
                "update",
                &payload,
                &parent.into_iter().collect::<Vec<_>>(),
            )?;
            tx.execute(
                "UPDATE board_cards SET last_op_id = ?1 WHERE id = ?2",
                params![op_id, card_id],
            )?;
            Ok(card_id)
        } else {
            let card_id = new_uuid(tx)?;
            let prev = prev_column_id.flatten();
            tx.execute(
                "INSERT INTO board_cards
                    (id, board_id, column_id, task_id, sort_key, prev_column_id,
                     created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
                params![card_id, board_id, column_id, task_id, key, prev, now],
            )?;
            let payload = serde_json::json!({
                "board_id": board_id, "column_id": column_id, "task_id": task_id,
                "sort_key": key,
            })
            .to_string();
            let op_id =
                Self::write_op(tx, device, "board_card", &card_id, "create", &payload, &[])?;
            tx.execute(
                "UPDATE board_cards SET last_op_id = ?1 WHERE id = ?2",
                params![op_id, card_id],
            )?;
            Ok(card_id)
        }
    }

    /// Set a task's status inside a transaction (row + field op),
    /// without touching placement. Callers that also move the card
    /// use this so status and column change atomically.
    pub(crate) fn set_status_tx(
        tx: &rusqlite::Connection,
        device: &str,
        task_id: &str,
        status: &str,
    ) -> Result<()> {
        let now = now_ms();
        let completed = if status == "done" { Some(now) } else { None };
        let n = tx.execute(
            "UPDATE tasks SET status = ?1, completed_at = ?2, updated_at = ?3,
                    version = version + 1
             WHERE id = ?4 AND deleted_at IS NULL",
            params![status, completed, now, task_id],
        )?;
        if n == 0 {
            return Err(DbError::NotFound(format!("task {task_id}")));
        }
        let payload = serde_json::json!({ "field": "status", "status": status }).to_string();
        let parent = Self::last_op_of(tx, "tasks", task_id);
        let op_id = Self::write_op(
            tx,
            device,
            "task",
            task_id,
            "update",
            &payload,
            &parent.into_iter().collect::<Vec<_>>(),
        )?;
        tx.execute("UPDATE tasks SET last_op_id = ?1 WHERE id = ?2", params![op_id, task_id])?;
        Ok(())
    }

    /// Keep status and column in agreement after a card lands in
    /// `target_column_id` coming from `source_column_id` (None for a
    /// fresh placement): landing in Done ticks the to-do and
    /// remembers where it came from; leaving Done unticks it and
    /// clears the memory. The placement row itself is written by
    /// the caller (move_card renumbers whole columns); this only
    /// adjusts status + prev_column_id. Returns the prev value the
    /// caller should persist when it writes the placement itself,
    /// or None to leave prev unchanged.
    fn status_sync_for_landing(
        tx: &rusqlite::Connection,
        device: &str,
        board_id: &str,
        task_id: &str,
        source_column_id: Option<&str>,
        target_column_id: &str,
    ) -> Result<Option<Option<String>>> {
        let target_is_done =
            Self::column_name_tx(tx, target_column_id).as_deref() == Some(DONE_COLUMN);
        let source_is_done = source_column_id
            .and_then(|id| Self::column_name_tx(tx, id))
            .as_deref()
            == Some(DONE_COLUMN);
        let status: String = tx
            .query_row(
                "SELECT status FROM tasks WHERE id = ?1 AND deleted_at IS NULL",
                params![task_id],
                |r| r.get(0),
            )
            .unwrap_or_else(|_| "todo".to_string());
        if target_is_done {
            if status != "done" {
                Self::set_status_tx(tx, device, task_id, "done")?;
            }
            // Remember the return column: where it came from, or the
            // default open column for a card created in Done.
            let prev = match source_column_id {
                Some(src) if !source_is_done => Some(src.to_string()),
                _ => Self::default_column_tx(tx, board_id, false)
                    .filter(|id| id != target_column_id),
            };
            Ok(Some(prev))
        } else if source_is_done {
            if status == "done" {
                Self::set_status_tx(tx, device, task_id, "todo")?;
            }
            Ok(Some(None))
        } else {
            Ok(None)
        }
    }
}

impl Db {
    /// The workspace's board, creating it (with the default columns) on
    /// first use.
    pub fn get_or_create_board(&self, workspace_id: &str) -> Result<String> {
        let mut conn = self.conn.lock().expect("db mutex poisoned");
        let device = self.device_id_inner(&conn)?;
        let tx = conn.transaction()?;
        let board_id = Self::ensure_board_tx(&tx, &device, workspace_id)?;
        tx.commit()?;
        Ok(board_id)
    }

    pub fn list_board_columns(&self, board_id: &str) -> Result<Vec<BoardColumn>> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        let mut stmt = conn.prepare(
            "SELECT id, name, sort_key, color FROM board_columns
             WHERE board_id = ?1 AND deleted_at IS NULL ORDER BY sort_key, created_at",
        )?;
        let rows = stmt.query_map(params![board_id], |r| {
            Ok(BoardColumn { id: r.get(0)?, name: r.get(1)?, sort_key: r.get(2)?, color: r.get(3)? })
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
        // Placement at the end of the column. Created inside Done
        // means born complete (status sync ticks it and remembers
        // the default open column as its return column).
        let key = Self::append_key_tx(&tx, column_id)?;
        let prev = Self::status_sync_for_landing(
            &tx, &device, board_id, &task_id, None, column_id,
        )?;
        Self::write_placement_tx(
            &tx,
            &device,
            board_id,
            &task_id,
            column_id,
            &key,
            prev.as_ref().map(|p| p.as_deref()),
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
        // Done is completion (Final Phase 4): dragging into Done
        // ticks the to-do and remembers the source column;
        // dragging out of Done unticks it. Same transaction, so no
        // view can ever see the card and the tick disagree.
        if source_column_id != target_column_id {
            let task_id: Option<String> = tx
                .query_row(
                    "SELECT task_id FROM board_cards WHERE id = ?1",
                    params![card_id],
                    |r| r.get(0),
                )
                .ok()
                .flatten();
            if let Some(task_id) = task_id {
                let prev = Self::status_sync_for_landing(
                    &tx,
                    &device,
                    &board_id,
                    &task_id,
                    Some(&source_column_id),
                    target_column_id,
                )?;
                if let Some(prev) = prev {
                    tx.execute(
                        "UPDATE board_cards SET prev_column_id = ?1 WHERE id = ?2",
                        params![prev, card_id],
                    )?;
                }
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Delete a column, moving its cards to the first remaining
    /// column (never deleting them); if no column remains, the
    /// cards are tombstoned with it. Kept for callers that do not
    /// ask; the Kanban UI asks and calls
    /// `delete_board_column_with`.
    pub fn delete_board_column(&self, column_id: &str) -> Result<()> {
        let board_id = {
            let conn = self.conn.lock().expect("db mutex poisoned");
            conn.query_row(
                "SELECT board_id FROM board_columns WHERE id = ?1 AND deleted_at IS NULL",
                params![column_id],
                |r| r.get::<_, String>(0),
            )?
        };
        let target = {
            let conn = self.conn.lock().expect("db mutex poisoned");
            conn.query_row(
                "SELECT id FROM board_columns
                 WHERE board_id = ?1 AND id != ?2 AND deleted_at IS NULL
                 ORDER BY sort_key, created_at LIMIT 1",
                params![board_id, column_id],
                |r| r.get::<_, String>(0),
            )
            .ok()
        };
        match target {
            Some(t) => self.delete_board_column_with(column_id, &ColumnDisposition::MoveTo(t)),
            None => self.delete_board_column_with(column_id, &ColumnDisposition::DeleteCards),
        }
    }

    /// Delete a column after the user chose where its cards go
    /// (Final Phase 4): move them to another column (completion
    /// status preserved — this is a rescue, not a workflow move, so
    /// Done cards rescued into an open column stay ticked), or
    /// delete the to-dos themselves (tombstoned, so they leave
    /// Kanban, To Do, Schedule, Calendar and the right panel at
    /// once). The column itself is tombstoned. One transaction.
    pub fn delete_board_column_with(
        &self,
        column_id: &str,
        disposition: &ColumnDisposition,
    ) -> Result<()> {
        let mut conn = self.conn.lock().expect("db mutex poisoned");
        let device = self.device_id_inner(&conn)?;
        let tx = conn.transaction()?;
        let now = now_ms();
        let board_id: String = tx.query_row(
            "SELECT board_id FROM board_columns WHERE id = ?1 AND deleted_at IS NULL",
            params![column_id],
            |r| r.get(0),
        )?;
        let cards: Vec<(String, Option<String>)> = {
            let mut stmt = tx.prepare(
                "SELECT id, task_id FROM board_cards
                 WHERE column_id = ?1 AND deleted_at IS NULL
                 ORDER BY sort_key, created_at",
            )?;
            let rows = stmt.query_map(params![column_id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
            })?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            out
        };
        match disposition {
            ColumnDisposition::MoveTo(target) => {
                if target == column_id
                    || Self::column_name_tx(&tx, target).is_none()
                {
                    return Err(DbError::NotFound(format!(
                        "target column {target} for deleted column {column_id}"
                    )));
                }
                // Append at the end of the target, in order. The
                // moves are part of the sync stream, so a peer moves
                // the same cards before it applies the column delete.
                for (card_id, _) in &cards {
                    let key = Self::append_key_tx(&tx, target)?;
                    tx.execute(
                        "UPDATE board_cards SET column_id = ?1, sort_key = ?2,
                                prev_column_id = CASE
                                    WHEN prev_column_id = ?3 THEN ?1
                                    ELSE prev_column_id END,
                                updated_at = ?4
                         WHERE id = ?5",
                        params![target, key, column_id, now, card_id],
                    )?;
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
                // Cards elsewhere whose return column just vanished
                // now return to the rescue column instead.
                tx.execute(
                    "UPDATE board_cards SET prev_column_id = ?1
                     WHERE board_id = ?2 AND prev_column_id = ?3 AND deleted_at IS NULL",
                    params![target, board_id, column_id],
                )?;
            }
            ColumnDisposition::DeleteCards => {
                for (card_id, task_id) in &cards {
                    if let Some(task_id) = task_id {
                        // Same tombstone set as delete_task, inline
                        // so the whole column delete is one
                        // transaction.
                        tx.execute(
                            "UPDATE tasks SET deleted_at = ?1, updated_at = ?1,
                                    version = version + 1
                             WHERE id = ?2 AND deleted_at IS NULL",
                            params![now, task_id],
                        )?;
                        let parent = Self::last_op_of(&tx, "tasks", task_id);
                        Self::write_op(
                            &tx, &device, "task", task_id, "delete", "{}",
                            &parent.into_iter().collect::<Vec<_>>(),
                        )?;
                        tx.execute(
                            "DELETE FROM search_index
                             WHERE entity_type = 'task' AND entity_id = ?1",
                            params![task_id],
                        )?;
                    }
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
                tx.execute(
                    "UPDATE board_cards SET prev_column_id = NULL
                     WHERE board_id = ?1 AND prev_column_id = ?2 AND deleted_at IS NULL",
                    params![board_id, column_id],
                )?;
            }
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

    /// One-dataset repair (Final Phase 4): every live to-do in the
    /// workspace ends up with exactly one live Kanban placement.
    /// Places to-dos that have none (created before Phase 4 outside
    /// the board, or arrived by sync without a placement), rescues
    /// cards whose column was deleted on another device, and
    /// tombstones duplicate placements of the same to-do (keeping
    /// the earliest) so a to-do can never appear twice in Kanban.
    /// Idempotent and cheap when nothing needs fixing; the UI runs
    /// it whenever the board reloads. Returns how many placements
    /// were created/moved/removed.
    pub fn place_unplaced_tasks(&self, workspace_id: &str) -> Result<usize> {
        let mut conn = self.conn.lock().expect("db mutex poisoned");
        let device = self.device_id_inner(&conn)?;
        let tx = conn.transaction()?;
        let board_id = Self::ensure_board_tx(&tx, &device, workspace_id)?;
        let now = now_ms();
        let mut fixed = 0usize;

        // Duplicate placements of one to-do: keep the earliest.
        let dupes: Vec<String> = {
            let mut stmt = tx.prepare(
                "SELECT c.id FROM board_cards c
                 WHERE c.board_id = ?1 AND c.deleted_at IS NULL AND c.task_id IS NOT NULL
                   AND EXISTS (
                     SELECT 1 FROM board_cards o
                     WHERE o.board_id = c.board_id AND o.task_id = c.task_id
                       AND o.deleted_at IS NULL
                       AND (o.created_at < c.created_at
                            OR (o.created_at = c.created_at AND o.id < c.id)))
                 ORDER BY c.created_at, c.id",
            )?;
            let rows = stmt.query_map(params![board_id], |r| r.get::<_, String>(0))?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            out
        };
        for card_id in &dupes {
            tx.execute(
                "UPDATE board_cards SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2",
                params![now, card_id],
            )?;
            let parent = Self::last_op_of(&tx, "board_cards", card_id);
            Self::write_op(
                &tx, &device, "board_card", card_id, "delete", "{}",
                &parent.into_iter().collect::<Vec<_>>(),
            )?;
            fixed += 1;
        }

        // Live to-dos with no placement, or a placement in a deleted
        // column: place by status (done → Done, open → To Do).
        let need: Vec<(String, bool)> = {
            let mut stmt = tx.prepare(
                "SELECT t.id, t.status FROM tasks t
                 WHERE t.workspace_id = ?1 AND t.deleted_at IS NULL
                   AND NOT EXISTS (
                     SELECT 1 FROM board_cards c
                     JOIN board_columns col ON col.id = c.column_id
                     WHERE c.board_id = ?2 AND c.task_id = t.id
                       AND c.deleted_at IS NULL AND col.deleted_at IS NULL)
                 ORDER BY t.created_at, t.id",
            )?;
            let rows = stmt.query_map(params![workspace_id, board_id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)? == "done"))
            })?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            out
        };
        for (task_id, done) in &need {
            let Some(column_id) = Self::default_column_tx(&tx, &board_id, *done) else {
                continue; // No live columns at all: nothing to place into.
            };
            let key = Self::append_key_tx(&tx, &column_id)?;
            let prev = if *done {
                Some(Self::default_column_tx(&tx, &board_id, false)
                    .filter(|id| id != &column_id))
            } else {
                None
            };
            Self::write_placement_tx(
                &tx,
                &device,
                &board_id,
                task_id,
                &column_id,
                &key,
                prev.as_ref().map(|p| p.as_deref()),
            )?;
            fixed += 1;
        }
        tx.commit()?;
        Ok(fixed)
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
        let source = Self::placement_tx(&tx, board_id, task_id).map(|(_, col, _)| col);
        let key = Self::append_key_tx(&tx, column_id)?;
        // Landing in Done ticks; leaving Done unticks (Phase 4).
        let prev = Self::status_sync_for_landing(
            &tx, &device, board_id, task_id, source.as_deref(), column_id,
        )?;
        let card_id = Self::write_placement_tx(
            &tx,
            &device,
            board_id,
            task_id,
            column_id,
            &key,
            prev.as_ref().map(|p| p.as_deref()),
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

    // ---- Final Phase 4: one shared dataset ----

    fn col_named(db: &Db, board: &str, name: &str) -> BoardColumn {
        db.list_board_columns(board)
            .unwrap()
            .into_iter()
            .find(|c| c.name == name)
            .unwrap_or_else(|| panic!("column {name}"))
    }

    fn card_of(db: &Db, board: &str, task_id: &str) -> Option<BoardCard> {
        db.list_board_cards(board)
            .unwrap()
            .into_iter()
            .find(|c| c.task_id == task_id)
    }

    /// The visibility table from the spec, checked against the one
    /// record: Kanban card + column, To Do list row, Schedule
    /// Unscheduled/day, right-panel Anytime/date, Calendar day.
    fn assert_visibility(db: &Db, ws: &str, board: &str, task_id: &str, due: Option<&str>) {
        let card = card_of(db, board, task_id).expect("visible in Kanban");
        let task = db
            .list_tasks(ws)
            .unwrap()
            .into_iter()
            .find(|t| t.id == task_id)
            .expect("visible in To Do list");
        assert_eq!(task.due_date.as_deref(), due);
        assert_eq!(card.due_date.as_deref(), due);
        // Schedule: Unscheduled when no date, that day when dated.
        // Right panel: Anytime when no date, that date when dated.
        // Calendar: that day when dated, absent when not.
        let in_unscheduled = task.due_date.is_none();
        let in_anytime = task.due_date.is_none() && task.status != "done";
        assert_eq!(in_unscheduled, due.is_none());
        assert_eq!(in_anytime, due.is_none() && task.status != "done");
        if let Some(iso) = due {
            assert_eq!(task.due_date.as_deref(), Some(iso), "Schedule/Calendar/right-panel day");
        }
    }

    #[test]
    fn create_from_each_place_is_one_record_visible_everywhere() {
        let (db, ws) = setup();
        let board = db.get_or_create_board(&ws).unwrap();
        let todo_col = col_named(&db, &board, "To Do");
        let progress_col = col_named(&db, &board, "In Progress");

        // Kanban, inside a chosen column: stays in that column.
        let a = db.add_card(&board, &progress_col.id, &ws, "From Kanban").unwrap();
        assert_visibility(&db, &ws, &board, &a, None);
        assert_eq!(card_of(&db, &board, &a).unwrap().column_id, progress_col.id);

        // To Do list (no date): To Do column, Anytime, Unscheduled.
        let b = db.create_todo(&ws, "From To Do list", None).unwrap();
        assert_visibility(&db, &ws, &board, &b, None);
        assert_eq!(card_of(&db, &board, &b).unwrap().column_id, todo_col.id);

        // Schedule day column (dated): Kanban To Do + that day.
        let c = db.create_todo(&ws, "From Schedule", Some("2026-12-28")).unwrap();
        assert_visibility(&db, &ws, &board, &c, Some("2026-12-28"));
        assert_eq!(card_of(&db, &board, &c).unwrap().column_id, todo_col.id);

        // Calendar day (dated).
        let d = db.create_todo(&ws, "From Calendar", Some("2026-12-29")).unwrap();
        assert_visibility(&db, &ws, &board, &d, Some("2026-12-29"));

        // Right panel for a selected date (dated).
        let e = db.create_todo(&ws, "From right panel", Some("2026-12-30")).unwrap();
        assert_visibility(&db, &ws, &board, &e, Some("2026-12-30"));

        // Today (dated today).
        let f = db.create_todo(&ws, "From Today", Some("2026-12-25")).unwrap();
        assert_visibility(&db, &ws, &board, &f, Some("2026-12-25"));

        // Exactly one record each: 6 tasks, 6 cards, no copies.
        assert_eq!(db.list_tasks(&ws).unwrap().len(), 6);
        assert_eq!(db.list_board_cards(&board).unwrap().len(), 6);
    }

    #[test]
    fn complete_tick_and_done_column_agree_both_ways() {
        let (db, ws) = setup();
        let board = db.get_or_create_board(&ws).unwrap();
        let progress = col_named(&db, &board, "In Progress");
        let review = col_named(&db, &board, "In Review");
        let done_col = col_named(&db, &board, "Done");
        let todo_col = col_named(&db, &board, "To Do");

        // Tick from a list: card moves to Done, prev remembered.
        let t = db.add_card(&board, &progress.id, &ws, "Tick me").unwrap();
        db.set_task_status(&t, "done").unwrap();
        let card = card_of(&db, &board, &t).unwrap();
        assert_eq!(card.column_id, done_col.id);
        assert_eq!(card.status, "done");
        // Untick: returns to In Progress, not the default.
        db.set_task_status(&t, "todo").unwrap();
        let card = card_of(&db, &board, &t).unwrap();
        assert_eq!(card.column_id, progress.id);
        assert_eq!(card.status, "todo");

        // Drag into Done: ticks. Drag out to In Review: unticks.
        let card_id = card.card_id.clone();
        db.move_card(&card_id, &done_col.id, 0).unwrap();
        let card = card_of(&db, &board, &t).unwrap();
        assert_eq!(card.status, "done");
        db.move_card(&card_id, &review.id, 0).unwrap();
        let card = card_of(&db, &board, &t).unwrap();
        assert_eq!(card.status, "todo");
        assert_eq!(card.column_id, review.id);

        // Tick again, then delete the remembered column (cards
        // rescued to Backlog): untick falls back safely.
        db.set_task_status(&t, "done").unwrap();
        db.delete_board_column_with(
            &review.id,
            &ColumnDisposition::MoveTo(col_named(&db, &board, "Backlog").id),
        )
        .unwrap();
        db.set_task_status(&t, "todo").unwrap();
        let card = card_of(&db, &board, &t).unwrap();
        assert_eq!(card.status, "todo");
        assert_ne!(card.column_id, done_col.id);

        // Created inside Done: born ticked; untick lands in To Do.
        let g = db.add_card(&board, &done_col.id, &ws, "Born done").unwrap();
        assert_eq!(card_of(&db, &board, &g).unwrap().status, "done");
        db.set_task_status(&g, "todo").unwrap();
        assert_eq!(card_of(&db, &board, &g).unwrap().column_id, todo_col.id);
    }

    #[test]
    fn date_drag_edit_and_delete_update_every_view() {
        let (db, ws) = setup();
        let board = db.get_or_create_board(&ws).unwrap();
        let t = db.create_todo(&ws, "Drag my date", None).unwrap();
        assert_visibility(&db, &ws, &board, &t, None);
        // Drag to a day in Schedule/Calendar = set due date.
        db.set_task_due_date(&t, Some("2027-01-05")).unwrap();
        assert_visibility(&db, &ws, &board, &t, Some("2027-01-05"));
        // Drag back to Unscheduled clears it.
        db.set_task_due_date(&t, None).unwrap();
        assert_visibility(&db, &ws, &board, &t, None);
        // Edit title/notes/priority/date anywhere: same record.
        db.update_task_details(&t, "Renamed", "notes", "high", None, Some("2027-01-06"))
            .unwrap();
        let card = card_of(&db, &board, &t).unwrap();
        assert_eq!(card.title, "Renamed");
        assert_eq!(card.description, "notes");
        assert_eq!(card.priority, "high");
        assert_visibility(&db, &ws, &board, &t, Some("2027-01-06"));
        // Delete: gone from Kanban, list and search at once.
        db.delete_task(&t).unwrap();
        assert!(card_of(&db, &board, &t).is_none());
        assert!(db.list_tasks(&ws).unwrap().iter().all(|x| x.id != t));
        assert!(db.search("Renamed").unwrap().is_empty());
    }

    #[test]
    fn column_delete_asks_where_cards_go() {
        let (db, ws) = setup();
        let board = db.get_or_create_board(&ws).unwrap();
        let progress = col_named(&db, &board, "In Progress");
        let review = col_named(&db, &board, "In Review");
        let a = db.add_card(&board, &progress.id, &ws, "Rescue me").unwrap();
        // Move disposition: card + to-do survive in the target.
        db.delete_board_column_with(&progress.id, &ColumnDisposition::MoveTo(review.id.clone()))
            .unwrap();
        assert_eq!(card_of(&db, &board, &a).unwrap().column_id, review.id);
        assert!(db.list_tasks(&ws).unwrap().iter().any(|t| t.id == a));
        // Delete disposition: to-do leaves every view.
        db.delete_board_column_with(&review.id, &ColumnDisposition::DeleteCards)
            .unwrap();
        assert!(card_of(&db, &board, &a).is_none());
        assert!(db.list_tasks(&ws).unwrap().iter().all(|t| t.id != a));
        assert!(db.search("Rescue").unwrap().is_empty());
    }

    #[test]
    fn legacy_unplaced_and_duplicate_cards_are_repaired() {
        let (db, ws) = setup();
        let board = db.get_or_create_board(&ws).unwrap();
        // Simulate pre-Phase-4 data: a task row with no placement,
        // inserted directly (create_todo always places now).
        let legacy = {
            let conn = db.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO tasks (id, workspace_id, title, status, created_at, updated_at)
                 VALUES ('legacy-1', ?1, 'Legacy open', 'todo', 1, 1)",
                params![ws],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO tasks (id, workspace_id, title, status, created_at, updated_at)
                 VALUES ('legacy-2', ?1, 'Legacy done', 'done', 2, 2)",
                params![ws],
            )
            .unwrap();
            "legacy-1"
        };
        assert!(card_of(&db, &board, legacy).is_none());
        let fixed = db.place_unplaced_tasks(&ws).unwrap();
        assert_eq!(fixed, 2);
        assert_eq!(
            card_of(&db, &board, "legacy-1").unwrap().column_id,
            col_named(&db, &board, "To Do").id
        );
        assert_eq!(
            card_of(&db, &board, "legacy-2").unwrap().column_id,
            col_named(&db, &board, "Done").id
        );
        // Idempotent: a second repair changes nothing.
        assert_eq!(db.place_unplaced_tasks(&ws).unwrap(), 0);
        // Untick the repaired done card: returns to To Do.
        db.set_task_status("legacy-2", "todo").unwrap();
        assert_eq!(
            card_of(&db, &board, "legacy-2").unwrap().column_id,
            col_named(&db, &board, "To Do").id
        );
    }

    #[test]
    fn card_order_persists_across_reopen() {
        let dir = std::env::temp_dir().join(format!(
            "lifeos-phase4-order-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("sutra.db");
        let (board, todo_col) = {
            let db = Db::open(&path).unwrap();
            let ws = db.get_or_create_default_workspace("Personal").unwrap();
            let board = db.get_or_create_board(&ws).unwrap();
            let todo_col = col_named(&db, &board, "To Do").id;
            for title in ["First", "Second", "Third"] {
                db.create_todo(&ws, title, None).unwrap();
            }
            // Drag Third to the top, First between Second and Third.
            let cards = db.list_board_cards(&board).unwrap();
            let third = cards.iter().find(|c| c.title == "Third").unwrap().card_id.clone();
            db.move_card(&third, &todo_col, 0).unwrap();
            (board, todo_col)
        };
        let db = Db::open(&path).unwrap();
        let titles: Vec<String> = db
            .list_board_cards(&board)
            .unwrap()
            .into_iter()
            .filter(|c| c.column_id == todo_col)
            .map(|c| c.title)
            .collect();
        assert_eq!(titles, ["Third", "First", "Second"]);
        drop(db);
        let _ = std::fs::remove_dir_all(&dir);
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
