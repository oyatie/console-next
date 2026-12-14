-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
-- A break entered with clock times, or added on save to clock times on a day with no work
-- schedule, in place of the schedule's breaks. The break is also the gap left between the
-- stored segments, in the middle of the longest span.
-- Rollback: the column stays. A binary from before this release ignores it, so it takes the
-- schedule's breaks off as well; a day saved with no schedule keeps its gap and still counts
-- only the time worked.
SET LOCAL lock_timeout = '2s';

ALTER TABLE attendance_entries ADD COLUMN break_minutes SMALLINT;
ALTER TABLE attendance_entries ADD CONSTRAINT attendance_entries_break_minutes_check
    CHECK (break_minutes IS NULL OR (break_minutes BETWEEN 1 AND 1440 AND kind = 'TIMES')) NOT VALID;
ALTER TABLE attendance_entries VALIDATE CONSTRAINT attendance_entries_break_minutes_check;

COMMENT ON COLUMN attendance_entries.break_minutes IS 'pd:personal — break minutes entered with clock times or added on save, in place of the schedule''s breaks';
