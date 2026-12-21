-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — Add an event trigger and rebuild the outstanding support receipts.
-- contract-of: 20261221160000000
-- migration-backfill: Reconstruct outstanding replies from the immutable tenant ledger.
SET LOCAL lock_timeout = '2s';

-- A derived, platform-only worklist. Message bodies and sender identities never
-- leave platform_request_events. One row per unanswered conversation.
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

-- Keep old and new writers consistent during rollout. Switch context only for
-- the derived write and restore the caller before any subsequent trigger runs.
-- No elevation, tenant reads or dynamic SQL.
CREATE FUNCTION platform_request_waiting_sync() RETURNS TRIGGER
LANGUAGE plpgsql SECURITY INVOKER
SET search_path = pg_catalog, public, pg_temp
AS $$
DECLARE previous_org TEXT := current_setting('app.current_org', true);
BEGIN
    PERFORM set_config('app.current_org', '00000000-0000-0000-0000-00000000face', true);
    IF NEW.vendor OR NEW.action = 'RESOLVE' THEN
        DELETE FROM public.platform_request_waiting
        WHERE customer_id = NEW.org_id AND request_id = NEW.request_id;
    ELSE
        INSERT INTO public.platform_request_waiting (customer_id, request_id, waiting_since)
        VALUES (NEW.org_id, NEW.request_id, NEW.created_at)
        ON CONFLICT (customer_id, request_id) DO NOTHING;
    END IF;
    PERFORM set_config('app.current_org', COALESCE(previous_org, ''), true);
    RETURN NULL;
END;
$$;
REVOKE ALL ON FUNCTION platform_request_waiting_sync() FROM PUBLIC;
CREATE TRIGGER platform_request_waiting_change AFTER INSERT ON platform_request_events
    FOR EACH ROW EXECUTE FUNCTION platform_request_waiting_sync();

-- The trigger installation holds a writer lock until commit. For each customer,
-- keep the first unanswered message after the last response or resolution.
DO $$
DECLARE
    tenant UUID;
    previous_org TEXT := current_setting('app.current_org', true);
BEGIN
    FOR tenant IN SELECT id FROM platform_list_organizations() LOOP
        PERFORM set_config('app.current_org', tenant::text, true);
        INSERT INTO platform_request_waiting (customer_id, request_id, waiting_since)
        SELECT e.org_id, e.request_id, e.created_at
        FROM platform_request_events e
        WHERE e.org_id = tenant AND NOT e.vendor AND e.action <> 'RESOLVE'
          AND NOT EXISTS (
              SELECT 1 FROM platform_request_events r
              WHERE r.org_id = e.org_id AND r.request_id = e.request_id
                AND r.revision > e.revision AND (r.vendor OR r.action = 'RESOLVE')
          )
        ORDER BY e.created_at, e.revision
        ON CONFLICT (customer_id, request_id) DO NOTHING;
    END LOOP;
    PERFORM set_config('app.current_org', COALESCE(previous_org, ''), true);
END;
$$;
ALTER TABLE platform_request_waiting ENABLE ROW LEVEL SECURITY;
ALTER TABLE platform_request_waiting FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON platform_request_waiting
    USING (org_id = NULLIF(current_setting('app.current_org',true),'')::uuid)
    WITH CHECK (org_id = NULLIF(current_setting('app.current_org',true),'')::uuid);
GRANT SELECT, INSERT, DELETE ON platform_request_waiting TO console_rt;
COMMENT ON TABLE platform_request_waiting IS 'pd:none -- derived reply worklist for platform operators';
COMMENT ON COLUMN platform_request_waiting.org_id IS 'pd:none -- platform boundary';
COMMENT ON COLUMN platform_request_waiting.position IS 'pd:none -- stable queue cursor';
COMMENT ON COLUMN platform_request_waiting.customer_id IS 'pd:none -- customer organization identifier';
COMMENT ON COLUMN platform_request_waiting.request_id IS 'pd:none -- customer-scoped request receipt';
COMMENT ON COLUMN platform_request_waiting.waiting_since IS 'pd:none -- first unanswered submission time';
