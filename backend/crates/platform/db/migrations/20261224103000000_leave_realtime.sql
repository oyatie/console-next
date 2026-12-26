-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — what happens to a leave request reaches the pages open in other sessions.
SET LOCAL lock_timeout = '2s';

-- The hub never sends these rows as they stand: it turns each into one hint per account that may read the request.
INSERT INTO realtime_topic_map (target_type, action, resource_type, carries_id) VALUES
    ('leave_request', 'leave_request.create', 'leave_request', true),
    ('leave_request', 'leave_request.decide', 'leave_request', true),
    ('leave_request', 'leave_request.withdraw', 'leave_request', true),
    ('leave_request', 'leave_request.charge_resolve', 'leave_request', true),
    ('leave_request', 'leave_request.alternate_dates_proposed', 'leave_request', true)
ON CONFLICT DO NOTHING;
