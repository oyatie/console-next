-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
SET LOCAL lock_timeout = '2s';

-- console-gate: audited-table approval_policies
CREATE TABLE approval_policies (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    org_id UUID NOT NULL REFERENCES organizations(id) ON DELETE RESTRICT,
    doc_class TEXT NOT NULL CHECK (doc_class IN ('org_structure','payroll_run','leave','attendance_close','people_correction','exit','appointment','general')),
    version INT NOT NULL CHECK (version >= 1),
    due_mode TEXT NOT NULL DEFAULT 'BUSINESS_DAYS' CHECK (due_mode IN ('LEGAL_DEADLINE','BUSINESS_DAYS')),
    default_step_business_days INT NOT NULL DEFAULT 3 CHECK (default_step_business_days BETWEEN 1 AND 30),
    allow_return BOOL NOT NULL DEFAULT true,
    allow_delegation BOOL NOT NULL DEFAULT true,
    active BOOL NOT NULL DEFAULT true,
    created_by UUID NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (id, org_id),
    UNIQUE (org_id, doc_class, version),
    FOREIGN KEY (created_by, org_id) REFERENCES users(id, org_id) ON DELETE RESTRICT
);

ALTER TABLE approval_policies ENABLE ROW LEVEL SECURITY;
ALTER TABLE approval_policies FORCE ROW LEVEL SECURITY;

CREATE POLICY org_isolation ON approval_policies
    USING (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid)
    WITH CHECK (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid);

REVOKE ALL ON approval_policies FROM PUBLIC, console_rt;
GRANT SELECT, INSERT, UPDATE ON approval_policies TO console_rt;

CREATE INDEX idx_approval_policies_org_class_active
    ON approval_policies (org_id, doc_class, active, version DESC);

COMMENT ON COLUMN approval_policies.id IS 'pd:none — unique identifier for this approval policy version';
COMMENT ON COLUMN approval_policies.org_id IS 'pd:none — tenant boundary';
COMMENT ON COLUMN approval_policies.doc_class IS 'pd:none — approval document class governed by this policy';
COMMENT ON COLUMN approval_policies.version IS 'pd:none — monotonic version number per tenant and document class';
COMMENT ON COLUMN approval_policies.due_mode IS 'pd:none — due-date rule mode (LEGAL_DEADLINE or BUSINESS_DAYS)';
COMMENT ON COLUMN approval_policies.default_step_business_days IS 'pd:none — default KST business days per approval step';
COMMENT ON COLUMN approval_policies.allow_return IS 'pd:none — whether return-for-revision is permitted';
COMMENT ON COLUMN approval_policies.allow_delegation IS 'pd:none — whether substitute approval delegation is permitted';
COMMENT ON COLUMN approval_policies.active IS 'pd:none — whether this version is currently active';
COMMENT ON COLUMN approval_policies.created_by IS 'pd:personal — account id of the administrator who saved this policy version';
COMMENT ON COLUMN approval_policies.created_at IS 'pd:none — timestamp when this policy version was recorded';

-- console-gate: audited-table approval_policy_steps
CREATE TABLE approval_policy_steps (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    org_id UUID NOT NULL REFERENCES organizations(id) ON DELETE RESTRICT,
    policy_id UUID NOT NULL,
    step_order INT NOT NULL CHECK (step_order BETWEEN 1 AND 20),
    step_kind TEXT NOT NULL DEFAULT 'APPROVE' CHECK (step_kind IN ('APPROVE','AGREE','REFERENCE')),
    resolver_kind TEXT NOT NULL CHECK (resolver_kind IN ('ORG_UNIT_HEAD','PARENT_UNIT_HEAD','WORKPLACE_HEAD','GRANT_HOLDER','NAMED_USER')),
    role_key TEXT NULL,
    user_id UUID NULL,
    business_days_override INT NULL CHECK (business_days_override IS NULL OR business_days_override BETWEEN 1 AND 30),
    allow_acting_head BOOL NOT NULL DEFAULT true,
    co_head_rule TEXT NOT NULL DEFAULT 'ANY' CHECK (co_head_rule IN ('ANY','ALL')),
    UNIQUE (policy_id, step_order),
    FOREIGN KEY (policy_id, org_id) REFERENCES approval_policies(id, org_id) ON DELETE CASCADE,
    FOREIGN KEY (user_id, org_id) REFERENCES users(id, org_id) ON DELETE RESTRICT
);

ALTER TABLE approval_policy_steps ENABLE ROW LEVEL SECURITY;
ALTER TABLE approval_policy_steps FORCE ROW LEVEL SECURITY;

CREATE POLICY org_isolation ON approval_policy_steps
    USING (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid)
    WITH CHECK (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid);

REVOKE ALL ON approval_policy_steps FROM PUBLIC, console_rt;
GRANT SELECT, INSERT ON approval_policy_steps TO console_rt;

