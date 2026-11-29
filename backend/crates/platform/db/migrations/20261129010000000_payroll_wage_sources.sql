-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — create the payroll source ledger and restrict runtime writes to append only.
-- contract-of: 0186
-- Rollback: previous applications ignore the additional source rows.
SET LOCAL lock_timeout = '2s';

-- console-gate: audited-table payroll_wage_sources
CREATE TABLE payroll_wage_sources (
    org_id UUID NOT NULL,
    run_id UUID NOT NULL,
    employee_id UUID NOT NULL,
    revision INTEGER NOT NULL CHECK (revision > 0),
    source_ref TEXT NOT NULL CHECK (length(btrim(source_ref)) BETWEEN 1 AND 200),
    figures JSONB NOT NULL CHECK (jsonb_typeof(figures) = 'object'),
    verified_by UUID NOT NULL,
    verified_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (org_id, run_id, employee_id, revision),
    FOREIGN KEY (run_id, org_id) REFERENCES payroll_draft_runs(id, org_id) ON DELETE CASCADE,
    FOREIGN KEY (employee_id, org_id) REFERENCES employees(id, org_id),
    FOREIGN KEY (verified_by, org_id) REFERENCES users(id, org_id)
);
ALTER TABLE payroll_wage_sources ENABLE ROW LEVEL SECURITY;
ALTER TABLE payroll_wage_sources FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON payroll_wage_sources
    USING (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid)
    WITH CHECK (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid);
REVOKE ALL ON payroll_wage_sources FROM PUBLIC, console_rt;
GRANT SELECT, INSERT ON payroll_wage_sources TO console_rt;
COMMENT ON COLUMN payroll_wage_sources.org_id IS 'pd:none — tenant partition';
COMMENT ON COLUMN payroll_wage_sources.run_id IS 'pd:none — payroll run identity';
COMMENT ON COLUMN payroll_wage_sources.employee_id IS 'pd:personal — employee whose payroll source was verified';
COMMENT ON COLUMN payroll_wage_sources.revision IS 'pd:none — source revision within the run';
COMMENT ON COLUMN payroll_wage_sources.source_ref IS 'pd:personal,undeclared — operator supplied evidence reference';
COMMENT ON COLUMN payroll_wage_sources.figures IS 'pd:personal — verified wage components and source withholding amounts';
COMMENT ON COLUMN payroll_wage_sources.verified_by IS 'pd:personal — verifying payroll operator';
COMMENT ON COLUMN payroll_wage_sources.verified_at IS 'pd:personal — source verification time';
