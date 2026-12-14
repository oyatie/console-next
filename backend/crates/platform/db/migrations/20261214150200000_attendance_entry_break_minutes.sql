-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
-- The break a save adds to clock times entered with no break on a day with no work schedule,
-- in place of the schedule's breaks. The break is also the gap left between the stored
-- segments, in the middle of the longest span.
-- Rollback: the column stays. A binary from before this release ignores it, so it takes the
-- schedule's breaks off as well; a day saved with no schedule keeps its gap and still counts
-- only the time worked.
SET LOCAL lock_timeout = '2s';

-- Every existing row is NULL, so the check holds without rewriting the table.
ALTER TABLE attendance_entries ADD COLUMN break_minutes SMALLINT
    CHECK (break_minutes IS NULL OR (break_minutes BETWEEN 1 AND 1440 AND kind = 'TIMES'));

COMMENT ON COLUMN attendance_entries.break_minutes IS 'pd:personal — break minutes a save added to clock times on a day with no work schedule, in place of the schedule''s breaks';
