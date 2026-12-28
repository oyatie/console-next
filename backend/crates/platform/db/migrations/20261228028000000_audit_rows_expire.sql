-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — the append-only guard of the audit record admits emptying a row past its retention.
-- contract-of: 20261020052001000
SET LOCAL lock_timeout = '2s';

ALTER TABLE audit_events ADD COLUMN emptied_at TIMESTAMPTZ;
COMMENT ON COLUMN audit_events.emptied_at IS 'pd:none — when names, address and device were removed after the retention of the act';

-- The signed proof that the nightly job, and nobody else, emptied these rows: the hash each had when
-- it was sealed, and the hash it has since. The arrays run in parallel.
CREATE TABLE audit_expiries (
    id UUID PRIMARY KEY,
    org_id UUID NOT NULL REFERENCES organizations(id),
    rule TEXT NOT NULL CHECK (rule IN ('audit.access_log.retention', 'audit.permission_change.retention')),
    years INTEGER NOT NULL CHECK (years >= 2),
    emptied_at TIMESTAMPTZ NOT NULL,
    event_ids UUID[] NOT NULL,
    sealed_hashes BYTEA[] NOT NULL,
    emptied_hashes BYTEA[] NOT NULL,
    signature BYTEA NOT NULL,
    key_ref TEXT NOT NULL,
    CHECK (cardinality(event_ids) BETWEEN 1 AND 500
       AND cardinality(event_ids) = cardinality(sealed_hashes)
       AND cardinality(event_ids) = cardinality(emptied_hashes))
);
COMMENT ON COLUMN audit_expiries.id IS 'pd:none — entry id';
COMMENT ON COLUMN audit_expiries.org_id IS 'pd:none — company of the emptied rows';
COMMENT ON COLUMN audit_expiries.rule IS 'pd:none — setting that gives the retention';
COMMENT ON COLUMN audit_expiries.years IS 'pd:none — retention in force that night';
COMMENT ON COLUMN audit_expiries.emptied_at IS 'pd:none — time of the job';
COMMENT ON COLUMN audit_expiries.event_ids IS 'pd:none — emptied audit rows';
COMMENT ON COLUMN audit_expiries.sealed_hashes IS 'pd:none — hash of each row before it was emptied';
COMMENT ON COLUMN audit_expiries.emptied_hashes IS 'pd:none — hash of each row after it was emptied';
COMMENT ON COLUMN audit_expiries.signature IS 'pd:none — signature of the entry';
COMMENT ON COLUMN audit_expiries.key_ref IS 'pd:none — key that signed the entry';
CREATE INDEX audit_expiries_event_ids_idx ON audit_expiries USING gin (event_ids);
CREATE INDEX audit_expiries_org_idx ON audit_expiries (org_id);
ALTER TABLE audit_expiries ENABLE ROW LEVEL SECURITY;
ALTER TABLE audit_expiries FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON audit_expiries
    USING (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid)
    WITH CHECK (org_id = NULLIF(current_setting('app.current_org', true), '')::uuid);
GRANT SELECT, INSERT ON audit_expiries TO console_rt;

CREATE FUNCTION audit_expiries_append_only() RETURNS TRIGGER
LANGUAGE plpgsql SET search_path = public, pg_temp AS $$
BEGIN
    IF TG_OP = 'DELETE' AND tenant_erase_covers(OLD.org_id) THEN
        RETURN OLD;
    END IF;
    RAISE EXCEPTION 'audit_expiries is append-only: % is forbidden', TG_OP USING ERRCODE = '55000';
END $$;
REVOKE ALL ON FUNCTION audit_expiries_append_only() FROM PUBLIC;
CREATE TRIGGER trg_audit_expiries_append_only BEFORE UPDATE OR DELETE ON audit_expiries
    FOR EACH ROW EXECUTE FUNCTION audit_expiries_append_only();
CREATE TRIGGER trg_audit_expiries_no_truncate BEFORE TRUNCATE ON audit_expiries
    FOR EACH STATEMENT EXECUTE FUNCTION audit_events_no_truncate();

-- The two kinds of row a company sets a retention for. Every other act has none and is never emptied.
CREATE FUNCTION audit_row_rule(p_action TEXT, p_after JSONB) RETURNS TEXT
LANGUAGE sql IMMUTABLE PARALLEL SAFE SET search_path = pg_catalog AS $$
    SELECT CASE
        WHEN p_after ? 'self_read' THEN 'audit.access_log.retention'
        WHEN p_action ~ '^(access[.](grant|grants|role|invites|request)|access_review|policy[.](role|role_assignment|account)|users?|account_link)[.]'
            THEN 'audit.permission_change.retention'
    END
$$;

