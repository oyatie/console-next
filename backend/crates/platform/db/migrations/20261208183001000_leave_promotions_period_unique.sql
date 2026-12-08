-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — scope leave_promotions uniqueness to each annual-leave use period so multi-year statutory promotions do not collide.
-- contract-of: 20261208183000000
SET LOCAL lock_timeout = '2s';

CREATE UNIQUE INDEX leave_promotions_period_key
    ON leave_promotions (org_id, target_employee_id, kind, round, track, leave_period_end)
    WHERE track IS NOT NULL AND leave_period_end IS NOT NULL;

ALTER TABLE leave_promotions
    DROP CONSTRAINT leave_promotions_org_id_target_employee_id_kind_round_key;
