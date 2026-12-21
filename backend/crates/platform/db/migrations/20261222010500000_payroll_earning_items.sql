-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand — Freeze the employee-facing earnings on the calculated revision.
-- Rollback: leave the nullable column for older writers and readers to ignore.
SET LOCAL lock_timeout = '2s';

ALTER TABLE payroll_line_calculations ADD COLUMN earning_items JSONB;
COMMENT ON COLUMN payroll_line_calculations.earning_items IS
    'pd:personal -- employee earning codes and exact whole won by item or rounded subtotal';
GRANT INSERT (earning_items) ON public.payroll_line_calculations TO console_rt;
