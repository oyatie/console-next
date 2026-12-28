-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — loosens one check: an issued recovery may be cancelled; every row the release before writes still passes.
-- contract-of: 20261021002934225
-- An approved recovery now gives fresh codes for a day, so it can also be cancelled after its first code.
SET LOCAL lock_timeout = '2s';

ALTER TABLE ops_recovery_requests
    DROP CONSTRAINT ops_recovery_requests_check7,
    ADD CONSTRAINT ops_recovery_issued_after_hold
        CHECK (issued_at IS NULL OR (approved_at IS NOT NULL AND issued_at >= hold_until)) NOT VALID;
ALTER TABLE ops_recovery_requests VALIDATE CONSTRAINT ops_recovery_issued_after_hold;