-- Ids, times, numbers and the values of code fields stay; every other text can hold a name and goes.
CREATE FUNCTION audit_without_text(p JSONB) RETURNS JSONB
LANGUAGE plpgsql IMMUTABLE PARALLEL SAFE SET search_path = public, pg_temp AS $$
BEGIN
    RETURN CASE jsonb_typeof(p)
        WHEN 'object' THEN (SELECT COALESCE(jsonb_object_agg(key,
                CASE WHEN jsonb_typeof(value) = 'string' AND key IN ('action', 'target_type', 'principal_type',
                    'export_purpose', 'reason_code', 'code', 'decision', 'outcome', 'status', 'kind', 'level',
                    'feature', 'permission', 'scope_kind', 'role_key', 'channel')
                THEN value ELSE audit_without_text(value) END), '{}') FROM jsonb_each(p))
        WHEN 'array' THEN (SELECT COALESCE(jsonb_agg(audit_without_text(value) ORDER BY n), '[]')
                FROM jsonb_array_elements(p) WITH ORDINALITY AS e(value, n))
        WHEN 'string' THEN CASE WHEN p #>> '{}' ~
                '^([0-9a-fA-F]{8}(-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12}|\d{4}-\d{2}-\d{2}([T ][0-9:.]+(Z|[+-]\d{2}(:?\d{2})?)?)?)$'
                THEN p ELSE 'null' END
        ELSE p
    END;
END $$;

CREATE FUNCTION audit_row_emptied(p_row audit_events, p_at TIMESTAMPTZ) RETURNS audit_events
LANGUAGE plpgsql IMMUTABLE SET search_path = public, pg_temp AS $$
BEGIN
    p_row.ip := NULL;
    p_row.user_agent := NULL;
    p_row.device := NULL;
    p_row.actor_display := NULL;
    p_row.reason := NULL;
    p_row.before_snap := audit_without_text(p_row.before_snap);
    p_row.after_snap := audit_without_text(p_row.after_snap);
    p_row.decision_snapshot := audit_without_text(p_row.decision_snapshot);
    p_row.emptied_at := p_at;
    RETURN p_row;
END $$;

CREATE OR REPLACE FUNCTION audit_events_immutable()
RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
    -- DELETE is never permitted under any circumstance.
    IF TG_OP = 'DELETE' THEN
        RAISE EXCEPTION
            'audit_events is append-only: % is forbidden (row id=%)',
            TG_OP, OLD.id;
    END IF;

    -- UPDATE: permit the sanctioned tenant-removal re-home (only the reference
    -- columns change, only when the DEFINER-armed GUC is on). Content is frozen.
    IF current_setting('app.audit_rehome', true) = 'on'
        AND NEW.id          IS NOT DISTINCT FROM OLD.id
        AND NEW.action      IS NOT DISTINCT FROM OLD.action
        AND NEW.target_type IS NOT DISTINCT FROM OLD.target_type
        AND NEW.target_id   IS NOT DISTINCT FROM OLD.target_id
        AND NEW.before_snap IS NOT DISTINCT FROM OLD.before_snap
        AND NEW.after_snap  IS NOT DISTINCT FROM OLD.after_snap
        AND NEW.trace_id    IS NOT DISTINCT FROM OLD.trace_id
        AND NEW.span_id     IS NOT DISTINCT FROM OLD.span_id
        AND NEW.occurred_at IS NOT DISTINCT FROM OLD.occurred_at
        AND NEW.created_at  IS NOT DISTINCT FROM OLD.created_at
    THEN
        IF OLD.org_id IS NOT NULL AND EXISTS (
            SELECT 1 FROM docs_evidence_legal_holds WHERE org_id = OLD.org_id AND status = 'ACTIVE'
        ) THEN
            RAISE EXCEPTION 'tenant % is under active legal hold: audit_events modification is forbidden',
                OLD.org_id
                USING ERRCODE = '55000',
                      CONSTRAINT = 'audit_legal_holds_active';
        END IF;
        RETURN NEW;
    END IF;

    -- Emptying a row past its retention removes exactly what audit_row_emptied names, once, and never
    -- within the shortest retention the law allows.
    IF current_setting('app.audit_empty', true) = 'on' AND OLD.emptied_at IS NULL AND NEW.emptied_at IS NOT NULL
        AND OLD.created_at < now() - interval '2 years'
        AND NEW IS NOT DISTINCT FROM audit_row_emptied(OLD, NEW.emptied_at)
    THEN
        RETURN NEW;
    END IF;

    RAISE EXCEPTION
        'audit_events is append-only: % is forbidden (row id=%)',
        TG_OP, OLD.id;
END;
$$;

