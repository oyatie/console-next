-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — a setup identity merge is recorded without a step-up; after go-live every merge still carries one.
-- contract-of: 0271
-- Owner rule: before go-live a merge applies as entered, with no step-up (the passkey is for the resident registration
-- number only). Each resolution records the phase it was made in, from the tenant's phase at insert time; a merge
-- without a step-up is allowed only when that mode is SETUP.
--
-- Rollback rehearsal (an older release on this schema): its writers never name change_mode, so their rows take the
-- default GOVERNED and always carry a step-up for a merge, as the old CHECK required. Its readers never select the
-- column, and a SETUP merge row reads as a merge with no assertion id, which every reader already handles as optional.
SET LOCAL lock_timeout = '2s';
ALTER TABLE employee_identity_resolutions
    ADD COLUMN change_mode TEXT NOT NULL DEFAULT 'GOVERNED' CHECK (change_mode IN ('SETUP', 'GOVERNED'));
ALTER TABLE employee_identity_resolutions
    DROP CONSTRAINT employee_identity_resolutions_merge_step_up,
    ADD CONSTRAINT employee_identity_resolutions_merge_step_up
        CHECK (verdict <> 'SAME' OR step_up_assertion_id IS NOT NULL OR change_mode = 'SETUP') NOT VALID;
ALTER TABLE employee_identity_resolutions
    VALIDATE CONSTRAINT employee_identity_resolutions_merge_step_up;
COMMENT ON COLUMN employee_identity_resolutions.change_mode IS
    'pd:none — SETUP when the resolution was made before go-live (a merge may then carry no step-up), GOVERNED after';
