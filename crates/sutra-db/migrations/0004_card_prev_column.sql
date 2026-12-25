-- Final Phase 4 (one shared dataset): remember which column a card
-- came from when it was ticked complete / moved into Done, so
-- unticking returns it to that column instead of a default.
-- Safe, additive migration: one nullable column, no data moves.
-- Db::open takes a verified VACUUM INTO backup beside the database
-- before applying this (see migrate_with_backup in lib.rs).
ALTER TABLE board_cards ADD COLUMN prev_column_id TEXT;
