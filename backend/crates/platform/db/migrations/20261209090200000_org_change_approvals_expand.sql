-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
SET LOCAL lock_timeout = '2s';

ALTER TABLE org_change_approval_steps
    ADD COLUMN due_at TIMESTAMPTZ NULL;

ALTER TABLE org_change_approval_steps
    ADD COLUMN assigned_user_id UUID NULL;

ALTER TABLE org_change_approval_steps
    ADD COLUMN acted_as_delegate_for UUID NULL;

ALTER TABLE org_change_approval_steps
    ADD COLUMN round SMALLINT NOT NULL DEFAULT 1;

ALTER TABLE org_change_approval_steps
    ADD COLUMN eligible_user_ids UUID[] NULL;

ALTER TABLE org_change_approval_steps
    ADD COLUMN required_grant TEXT NULL;

CREATE INDEX idx_org_change_approval_steps_round
    ON org_change_approval_steps (org_id, request_id, round DESC, step_order ASC);

GRANT SELECT (due_at, assigned_user_id, acted_as_delegate_for, round, eligible_user_ids, required_grant),
      INSERT (due_at, assigned_user_id, acted_as_delegate_for, round, eligible_user_ids, required_grant),
      UPDATE (acted_as_delegate_for)
    ON public.org_change_approval_steps TO console_rt;

COMMENT ON COLUMN org_change_approval_steps.due_at IS
    'pd:none — approval step due timestamp in UTC';
COMMENT ON COLUMN org_change_approval_steps.assigned_user_id IS
    'pd:personal — optional designated approver account for this step';
COMMENT ON COLUMN org_change_approval_steps.acted_as_delegate_for IS
    'pd:personal — delegator account when step was decided under active delegation';
COMMENT ON COLUMN org_change_approval_steps.round IS
    'pd:none — 1-based submission round number for append-only step history';
COMMENT ON COLUMN org_change_approval_steps.eligible_user_ids IS
    'pd:none — optional resolved set of eligible approver user ids for co-head consensus steps';
COMMENT ON COLUMN org_change_approval_steps.required_grant IS
    'pd:none — Access action group (domain::level) the deciding authority must hold, for a grant-holder step';
