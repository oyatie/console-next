-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — the append-only guard of the audit record admits emptying a row past its retention.
-- contract-of: 20261020052001000
SET LOCAL lock_timeout = '2s';

-- What a removed company's people did stays as it was written. Rewriting each row took most of an
-- erasure's time and of its write-ahead log, which has to fit on the disk every customer shares. The rows
-- keep the id of their company; how long they are kept stands once, as the company had set it.
CREATE TABLE removed_companies (
    company_id UUID PRIMARY KEY,
    removed_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    access_log_years INTEGER NOT NULL CHECK (access_log_years >= 2),
    permission_change_years INTEGER NOT NULL CHECK (permission_change_years >= 2)
);
COMMENT ON COLUMN removed_companies.company_id IS 'pd:none — id the company had, as erasure_ledger and its audit rows name it';
COMMENT ON COLUMN removed_companies.removed_at IS 'pd:none — when its rows were deleted';
COMMENT ON COLUMN removed_companies.access_log_years IS 'pd:none — retention of its access record at the removal';
COMMENT ON COLUMN removed_companies.permission_change_years IS 'pd:none — retention of its other acts at the removal';
REVOKE ALL ON removed_companies FROM PUBLIC, console_rt;

ALTER TABLE audit_events DROP CONSTRAINT audit_events_org_fk;
ALTER TABLE audit_events DROP CONSTRAINT audit_events_branch_id_fkey;
-- A new row still has to name an account, a company and a branch that exist.
DROP TRIGGER trg_audit_actor_exists ON audit_events;
DROP FUNCTION audit_actor_exists();
CREATE FUNCTION audit_references_exist() RETURNS TRIGGER
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public, pg_temp AS $$
DECLARE
    missing TEXT := CASE
        WHEN NEW.actor IS NOT NULL AND NOT EXISTS (SELECT 1 FROM users WHERE id = NEW.actor) THEN 'actor'
        WHEN NEW.org_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM organizations WHERE id = NEW.org_id) THEN 'org_id'
        WHEN NEW.branch_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM branches WHERE id = NEW.branch_id) THEN 'branch_id'
    END;
BEGIN
    IF missing IS NOT NULL THEN
        RAISE EXCEPTION 'audit row % names something that does not exist: %', NEW.id, missing
            USING ERRCODE = '23503', TABLE = 'audit_events', COLUMN = missing, CONSTRAINT = 'audit_references_exist';
    END IF;
    RETURN NULL;
END $$;
REVOKE ALL ON FUNCTION audit_references_exist() FROM PUBLIC;
CREATE TRIGGER trg_audit_references_exist AFTER INSERT ON audit_events
    FOR EACH ROW EXECUTE FUNCTION audit_references_exist();

-- No session reads them, not even one that still names the removed company.
CREATE POLICY company_exists ON audit_events AS RESTRICTIVE FOR SELECT TO console_rt
    USING ((SELECT EXISTS (SELECT 1 FROM organizations
        WHERE id = NULLIF(current_setting('app.current_org', true), '')::uuid)));

CREATE OR REPLACE FUNCTION platform_delete_company_rows(p_id UUID, p_tables NAME[], p_emptied UUID[]) RETURNS VOID
LANGUAGE plpgsql SET search_path = public, pg_temp AS $$
DECLARE
    deletes TEXT;
