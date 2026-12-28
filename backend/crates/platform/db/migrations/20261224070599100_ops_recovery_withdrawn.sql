-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
-- An approved recovery now gives fresh codes for a day, so it can also be cancelled after its first code.
SET LOCAL lock_timeout = '2s';

ALTER TABLE ops_recovery_requests
    DROP CONSTRAINT ops_recovery_requests_check7,
    ADD CONSTRAINT ops_recovery_issued_after_hold
        CHECK (issued_at IS NULL OR (approved_at IS NOT NULL AND issued_at >= hold_until)) NOT VALID;
ALTER TABLE ops_recovery_requests VALIDATE CONSTRAINT ops_recovery_issued_after_hold;
