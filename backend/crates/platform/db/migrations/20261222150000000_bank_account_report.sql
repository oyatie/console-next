-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
SET LOCAL lock_timeout = '2s';

-- An employee's report of a salary account change they did not make stands until the account is
-- written again or the employee confirms it: until then no transfer file pays the account.
ALTER TABLE employee_bank_accounts ADD COLUMN reported_at TIMESTAMPTZ NULL;
GRANT UPDATE (reported_at) ON employee_bank_accounts TO console_rt;
COMMENT ON COLUMN employee_bank_accounts.reported_at IS 'pd:none — when the employee reported a change they did not make; cleared by a new write or their confirmation';
