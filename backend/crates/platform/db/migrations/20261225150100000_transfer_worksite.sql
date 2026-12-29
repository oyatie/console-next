-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand — A transfer may name the recorded place of work; the row keeps the place before and after it.
-- Rollback: leave the nullable columns; an older binary neither reads nor writes them.
SET LOCAL lock_timeout = '2s';

ALTER TABLE employee_lifecycle_events ADD COLUMN from_worksite_name TEXT NULL;
ALTER TABLE employee_lifecycle_events ADD COLUMN from_worksite_address TEXT NULL;
ALTER TABLE employee_lifecycle_events ADD COLUMN to_worksite_name TEXT
    CHECK (to_worksite_name IS NULL OR (event_type = 'TRANSFER'));
ALTER TABLE employee_lifecycle_events ADD COLUMN to_worksite_address TEXT
    CHECK (to_worksite_address IS NULL OR (COALESCE(to_worksite_name, '') <> ''));

-- The runner records the place a scheduled transfer actually met.
GRANT UPDATE (from_worksite_name, from_worksite_address) ON employee_lifecycle_events TO console_rt;

COMMENT ON COLUMN employee_lifecycle_events.from_worksite_name IS 'pd:personal — recorded place of work before a TRANSFER that names one (restored by a rescission); identifies when combined, Personal Information Protection Act art. 2 no. 1 (b)';
COMMENT ON COLUMN employee_lifecycle_events.from_worksite_address IS 'pd:personal — address of the recorded place of work before that TRANSFER; identifies when combined, Personal Information Protection Act art. 2 no. 1 (b)';
COMMENT ON COLUMN employee_lifecycle_events.to_worksite_name IS 'pd:personal — recorded place of work after a TRANSFER; NULL = the transfer left it as it was; identifies when combined, Personal Information Protection Act art. 2 no. 1 (b)';
COMMENT ON COLUMN employee_lifecycle_events.to_worksite_address IS 'pd:personal — address of the recorded place of work after that TRANSFER; identifies when combined, Personal Information Protection Act art. 2 no. 1 (b)';