BEGIN
    SELECT string_agg(format('d%s AS (DELETE FROM public.%I WHERE org_id = $1%s)', n, name,
            CASE name WHEN 'users' THEN ' AND id <> ALL($2)' END), ', ')
      INTO deletes FROM unnest(p_tables) WITH ORDINALITY AS t(name, n);
    -- What would have gone with the account, such as its sign-in, goes all the same.
    SELECT deletes || string_agg(format(', e%s AS (DELETE FROM %s WHERE %I = ANY($2)%s)', f.oid, f.conrelid::regclass, a.attname,
            CASE WHEN EXISTS (SELECT 1 FROM pg_attribute o WHERE o.attrelid = f.conrelid AND o.attname = 'org_id' AND NOT o.attisdropped)
                THEN ' AND org_id IS DISTINCT FROM $1' END), '')
      INTO deletes FROM pg_constraint f JOIN pg_attribute a ON a.attrelid = f.conrelid AND a.attnum = f.conkey[1]
     WHERE f.contype = 'f' AND f.confrelid = 'users'::regclass AND cardinality(f.conkey) = 1
       AND f.confdeltype = 'c' AND f.conparentid = 0;
    INSERT INTO audit_events (org_id, actor, actor_display, action, target_type, target_id, after_snap,
            trace_id, span_id, occurred_at, principal_type, actor_kind, source, outcome)
    SELECT u.org_id, a.actor, a.actor_display, 'platform.tenant.operator_act', 'organizations', p_id::text,
            jsonb_strip_nulls(jsonb_build_object('event_id', a.id, 'action', a.action, 'target_type', a.target_type,
                'target_id', a.target_id, 'path', a.after_snap -> 'path')),
            a.trace_id, a.span_id, a.occurred_at, a.principal_type, a.actor_kind, a.source, a.outcome
      FROM audit_events a JOIN users u ON u.id = a.actor
     WHERE a.org_id = p_id AND u.org_id = '00000000-0000-0000-0000-00000000face' AND u.erased_at IS NULL;
    INSERT INTO removed_companies (company_id, access_log_years, permission_change_years)
    VALUES (p_id, company_retention_years(p_id, 'audit.access_log.retention'),
        company_retention_years(p_id, 'audit.permission_change.retention'));
    EXECUTE 'WITH ' || deletes
        || $sql$, emptied AS (UPDATE users SET org_id = '00000000-0000-0000-0000-00000000face', display_name = '-',
                 phone = NULL, roles = '{}', team = NULL, is_active = false, is_org_lead = false, is_tenant_ops = false,
                 employee_id = NULL, person_id = NULL, principal_kind = 'VENDOR', erased_at = clock_timestamp()
                 WHERE id = ANY($2) RETURNING id),
                 retired AS (UPDATE auth_security.account_state s SET status = 'retired', revision = revision + 1,
                 retired_at = COALESCE(retired_at, clock_timestamp()) FROM emptied WHERE account_id = emptied.id)
                 SELECT $1 $sql$
        USING p_id, p_emptied;
END $$;

-- Without the rewrite the size of the audit record no longer decides whether a company can be erased.
DO $$
DECLARE
    installed TEXT := pg_get_functiondef('platform_run_tenant_erase(uuid)'::regprocedure);
    patched TEXT := regexp_replace(installed,
        '[[:space:]]*-- shortcut: more audit rows.*?ELSE BEGIN(.*?)END; END IF;', E'\n    BEGIN\\1END;');
BEGIN
    IF patched = installed OR patched LIKE '%storage_check%' THEN
        RAISE EXCEPTION 'the check on the number of audit rows was not found';
    END IF;
    EXECUTE patched;
END $$;

-- Rows of a company erased before this release go back to their company.
SELECT set_config('row_security', 'off', true), set_config('app.audit_rehome', 'on', true);
INSERT INTO removed_companies (company_id, access_log_years, permission_change_years)
SELECT erased_org_id, COALESCE(max(years) FILTER (WHERE looked), 2), COALESCE(max(years) FILTER (WHERE NOT looked), 3)
  FROM (SELECT erased_org_id, after_snap ? 'self_read' IS TRUE AS looked,
               extract(year FROM age(keep_until, occurred_at))::integer AS years
          FROM audit_events WHERE erased_org_id IS NOT NULL) kept
 GROUP BY erased_org_id;
UPDATE audit_events SET org_id = erased_org_id, erased_org_id = NULL, keep_until = NULL WHERE erased_org_id IS NOT NULL;
SELECT set_config('app.audit_rehome', 'off', true);
COMMENT ON COLUMN audit_events.erased_org_id IS 'pd:none — no longer written, org_id stays';
COMMENT ON COLUMN audit_events.keep_until IS 'pd:none — no longer written, removed_companies says how long';

