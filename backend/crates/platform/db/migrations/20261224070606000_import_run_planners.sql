-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
SET LOCAL lock_timeout = '2s';

-- Whoever planned an import keeps their own line out of it, also when somebody else applies it.
ALTER TABLE data_import_runs ADD COLUMN planned_by UUID[] NOT NULL DEFAULT '{}';
COMMENT ON COLUMN data_import_runs.planned_by IS 'pd:personal — accounts whose dry run planned this import';
