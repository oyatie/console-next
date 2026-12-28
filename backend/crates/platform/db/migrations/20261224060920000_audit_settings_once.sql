-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — only takes the new functions from everybody; tables, views and rows of the running release stay as they are.
-- contract-of: 20261025010000003
SET LOCAL lock_timeout = '2s';

-- An audit row names the version of every setting in force. About 160 of them are the program's own defaults, the
-- same in every row until a release changes one, and made up nineteen of each twenty bytes of the record. They are
-- stored once under their checksum; a row names it and keeps only what the company had set itself. This release
-- reads both forms and writes the old one: the release before knows nothing of the new.
CREATE TABLE audit_setting_sets (
    digest BYTEA PRIMARY KEY,
    versions JSONB NOT NULL,
    first_used_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    CONSTRAINT audit_setting_sets_own_checksum CHECK (digest = sha256(convert_to(versions::text, 'UTF8'))),
    CONSTRAINT audit_setting_sets_versions_only CHECK (jsonb_typeof(versions) = 'object'
        AND NOT jsonb_path_exists(versions, '$.* ? (@.type() != "string")')
        AND jsonb_path_query_array(versions, '$.*')::text ~ '^\[(?:"sha256:[0-9a-f]{64}"(?:, )?)*\]$'
        AND jsonb_path_query_array(versions, '$.keyvalue().key')::text ~ '^\[(?:"[a-z0-9_.]{1,100}"(?:, )?)*\]$')
);
COMMENT ON COLUMN audit_setting_sets.digest IS 'pd:none — checksum of the set';
COMMENT ON COLUMN audit_setting_sets.versions IS 'pd:none — setting keys and checksums of their defaults, never values';
COMMENT ON COLUMN audit_setting_sets.first_used_at IS 'pd:none — time of the first audit row under these defaults';
REVOKE ALL ON audit_setting_sets FROM PUBLIC, console_rt;

-- A row may name any set for as long as it is kept, so none is ever changed. None is deleted either: a release that
-- changes a default adds one of about 20 KB, while finding out that no row names one means reading every audit row.
CREATE FUNCTION audit_setting_sets_append_only() RETURNS TRIGGER
LANGUAGE plpgsql SET search_path = public, pg_temp AS $$
BEGIN
    RAISE EXCEPTION 'audit_setting_sets is append-only: % is forbidden', TG_OP USING ERRCODE = '55000';
END $$;
REVOKE ALL ON FUNCTION audit_setting_sets_append_only() FROM PUBLIC;
CREATE TRIGGER trg_audit_setting_sets_append_only BEFORE UPDATE OR DELETE ON audit_setting_sets
    FOR EACH ROW EXECUTE FUNCTION audit_setting_sets_append_only();
CREATE TRIGGER trg_audit_setting_sets_no_truncate BEFORE TRUNCATE ON audit_setting_sets
    FOR EACH STATEMENT EXECUTE FUNCTION audit_setting_sets_append_only();

ALTER TABLE audit_events ADD COLUMN setting_set BYTEA;
COMMENT ON COLUMN audit_events.setting_set IS
    'pd:none — defaults in force, see audit_setting_sets; read them with audit_decision, never decision_snapshot alone';
-- The checksum instead of a foreign key, which would lock the one row that every audit row names.
CREATE OR REPLACE FUNCTION audit_references_exist() RETURNS TRIGGER
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public, pg_temp AS $$
DECLARE
    missing TEXT := CASE
        WHEN NEW.actor IS NOT NULL AND NOT EXISTS (SELECT 1 FROM users WHERE id = NEW.actor) THEN 'actor'
        WHEN NEW.org_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM organizations WHERE id = NEW.org_id) THEN 'org_id'
        WHEN NEW.branch_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM branches WHERE id = NEW.branch_id) THEN 'branch_id'
        WHEN NEW.setting_set IS NOT NULL AND NOT EXISTS (SELECT 1 FROM audit_setting_sets WHERE digest = NEW.setting_set)
            THEN 'setting_set'
    END;
BEGIN
    IF missing IS NOT NULL THEN
        RAISE EXCEPTION 'audit row % names something that does not exist: %', NEW.id, missing
            USING ERRCODE = '23503', TABLE = 'audit_events', COLUMN = missing, CONSTRAINT = 'audit_references_exist';
    END IF;
    RETURN NULL;
END $$;

-- Every version in force for one row, whichever way it was written: what the company had set goes over the defaults.
-- Without its set the row has none at all, and its seal no longer fits.
CREATE FUNCTION audit_decision(p_set BYTEA, p_own JSONB) RETURNS JSONB
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public, pg_temp AS $$
    SELECT CASE WHEN p_set IS NULL THEN p_own
        ELSE (SELECT versions FROM audit_setting_sets WHERE digest = p_set) || p_own END
