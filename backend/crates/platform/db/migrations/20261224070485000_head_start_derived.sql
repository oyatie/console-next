-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
-- During setup a head entered without a date starts on a day the server works out, and entering another corrects that
-- entry. A head recorded with their own date is history and stays: the next one follows them. This column tells the two
-- apart; every row so far, and every row the previous release writes, counts as one with its own date.
-- Rollback: drop the column.
SET LOCAL lock_timeout = '2s';

ALTER TABLE org_unit_head_appointments ADD COLUMN start_derived boolean NOT NULL DEFAULT false;
COMMENT ON COLUMN org_unit_head_appointments.start_derived IS 'pd:none — true when valid_from was worked out during setup because no date was entered';
