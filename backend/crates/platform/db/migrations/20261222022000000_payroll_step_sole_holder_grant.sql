-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
-- A payroll approval step decided under a sole-holder exception records the exception in the
-- same write as the decision; the runtime role's column grant on the steps gains that column.
SET LOCAL lock_timeout = '2s';

GRANT UPDATE (sole_holder_exception_id) ON payroll_run_approval_steps TO console_rt;
