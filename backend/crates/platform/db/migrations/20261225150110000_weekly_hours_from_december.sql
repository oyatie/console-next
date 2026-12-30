-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
-- migration-backfill: one row that names the first month of the weekly 40-hour rule moves back to December 2026.
-- The owner decided that work past 40 hours a week counts as overtime from December 2026. The step that
-- made the row wrote the month it ran in, which is later on a database upgraded in January. An earlier month stays.
-- A month closed before the rule arrived keeps its figures whatever stands here: its close says which rule it had.
SET LOCAL lock_timeout = '2s';

UPDATE attendance_recognition_rules SET effective_month = DATE '2026-12-01'
WHERE rule_version = 'ATTENDANCE_RECOGNITION_V2' AND effective_month > DATE '2026-12-01';
