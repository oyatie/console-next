-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — register the go-live audit on the existing tenant-wide policy hint.
SET LOCAL lock_timeout = '2s';

-- Go-live puts every grant that waited for it in force. Its `tenant` hint reaches only organization readers, so a
-- grantee's open session kept the access it had in setup. The tenant-wide policy hint reaches every signed-in
-- session of the tenant, which re-reads its own access.
INSERT INTO realtime_topic_map (target_type, action, resource_type, carries_id)
VALUES ('tenant', 'tenant.go_live', 'tenant_settings', false)
ON CONFLICT DO NOTHING;
