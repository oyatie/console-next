-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — check the rows already there against the second snapshot check; every one of them passed the same rule when it was written.
-- contract-of: 0333
SET LOCAL lock_timeout = '2s';
-- Reads the whole table while others go on reading and writing it, so it may take longer than a migration usually has,
-- but not as long as the ten minutes the job has for all of them: a job that ends first leaves the reading behind.
-- Cut, it is undone alone: the check stays unvalidated beside the old one, and the next start takes it up again.
SET LOCAL statement_timeout = '5min';
ALTER TABLE audit_events VALIDATE CONSTRAINT audit_events_decision_snapshot_versions_check;
