-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
SET LOCAL lock_timeout = '2s';

-- Every exit of one person, closed ones too: whether an earlier employment's first day was ever recorded is asked
-- for each enrolment step, and the only index by person holds open cases.
CREATE INDEX employee_exit_cases_person_idx ON public.employee_exit_cases (org_id, employee_id);
