-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — register the settlement audits on the exit case and lifecycle trail topics.
SET LOCAL lock_timeout = '2s';

-- A settlement save that drafts nothing computes the package again and takes the case back to the settlement
-- step. It is recorded under its own action, so an open case page re-reads the case as it does for a draft.
INSERT INTO realtime_topic_map (target_type, action, resource_type, carries_id) VALUES
    ('employee_exit_case', 'employee.exit.settlement_recomputed', 'exit_case', true)
ON CONFLICT DO NOTHING;

-- A settlement draft, submit or recompute decides the case's severance items, as HQ confirmation decides its
-- items, so each wakes the trail the exit page shows, named without a record as HQ confirmation's are.
INSERT INTO realtime_topic_map (target_type, action, resource_type, carries_id)
SELECT 'employee_exit_case', action, resource, false
FROM (VALUES ('employee.exit.approval_draft'), ('employee.exit.settlement_recomputed')) a(action)
CROSS JOIN (VALUES ('lifecycle_case'), ('lifecycle_case_item')) r(resource)
ON CONFLICT DO NOTHING;
