-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — Expand api_idempotency_keys_operation_check to allow employee_import.crews while retaining all prior operations.
-- contract-of: 20261127020000000
SET LOCAL lock_timeout = '2s';
ALTER TABLE api_idempotency_keys
    DROP CONSTRAINT IF EXISTS api_idempotency_keys_operation_check,
    ADD CONSTRAINT api_idempotency_keys_operation_check CHECK (operation IN (
        'users.create', 'access.invites.create', 'employee.lifecycle.create', 'hr.exit_case.create',
        'hr.exit_case.bulk_create', 'employee.lifecycle.bulk',
        'period_lock.lock', 'period_lock.unlock', 'period_lock.unlock_approve', 'period_lock.unlock_reject',
        'employee.correction.bulk', 'appointment_notice.issue', 'tenant.domain.request', 'platform.tenant.rename',
        'certificate.issue', 'certificate.void', 'certificate.reissue',
        'platform.tenant.ops_recovery.open', 'platform.tenant.ops_recovery.approve',
        'platform.tenant.ops_recovery.issue', 'platform.tenant.ops_recovery.cancel',
        'employee_import.rollback', 'employee_import.crews', 'access_log_review.start', 'access_log_review.finding',
        'access_log_review.complete',
        'access_review.start', 'access_review.decide', 'access_review.complete'
    )) NOT VALID;
ALTER TABLE api_idempotency_keys
    VALIDATE CONSTRAINT api_idempotency_keys_operation_check;
