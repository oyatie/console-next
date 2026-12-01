-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand — Preserve the latest manager reason on the inspection schedule alongside its audit history.
SET LOCAL lock_timeout = '2s';

ALTER TABLE regular_inspection_schedules ADD COLUMN last_change_reason text;
COMMENT ON COLUMN regular_inspection_schedules.last_change_reason IS 'pd:personal — manager reason for changing the schedule';
