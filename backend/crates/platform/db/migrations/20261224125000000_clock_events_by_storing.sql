-- no-transaction
-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
-- The clock events of a day that were stored after its close, over years of closed months: the month grid, a person's
-- month and the answer to each clock event ask for them, and there are none on almost every day.
-- Built beside the table's writers: a million events take seconds, and people clock in meanwhile.
CREATE INDEX CONCURRENTLY employee_attendance_records_stored_idx
    ON public.employee_attendance_records (org_id, work_date, created_at);
