-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand — Approved overtime keeps exact minutes beside the rounded decimal hours.
SET LOCAL lock_timeout = '2s';

-- ot_hours is NUMERIC(5,2), so 80 minutes is stored as 1.33. The writer now
-- stores the minutes it was given here and still fills ot_hours for readers of
-- the previous release; readers use the minutes and fall back to the hours for
-- rows written before this column.
ALTER TABLE attendance_exception_resolutions
    ADD COLUMN ot_minutes INTEGER CHECK (ot_minutes IS NULL OR (ot_minutes > 0));

COMMENT ON COLUMN attendance_exception_resolutions.ot_minutes IS
    'pd:personal — approved overtime in exact minutes';