ALTER TABLE audit_events ADD COLUMN emptied_at TIMESTAMPTZ;
COMMENT ON COLUMN audit_events.emptied_at IS 'pd:none — when names, address and device were removed after the retention of the act';

-- The signed proof that the daily job, and nobody else, emptied these rows: the hash each had when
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
-- Whoever writes an audit row runs audit_row_rule for this index, so everybody may; a later version of the
-- function needs the index built anew.
CREATE INDEX audit_events_to_empty_idx ON audit_events (org_id, audit_row_rule(action, after_snap), created_at, id)
    WHERE emptied_at IS NULL;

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

-- A removal leaves the rows alone, so nothing may move one to another company any more.
CREATE OR REPLACE FUNCTION audit_events_immutable()
RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
    -- DELETE is never permitted under any circumstance.
    IF TG_OP = 'DELETE' THEN
        RAISE EXCEPTION
            'audit_events is append-only: % is forbidden (row id=%)',
            TG_OP, OLD.id;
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

-- p_ids asks about these rows alone. OFFSET 0: who still needs a row is asked for no more rows than the limit,
-- however many are due.
CREATE FUNCTION audit_rows_due(p_rule TEXT, p_limit INTEGER, p_ids UUID[] DEFAULT NULL)
RETURNS TABLE (id UUID, years INTEGER)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public, pg_temp SET plan_cache_mode = force_custom_plan AS $$
    WITH company AS MATERIALIZED (
        SELECT o.id, c.years, now() - make_interval(years => c.years) AS until
          FROM organizations o CROSS JOIN LATERAL (SELECT company_retention_years(o.id, p_rule) AS years) c
         WHERE o.id = NULLIF(current_setting('app.current_org', true), '')::uuid
           AND NOT EXISTS (SELECT 1 FROM docs_evidence_legal_holds h WHERE h.org_id = o.id AND h.status = 'ACTIVE'))
    SELECT due.id, c.years
      FROM company c CROSS JOIN LATERAL (
        SELECT a.id, a.created_at FROM audit_events a
         WHERE a.org_id = c.id AND a.emptied_at IS NULL AND audit_row_rule(a.action, a.after_snap) = p_rule
           AND a.created_at < c.until AND a.occurred_at < c.until AND (p_ids IS NULL OR a.id = ANY(p_ids))
         ORDER BY a.created_at, a.id OFFSET 0) due
     WHERE NOT audit_row_held(c.id, due.id, due.created_at) LIMIT p_limit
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

-- The rows of removed companies belong to no sealed chain any more; the platform's own record says how many.
CREATE FUNCTION audit_empty_erased_rows(p_limit INTEGER) RETURNS BIGINT
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public, pg_temp AS $$
DECLARE
    emptied BIGINT;
BEGIN
    PERFORM set_config('app.audit_empty', 'on', true);
    UPDATE audit_events a SET (ip, user_agent, device, actor_display, reason, before_snap, after_snap,
            decision_snapshot, emptied_at) =
        (SELECT e.ip, e.user_agent, e.device, e.actor_display, e.reason, e.before_snap, e.after_snap,
                e.decision_snapshot, e.emptied_at FROM audit_row_emptied(a, now()) e)
     WHERE a.id IN (SELECT r.id FROM removed_companies c JOIN audit_events r ON r.org_id = c.company_id
        WHERE r.emptied_at IS NULL AND r.created_at < now() - interval '2 years'
          AND r.occurred_at < now() - make_interval(years =>
              CASE WHEN r.after_snap ? 'self_read' THEN c.access_log_years ELSE c.permission_change_years END)
        LIMIT p_limit);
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
REVOKE ALL ON FUNCTION audit_without_text(JSONB), audit_row_emptied(audit_events, TIMESTAMPTZ),
    audit_row_held(UUID, UUID, TIMESTAMPTZ), audit_rows_due(TEXT, INTEGER, UUID[]), audit_empty_rows(TEXT, UUID[]),
    audit_empty_erased_rows(INTEGER) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION audit_rows_due(TEXT, INTEGER, UUID[]), audit_empty_rows(TEXT, UUID[]),
    audit_empty_erased_rows(INTEGER) TO console_rt;
