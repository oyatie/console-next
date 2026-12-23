-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
SET LOCAL lock_timeout = '2s';

-- console-gate: audited-table payroll_run_approval_steps
CREATE TABLE payroll_run_approval_steps (
    id                    UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    org_id                UUID        NOT NULL REFERENCES organizations (id) ON DELETE RESTRICT,
    run_id                UUID        NOT NULL,
    round                 SMALLINT    NOT NULL DEFAULT 1 CHECK (round >= 1),
    step_order            INT         NOT NULL CHECK (step_order BETWEEN 1 AND 100),
    step_kind             TEXT        NOT NULL DEFAULT 'APPROVE'
        CHECK (step_kind IN ('APPROVE', 'AGREE', 'REFERENCE')),
    role_key              TEXT        NOT NULL
        CHECK (btrim(role_key) <> '' AND char_length(role_key) <= 100),
    assigned_user_id      UUID        NULL,
    eligible_user_ids     UUID[]      NULL,
    decision              TEXT        NOT NULL DEFAULT 'PENDING'
        CHECK (decision IN ('PENDING', 'APPROVED', 'REJECTED', 'RETURNED')),
    decided_by            UUID        NULL,
    acted_as_delegate_for UUID        NULL,
    decided_at            TIMESTAMPTZ NULL,
    due_at                TIMESTAMPTZ NULL,
    reason_code           TEXT        NULL
        CHECK (reason_code IS NULL OR reason_code_well_formed(reason_code)),
    comment               TEXT        NULL
        CHECK (comment IS NULL OR char_length(comment) <= 2000),
    created_at            TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (id, org_id),
    UNIQUE (run_id, round, step_order),
    FOREIGN KEY (run_id, org_id) REFERENCES payroll_draft_runs (id, org_id) ON DELETE CASCADE,
    FOREIGN KEY (assigned_user_id, org_id) REFERENCES users (id, org_id) ON DELETE RESTRICT,
    FOREIGN KEY (decided_by, org_id) REFERENCES users (id, org_id) ON DELETE RESTRICT,
    FOREIGN KEY (acted_as_delegate_for, org_id) REFERENCES users (id, org_id) ON DELETE RESTRICT
);

CREATE INDEX idx_payroll_run_approval_steps_org_run
    ON payroll_run_approval_steps (org_id, run_id, step_order);

CREATE INDEX idx_payroll_run_approval_steps_round
    ON payroll_run_approval_steps (org_id, run_id, round DESC, step_order ASC);

CREATE INDEX idx_payroll_draft_runs_org_approval_sort
    ON payroll_draft_runs (org_id, COALESCE(submitted_at, created_at) DESC, id DESC)
    WHERE (submitted_by IS NOT NULL);

ALTER TABLE payroll_run_approval_steps ENABLE ROW LEVEL SECURITY;
ALTER TABLE payroll_run_approval_steps FORCE ROW LEVEL SECURITY;

CREATE POLICY org_isolation ON payroll_run_approval_steps
    USING (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid)
    WITH CHECK (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid);

REVOKE ALL ON payroll_run_approval_steps FROM PUBLIC, console_rt;
GRANT SELECT, INSERT, UPDATE ON payroll_run_approval_steps TO console_rt;

COMMENT ON TABLE payroll_run_approval_steps IS
    'pd:personal — append-only multi-round approval route steps for payroll draft runs';
COMMENT ON COLUMN payroll_run_approval_steps.id IS
    'pd:none — primary key of the payroll run approval step';
COMMENT ON COLUMN payroll_run_approval_steps.org_id IS
    'pd:none — tenant organization id';
COMMENT ON COLUMN payroll_run_approval_steps.run_id IS
    'pd:none — parent payroll draft run id';
COMMENT ON COLUMN payroll_run_approval_steps.round IS
    'pd:none — 1-based submission round number for append-only step history';
COMMENT ON COLUMN payroll_run_approval_steps.step_order IS
    'pd:none — 1-based execution order of the approval step';
COMMENT ON COLUMN payroll_run_approval_steps.step_kind IS
    'pd:none — step kind (APPROVE, AGREE, or REFERENCE)';
COMMENT ON COLUMN payroll_run_approval_steps.role_key IS
    'pd:none — grant or head-resolver role key required for this approval step';
COMMENT ON COLUMN payroll_run_approval_steps.assigned_user_id IS
    'pd:personal — optional designated approver account for this step';
COMMENT ON COLUMN payroll_run_approval_steps.eligible_user_ids IS
    'pd:personal — optional resolved set of eligible approver user ids for co-head consensus steps';
COMMENT ON COLUMN payroll_run_approval_steps.decision IS
    'pd:none — step decision state (PENDING, APPROVED, REJECTED, or RETURNED)';
COMMENT ON COLUMN payroll_run_approval_steps.decided_by IS
    'pd:personal — account that decided this approval step';
COMMENT ON COLUMN payroll_run_approval_steps.acted_as_delegate_for IS
    'pd:personal — delegator account when decided under active delegation';
COMMENT ON COLUMN payroll_run_approval_steps.decided_at IS
    'pd:none — timestamp when the step was decided';
COMMENT ON COLUMN payroll_run_approval_steps.due_at IS
    'pd:none — approval step due timestamp in UTC';
COMMENT ON COLUMN payroll_run_approval_steps.reason_code IS
    'pd:none — catalog reason code for rejection or return';
COMMENT ON COLUMN payroll_run_approval_steps.comment IS
    'pd:personal — optional reviewer opinion or decision note';
COMMENT ON COLUMN payroll_run_approval_steps.created_at IS
    'pd:none — timestamp when the approval step row was created';
