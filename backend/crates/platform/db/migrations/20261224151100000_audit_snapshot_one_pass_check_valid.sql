-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — check the rows already there against the second snapshot check; every one of them passed the same rule when it was written.
-- contract-of: 0333
SET LOCAL lock_timeout = '2s';
-- Reads the whole table while others go on reading and writing it, so it may take longer than a migration usually has.
SET LOCAL statement_timeout = '15min';
ALTER TABLE audit_events VALIDATE CONSTRAINT audit_events_decision_snapshot_versions_check;
