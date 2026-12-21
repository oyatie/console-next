-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — rebuild the worklist rows of conversations a writer recorded without them.
-- contract-of: 20261221200000000
-- migration-backfill: Reconstruct outstanding replies from the immutable tenant ledger.
SET LOCAL lock_timeout = '2s';

-- For each conversation, the first customer message after the last response or resolution,
-- which is the row platform_request_waiting_sync keeps. Every tenant is read first and the
-- rows are numbered once, oldest wait first, so queue positions follow waiting time. New
-- messages wait for the rebuild (and it for messages in flight), so an answer that lands
-- meanwhile can never leave its conversation listed as waiting.
LOCK TABLE platform_request_events IN SHARE MODE;
DO $$
DECLARE
    tenant UUID;
    previous_org TEXT := current_setting('app.current_org', true);
BEGIN
    CREATE TEMP TABLE platform_request_waiting_rebuild (
        customer_id UUID, request_id UUID, waiting_since TIMESTAMPTZ
    ) ON COMMIT DROP;
    FOR tenant IN SELECT id FROM platform_list_organizations() LOOP
        PERFORM set_config('app.current_org', tenant::text, true);
        INSERT INTO platform_request_waiting_rebuild (customer_id, request_id, waiting_since)
        SELECT DISTINCT ON (e.request_id) e.org_id, e.request_id, e.created_at
        FROM platform_request_events e
        WHERE e.org_id = tenant AND NOT e.vendor AND e.action <> 'RESOLVE'
          AND NOT EXISTS (
              SELECT 1 FROM platform_request_events r
              WHERE r.org_id = e.org_id AND r.request_id = e.request_id
                AND r.revision > e.revision AND (r.vendor OR r.action = 'RESOLVE')
          )
        ORDER BY e.request_id, e.revision;
    END LOOP;
    PERFORM set_config('app.current_org', '00000000-0000-0000-0000-00000000face', true);
    INSERT INTO platform_request_waiting (customer_id, request_id, waiting_since)
    SELECT customer_id, request_id, waiting_since FROM platform_request_waiting_rebuild
    ORDER BY waiting_since, customer_id, request_id
    ON CONFLICT (customer_id, request_id) DO NOTHING;
    PERFORM set_config('app.current_org', COALESCE(previous_org, ''), true);
END;
$$;
