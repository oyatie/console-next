-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — Add multi-round step history, co-head eligible user lists, widened step order and role key constraints, append-only payroll step history, and bounded approval sort index.
-- contract-of: 20261209070200000
SET LOCAL lock_timeout = '2s';

-- org_change_approval_steps: append-only multi-round history, co-head eligibility,
-- widened step_order (1..100) and role_key (<= 100 chars).
ALTER TABLE org_change_approval_steps
    ADD COLUMN round SMALLINT NOT NULL DEFAULT 1 CHECK (round >= 1),
    ADD COLUMN eligible_user_ids UUID[] NULL;

COMMENT ON COLUMN org_change_approval_steps.round IS
    'pd:none — 1-based submission round number for append-only step history';
COMMENT ON COLUMN org_change_approval_steps.eligible_user_ids IS
    'pd:none — optional resolved set of eligible approver user ids for co-head consensus steps';

GRANT SELECT (round, eligible_user_ids), INSERT (round, eligible_user_ids)
    ON public.org_change_approval_steps TO console_rt;

ALTER TABLE org_change_approval_steps
    DROP CONSTRAINT org_change_approval_steps_org_id_request_id_step_order_key;

ALTER TABLE org_change_approval_steps
    ADD CONSTRAINT org_change_approval_steps_org_id_request_id_round_step_order_key
    UNIQUE (org_id, request_id, round, step_order);

CREATE INDEX idx_org_change_approval_steps_round
    ON org_change_approval_steps (org_id, request_id, round DESC, step_order ASC);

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

-- payroll_run_approval_steps: append-only multi-round history, co-head eligibility,
-- widened role_key (<= 100 chars), and revoke DELETE from console_rt.
ALTER TABLE payroll_run_approval_steps
    ADD COLUMN round SMALLINT NOT NULL DEFAULT 1 CHECK (round >= 1),
    ADD COLUMN eligible_user_ids UUID[] NULL;

COMMENT ON COLUMN payroll_run_approval_steps.round IS
    'pd:none — 1-based submission round number for append-only step history';
COMMENT ON COLUMN payroll_run_approval_steps.eligible_user_ids IS
    'pd:none — optional resolved set of eligible approver user ids for co-head consensus steps';

GRANT SELECT (round, eligible_user_ids), INSERT (round, eligible_user_ids)
    ON public.payroll_run_approval_steps TO console_rt;

ALTER TABLE payroll_run_approval_steps
    DROP CONSTRAINT payroll_run_approval_steps_run_id_step_order_key;

ALTER TABLE payroll_run_approval_steps
    ADD CONSTRAINT payroll_run_approval_steps_run_id_round_step_order_key
    UNIQUE (run_id, round, step_order);

CREATE INDEX idx_payroll_run_approval_steps_round
    ON payroll_run_approval_steps (org_id, run_id, round DESC, step_order ASC);

ALTER TABLE payroll_run_approval_steps
    DROP CONSTRAINT payroll_run_approval_steps_role_key_check;

ALTER TABLE payroll_run_approval_steps
    ADD CONSTRAINT payroll_run_approval_steps_role_key_check
    CHECK (btrim(role_key) <> '' AND char_length(role_key) <= 100) NOT VALID;

ALTER TABLE payroll_run_approval_steps
    VALIDATE CONSTRAINT payroll_run_approval_steps_role_key_check;

REVOKE DELETE ON public.payroll_run_approval_steps FROM console_rt;

-- payroll_draft_runs: partial index supporting bounded keyset pagination in approvals inbox.
CREATE INDEX idx_payroll_draft_runs_org_approval_sort
    ON payroll_draft_runs (org_id, COALESCE(submitted_at, created_at) DESC, id DESC)
    WHERE submitted_by IS NOT NULL;
