-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — restrict professional validation receipts to tenant-scoped append-only writes.
-- contract-of: 0186
-- Rollback: earlier readers use the conventional release_gate within the run's legal basis.
SET LOCAL lock_timeout = '2s';
-- console-gate: audited-table payroll_release_validations
CREATE TABLE payroll_release_validations (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    org_id uuid NOT NULL REFERENCES organizations(id),
    run_id uuid NOT NULL,
    revision integer NOT NULL CHECK (revision > 0),
    action text NOT NULL CHECK (action IN ('PROPOSE','APPROVE','REJECT')),
    proposal_id uuid,
    evidence_copy_id uuid NOT NULL,
    pay_date date NOT NULL,
    calculation_version integer NOT NULL CHECK (calculation_version > 0),
    gate jsonb NOT NULL CHECK (jsonb_typeof(gate)='object'),
    reason text CHECK (char_length(btrim(reason)) BETWEEN 1 AND 2000),
    actor_id uuid NOT NULL,
    recorded_at timestamptz NOT NULL DEFAULT now(),
    request_id uuid NOT NULL,
    request_sha256 text NOT NULL CHECK (request_sha256 ~ '^[0-9a-f]{64}$'),
    UNIQUE (org_id,run_id,id),
    UNIQUE (org_id,run_id,revision),
    UNIQUE (org_id,run_id,request_id),
    FOREIGN KEY (run_id,org_id) REFERENCES payroll_draft_runs(id,org_id),
    FOREIGN KEY (evidence_copy_id,org_id) REFERENCES docs_evidence_copies(id,org_id),
    FOREIGN KEY (actor_id,org_id) REFERENCES users(id,org_id),
    FOREIGN KEY (org_id,run_id,proposal_id) REFERENCES payroll_release_validations(org_id,run_id,id),
    CHECK ((action='PROPOSE')=(proposal_id IS NULL)),
    CHECK ((action='REJECT')=(reason IS NOT NULL))
);
ALTER TABLE payroll_release_validations ENABLE ROW LEVEL SECURITY;
ALTER TABLE payroll_release_validations FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON payroll_release_validations
    USING (org_id=NULLIF(current_setting('app.current_org',true),'')::uuid)
    WITH CHECK (org_id=NULLIF(current_setting('app.current_org',true),'')::uuid);
REVOKE ALL ON payroll_release_validations FROM PUBLIC, console_rt;
GRANT SELECT, INSERT ON payroll_release_validations TO console_rt;
CREATE FUNCTION payroll_release_validation_immutable() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN RAISE EXCEPTION 'payroll professional validation receipts are immutable' USING ERRCODE='25006'; END $$;
CREATE TRIGGER payroll_validation_append_only BEFORE UPDATE OR DELETE ON payroll_release_validations
    FOR EACH ROW EXECUTE FUNCTION payroll_release_validation_immutable();
COMMENT ON COLUMN payroll_release_validations.id IS 'pd:none — receipt identifier';
COMMENT ON COLUMN payroll_release_validations.org_id IS 'pd:none — tenant partition';
COMMENT ON COLUMN payroll_release_validations.run_id IS 'pd:none — payroll run identifier';
COMMENT ON COLUMN payroll_release_validations.revision IS 'pd:none — ordered run review sequence';
COMMENT ON COLUMN payroll_release_validations.action IS 'pd:none — review transition';
COMMENT ON COLUMN payroll_release_validations.proposal_id IS 'pd:none — reviewed proposal identifier';
COMMENT ON COLUMN payroll_release_validations.evidence_copy_id IS 'pd:personal — original professional evidence reference';
COMMENT ON COLUMN payroll_release_validations.pay_date IS 'pd:none — run applicability';
COMMENT ON COLUMN payroll_release_validations.calculation_version IS 'pd:none — reviewed calculation revision';
COMMENT ON COLUMN payroll_release_validations.gate IS 'pd:personal — professional record reference and reviewed calculation cases';
COMMENT ON COLUMN payroll_release_validations.reason IS 'pd:personal — independent review refusal';
COMMENT ON COLUMN payroll_release_validations.actor_id IS 'pd:personal — proposing or checking operator';
COMMENT ON COLUMN payroll_release_validations.recorded_at IS 'pd:none — receipt timestamp';
COMMENT ON COLUMN payroll_release_validations.request_id IS 'pd:none — retry identity';
COMMENT ON COLUMN payroll_release_validations.request_sha256 IS 'pd:none — request integrity digest';
