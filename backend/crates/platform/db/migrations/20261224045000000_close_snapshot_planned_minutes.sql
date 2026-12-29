-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
SET LOCAL lock_timeout = '2s';

-- A shift planned on a public holiday is no contractual work, so scheduled_minutes holds 0 for it.
ALTER TABLE attendance_close_snapshot_days ADD COLUMN planned_minutes INTEGER NULL CHECK (planned_minutes IS NULL OR (planned_minutes >= 0));
COMMENT ON COLUMN attendance_close_snapshot_days.planned_minutes IS 'pd:personal — minutes of the shift planned for the day, on a holiday too; none where an earlier release froze the day';

-- What an earlier release did not freeze is filled in once. Nothing else frozen can change.
GRANT UPDATE (planned_minutes) ON TABLE attendance_close_snapshot_days TO console_rt;
