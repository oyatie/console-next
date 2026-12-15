-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
SET LOCAL lock_timeout = '2s';

-- A rolled-back import forgets the column labels and cell values it mapped, so the same file
-- is read afresh: a wrong mapping is not offered again as remembered. Memory is a convenience
-- cache, not a record; the run keeps its own mapping profile and decisions. The tables'
-- org_isolation policies name no command, so they already cover DELETE.
-- Rollback: REVOKE DELETE ON import_column_memory, import_value_memory FROM console_rt;
GRANT DELETE ON import_column_memory, import_value_memory TO console_rt;
