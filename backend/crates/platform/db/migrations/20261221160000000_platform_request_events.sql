-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
SET LOCAL lock_timeout = '2s';

-- console-gate: audited-table platform_request_events
CREATE TABLE platform_request_events (
    org_id UUID NOT NULL REFERENCES organizations(id) ON DELETE RESTRICT,
    id UUID NOT NULL,
    request_id UUID NOT NULL,
    revision INTEGER NOT NULL CHECK (revision > 0),
    requester_id UUID NOT NULL,
    actor_id UUID NOT NULL,
    vendor BOOLEAN NOT NULL,
    category TEXT NOT NULL CHECK (category IN ('SUPPORT', 'FEATURE')),
    action TEXT NOT NULL CHECK (action IN ('OPEN', 'REPLY', 'RESOLVE', 'REOPEN')),
    message TEXT NOT NULL CHECK (char_length(message) BETWEEN 1 AND 2000 AND btrim(message) <> ''),
    created_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (org_id, id),
    UNIQUE (org_id, request_id, revision),
    FOREIGN KEY (requester_id, org_id) REFERENCES users(id, org_id) ON DELETE RESTRICT,
    CHECK (vendor OR requester_id = actor_id),
    CHECK ((revision = 1 AND action = 'OPEN' AND id = request_id AND NOT vendor)
        OR (revision > 1 AND action <> 'OPEN' AND id <> request_id))
);
CREATE INDEX platform_request_owner ON platform_request_events (org_id, requester_id, created_at DESC, id DESC);
CREATE INDEX platform_request_queue ON platform_request_events (org_id, created_at DESC, id DESC);
ALTER TABLE platform_request_events ENABLE ROW LEVEL SECURITY;
ALTER TABLE platform_request_events FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON platform_request_events
    USING (org_id = NULLIF(current_setting('app.current_org',true),'')::uuid)
    WITH CHECK (org_id = NULLIF(current_setting('app.current_org',true),'')::uuid);
REVOKE ALL ON platform_request_events FROM PUBLIC, console_rt;
GRANT SELECT, INSERT ON platform_request_events TO console_rt;

COMMENT ON TABLE platform_request_events IS 'pd:personal -- tenant-submitted requests and vendor replies';
COMMENT ON COLUMN platform_request_events.org_id IS 'pd:none -- tenant boundary';
COMMENT ON COLUMN platform_request_events.id IS 'pd:none -- idempotent submission receipt';
COMMENT ON COLUMN platform_request_events.request_id IS 'pd:none -- first event in a conversation';
COMMENT ON COLUMN platform_request_events.revision IS 'pd:none -- ordered conversation version';
COMMENT ON COLUMN platform_request_events.requester_id IS 'pd:personal -- original requester account';
COMMENT ON COLUMN platform_request_events.actor_id IS 'pd:personal -- author of this event';
COMMENT ON COLUMN platform_request_events.vendor IS 'pd:none -- vendor response indicator';
COMMENT ON COLUMN platform_request_events.category IS 'pd:none -- request type';
COMMENT ON COLUMN platform_request_events.action IS 'pd:none -- transition';
COMMENT ON COLUMN platform_request_events.message IS 'pd:personal -- explicit customer message or response';
COMMENT ON COLUMN platform_request_events.created_at IS 'pd:none -- event time';
