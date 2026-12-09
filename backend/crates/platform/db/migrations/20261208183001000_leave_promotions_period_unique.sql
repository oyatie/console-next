-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — add period-scoped partial unique index on leave_promotions while keeping the legacy unique constraint intact through the rolling rollout and rollback window.
SET LOCAL lock_timeout = '2s';

-- Keep `leave_promotions_org_id_target_employee_id_kind_round_key` intact
-- through the rolling rollout and rollback window: previous-release replicas
-- execute `ON CONFLICT (org_id, target_employee_id, kind, round) DO NOTHING`,
-- which fails with SQLSTATE 42P10 if that constraint is dropped before old
-- replicas drain. Retiring the legacy constraint belongs in a subsequent
-- contract release after rollout completes.
CREATE UNIQUE INDEX leave_promotions_period_key
    ON leave_promotions (org_id, target_employee_id, kind, round, track, leave_period_end)
    WHERE track IS NOT NULL AND leave_period_end IS NOT NULL;
