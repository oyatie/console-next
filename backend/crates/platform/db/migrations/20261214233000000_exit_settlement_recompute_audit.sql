-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — register the settlement recompute audit on the existing exit case topic.
SET LOCAL lock_timeout = '2s';

-- A settlement save that drafts nothing computes the package again and takes the case back to the settlement
-- step. It is recorded under its own action, so an open case page re-reads the case as it does for a draft.
INSERT INTO realtime_topic_map (target_type, action, resource_type, carries_id) VALUES
    ('employee_exit_case', 'employee.exit.settlement_recomputed', 'exit_case', true)
ON CONFLICT DO NOTHING;
