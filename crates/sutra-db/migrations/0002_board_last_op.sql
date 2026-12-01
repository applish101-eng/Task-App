-- Board entities join the sync model: like pages/tasks/events they get a
-- last_op_id so the sync engine can compute fast-forward vs concurrent
-- relations for board, board_column and board_card ops.
-- Safe, additive migration: one nullable column per table, no data moves.
ALTER TABLE boards ADD COLUMN last_op_id TEXT;
ALTER TABLE board_columns ADD COLUMN last_op_id TEXT;
ALTER TABLE board_cards ADD COLUMN last_op_id TEXT;
