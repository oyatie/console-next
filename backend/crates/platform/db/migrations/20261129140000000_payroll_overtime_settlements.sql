-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — limit access to append-only reconciliation evidence.
-- contract-of: 0186
-- Rollback: previous applications keep reading the verified gross and ignore the linked evidence.
SET LOCAL lock_timeout = '2s';

CREATE TABLE payroll_overtime_settlements (
    org_id UUID NOT NULL,
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    run_id UUID NOT NULL,
    employee_id UUID NOT NULL,
    revision INTEGER NOT NULL,
    work_date DATE NOT NULL,
    from_minutes INTEGER NOT NULL CHECK (from_minutes >= 0),
    to_minutes INTEGER NOT NULL CHECK (to_minutes > from_minutes AND to_minutes <= 2880),
    pay_component TEXT NOT NULL CHECK (pay_component IN ('OVERTIME','NIGHT','HOLIDAY')),
    entry_id UUID NOT NULL,
    evidence_kind TEXT NOT NULL CHECK (evidence_kind IN ('DECISION','EXCEPTION_RESOLUTION')),
    evidence_id UUID NOT NULL,
    imported_won BIGINT NOT NULL CHECK (imported_won >= 0),
    entitlement_won BIGINT NOT NULL CHECK (entitlement_won >= 0),
    prior_won BIGINT NOT NULL CHECK (prior_won BETWEEN 0 AND entitlement_won),
    due_won BIGINT GENERATED ALWAYS AS (entitlement_won - prior_won) STORED,
    prior_id UUID,
    adjustment_won BIGINT GENERATED ALWAYS AS (CASE WHEN prior_id IS NULL THEN entitlement_won - imported_won ELSE entitlement_won - prior_won END) STORED,
    UNIQUE (org_id,employee_id,id),
    FOREIGN KEY (org_id,run_id,employee_id,revision) REFERENCES payroll_wage_sources ON DELETE CASCADE,
    FOREIGN KEY (org_id,employee_id,prior_id) REFERENCES payroll_overtime_settlements(org_id,employee_id,id) DEFERRABLE INITIALLY DEFERRED,
    UNIQUE (org_id,run_id,employee_id,revision,work_date,from_minutes,to_minutes,pay_component)
);
CREATE INDEX payroll_overtime_lookup ON payroll_overtime_settlements(org_id, employee_id, pay_component, work_date);
ALTER TABLE payroll_overtime_settlements ENABLE ROW LEVEL SECURITY;
ALTER TABLE payroll_overtime_settlements FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON payroll_overtime_settlements
    USING (org_id = NULLIF(current_setting('app.current_org',true),'')::uuid)
    WITH CHECK (org_id = NULLIF(current_setting('app.current_org',true),'')::uuid);
REVOKE ALL ON payroll_overtime_settlements FROM PUBLIC, console_rt;
GRANT SELECT, INSERT ON payroll_overtime_settlements TO console_rt;
COMMENT ON COLUMN payroll_overtime_settlements.org_id IS 'pd:none — tenant identifier';
COMMENT ON COLUMN payroll_overtime_settlements.id IS 'pd:none — receipt identifier';
COMMENT ON COLUMN payroll_overtime_settlements.run_id IS 'pd:none — linked payroll run';
COMMENT ON COLUMN payroll_overtime_settlements.employee_id IS 'pd:personal — employee whose pay was reconciled';
COMMENT ON COLUMN payroll_overtime_settlements.revision IS 'pd:none — linked source revision';
COMMENT ON COLUMN payroll_overtime_settlements.work_date IS 'pd:personal — attendance date';
COMMENT ON COLUMN payroll_overtime_settlements.from_minutes IS 'pd:personal — worked interval start';
COMMENT ON COLUMN payroll_overtime_settlements.to_minutes IS 'pd:personal — worked interval end';
COMMENT ON COLUMN payroll_overtime_settlements.pay_component IS 'pd:personal — verified earning category';
COMMENT ON COLUMN payroll_overtime_settlements.entry_id IS 'pd:personal — original work entry';
COMMENT ON COLUMN payroll_overtime_settlements.evidence_kind IS 'pd:none — attendance decision source type';
COMMENT ON COLUMN payroll_overtime_settlements.evidence_id IS 'pd:personal — approving attendance decision';
COMMENT ON COLUMN payroll_overtime_settlements.imported_won IS 'pd:personal — imported gross component';
COMMENT ON COLUMN payroll_overtime_settlements.entitlement_won IS 'pd:personal — verified cumulative entitlement';
COMMENT ON COLUMN payroll_overtime_settlements.prior_won IS 'pd:personal — previous settlement';
COMMENT ON COLUMN payroll_overtime_settlements.due_won IS 'pd:personal — current settlement';
COMMENT ON COLUMN payroll_overtime_settlements.adjustment_won IS 'pd:personal — verified difference from the previous settlement or initial imported amount';
COMMENT ON COLUMN payroll_overtime_settlements.prior_id IS 'pd:personal — immediately preceding settlement receipt';
