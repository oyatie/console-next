-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — map the one-call legal-entity assign to the entity and the people it placed.
SET LOCAL lock_timeout = '2s';

INSERT INTO realtime_topic_map (target_type, action, resource_type, carries_id) VALUES
    ('legal_entity', 'employment_assignment.assign_entity', 'legal_entity', true),
    ('legal_entity', 'employment_assignment.assign_entity', 'employee', false)
ON CONFLICT DO NOTHING;
