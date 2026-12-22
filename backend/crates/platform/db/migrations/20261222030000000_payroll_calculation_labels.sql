-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
-- A payslip prints the unit and title the person held at the period end, as the calculation
-- resolved them, not whatever they are when it is issued. A row an earlier release wrote has
-- no labels_as_of; issuance reads today's labels for it.
SET LOCAL lock_timeout = '2s';

ALTER TABLE payroll_line_calculations ADD COLUMN labels_as_of DATE NULL;
ALTER TABLE payroll_line_calculations ADD COLUMN org_unit_label TEXT NULL;
ALTER TABLE payroll_line_calculations ADD COLUMN org_unit_revision BIGINT NULL CHECK (org_unit_revision IS NULL OR (org_unit_revision >= 1));
ALTER TABLE payroll_line_calculations ADD COLUMN position_label TEXT NULL;
COMMENT ON COLUMN payroll_line_calculations.labels_as_of IS 'pd:none — the date the unit and title labels were resolved for: the run period end';
COMMENT ON COLUMN payroll_line_calculations.org_unit_label IS 'pd:personal — the unit the person belonged to on labels_as_of, as named then; combinable personal identifier';
COMMENT ON COLUMN payroll_line_calculations.org_unit_revision IS 'pd:none — the unit revision the label was read from';
COMMENT ON COLUMN payroll_line_calculations.position_label IS 'pd:personal — the title the person held on labels_as_of; combinable personal identifier';

GRANT INSERT (labels_as_of, org_unit_label, org_unit_revision, position_label) ON public.payroll_line_calculations TO console_rt;
