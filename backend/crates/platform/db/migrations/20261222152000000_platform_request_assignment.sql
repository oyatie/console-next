-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand — Previous queue writers retain their original table and grants.
SET LOCAL lock_timeout = '2s';

-- One ordered sequence per uninterrupted wait. Older writers already delete
-- the parent on an answer or resolution. Even a tenant erasure or a reply
-- from the previous build removes the temporary assignment data.
-- console-gate: audited-table platform_request_assignments
CREATE TABLE platform_request_assignments (
    org_id UUID NOT NULL DEFAULT '00000000-0000-0000-0000-00000000face'::uuid
        REFERENCES organizations(id) ON DELETE RESTRICT
        CHECK (org_id = '00000000-0000-0000-0000-00000000face'::uuid),
    position BIGINT NOT NULL REFERENCES platform_request_waiting(position) ON DELETE CASCADE,
    revision INTEGER NOT NULL CHECK (revision > 0),
    actor_id UUID NOT NULL REFERENCES users(id) ON DELETE RESTRICT,
    claimed BOOLEAN NOT NULL,
    PRIMARY KEY (position, revision)
);
REVOKE ALL ON platform_request_assignments FROM PUBLIC, console_rt;
ALTER TABLE platform_request_assignments ENABLE ROW LEVEL SECURITY;
ALTER TABLE platform_request_assignments FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON platform_request_assignments
    USING (org_id = NULLIF(current_setting('app.current_org',true),'')::uuid)
    WITH CHECK (org_id = NULLIF(current_setting('app.current_org',true),'')::uuid);
GRANT SELECT, INSERT ON platform_request_assignments TO console_rt;
COMMENT ON TABLE platform_request_assignments IS 'pd:personal -- platform reply assignment transitions';
COMMENT ON COLUMN platform_request_assignments.org_id IS 'pd:none -- platform boundary';
COMMENT ON COLUMN platform_request_assignments.position IS 'pd:none -- waiting interval identifier';
COMMENT ON COLUMN platform_request_assignments.revision IS 'pd:none -- consecutive assignment version';
COMMENT ON COLUMN platform_request_assignments.actor_id IS 'pd:personal -- operator who claimed or released a reply';
COMMENT ON COLUMN platform_request_assignments.claimed IS 'pd:none -- whether an operator is handling the reply';
