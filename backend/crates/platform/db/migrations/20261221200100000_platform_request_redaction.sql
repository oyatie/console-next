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

-- Replaces the text of the armed tenant's conversation (only a requester's own when one is
-- named) and returns how many messages changed. Execution is narrowed to the runtime role by
-- the pending contract half.
CREATE FUNCTION platform_request_redact(p_org UUID, p_request UUID, p_requester UUID, p_actor UUID)
RETURNS INTEGER
LANGUAGE plpgsql SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
AS $$
DECLARE removed INTEGER;
BEGIN
    IF p_org IS DISTINCT FROM NULLIF(current_setting('app.current_org', true), '')::uuid THEN
        RAISE EXCEPTION 'redaction outside the armed tenant' USING ERRCODE = '42501';
    END IF;
    UPDATE public.platform_request_events
       SET message = '[redacted]', redacted_at = clock_timestamp(), redacted_by = p_actor
     WHERE org_id = p_org AND request_id = p_request AND redacted_at IS NULL
       AND (p_requester IS NULL OR requester_id = p_requester);
    GET DIAGNOSTICS removed = ROW_COUNT;
    RETURN removed;
END;
$$;
GRANT EXECUTE ON FUNCTION platform_request_redact(UUID, UUID, UUID, UUID) TO console_rt;
