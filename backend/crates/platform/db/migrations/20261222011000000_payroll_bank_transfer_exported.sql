-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand — A run records the last bank transfer file downloaded for the bank.
SET LOCAL lock_timeout = '2s';

-- The file that reaches the bank is the one downloaded, not one worked out
-- again at submission: submission records this, and PAID is checked against it.
-- NULL is a run whose file was never downloaded.
ALTER TABLE payroll_draft_runs ADD COLUMN bank_transfer_file JSONB NULL CHECK (bank_transfer_file IS NULL OR (jsonb_typeof(bank_transfer_file) = 'array'));
COMMENT ON COLUMN payroll_draft_runs.bank_transfer_file IS
    'pd:personal -- payroll line ids and integer won net pay of the bank transfer file last downloaded for the bank';
