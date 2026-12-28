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
-- An emptied row that finds room on its own page leaves every index alone. Without the room, or with an index
-- that names emptied_at or a column emptying clears, each row costs a page image in every index of the table.
ALTER TABLE audit_events SET (fillfactor = 80);
-- The same two views once more, so that a.* shows the new column.
CREATE OR REPLACE VIEW ordinary_audit_events WITH (security_invoker = true) AS
SELECT a.*
FROM audit_events a
WHERE NOT (
    a.target_type = 'audit_stream' AND a.target_id = 'ceo_covert_audit'
    AND a.action IN ('audit_stream.ceo_read', 'audit_stream.access_log_read')
)
AND NOT EXISTS (
    SELECT 1 FROM audit_stream_event_labels l
    WHERE l.org_id = a.org_id AND l.audit_event_id = a.id
      AND l.stream_key = 'ceo_covert_audit' AND l.sensitivity = 'CEO_COVERT'
);
CREATE OR REPLACE VIEW ordinary_audit_register WITH (security_invoker = true) AS
SELECT a.*
FROM ordinary_audit_events a
WHERE a.action <> 'access_log_review.finding' OR NOT EXISTS (
    SELECT 1 FROM audit_stream_event_labels l
    WHERE l.org_id = a.org_id AND l.audit_event_id::text = a.after_snap->>'event_id'
      AND l.stream_key = 'ceo_covert_audit' AND l.sensitivity = 'CEO_COVERT'
);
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
CREATE INDEX audit_expiries_org_emptied_at_idx ON audit_expiries (org_id, emptied_at);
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

-- The two kinds of row a company sets a retention for: who signed in or looked at personal data, and who
-- changed rights. Every other act has none and is never emptied while the company is a customer.
-- Whoever gives another act a rule deletes audit_expiry_marks with it: they passed over its older rows.
CREATE FUNCTION audit_row_rule(p_action TEXT, p_after JSONB) RETURNS TEXT
LANGUAGE sql IMMUTABLE PARALLEL SAFE SET search_path = pg_catalog AS $$
    SELECT CASE
        WHEN p_after ? 'self_read' OR p_action IN ('auth.login', 'auth.logout', 'auth.logout.everywhere',
                'auth.first_enrollment.admit', 'auth.otp.consume', 'auth.otp.redeem', 'auth.otp.redeem_failed', 'auth.otp.signin',
                'auth.otp.birth_date_failed', 'auth.lost_phone.report',
                'auth.recovery_code.redeem', 'auth.recovery_code.redeem_failed', 'auth.recovery_code.signin',
                'auth.device_login.start', 'auth.device_login.approve', 'auth.device_login.approve_session', 'auth.device_login.consume',
                'auth.refresh', 'auth.refresh.issue', 'auth.refresh.grace_replay', 'auth.refresh.reuse_detected',
                'auth.refresh.absolute_ttl_revoked', 'auth.session.idle_timeout')
            THEN 'audit.access_log.retention'
        WHEN p_action ~ '^(access[.](grant|grants|head_rule|role|invites|request)|access_review|ops_holder|policy[.](role|role_assignment|account)|users?|account_link)[.]'
            THEN 'audit.permission_change.retention'
    END
$$;
REVOKE ALL ON FUNCTION audit_row_rule(TEXT, JSONB) FROM PUBLIC;

-- Up to when the rows of a company are done under one rule. Every row before it is emptied; the first one that
-- someone still needs stops it. An index of the full rows would name emptied_at, see above.
-- A customer's mark passes over the acts without a rule. With the removal every act gets one, so it starts anew.
CREATE TABLE audit_expiry_marks (
    company_id UUID NOT NULL,
    living BOOLEAN NOT NULL,
    rule TEXT NOT NULL CHECK (rule IN ('audit.access_log.retention', 'audit.permission_change.retention')),
    done_until TIMESTAMPTZ NOT NULL,
    PRIMARY KEY (company_id, living, rule)
);
COMMENT ON COLUMN audit_expiry_marks.company_id IS 'pd:none — company of the rows, also after its removal';
COMMENT ON COLUMN audit_expiry_marks.living IS 'pd:none — whether the company was a customer then';
COMMENT ON COLUMN audit_expiry_marks.rule IS 'pd:none — setting that gives the retention';
COMMENT ON COLUMN audit_expiry_marks.done_until IS 'pd:none — rows written before are emptied';
REVOKE ALL ON audit_expiry_marks FROM PUBLIC, console_rt;

