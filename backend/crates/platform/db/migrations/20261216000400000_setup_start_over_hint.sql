-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — register the start-over audit on the existing tenant-wide change hint.
--
-- Rollback rehearsal (an older release on this schema): its binary never writes org.setup_reset, so the row maps
-- nothing for it. Rollback: DELETE FROM realtime_topic_map WHERE action = 'org.setup_reset'.
SET LOCAL lock_timeout = '2s';

-- A start-over job's end (done or failed) is one org.setup_reset audit event: the tenant hint makes every open screen
-- of the tenant, the start-over dialog included, read again.
INSERT INTO realtime_topic_map (target_type, action, resource_type, carries_id)
VALUES ('organization', 'org.setup_reset', 'tenant', false)
ON CONFLICT DO NOTHING;
