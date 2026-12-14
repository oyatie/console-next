-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — Widen org change request status and approval step constraints for RETURNED, multi-round uniqueness, step order, role key, and tenant-scoped user foreign keys.
-- contract-of: 0198
SET LOCAL lock_timeout = '2s';

ALTER TABLE org_change_requests
    DROP CONSTRAINT org_change_requests_status_check;

ALTER TABLE org_change_requests
    ADD CONSTRAINT org_change_requests_status_check CHECK (
        status IN (
            'DRAFT',
            'PRECHECKED',
            'IN_APPROVAL',
            'RETURNED',
            'APPROVED',
            'APPLIED',
            'SETTLING',
            'ARCHIVED',
            'REJECTED',
            'CANCELLED'
        )
    ) NOT VALID;

ALTER TABLE org_change_requests
    VALIDATE CONSTRAINT org_change_requests_status_check;

ALTER TABLE org_change_approval_steps
    DROP CONSTRAINT org_change_approval_steps_decision_check;

ALTER TABLE org_change_approval_steps
    ADD CONSTRAINT org_change_approval_steps_decision_check CHECK (
        decision IN ('PENDING', 'APPROVED', 'REJECTED', 'RETURNED')
    ) NOT VALID;

ALTER TABLE org_change_approval_steps
    VALIDATE CONSTRAINT org_change_approval_steps_decision_check;

ALTER TABLE org_change_approval_steps
    DROP CONSTRAINT org_change_approval_steps_org_id_request_id_step_order_key;

ALTER TABLE org_change_approval_steps
    ADD CONSTRAINT org_change_approval_steps_org_id_request_id_round_step_order_key
    UNIQUE (org_id, request_id, round, step_order);

ALTER TABLE org_change_approval_steps
    DROP CONSTRAINT org_change_approval_steps_step_order_check;

ALTER TABLE org_change_approval_steps
    ADD CONSTRAINT org_change_approval_steps_step_order_check
    CHECK (step_order BETWEEN 1 AND 100) NOT VALID;

ALTER TABLE org_change_approval_steps
    VALIDATE CONSTRAINT org_change_approval_steps_step_order_check;

ALTER TABLE org_change_approval_steps
    DROP CONSTRAINT org_change_approval_steps_role_key_check;

ALTER TABLE org_change_approval_steps
    ADD CONSTRAINT org_change_approval_steps_role_key_check
    CHECK (btrim(role_key) <> '' AND char_length(role_key) <= 100) NOT VALID;

ALTER TABLE org_change_approval_steps
    VALIDATE CONSTRAINT org_change_approval_steps_role_key_check;

ALTER TABLE org_change_approval_steps
    ADD CONSTRAINT org_change_approval_steps_round_check
    CHECK (round >= 1) NOT VALID;

ALTER TABLE org_change_approval_steps
    VALIDATE CONSTRAINT org_change_approval_steps_round_check;

ALTER TABLE org_change_approval_steps
    ADD CONSTRAINT org_change_approval_steps_assigned_user_fk
    FOREIGN KEY (assigned_user_id, org_id) REFERENCES users (id, org_id)
    ON DELETE RESTRICT NOT VALID;

ALTER TABLE org_change_approval_steps
    VALIDATE CONSTRAINT org_change_approval_steps_assigned_user_fk;

ALTER TABLE org_change_approval_steps
    ADD CONSTRAINT org_change_approval_steps_delegate_for_fk
    FOREIGN KEY (acted_as_delegate_for, org_id) REFERENCES users (id, org_id)
    ON DELETE RESTRICT NOT VALID;

ALTER TABLE org_change_approval_steps
    VALIDATE CONSTRAINT org_change_approval_steps_delegate_for_fk;
