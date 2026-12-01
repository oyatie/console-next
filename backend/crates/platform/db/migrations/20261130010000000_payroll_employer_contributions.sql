-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — bind active monthly employer assessments across payroll runs and expose their immutable calculation snapshots.
-- contract-of: 20261129141000000
SET LOCAL lock_timeout = '2s';

ALTER TABLE payroll_draft_lines ADD COLUMN employer_assessment_month DATE,
    ADD COLUMN employer_assessment_entity_id UUID, ADD COLUMN employer_assessment_workplace_id UUID;
COMMENT ON COLUMN payroll_draft_lines.employer_assessment_entity_id IS 'pd:personal — establishment owner on the verified employee assessment';
COMMENT ON COLUMN payroll_draft_lines.employer_assessment_workplace_id IS 'pd:personal — establishment on the verified employee assessment';
ALTER TABLE payroll_line_calculations ADD COLUMN employer_contributions JSONB;
COMMENT ON COLUMN payroll_draft_lines.employer_assessment_month IS 'pd:personal — employee-linked insurance assessment period';
COMMENT ON COLUMN payroll_line_calculations.employer_contributions IS 'pd:personal — employee-linked employer premium and establishment receipt';

CREATE UNIQUE INDEX payroll_active_monthly_employer_assessment
    ON payroll_draft_lines (org_id,employee_id,employer_assessment_entity_id,employer_assessment_workplace_id,employer_assessment_month)
    WHERE employer_assessment_month IS NOT NULL AND calculation_status <> 'VOID';

CREATE OR REPLACE VIEW payroll_current_line_calculations WITH (security_invoker=true) AS
SELECT c.* FROM payroll_line_calculations c
JOIN payroll_draft_lines l ON (l.org_id,l.run_id,l.id)=(c.org_id,c.run_id,c.line_id)
JOIN (
    SELECT org_id,run_id,max(version) AS version FROM payroll_line_calculations GROUP BY org_id,run_id
) latest ON (latest.org_id,latest.run_id,latest.version)=(c.org_id,c.run_id,c.version)
WHERE l.calculation_status IN ('READY_FOR_REVIEW','APPROVED','ISSUED');

GRANT INSERT (employer_contributions) ON public.payroll_line_calculations TO console_rt;
GRANT UPDATE (employer_assessment_month, employer_assessment_entity_id, employer_assessment_workplace_id) ON public.payroll_draft_lines TO console_rt;
