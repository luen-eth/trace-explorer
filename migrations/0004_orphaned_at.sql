-- 0004: timestamp the moment a block was orphaned (roadmap #11).
--
-- The orphan retention policy is age-based, and age needs a birth mark:
-- a block orphaned a minute ago may still come back (a snapshot revert can
-- re-canonicalise it), while one orphaned long ago is history. Without this
-- column there is no honest way to tell the two apart, so the cleanup job
-- never deletes rows whose age it cannot prove.
--
-- Rows orphaned before this migration have no timestamp and are never
-- deleted automatically; that is recorded in docs/architecture.md rather
-- than papered over by guessing an age.

ALTER TABLE blocks ADD COLUMN orphaned_at timestamptz;
