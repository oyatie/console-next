-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand — expose only the current successful calculation to payroll lifecycle consumers.
SET LOCAL lock_timeout = '2s';
CREATE VIEW payroll_current_line_calculations WITH (security_invoker=true) AS
SELECT c.* FROM payroll_line_calculations c
JOIN payroll_draft_lines l ON (l.org_id,l.run_id,l.id)=(c.org_id,c.run_id,c.line_id)
JOIN (
    SELECT org_id,run_id,max(version) AS version FROM payroll_line_calculations GROUP BY org_id,run_id
) latest ON (latest.org_id,latest.run_id,latest.version)=(c.org_id,c.run_id,c.version)
WHERE l.calculation_status IN ('READY_FOR_REVIEW','APPROVED','ISSUED');
GRANT SELECT ON payroll_current_line_calculations TO console_rt;