CREATE INDEX idx_approval_policy_steps_org_policy
    ON approval_policy_steps (org_id, policy_id, step_order);

COMMENT ON COLUMN approval_policy_steps.id IS 'pd:none — unique identifier for this policy step';
COMMENT ON COLUMN approval_policy_steps.org_id IS 'pd:none — tenant boundary';
COMMENT ON COLUMN approval_policy_steps.policy_id IS 'pd:none — owning approval policy version';
COMMENT ON COLUMN approval_policy_steps.step_order IS 'pd:none — 1-based execution order within the route';
COMMENT ON COLUMN approval_policy_steps.step_kind IS 'pd:none — step participation role (APPROVE, AGREE, or REFERENCE)';
COMMENT ON COLUMN approval_policy_steps.resolver_kind IS 'pd:none — approver resolution rule';
COMMENT ON COLUMN approval_policy_steps.role_key IS 'pd:none — target grant key when resolver_kind is GRANT_HOLDER';
COMMENT ON COLUMN approval_policy_steps.user_id IS 'pd:personal — target account id when resolver_kind is NAMED_USER';
COMMENT ON COLUMN approval_policy_steps.business_days_override IS 'pd:none — optional per-step KST business-day due override';
COMMENT ON COLUMN approval_policy_steps.allow_acting_head IS 'pd:none — whether acting heads may resolve this step';
COMMENT ON COLUMN approval_policy_steps.co_head_rule IS 'pd:none — co-head consensus rule (ANY or ALL)';

-- console-gate: audited-table approval_delegations
CREATE TABLE approval_delegations (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    org_id UUID NOT NULL REFERENCES organizations(id) ON DELETE RESTRICT,
    delegator_user_id UUID NOT NULL,
    delegate_user_id UUID NOT NULL,
    doc_classes TEXT[] NULL,
    valid_from DATE NOT NULL,
    valid_to DATE NOT NULL,
    reason TEXT NOT NULL DEFAULT '',
    revoked_at TIMESTAMPTZ NULL,
    revoked_by UUID NULL,
    created_by UUID NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    FOREIGN KEY (delegator_user_id, org_id) REFERENCES users(id, org_id) ON DELETE RESTRICT,
    FOREIGN KEY (delegate_user_id, org_id) REFERENCES users(id, org_id) ON DELETE RESTRICT,
    FOREIGN KEY (created_by, org_id) REFERENCES users(id, org_id) ON DELETE RESTRICT,
    FOREIGN KEY (revoked_by, org_id) REFERENCES users(id, org_id) ON DELETE RESTRICT,
    CHECK (delegator_user_id <> delegate_user_id),
    CHECK (delegator_user_id = created_by OR delegate_user_id <> created_by),
    CHECK (valid_to >= valid_from)
);

ALTER TABLE approval_delegations ENABLE ROW LEVEL SECURITY;
ALTER TABLE approval_delegations FORCE ROW LEVEL SECURITY;

CREATE POLICY org_isolation ON approval_delegations
    USING (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid)
    WITH CHECK (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid);

REVOKE ALL ON approval_delegations FROM PUBLIC, console_rt;
GRANT SELECT, INSERT, UPDATE ON approval_delegations TO console_rt;

CREATE INDEX idx_approval_delegations_org_delegator
    ON approval_delegations (org_id, delegator_user_id, valid_from, valid_to);

CREATE INDEX idx_approval_delegations_org_delegate
    ON approval_delegations (org_id, delegate_user_id, valid_from, valid_to);

COMMENT ON COLUMN approval_delegations.id IS 'pd:none — unique identifier for this approval delegation';
COMMENT ON COLUMN approval_delegations.org_id IS 'pd:none — tenant boundary';
COMMENT ON COLUMN approval_delegations.delegator_user_id IS 'pd:personal — account id of the delegating approver';
COMMENT ON COLUMN approval_delegations.delegate_user_id IS 'pd:personal — account id of the substitute approver';
COMMENT ON COLUMN approval_delegations.doc_classes IS 'pd:none — optional subset of approval document classes (NULL for all)';
COMMENT ON COLUMN approval_delegations.valid_from IS 'pd:none — inclusive start date of the delegation window';
COMMENT ON COLUMN approval_delegations.valid_to IS 'pd:none — inclusive end date of the delegation window';
COMMENT ON COLUMN approval_delegations.reason IS 'pd:personal — free-text business reason for the delegation';
COMMENT ON COLUMN approval_delegations.revoked_at IS 'pd:none — timestamp when the delegation was revoked, if applicable';
COMMENT ON COLUMN approval_delegations.revoked_by IS 'pd:personal — account id of the actor who revoked the delegation';
COMMENT ON COLUMN approval_delegations.created_by IS 'pd:personal — account id of the actor who created the delegation';
COMMENT ON COLUMN approval_delegations.created_at IS 'pd:none — timestamp when the delegation was recorded';