$$;

-- Stores a set the first time it is used and returns its checksum. It returns none while another transaction is
-- storing the same set, and the row then holds its versions itself: no audit row ever waits for another's commit.
CREATE FUNCTION audit_setting_set(p_versions JSONB) RETURNS BYTEA
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public, pg_temp AS $$
DECLARE
    named BYTEA := sha256(convert_to(p_versions::text, 'UTF8'));
BEGIN
    IF EXISTS (SELECT 1 FROM audit_setting_sets WHERE digest = named) THEN
        RETURN named;
    END IF;
    -- A transaction with one snapshot could not see that the other one has finished meanwhile.
    IF current_setting('transaction_isolation') <> 'read committed' OR current_setting('transaction_read_only')::boolean
        OR NOT pg_try_advisory_xact_lock(hashtext('audit_setting_sets'), hashtext(encode(named, 'hex')))
    THEN
        RETURN NULL;
    END IF;
    INSERT INTO audit_setting_sets (digest, versions) VALUES (named, p_versions) ON CONFLICT DO NOTHING;
    RETURN named;
END $$;
REVOKE ALL ON FUNCTION audit_decision(BYTEA, JSONB), audit_setting_set(JSONB) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION audit_decision(BYTEA, JSONB), audit_setting_set(JSONB) TO console_rt;
-- A command names its set before the leave and ontology functions run, on their own logins.
GRANT EXECUTE ON FUNCTION audit_setting_set(JSONB) TO console_leave_cmd, console_ontology_cmd;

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

-- A command whose context names its set hands it on to the rows that database functions write for it.
CREATE OR REPLACE FUNCTION inherit_command_audit_context() RETURNS trigger LANGUAGE plpgsql
SET search_path = pg_catalog, public AS $$
DECLARE ctx JSONB; phase TEXT; parents UUID[]; versions JSONB; scopes UUID[];
BEGIN
    NEW.actor_display:=NULLIF(btrim(NEW.actor_display),'');
    ctx:=NULLIF(current_setting('app.audit_command',true),'')::JSONB;
    IF ctx IS NULL OR NEW.source IS NOT NULL THEN RETURN NEW; END IF;
    IF NEW.org_id IS DISTINCT FROM (ctx->>'org_id')::UUID THEN
        RAISE EXCEPTION 'audit tenant does not match transaction' USING ERRCODE='42501';
    END IF;
    SELECT COALESCE(array_agg(value::UUID),'{}'::UUID[]) INTO scopes FROM jsonb_array_elements_text(ctx->'scope_ids');
    scopes:=array_append(scopes,NEW.org_id);
    IF NEW.branch_id IS NOT NULL THEN scopes:=array_append(scopes,NEW.branch_id); END IF;
    SELECT a.phase,a.parent_scopes,a.versions INTO phase,parents,versions FROM audit_admission_snapshot(NEW.org_id,scopes) a;
    NEW.source:=ctx->>'source';
    NEW.change_mode:=COALESCE(ctx->>'change_mode',CASE WHEN phase='SETUP' THEN 'SETUP' ELSE 'DIRECT' END);
    NEW.reason_code:=COALESCE(ctx->>'reason_code',NEW.after_snap->>'reason_code');
    NEW.decision_snapshot:=COALESCE(ctx->'decision_snapshot','{}'::JSONB)||versions;
    NEW.setting_set:=decode(ctx->>'setting_set','hex');
    NEW.command_id:=(ctx->>'command_id')::UUID;
    SELECT array_agg(DISTINCT value ORDER BY value) INTO NEW.scope_ids FROM unnest(scopes||parents) value;
    NEW.actor_kind:=ctx->>'actor_kind';
    NEW.principal_type:=CASE WHEN NEW.actor_kind='OPS_ACCOUNT' THEN 'TENANT_USER' ELSE NEW.actor_kind END;
    NEW.session_id:=(ctx->>'session_id')::UUID;
    NEW.outcome:=CASE WHEN NEW.action ~ '(\.refused$|_refused$|\.denied$)' THEN 'DENIED' ELSE COALESCE(ctx->>'outcome','ALLOWED') END;
    SELECT NULLIF(btrim(display_name),'') INTO NEW.actor_display FROM person_accounts_current WHERE org_id=NEW.org_id AND id=NEW.actor;
    NEW.actor_employer:=ctx->>'actor_employer';
    NEW.row_hash_version:=2;
    RETURN NEW;
END $$;
