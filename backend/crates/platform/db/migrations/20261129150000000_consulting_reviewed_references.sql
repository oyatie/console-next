-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — Permit scoped insertion of reviewed source snapshots.
-- contract-of: 0174
-- Reference snapshots are immutable; the API derives org, actor and version from authorized sources.
SET LOCAL lock_timeout = '2s';
GRANT INSERT (org_id, source_kind, source_id, source_version, evaluated_by) ON consulting_reference_bindings TO console_rt;
