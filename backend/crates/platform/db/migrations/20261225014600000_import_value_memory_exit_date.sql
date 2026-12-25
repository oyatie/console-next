-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — widen the value memory's field check so what a heading's exit date means can be remembered, keeping every prior field.
-- contract-of: 0296
SET LOCAL lock_timeout = '2s';

-- The import's value memory also keeps what an operator said of an exit date that stands while another
-- exit column is blank: which day its heading holds, or that the people stay. Widening the field list
-- only: a binary that predates it reads no 'exit_date' row (its reader skips fields it does not know)
-- and writes none, and every existing row stays valid.
-- Rollback: DELETE FROM import_value_memory WHERE field = 'exit_date'; then restore the six-field check.
ALTER TABLE import_value_memory DROP CONSTRAINT import_value_memory_field_check;
ALTER TABLE import_value_memory ADD CONSTRAINT import_value_memory_field_check CHECK (field IN (
    'org_unit', 'workplace', 'employment_type', 'employment_status', 'leave_type', 'company',
    'exit_date'));