-- Ids, times, numbers and the values of code fields stay; every other text can hold a name and goes.
CREATE FUNCTION audit_without_text(p JSONB) RETURNS JSONB
LANGUAGE plpgsql IMMUTABLE PARALLEL SAFE SET search_path = public, pg_temp AS $$
BEGIN
    RETURN CASE jsonb_typeof(p)
        WHEN 'object' THEN (SELECT COALESCE(jsonb_object_agg(key,
                CASE WHEN jsonb_typeof(value) = 'string' AND key IN ('action', 'target_type', 'principal_type',
                    'export_purpose', 'reason_code', 'code', 'decision', 'outcome', 'status', 'kind', 'level',
                    'feature', 'permission', 'scope_kind', 'role_key', 'channel',
                    'field', 'projection', 'purpose_code', 'revoked_reason', 'subject_id_kind', 'attempt', 'refusal_code')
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
    p_row.emptied_at := p_at;
    RETURN p_row;
END $$;

-- A removal leaves the rows alone, so nothing may move one to another company any more.
CREATE OR REPLACE FUNCTION audit_events_immutable()
RETURNS TRIGGER LANGUAGE plpgsql AS $$
DECLARE
    -- Comparing NEW itself would load its large values into it, and the update would then store them anew.
    asked audit_events := NEW;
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
        AND asked IS NOT DISTINCT FROM audit_row_emptied(OLD, asked.emptied_at)
    THEN
        RETURN NEW;
    END IF;

    RAISE EXCEPTION
        'audit_events is append-only: % is forbidden (row id=%)',
        TG_OP, OLD.id;
END;
$$;

-- The next full rows of a company past their retention, in the order they lie on disk and at most two of a page:
-- so many find room beside their old versions, which make room for the next two once this batch is committed.
-- Who still needs a row is read once for all of them: a finding or a piece of evidence names it, or its month
-- is under review. A removed company's rows are held by nobody, and all of them expire.
CREATE FUNCTION audit_rows_past(p_company UUID, p_living BOOLEAN, p_rule TEXT, p_until TIMESTAMPTZ, p_limit INTEGER,
    p_ids UUID[] DEFAULT NULL, p_marked BOOLEAN DEFAULT true)
RETURNS TABLE (id UUID, kept_since TIMESTAMPTZ)
LANGUAGE sql STABLE SET search_path = public, pg_temp SET plan_cache_mode = force_custom_plan AS $$
    WITH named AS MATERIALIZED (
        SELECT f.source_audit_event_id::text AS id FROM governance_findings f
         WHERE f.org_id = p_company AND f.status IN ('OPEN', 'ESCALATED') AND f.source_audit_event_id IS NOT NULL
        UNION ALL
        SELECT n.id FROM compliance_evidence_bindings b CROSS JOIN LATERAL (VALUES (b.source_audit_event_id::text),
                (CASE WHEN b.evidence_target_type = 'audit_event' THEN b.evidence_target_id END)) n(id)
         WHERE b.org_id = p_company AND b.status <> 'REJECTED' AND n.id IS NOT NULL),
    review AS MATERIALIZED (
        SELECT (s.after_snap #>> '{period,from}')::timestamptz AS since, (s.after_snap #>> '{period,to}')::timestamptz AS until
          FROM audit_events s
         WHERE p_living AND s.org_id = p_company AND s.action = 'access_log_review.start'
           AND NOT EXISTS (SELECT 1 FROM audit_events c WHERE c.org_id = p_company
               AND c.action = 'access_log_review.complete' AND c.target_id = s.target_id)),
    past AS (
        SELECT a.id, GREATEST(a.created_at, a.occurred_at) AS kept_since, a.created_at, (a.ctid::text::point)[0] AS page
          FROM audit_events a
         WHERE a.org_id = p_company AND a.emptied_at IS NULL
           AND a.created_at >= COALESCE((SELECT m.done_until FROM audit_expiry_marks m
               WHERE p_marked AND m.company_id = p_company AND m.living = p_living AND m.rule = p_rule), '-infinity')
           AND a.created_at < p_until AND a.occurred_at < p_until
           AND COALESCE(audit_row_rule(a.action, a.after_snap),
               CASE WHEN NOT p_living THEN 'audit.permission_change.retention' END) = p_rule
           AND (p_ids IS NULL OR a.id = ANY(p_ids))
           AND NOT EXISTS (SELECT 1 FROM review r WHERE r.since <= a.created_at AND r.until > a.created_at)
           AND a.id::text NOT IN (SELECT n.id FROM named n)
         ORDER BY a.created_at, a.id LIMIT p_limit * 5)
    SELECT n.id, n.kept_since
      FROM (SELECT p.*, row_number() OVER (PARTITION BY p.page ORDER BY p.created_at, p.id) AS nth FROM past p) n
     WHERE n.nth <= 2 ORDER BY n.created_at, n.id LIMIT p_limit
$$;

-- p_ids asks about these rows alone.
CREATE FUNCTION audit_rows_due(p_rule TEXT, p_limit INTEGER, p_ids UUID[] DEFAULT NULL)
RETURNS TABLE (id UUID, years INTEGER, kept_since TIMESTAMPTZ)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public, pg_temp AS $$
    SELECT past.id, c.years, past.kept_since
      FROM organizations o CROSS JOIN LATERAL (SELECT company_retention_years(o.id, p_rule) AS years) c
     CROSS JOIN LATERAL audit_rows_past(o.id, true, p_rule, now() - make_interval(years => c.years), p_limit, p_ids) past
     WHERE o.id = NULLIF(current_setting('app.current_org', true), '')::uuid
       AND NOT EXISTS (SELECT 1 FROM docs_evidence_legal_holds h WHERE h.org_id = o.id AND h.status = 'ACTIVE')
$$;

CREATE FUNCTION audit_move_mark(p_company UUID, p_living BOOLEAN, p_rule TEXT, p_until TIMESTAMPTZ) RETURNS VOID
LANGUAGE sql SET search_path = public, pg_temp SET plan_cache_mode = force_custom_plan AS $$
    INSERT INTO audit_expiry_marks AS m (company_id, living, rule, done_until)
    VALUES (p_company, p_living, p_rule, COALESCE((SELECT a.created_at FROM audit_events a
        WHERE a.org_id = p_company AND a.emptied_at IS NULL AND a.created_at < p_until
          AND a.created_at >= COALESCE((SELECT done_until FROM audit_expiry_marks
              WHERE company_id = p_company AND living = p_living AND rule = p_rule), '-infinity')
          AND COALESCE(audit_row_rule(a.action, a.after_snap),
              CASE WHEN NOT p_living THEN 'audit.permission_change.retention' END) = p_rule
        ORDER BY a.created_at, a.id LIMIT 1), p_until))
    ON CONFLICT (company_id, living, rule) DO UPDATE SET done_until = EXCLUDED.done_until
        WHERE m.done_until < EXCLUDED.done_until
$$;

-- Says what the rows count against the day's limit. Indexes name after_snap, so a row that loses a name there
-- is written into every index of the table: ten times the log of a row that stays on its page.
CREATE FUNCTION audit_empty_these(p_ids UUID[]) RETURNS INTEGER
LANGUAGE plpgsql SET search_path = public, pg_temp AS $$
DECLARE
    counted INTEGER;
BEGIN
    PERFORM set_config('app.audit_empty', 'on', true);
    WITH done AS (
        UPDATE audit_events a SET (ip, user_agent, device, actor_display, reason, before_snap, after_snap, emptied_at) =
            (SELECT e.ip, e.user_agent, e.device, e.actor_display, e.reason, e.before_snap, e.after_snap, e.emptied_at
               FROM audit_row_emptied(a, now()) e)
         WHERE a.id = ANY(p_ids) RETURNING old.after_snap IS DISTINCT FROM new.after_snap AS moved)
    SELECT sum(CASE WHEN moved THEN 10 ELSE 1 END) INTO counted FROM done;
    PERFORM set_config('app.audit_empty', 'off', true);
    RETURN counted;
END $$;

-- What is done until now is passed over from here on, so a day reads the rows of a day.
CREATE FUNCTION audit_pass_emptied(p_rule TEXT) RETURNS VOID
LANGUAGE sql SECURITY DEFINER SET search_path = public, pg_temp AS $$
    SELECT audit_move_mark(o.id, true, p_rule, now() - make_interval(years => company_retention_years(o.id, p_rule)))
      FROM organizations o WHERE o.id = NULLIF(current_setting('app.current_org', true), '')::uuid
$$;

CREATE FUNCTION audit_empty_rows(p_rule TEXT, p_ids UUID[], OUT emptied_at TIMESTAMPTZ, OUT counted INTEGER)
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public, pg_temp AS $$
BEGIN
    IF (SELECT count(*) FROM audit_rows_due(p_rule, cardinality(p_ids), p_ids)) <> cardinality(p_ids) THEN
        RAISE EXCEPTION 'an audit row is not past its retention' USING ERRCODE = '55000';
    END IF;
    counted := audit_empty_these(p_ids);
    emptied_at := now();
END $$;

-- The rows of removed companies belong to no sealed chain any more; the platform's own record says how many.
CREATE FUNCTION audit_empty_erased_rows(p_limit INTEGER) RETURNS INTEGER
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public, pg_temp AS $$
DECLARE
    past RECORD;
    ids UUID[];
    counted INTEGER := 0;
BEGIN
    FOR past IN
        SELECT company_id, rule, now() - make_interval(years => years) AS until FROM removed_companies
         CROSS JOIN LATERAL (VALUES ('audit.access_log.retention', access_log_years),
             ('audit.permission_change.retention', permission_change_years)) r(rule, years)
    LOOP
        PERFORM audit_move_mark(past.company_id, false, past.rule, past.until);
        ids := ARRAY(SELECT id FROM audit_rows_past(past.company_id, false, past.rule, past.until, p_limit));
        EXIT WHEN ids <> '{}';
    END LOOP;
    IF ids <> '{}' THEN
        counted := audit_empty_these(ids);
        INSERT INTO audit_events (org_id, action, target_type, target_id, after_snap, trace_id, span_id,
                occurred_at, principal_type, actor_kind, source, outcome)
        VALUES ('00000000-0000-0000-0000-00000000face', 'audit.rows.emptied', 'audit_events', 'erased_companies',
                jsonb_build_object('rows', cardinality(ids)), replace(gen_random_uuid()::text, '-', ''),
                left(replace(gen_random_uuid()::text, '-', ''), 16), now(), 'SYSTEM', 'SYSTEM', 'SYSTEM', 'ALLOWED');
    END IF;
    RETURN counted;
END $$;

-- For how many whole days the oldest row of a company has been waiting, or without one of all removed companies:
-- 0 or 1 as long as the job runs. Read from the rows and not from the marks, so that a wrong mark shows.
CREATE FUNCTION audit_rows_overdue_days(p_company UUID) RETURNS INTEGER
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = public, pg_temp AS $$
DECLARE
    waiting INTERVAL;
BEGIN
    IF p_company IS NULL THEN
        SELECT max(now() - (d.kept_since + make_interval(years => r.years))) INTO waiting
          FROM removed_companies CROSS JOIN LATERAL (VALUES ('audit.access_log.retention', access_log_years),
              ('audit.permission_change.retention', permission_change_years)) r(rule, years)
         CROSS JOIN LATERAL audit_rows_past(company_id, false, r.rule, now() - make_interval(years => r.years), 1, NULL, false) d;
    ELSE
        SELECT max(now() - (d.kept_since + make_interval(years => c.years))) INTO waiting
          FROM (VALUES ('audit.access_log.retention'), ('audit.permission_change.retention')) r(rule)
         CROSS JOIN LATERAL (SELECT company_retention_years(p_company, r.rule) AS years) c
         CROSS JOIN LATERAL audit_rows_past(p_company, true, r.rule, now() - make_interval(years => c.years), 1, NULL, false) d
         WHERE NOT EXISTS (SELECT 1 FROM docs_evidence_legal_holds h WHERE h.org_id = p_company AND h.status = 'ACTIVE');
    END IF;
    RETURN COALESCE(extract(day FROM waiting), 0);
END $$;

REVOKE ALL ON FUNCTION audit_without_text(JSONB), audit_row_emptied(audit_events, TIMESTAMPTZ),
    audit_rows_past(UUID, BOOLEAN, TEXT, TIMESTAMPTZ, INTEGER, UUID[], BOOLEAN), audit_move_mark(UUID, BOOLEAN, TEXT, TIMESTAMPTZ),
    audit_empty_these(UUID[]), audit_rows_due(TEXT, INTEGER, UUID[]), audit_pass_emptied(TEXT),
    audit_empty_rows(TEXT, UUID[]), audit_empty_erased_rows(INTEGER), audit_rows_overdue_days(UUID) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION audit_rows_due(TEXT, INTEGER, UUID[]), audit_pass_emptied(TEXT),
    audit_empty_rows(TEXT, UUID[]), audit_empty_erased_rows(INTEGER), audit_rows_overdue_days(UUID) TO console_rt;
