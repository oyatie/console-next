-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
SET LOCAL lock_timeout = '2s';

-- The requester or a vendor operator can remove a conversation's text. The receipts, the
-- order and the audit trail stay; only the text becomes the fixed tombstone. The events stay
-- append-only for the runtime role: the one change it can make is this function's.
ALTER TABLE platform_request_events ADD COLUMN redacted_at TIMESTAMPTZ
    CHECK (redacted_at IS NULL OR (message = '[redacted]'));
ALTER TABLE platform_request_events ADD COLUMN redacted_by UUID;
COMMENT ON COLUMN platform_request_events.redacted_at IS 'pd:none -- time the conversation text was removed';
COMMENT ON COLUMN platform_request_events.redacted_by IS 'pd:personal -- account that removed the conversation text';

-- Replaces the text of one conversation of the armed tenant and returns how many messages
-- changed. It takes no arguments, so only the runtime role may run it from the start: the
-- caller sets app.redact_request and app.redact_actor, and app.redact_requester to reach only
-- that requester's own conversation (empty for staff), in the same transaction.
CREATE FUNCTION platform_request_redact() RETURNS INTEGER
LANGUAGE plpgsql VOLATILE SECURITY DEFINER SET search_path = pg_catalog, public, pg_temp AS $$
DECLARE
    v_org UUID := NULLIF(current_setting('app.current_org', true), '')::uuid;
    v_request UUID := NULLIF(current_setting('app.redact_request', true), '')::uuid;
    v_requester UUID := NULLIF(current_setting('app.redact_requester', true), '')::uuid;
    v_actor UUID := NULLIF(current_setting('app.redact_actor', true), '')::uuid;
    v_removed INTEGER;
BEGIN
    IF v_org IS NULL OR v_request IS NULL OR v_actor IS NULL THEN
        RAISE EXCEPTION 'redaction needs an armed tenant, a request and an actor' USING ERRCODE = '42501';
    END IF;
    UPDATE public.platform_request_events
       SET message = '[redacted]', redacted_at = clock_timestamp(), redacted_by = v_actor
     WHERE org_id = v_org AND request_id = v_request AND redacted_at IS NULL
       AND (v_requester IS NULL OR requester_id = v_requester);
    GET DIAGNOSTICS v_removed = ROW_COUNT;
    RETURN v_removed;
END;
$$;
REVOKE ALL ON FUNCTION platform_request_redact() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION platform_request_redact() TO console_rt;
