-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
SET LOCAL lock_timeout = '2s';

-- The clock events of a day that were stored after its close, over years of closed months: the month grid, a person's
-- month and the answer to each clock event ask for them, and there are none on almost every day.
CREATE INDEX employee_attendance_records_stored_idx ON public.employee_attendance_records (org_id, work_date, created_at);
