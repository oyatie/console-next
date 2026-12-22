-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
SET LOCAL lock_timeout = '2s';

-- An employee's report of a salary account change they did not make stands until the account is
-- written again or the employee confirms it: until then no transfer file pays the account.
ALTER TABLE employee_bank_accounts ADD COLUMN reported_at TIMESTAMPTZ NULL;
GRANT UPDATE (reported_at) ON employee_bank_accounts TO console_rt;
COMMENT ON COLUMN employee_bank_accounts.reported_at IS 'pd:none — when the employee reported a change they did not make; cleared by a new write or their confirmation';

-- The salary account on file when the settlement was verified: the reviewed destination vouches
-- for that version only (its recorded time and last four digits), never for a later one.
ALTER TABLE payroll_exit_payment_statements ADD COLUMN account_recorded_at TIMESTAMPTZ NULL;
ALTER TABLE payroll_exit_payment_statements
    ADD COLUMN account_last4 TEXT NULL CHECK (account_last4 IS NULL OR (account_last4 ~ '^[0-9]{4}$'));
COMMENT ON COLUMN payroll_exit_payment_statements.account_recorded_at IS 'pd:none — recorded time of the salary account on file when the settlement was verified';
COMMENT ON COLUMN payroll_exit_payment_statements.account_last4 IS 'pd:personal — last four digits of the salary account on file when the settlement was verified';
