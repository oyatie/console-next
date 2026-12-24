-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — drop the slow snapshot check; the one beside it accepts and refuses the same snapshots.
-- contract-of: 0333
SET LOCAL lock_timeout = '2s';
ALTER TABLE audit_events DROP CONSTRAINT audit_events_decision_snapshot_check;
