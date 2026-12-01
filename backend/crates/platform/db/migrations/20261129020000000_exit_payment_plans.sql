-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — isolate verified exit payment statements and their run bindings.
-- contract-of: 0092
-- Rollback: previous versions ignore the additional payment plans and bindings.
SET LOCAL lock_timeout = '2s';
ALTER TABLE employee_exit_cases
    ADD COLUMN final_pay_planned_on DATE,
    ADD COLUMN severance_planned_on DATE;
COMMENT ON COLUMN employee_exit_cases.final_pay_planned_on IS 'pd:personal — employer-confirmed date for final wages and other money owed';
COMMENT ON COLUMN employee_exit_cases.severance_planned_on IS 'pd:personal — employer-confirmed date for severance payment';

-- Each component has one settlement run. A rejected draft can be replaced;
-- the rejected statement and independently reviewed run remain in the audit trail.
-- console-gate: audited-table payroll_exit_payment_statements
CREATE TABLE payroll_exit_payment_statements (
    org_id UUID NOT NULL,
    case_id UUID NOT NULL,
    component TEXT NOT NULL CHECK (component IN ('FINAL_PAY','SEVERANCE_PAY')),
    run_id UUID NOT NULL,
    statement_evidence_id UUID NOT NULL,
    destination_evidence_id UUID NOT NULL,
    package_digest TEXT,
    statement JSONB NOT NULL CHECK (jsonb_typeof(statement)='object'),
    verified_by UUID NOT NULL,
    superseded_at TIMESTAMPTZ,
    PRIMARY KEY (org_id,run_id),
    UNIQUE (org_id,statement_evidence_id,component),
    FOREIGN KEY (case_id,org_id) REFERENCES employee_exit_cases(id,org_id),
    FOREIGN KEY (run_id,org_id) REFERENCES payroll_draft_runs(id,org_id),
    FOREIGN KEY (statement_evidence_id,org_id) REFERENCES docs_evidence_objects(id,org_id),
    FOREIGN KEY (destination_evidence_id,org_id) REFERENCES docs_evidence_objects(id,org_id),
    FOREIGN KEY (verified_by,org_id) REFERENCES users(id,org_id),
    CHECK ((component='SEVERANCE_PAY')=(package_digest IS NOT NULL))
);
CREATE UNIQUE INDEX payroll_exit_active_component ON payroll_exit_payment_statements(org_id,case_id,component) WHERE superseded_at IS NULL;
ALTER TABLE payroll_exit_payment_statements ENABLE ROW LEVEL SECURITY;
ALTER TABLE payroll_exit_payment_statements FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation ON payroll_exit_payment_statements USING (org_id=NULLIF(current_setting('app.current_org',true),'')::uuid)
    WITH CHECK (org_id=NULLIF(current_setting('app.current_org',true),'')::uuid);
REVOKE ALL ON payroll_exit_payment_statements FROM PUBLIC, console_rt;
GRANT SELECT,INSERT,UPDATE(superseded_at) ON payroll_exit_payment_statements TO console_rt;
COMMENT ON TABLE payroll_exit_payment_statements IS 'Employee settlement statement attached to a single payroll run';
COMMENT ON COLUMN payroll_exit_payment_statements.org_id IS 'pd:none — tenant boundary';
COMMENT ON COLUMN payroll_exit_payment_statements.case_id IS 'pd:personal — exit case';
COMMENT ON COLUMN payroll_exit_payment_statements.component IS 'pd:personal — payment component';
COMMENT ON COLUMN payroll_exit_payment_statements.run_id IS 'pd:personal — settlement payroll run';
COMMENT ON COLUMN payroll_exit_payment_statements.statement_evidence_id IS 'pd:personal — reviewed settlement statement reference';
COMMENT ON COLUMN payroll_exit_payment_statements.destination_evidence_id IS 'pd:personal — verified receiving destination reference';
COMMENT ON COLUMN payroll_exit_payment_statements.package_digest IS 'pd:personal — certified severance revision';
COMMENT ON COLUMN payroll_exit_payment_statements.statement IS 'pd:personal — verified payable figures and statutory references';
COMMENT ON COLUMN payroll_exit_payment_statements.verified_by IS 'pd:personal — statement verifier';
COMMENT ON COLUMN payroll_exit_payment_statements.superseded_at IS 'pd:personal — replacement of rejected statement';
