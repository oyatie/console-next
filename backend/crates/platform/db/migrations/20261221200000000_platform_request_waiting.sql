-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
SET LOCAL lock_timeout = '2s';

-- A derived, platform-only worklist: one row per conversation awaiting a vendor response.
-- Message bodies and sender identities never leave platform_request_events. The request
-- writer keeps it in the same transaction through platform_request_waiting_sync; rows for
-- conversations a writer recorded without it are rebuilt by the pending contract half.
-- console-gate: audited-table platform_request_waiting
CREATE TABLE platform_request_waiting (
    org_id UUID NOT NULL DEFAULT '00000000-0000-0000-0000-00000000face'::uuid
        REFERENCES organizations(id) ON DELETE RESTRICT
        CHECK (org_id = '00000000-0000-0000-0000-00000000face'::uuid),
    position BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    customer_id UUID NOT NULL,
    request_id UUID NOT NULL,
    waiting_since TIMESTAMPTZ NOT NULL,
    UNIQUE (customer_id, request_id),
    FOREIGN KEY (customer_id, request_id) REFERENCES platform_request_events(org_id, id) ON DELETE CASCADE,
    CHECK (customer_id <> org_id)
);
REVOKE ALL ON platform_request_waiting FROM PUBLIC, console_rt;
ALTER TABLE platform_request_waiting ENABLE ROW LEVEL SECURITY;
ALTER TABLE platform_request_waiting FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON platform_request_waiting
    USING (org_id = NULLIF(current_setting('app.current_org',true),'')::uuid)
    WITH CHECK (org_id = NULLIF(current_setting('app.current_org',true),'')::uuid);
GRANT SELECT, INSERT, DELETE ON platform_request_waiting TO console_rt;

-- Reads the event under the caller's tenant, then switches to the platform boundary only
-- for the derived write and restores the caller. No elevation, no dynamic SQL.
CREATE FUNCTION platform_request_waiting_sync(p_customer UUID, p_event UUID) RETURNS VOID
LANGUAGE plpgsql SECURITY INVOKER
SET search_path = pg_catalog, public, pg_temp
AS $$
DECLARE
    previous_org TEXT := current_setting('app.current_org', true);
    answered BOOLEAN;
    conversation UUID;
    at TIMESTAMPTZ;
BEGIN
    SELECT e.vendor OR e.action = 'RESOLVE', e.request_id, e.created_at INTO STRICT answered, conversation, at
    FROM public.platform_request_events e WHERE e.org_id = p_customer AND e.id = p_event;
    PERFORM set_config('app.current_org', '00000000-0000-0000-0000-00000000face', true);
    IF answered THEN
        DELETE FROM public.platform_request_waiting
        WHERE customer_id = p_customer AND request_id = conversation;
    ELSE
        INSERT INTO public.platform_request_waiting (customer_id, request_id, waiting_since)
        VALUES (p_customer, conversation, at)
        ON CONFLICT (customer_id, request_id) DO NOTHING;
    END IF;
    PERFORM set_config('app.current_org', COALESCE(previous_org, ''), true);
END;
$$;

COMMENT ON TABLE platform_request_waiting IS 'pd:none -- derived reply worklist for platform operators';
COMMENT ON COLUMN platform_request_waiting.org_id IS 'pd:none -- platform boundary';
COMMENT ON COLUMN platform_request_waiting.position IS 'pd:none -- stable queue cursor';
COMMENT ON COLUMN platform_request_waiting.customer_id IS 'pd:none -- customer organization identifier';
COMMENT ON COLUMN platform_request_waiting.request_id IS 'pd:none -- customer-scoped request receipt';
COMMENT ON COLUMN platform_request_waiting.waiting_since IS 'pd:none -- first unanswered submission time';
