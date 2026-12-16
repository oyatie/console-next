-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — widen the value memory's field check so a picked legal entity can be remembered, keeping every prior field.
-- contract-of: 0296
SET LOCAL lock_timeout = '2s';

-- The import's value memory also keeps the legal entity an operator picked for a company cell, so the
-- next file that names the company the same way is answered the same, without asking again. Widening
-- the field list only: a binary that predates it reads no 'company' row (its reader skips fields it
-- does not know) and writes none, and every existing row stays valid.
-- Rollback: DELETE FROM import_value_memory WHERE field = 'company'; then restore the five-field check.
ALTER TABLE import_value_memory DROP CONSTRAINT import_value_memory_field_check;
ALTER TABLE import_value_memory ADD CONSTRAINT import_value_memory_field_check CHECK (field IN (
    'org_unit', 'workplace', 'employment_type', 'employment_status', 'leave_type', 'company'));
