-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — map the org-change return and head appointment audit actions to realtime topics
SET LOCAL lock_timeout = '2s';

INSERT INTO realtime_topic_map (target_type, action, resource_type, carries_id)
VALUES
    ('org_change_approval_step', 'org_change.step.return', 'org_change', false),
    ('org_unit', 'org_unit.head_appoint', 'org_unit', true),
    ('org_unit', 'org_unit.head_end', 'org_unit', true),
    ('workplace', 'workplace.head_appoint', 'workplace', true),
    ('workplace', 'workplace.head_end', 'workplace', true)
ON CONFLICT DO NOTHING;
