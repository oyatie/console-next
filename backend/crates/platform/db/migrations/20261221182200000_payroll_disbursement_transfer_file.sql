-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand — Records the bank transfer file a disbursement was submitted with and the net it left unpaid.
SET LOCAL lock_timeout = '2s';

-- Written by this release at SUBMITTED_TO_BANK and PAID; a release that does not know
-- them leaves them NULL, and PAID then checks against no recorded file.
ALTER TABLE payroll_disbursements ADD COLUMN submitted_transfer JSONB NULL;
ALTER TABLE payroll_disbursements ADD COLUMN outstanding_won BIGINT NULL;

COMMENT ON COLUMN payroll_disbursements.submitted_transfer IS
    'pd:personal -- payroll line ids and integer won net pay the bank transfer file carried when it was submitted to the bank';
COMMENT ON COLUMN payroll_disbursements.outstanding_won IS
    'pd:personal -- integer won approved net pay the transfer file left unpaid, recorded when the run was attested paid';
