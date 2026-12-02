-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — register the rights-request audits on the existing account inbox hint.
SET LOCAL lock_timeout = '2s';

-- A filed rights request (or an objection) enters the inbox of whoever may decide it, and a decision or a
-- postponement changes or clears it there. Nothing told an open inbox, so a handler looking at it missed a request
-- whose legal clock runs. The inbox hint names no record and makes each session re-read only its own inbox.
INSERT INTO realtime_topic_map (target_type, action, resource_type, carries_id) VALUES
    ('privacy_rights_request', 'privacy_request.received', 'inbox', false),
    ('privacy_rights_request', 'privacy_request.objection_received', 'inbox', false),
    ('privacy_rights_request', 'privacy_request.decided', 'inbox', false),
    ('privacy_rights_request', 'privacy_request.postponed', 'inbox', false)
ON CONFLICT DO NOTHING;
