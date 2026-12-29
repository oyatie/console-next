-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
SET LOCAL lock_timeout = '2s';

-- The questions of one person over the months: what they answered before is looked up for each person of a run, and
-- both other indexes start with the run, so all of the company's questions were read again for each.
CREATE INDEX payroll_run_exceptions_employee_idx ON public.payroll_run_exceptions (org_id, employee_id);
