-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
-- The break a save adds to clock times entered with no break on a day with no work schedule.
-- The clock times are stored as entered. A read takes the break out of the middle of the
-- longest span while the day has no schedule, and drops it once a schedule is assigned to the
-- day, whose breaks then apply.
-- No row stores carved times beside a break: this shape is the only one ever written.
-- Rollback: the column stays. A binary from before this release ignores it and counts the
-- clock times whole, as it did before this release.
SET LOCAL lock_timeout = '2s';

-- Every existing row is NULL, so the check holds without rewriting the table.
ALTER TABLE attendance_entries ADD COLUMN break_minutes SMALLINT
    CHECK (break_minutes IS NULL OR (break_minutes BETWEEN 1 AND 1440 AND kind = 'TIMES'));

COMMENT ON COLUMN attendance_entries.break_minutes IS 'pd:personal — break minutes a save added to clock times on a day with no work schedule; applies only while the day has none';
