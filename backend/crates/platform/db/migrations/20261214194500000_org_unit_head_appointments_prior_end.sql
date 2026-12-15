-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
SET LOCAL lock_timeout = '2s';

-- The end a PRIMARY head had in its own right when a successor cut it short: open-ended (null)
-- or a date. Withdrawing that successor before it starts gives the head this end back.
ALTER TABLE org_unit_head_appointments ADD COLUMN prior_valid_to date;
GRANT UPDATE (prior_valid_to) ON org_unit_head_appointments TO console_rt;
COMMENT ON COLUMN org_unit_head_appointments.prior_valid_to IS 'pd:none — inclusive KST calendar end date the appointment had in its own right before a successor cut it short; NULL when open-ended or not cut';
