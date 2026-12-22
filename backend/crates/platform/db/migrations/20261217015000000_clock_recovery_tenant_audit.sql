-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — a new trigger on clock_recovery_requests copies each open, approval and application into the target tenant's audit trail, and a new function purges unapplied requests after 24 hours and records each expiry in both trails; no column, row or existing writer changes, so a binary from before this release runs unchanged.
SET LOCAL lock_timeout = '2s';

-- The tenant's audit trail shows platform staff opening, approving and applying a
-- recovery of its attendance, in the transaction that makes each change, whichever
-- writer makes it. The row names the request only: no proof, employee or day. It shows
-- the vendor's name as the actor, never the operator's: the tenant cannot resolve that account.
CREATE FUNCTION audit_clock_recovery_in_tenant() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path=public,pg_temp AS $$
DECLARE prior_org text := current_setting('app.current_org', true); step text; actor uuid;
    vendor constant text := (SELECT left(name,200) FROM organizations WHERE id=NEW.org_id);
BEGIN
    IF TG_OP='INSERT' THEN step:='open'; actor:=NEW.requested_by;
    ELSIF OLD.approved_at IS NULL AND NEW.approved_at IS NOT NULL THEN step:='approve'; actor:=NEW.approved_by;
    ELSIF OLD.applied_at IS NULL AND NEW.applied_at IS NOT NULL THEN step:='apply';
    ELSE RETURN NULL;
    END IF;
    PERFORM set_config('app.current_org',NEW.target_org_id::text,true);
    -- An explicit source keeps a caller's command context from claiming this row. The
    -- write time, not the transaction's start, keeps a long apply from landing behind
    -- audit rows that are already sealed.
    INSERT INTO audit_events (org_id, actor, action, target_type, target_id, after_snap,
        trace_id, span_id, occurred_at, created_at, actor_display,
        principal_type, actor_kind, source, outcome)
    VALUES (NEW.target_org_id, actor, 'platform.clock_recovery.'||step, 'clock_recovery_request', NEW.id::text,
        CASE WHEN step='apply' THEN jsonb_build_object('restored_events',NEW.missing_events,
            'invalidated_lines',NEW.invalidated_lines) END,
        replace(gen_random_uuid()::text,'-',''), left(replace(gen_random_uuid()::text,'-',''),16),
        clock_timestamp(), clock_timestamp(), vendor,
        CASE WHEN actor IS NULL THEN 'SYSTEM' ELSE 'SUPPORT_OPERATOR' END,
        CASE WHEN actor IS NULL THEN 'SYSTEM' ELSE 'SUPPORT_OPERATOR' END,
        CASE WHEN actor IS NULL THEN 'SYSTEM' ELSE 'API' END, 'ALLOWED');
    PERFORM set_config('app.current_org',coalesce(prior_org,''),true);
    RETURN NULL;
END $$;
REVOKE ALL ON FUNCTION audit_clock_recovery_in_tenant() FROM PUBLIC;
CREATE TRIGGER audit_clock_recovery_in_tenant AFTER INSERT OR UPDATE ON clock_recovery_requests
    FOR EACH ROW EXECUTE FUNCTION audit_clock_recovery_in_tenant();

-- A request not applied within its 24 hours can no longer be approved or applied.
-- It goes, with its employee and day; the platform's and the tenant's audit trails
-- each record the expiry. An erased tenant has no trail left, so only the platform's
-- records that one. Applied requests stay as the receipt.
CREATE FUNCTION purge_expired_clock_recovery_requests() RETURNS bigint
LANGUAGE plpgsql SECURITY DEFINER SET search_path=public,pg_temp AS $$
DECLARE
    prior_org text := current_setting('app.current_org', true);
    platform_org constant uuid := '00000000-0000-0000-0000-00000000face';
    expired record;
    vendor text;
    trail uuid;
    purged bigint := 0;
BEGIN
    PERFORM set_config('app.current_org',platform_org::text,true);
    SELECT left(name,200) INTO vendor FROM organizations WHERE id=platform_org;
    FOR expired IN SELECT id, target_org_id FROM clock_recovery_requests
        WHERE applied_at IS NULL AND opened_at <= clock_timestamp() - interval '24 hours'
        ORDER BY opened_at FOR UPDATE SKIP LOCKED
    LOOP
        DELETE FROM clock_recovery_requests WHERE id=expired.id;
        FOREACH trail IN ARRAY ARRAY[platform_org, expired.target_org_id] LOOP
            PERFORM set_config('app.current_org',trail::text,true);
            -- Locked, so a concurrent erase either waits for this row or has already removed the tenant.
            PERFORM 1 FROM organizations WHERE id=trail FOR KEY SHARE;
            CONTINUE WHEN NOT FOUND;
            INSERT INTO audit_events (org_id, action, target_type, target_id, after_snap,
                trace_id, span_id, occurred_at, created_at, actor_display,
                principal_type, actor_kind, source, outcome)
            VALUES (trail, 'platform.clock_recovery.expire', 'clock_recovery_request', expired.id::text,
                CASE WHEN trail=platform_org THEN jsonb_build_object('target_org_id',expired.target_org_id) END,
                replace(gen_random_uuid()::text,'-',''), left(replace(gen_random_uuid()::text,'-',''),16),
                clock_timestamp(), clock_timestamp(), vendor, 'SYSTEM', 'SYSTEM', 'SCHEDULER', 'ALLOWED');
        END LOOP;
        PERFORM set_config('app.current_org',platform_org::text,true);
        purged := purged + 1;
    END LOOP;
    PERFORM set_config('app.current_org',coalesce(prior_org,''),true);
    RETURN purged;
END $$;
REVOKE ALL ON FUNCTION purge_expired_clock_recovery_requests() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION purge_expired_clock_recovery_requests() TO console_rt;