-- Someone may still need the whole row: a finding or a piece of evidence names it, or its month is under review.
CREATE FUNCTION audit_row_held(p_org UUID, p_id UUID, p_at TIMESTAMPTZ) RETURNS BOOLEAN
LANGUAGE sql STABLE SET search_path = public, pg_temp AS $$
    SELECT EXISTS (SELECT 1 FROM governance_findings WHERE org_id = p_org AND source_audit_event_id = p_id
                    AND status IN ('OPEN', 'ESCALATED'))
        OR EXISTS (SELECT 1 FROM compliance_evidence_bindings WHERE org_id = p_org AND status <> 'REJECTED'
                    AND (source_audit_event_id = p_id
                         OR (evidence_target_type = 'audit_event' AND evidence_target_id = p_id::text)))
        OR EXISTS (SELECT 1 FROM audit_events s WHERE s.org_id = p_org AND s.action = 'access_log_review.start'
                    AND (s.after_snap #>> '{period,from}')::timestamptz <= p_at
                    AND (s.after_snap #>> '{period,to}')::timestamptz > p_at
                    AND NOT EXISTS (SELECT 1 FROM audit_events c WHERE c.org_id = p_org
                        AND c.action = 'access_log_review.complete' AND c.target_id = s.target_id))
$$;

-- shortcut: reads every row of the company past its retention once a night; index the rows not yet
-- emptied when that takes minutes.
CREATE FUNCTION audit_rows_due(p_rule TEXT, p_limit INTEGER, p_ids UUID[] DEFAULT NULL)
RETURNS TABLE (id UUID, years INTEGER)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public, pg_temp AS $$
    WITH company AS MATERIALIZED (
        SELECT o.id, company_retention_years(o.id, p_rule) AS years FROM organizations o
         WHERE o.id = NULLIF(current_setting('app.current_org', true), '')::uuid
           AND NOT EXISTS (SELECT 1 FROM docs_evidence_legal_holds h WHERE h.org_id = o.id AND h.status = 'ACTIVE'))
    SELECT a.id, c.years FROM company c JOIN audit_events a ON a.org_id = c.id
     WHERE a.emptied_at IS NULL AND (p_ids IS NULL OR a.id = ANY(p_ids))
       AND greatest(a.created_at, a.occurred_at) < now() - make_interval(years => c.years)
       AND audit_row_rule(a.action, a.after_snap) = p_rule
       AND NOT audit_row_held(c.id, a.id, a.created_at)
     ORDER BY a.created_at, a.id LIMIT p_limit
$$;

CREATE FUNCTION audit_empty_rows(p_rule TEXT, p_ids UUID[]) RETURNS TIMESTAMPTZ
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public, pg_temp AS $$
BEGIN
    IF (SELECT count(*) FROM audit_rows_due(p_rule, cardinality(p_ids), p_ids)) <> cardinality(p_ids) THEN
        RAISE EXCEPTION 'an audit row is not past its retention' USING ERRCODE = '55000';
    END IF;
    PERFORM set_config('app.audit_empty', 'on', true);
    UPDATE audit_events a SET (ip, user_agent, device, actor_display, reason, before_snap, after_snap,
            decision_snapshot, emptied_at) =
        (SELECT e.ip, e.user_agent, e.device, e.actor_display, e.reason, e.before_snap, e.after_snap,
                e.decision_snapshot, e.emptied_at FROM audit_row_emptied(a, now()) e)
     WHERE a.id = ANY(p_ids);
    PERFORM set_config('app.audit_empty', 'off', true);
    RETURN now();
END $$;

-- The rows of erased companies belong to no company and no sealed chain; the platform's own record says how many.
CREATE FUNCTION audit_empty_erased_rows() RETURNS BIGINT
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public, pg_temp AS $$
DECLARE
    emptied BIGINT;
BEGIN
    PERFORM set_config('app.audit_empty', 'on', true);
    UPDATE audit_events a SET (ip, user_agent, device, actor_display, reason, before_snap, after_snap,
            decision_snapshot, emptied_at) =
        (SELECT e.ip, e.user_agent, e.device, e.actor_display, e.reason, e.before_snap, e.after_snap,
                e.decision_snapshot, e.emptied_at FROM audit_row_emptied(a, now()) e)
     WHERE a.org_id IS NULL AND a.emptied_at IS NULL AND a.keep_until < now()
       AND a.created_at < now() - interval '2 years';
    GET DIAGNOSTICS emptied = ROW_COUNT;
    PERFORM set_config('app.audit_empty', 'off', true);
    IF emptied > 0 THEN
        INSERT INTO audit_events (org_id, action, target_type, target_id, after_snap, trace_id, span_id,
                occurred_at, principal_type, actor_kind, source, outcome)
        VALUES ('00000000-0000-0000-0000-00000000face', 'audit.rows.emptied', 'audit_events', 'erased_companies',
                jsonb_build_object('rows', emptied), replace(gen_random_uuid()::text, '-', ''),
                left(replace(gen_random_uuid()::text, '-', ''), 16), now(), 'SYSTEM', 'SYSTEM', 'SYSTEM', 'ALLOWED');
    END IF;
    RETURN emptied;
END $$;
REVOKE ALL ON FUNCTION audit_row_rule(TEXT, JSONB), audit_without_text(JSONB), audit_row_emptied(audit_events, TIMESTAMPTZ),
    audit_row_held(UUID, UUID, TIMESTAMPTZ), audit_rows_due(TEXT, INTEGER, UUID[]), audit_empty_rows(TEXT, UUID[]),
    audit_empty_erased_rows() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION audit_rows_due(TEXT, INTEGER, UUID[]), audit_empty_rows(TEXT, UUID[]),
    audit_empty_erased_rows() TO console_rt;
