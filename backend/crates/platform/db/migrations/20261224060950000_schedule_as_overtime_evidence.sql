-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — loosens one check: a settlement may also name the schedule that approved its hours; every write an older binary makes still satisfies it.
-- contract-of: 20261129140000000
-- Rollback: an older application never writes the new kind and refuses to approve a run that already names it.
SET LOCAL lock_timeout = '2s';
ALTER TABLE payroll_overtime_settlements DROP CONSTRAINT payroll_overtime_settlements_evidence_kind_check;
ALTER TABLE payroll_overtime_settlements ADD CONSTRAINT payroll_overtime_settlements_evidence_kind_check
    CHECK (evidence_kind IN ('DECISION','EXCEPTION_RESOLUTION','SCHEDULE'));
