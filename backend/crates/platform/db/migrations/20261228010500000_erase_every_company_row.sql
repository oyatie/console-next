-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — an approved tenant erasure removes every row of the company and records a failed run.
-- contract-of: 20261025120000001
SET LOCAL lock_timeout = '2s';

ALTER TABLE tenant_erase_requests ADD COLUMN failed_at TIMESTAMPTZ;
ALTER TABLE tenant_erase_requests ADD COLUMN failure TEXT;
COMMENT ON COLUMN tenant_erase_requests.failed_at IS 'pd:none — last run that did not erase the tenant';
COMMENT ON COLUMN tenant_erase_requests.failure IS 'pd:none — refusal code, or SQLSTATE with the table and constraint that stopped the run';

-- What an erased company's people did stays provable until the retention of the act has passed: the
-- row says which company it was, under the org_id its proof has in erasure_ledger, and until when.
ALTER TABLE audit_events ADD COLUMN erased_org_id UUID;
ALTER TABLE audit_events ADD COLUMN keep_until TIMESTAMPTZ;
COMMENT ON COLUMN audit_events.erased_org_id IS 'pd:none — erased company the row belonged to, as erasure_ledger names it';
COMMENT ON COLUMN audit_events.keep_until IS 'pd:none — end of the retention the company had at its erasure, counted from the act';

-- Each erased entry looks for the entries that supersede it; without this index that is a scan per entry.
CREATE INDEX attendance_entries_supersedes_idx ON attendance_entries (supersedes_id, org_id)
    WHERE supersedes_id IS NOT NULL;
CREATE INDEX attendance_entries_created_by_idx ON attendance_entries (created_by, org_id);

-- A record keeps the account it names when that account's company is erased: the row is hash-chained
-- and can belong to another company. A new record still has to name an existing account.
ALTER TABLE audit_events DROP CONSTRAINT audit_events_actor_fkey;
CREATE FUNCTION audit_actor_exists() RETURNS TRIGGER
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public, pg_temp AS $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM users WHERE id = NEW.actor) THEN
        RAISE EXCEPTION 'audit actor % is not an account', NEW.actor
            USING ERRCODE = '23503', TABLE = 'audit_events', CONSTRAINT = 'audit_actor_exists';
    END IF;
    RETURN NULL;
END $$;
REVOKE ALL ON FUNCTION audit_actor_exists() FROM PUBLIC;
CREATE TRIGGER trg_audit_actor_exists AFTER INSERT ON audit_events
    FOR EACH ROW WHEN (NEW.actor IS NOT NULL) EXECUTE FUNCTION audit_actor_exists();

CREATE FUNCTION audit_actor_erased(p_actor UUID) RETURNS BOOLEAN
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public, pg_temp AS $$
    SELECT p_actor IS NOT NULL AND NOT EXISTS (SELECT 1 FROM users WHERE id = p_actor)
$$;
REVOKE ALL ON FUNCTION audit_actor_erased(UUID) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION audit_actor_erased(UUID) TO console_rt;

-- An append-only guard steps aside only while the removal command itself runs, and only for a
-- company whose two-operator request is approved, past its cooling time and still open.
CREATE FUNCTION tenant_erase_covers(p_org UUID) RETURNS BOOLEAN
LANGUAGE plpgsql STABLE SET search_path = pg_catalog AS $$
BEGIN
    IF current_setting('app.platform_force_remove_org', true) IS DISTINCT FROM 'on'
       OR current_user <> pg_get_userbyid((SELECT proowner FROM pg_proc
           WHERE oid = 'public.platform_force_remove_organization(uuid)'::regprocedure)) THEN
        RETURN FALSE;
    END IF;
    RETURN EXISTS (SELECT 1 FROM public.tenant_erase_requests
        WHERE target_org_id = p_org AND approved_by IS NOT NULL AND cooling_until <= clock_timestamp()
          AND cancelled_at IS NULL AND erased_at IS NULL);
END $$;

-- Each guard below refused every DELETE, so a company that ever used its table could not be erased.
-- The installed body stays as it is and gains one first line.
DO $$
DECLARE
    guard TEXT;
    patched TEXT;
BEGIN
    FOREACH guard IN ARRAY ARRAY[
        'attendance_batches_undo_only', 'attendance_entries_append_only', 'attendance_overtime_immutable',
        'attendance_schedule_layer_no_delete', 'audit_stream_event_labels_append_only',
        'canonical_employment_row_immutable', 'canonical_org_structure_row_immutable',
        'canonical_person_row_immutable', 'cedar_decision_log_append_only', 'cedar_policy_attach_append_only',
        'collaboration_append_only_immutable', 'compliance_append_only_relation',
        'consulting_reject_terminal_child_write', 'consulting_reject_terminal_engagement_write',
        'employee_contract_wages_append_only', 'employee_contracts_append_only', 'employee_number_history_guard',
        'entity_setup_batches_guard', 'equipment_3r_history_append_only',
        'equipment_ownership_transfer_events_append_only', 'equipment_ownership_transfer_requests_no_delete',
        'governance_append_only_record', 'import_run_effects_immutable', 'insurance_filing_records_guard',
        'leave_charge_resolutions_immutable', 'logistics_history_append_only',
        'ont_action_command_receipts_immutable', 'ont_instance_revisions_append_only', 'org_setup_batches_guard',
        'platform_append_only_immutable', 'leave_api.protected_request_writer_guard', 'recruit_stage_events_append_only',
        'workflow_runtime_no_delete', 'workflow_studio_append_only_immutable'
    ] LOOP
        patched := regexp_replace(pg_get_functiondef((guard || '()')::regprocedure), '\mBEGIN\M',
            E'BEGIN\n    IF TG_OP = ''DELETE'' AND public.tenant_erase_covers(OLD.org_id) THEN RETURN OLD; END IF;');
        IF patched NOT LIKE '%tenant_erase_covers%' THEN
            RAISE EXCEPTION 'guard % has no body to extend', guard;
        END IF;
        EXECUTE patched;
    END LOOP;
END $$;

-- Every table with an org_id is company data, so a table added later is erased without being listed.
-- Not here: the audit trail is kept, and three tables keep the proof of the erasure,
-- the shredded keys and the company's reserved domains.
CREATE FUNCTION platform_company_tables() RETURNS NAME[]
LANGUAGE sql STABLE SET search_path = pg_catalog AS $$
    SELECT array_agg(c.relname ORDER BY c.relname) FROM pg_class c
      JOIN pg_attribute a ON a.attrelid = c.oid AND a.attname = 'org_id' AND NOT a.attisdropped
     WHERE c.relnamespace = 'public'::regnamespace AND c.relkind IN ('r', 'p') AND NOT c.relispartition
       AND c.relname NOT IN ('audit_events', 'erasure_ledger', 'organization_domains', 'tenant_encryption_keys')
$$;

-- The longest value in force anywhere in the company, never less than the legal floor.
CREATE FUNCTION company_retention_years(p_org UUID, p_key TEXT) RETURNS INTEGER
LANGUAGE sql STABLE SET search_path = public, pg_temp AS $$
    SELECT GREATEST(d.min_value, COALESCE((
        SELECT max(setting_ordinal(d.kind, d.codes, s.value)) FROM (
            SELECT DISTINCT ON (scope_entity_id) value FROM tenant_setting_overrides
             WHERE org_id = p_org AND key = p_key AND effective_from <= clock_timestamp()
             ORDER BY scope_entity_id, effective_from DESC) s), d.default_ordinal))::integer
      FROM setting_definition(p_key) d
$$;
REVOKE ALL ON FUNCTION company_retention_years(UUID, TEXT) FROM PUBLIC;

-- One statement checks its foreign keys after the last row is gone, so neither the order of the
-- tables nor a ring of references decides whether a company can be removed.
-- The company's audit rows stay without a company. In the platform's own rows they would lie before
-- the end of its sealed chain and read as tampering, so what our operators did in the company is
-- written there anew.
CREATE FUNCTION platform_delete_company_rows(p_id UUID, p_tables NAME[]) RETURNS VOID
LANGUAGE plpgsql SET search_path = public, pg_temp AS $$
DECLARE
    deletes TEXT;
BEGIN
    SELECT string_agg(format('d%s AS (DELETE FROM public.%I WHERE org_id = $1)', n, name), ', ')
      INTO deletes FROM unnest(p_tables) WITH ORDINALITY AS t(name, n);
    INSERT INTO audit_events (org_id, actor, actor_display, action, target_type, target_id, after_snap,
            trace_id, span_id, occurred_at, principal_type, actor_kind, source, outcome)
    SELECT u.org_id, a.actor, a.actor_display, 'platform.tenant.operator_act', 'organizations', p_id::text,
            jsonb_strip_nulls(jsonb_build_object('event_id', a.id, 'action', a.action, 'target_type', a.target_type,
                'target_id', a.target_id, 'path', a.after_snap -> 'path')),
            a.trace_id, a.span_id, a.occurred_at, a.principal_type, a.actor_kind, a.source, a.outcome
      FROM audit_events a JOIN users u ON u.id = a.actor
     WHERE a.org_id = p_id AND u.org_id = '00000000-0000-0000-0000-00000000face';
    EXECUTE 'WITH ' || deletes
        || $sql$ UPDATE audit_events SET org_id = NULL, branch_id = NULL, erased_org_id = $1,
                 keep_until = occurred_at + make_interval(years => CASE WHEN after_snap ? 'self_read' THEN $2 ELSE $3 END)
                 WHERE org_id = $1 $sql$
        USING p_id, company_retention_years(p_id, 'audit.access_log.retention'),
            company_retention_years(p_id, 'audit.permission_change.retention');
END $$;
REVOKE ALL ON FUNCTION platform_delete_company_rows(UUID, NAME[]) FROM PUBLIC;

CREATE OR REPLACE FUNCTION platform_force_remove_direct_org_children(p_id UUID)
RETURNS VOID
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
BEGIN
    PERFORM platform_delete_company_rows(p_id, platform_company_tables());
END;
$$;

CREATE OR REPLACE FUNCTION platform_force_remove_organization(p_id UUID)
RETURNS TEXT
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
DECLARE
    sentinel_org CONSTANT UUID := '00000000-0000-0000-0000-00000000face'::uuid;
    org_status   TEXT;
    marker       TEXT;
BEGIN
    IF p_id = sentinel_org THEN
        RETURN 'not_found';
    END IF;

    SET LOCAL row_security = off;
    org_status := platform_lock_organization_accounts_for_removal(p_id);
    IF org_status IS NULL THEN
        SET LOCAL row_security = on;
        RETURN 'not_found';
    END IF;
    IF org_status <> 'ARCHIVED' THEN
        SET LOCAL row_security = on;
        RETURN 'blocked_active';
    END IF;

    PERFORM auth_security.retire_company_accounts(p_id);

    FOREACH marker IN ARRAY ARRAY['app.maintenance_force_remove', 'app.platform_force_remove_org', 'app.audit_rehome'] LOOP
        PERFORM set_config(marker, 'on', true);
    END LOOP;
    PERFORM platform_force_remove_direct_org_children(p_id);
    DELETE FROM organizations WHERE id = p_id;
    -- Checks that wait for the commit run here, where a refusal still belongs to this company.
    SET CONSTRAINTS ALL IMMEDIATE;
    SET CONSTRAINTS ALL DEFERRED;
    FOREACH marker IN ARRAY ARRAY['app.maintenance_force_remove', 'app.platform_force_remove_org', 'app.audit_rehome'] LOOP
        PERFORM set_config(marker, 'off', true);
    END LOOP;

    SET LOCAL row_security = on;
    RETURN 'removed';
END;
$$;

-- One company per call: a company that fails or runs into the time limit keeps its reason on its own
-- request and waits an hour, so it neither undoes nor holds up another company's erasure.
CREATE OR REPLACE FUNCTION platform_run_due_tenant_erases() RETURNS BIGINT
LANGUAGE plpgsql SECURITY DEFINER SET search_path=public,pg_temp AS $$
DECLARE
    due RECORD;
    result TEXT;
    at_table TEXT;
    at_constraint TEXT;
BEGIN
    SET LOCAL row_security=off;
    SELECT id,target_org_id,approved_by INTO due FROM tenant_erase_requests
        WHERE approved_by IS NOT NULL AND cancelled_at IS NULL AND erased_at IS NULL
        AND cooling_until<=clock_timestamp()
        AND (failed_at IS NULL OR failed_at<=clock_timestamp()-interval '1 hour')
        AND NOT EXISTS(SELECT 1 FROM docs_evidence_legal_holds h WHERE h.org_id=target_org_id AND h.status='ACTIVE')
        ORDER BY failed_at NULLS FIRST,cooling_until,id LIMIT 1;
    IF NOT FOUND THEN
        RETURN 0;
    END IF;
    BEGIN
        result:=platform_force_remove_organization_command(due.target_org_id,due.approved_by,
            replace(gen_random_uuid()::text,'-','')::char(32),left(replace(gen_random_uuid()::text,'-',''),16)::char(16),clock_timestamp());
    EXCEPTION WHEN query_canceled OR OTHERS THEN
        GET STACKED DIAGNOSTICS at_table=TABLE_NAME,at_constraint=CONSTRAINT_NAME;
        result:=concat_ws(' ',SQLSTATE,NULLIF(at_table,''),NULLIF(at_constraint,''));
    END;
    IF result='removed' THEN
        RETURN 1;
    END IF;
    UPDATE tenant_erase_requests SET failed_at=clock_timestamp(),failure=result
        WHERE id=due.id AND cancelled_at IS NULL AND erased_at IS NULL;
    RETURN 0;
END $$;

-- What a person has to look at: a due erasure that failed or has not run within the hour, and one
-- whose approval was taken back.
CREATE FUNCTION platform_organization_erase_notice(p_id UUID) RETURNS TABLE(erase_notice TEXT, erase_notice_since TIMESTAMPTZ)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path=public,pg_temp ROWS 1 AS $$
    SELECT CASE WHEN approved_by IS NULL THEN 'RECONFIRM' ELSE 'OVERDUE' END, COALESCE(cooling_until,failed_at)
    FROM tenant_erase_requests
    WHERE target_org_id=p_id AND cancelled_at IS NULL AND erased_at IS NULL
      AND (failed_at>=cooling_until OR cooling_until<statement_timestamp()-interval '1 hour'
        OR (approved_by IS NULL AND failure='approval_withdrawn'))
$$;
REVOKE ALL ON FUNCTION platform_organization_erase_notice(UUID) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION platform_organization_erase_notice(UUID) TO console_rt;

-- What opening a company, and one administrator trying the product, leaves behind.
CREATE FUNCTION platform_tenant_start_tables() RETURNS NAME[]
LANGUAGE sql IMMUTABLE AS $$
    SELECT ARRAY[
        'access_grant_receipts', 'access_grants', 'access_ops_usage', 'access_requests', 'access_review_decisions',
        'access_review_items', 'access_reviews', 'access_role_lines', 'access_role_versions', 'access_roles',
        'action_inbox_snoozes',
        'api_idempotency_keys', 'approval_policies', 'approval_policy_steps', 'audit_chain_seals',
        'auth_bootstrap_credentials', 'auth_legacy_otp_family_sources', 'auth_legacy_registration_bindings',
        'auth_refresh_token_families', 'auth_refresh_tokens', 'auth_webauthn_credentials', 'authz_grant_ledger',
        'branches', 'cedar_policy_catalog_entries', 'cedar_policy_catalog_normalization_blockers',
        'cedar_policy_drafts', 'command_outcomes', 'console_route_telemetry', 'employee_number_rules', 'employee_views',
        'excel_export_logs', 'group_memberships', 'me_workspace_layouts', 'messenger_presence', 'notification_policies',
        'notifications',
        'ont_action_types', 'ont_builtin_catalog_installs', 'ont_link_types', 'ont_object_type_key_revisions',
        'ont_object_types', 'ont_property_defs', 'ops_account_holders', 'ops_recovery_requests',
        'org_runtime_flags', 'organization_domain_requests', 'person_revisions', 'persons',
        'platform_group_join_requests', 'platform_request_assignments', 'platform_request_events',
        'platform_request_waiting', 'policy_assignment_preview_receipts', 'policy_role_conditions',
        'policy_role_permissions', 'policy_roles', 'policy_versions', 'reason_codes', 'recovery_codes',
        'recovery_contact_challenges', 'recovery_contacts', 'regions', 'resource_changes',
        'roster_field_definitions', 'step_up_assertions', 'subject_authz_versions', 'support_session_decisions',
        'support_sessions', 'tenant_module_enrollments', 'tenant_phase', 'tenant_phase_events',
        'tenant_setting_overrides', 'tenant_setup_step_owners', 'user_branches', 'user_feature_preferences',
        'user_role_assignments', 'user_role_grants_pending', 'user_sign_in_ids', 'users', 'workplace_kinds'
    ]::NAME[]
$$;

-- The one answer to "can this company be deleted without an erasure request", for the page and the command.
CREATE FUNCTION platform_tenant_removal_refusal(p_id UUID) RETURNS TEXT
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = public, pg_temp SET row_security = off AS $$
DECLARE
    probe TEXT;
    has_records BOOLEAN;
BEGIN
    IF EXISTS (SELECT 1 FROM docs_evidence_legal_holds WHERE org_id = p_id AND status = 'ACTIVE') THEN
        RETURN 'blocked_legal_hold';
    END IF;
    IF platform_tenant_has_data(p_id) THEN
        RETURN 'tenant_has_data';
    END IF;
    SELECT string_agg(format('SELECT 1 FROM public.%I WHERE org_id = $1', name), ' UNION ALL ')
      INTO probe FROM unnest(platform_company_tables()) AS t(name)
     WHERE name <> ALL (platform_tenant_start_tables());
    EXECUTE 'SELECT EXISTS (' || probe || ')' INTO has_records USING p_id;
    RETURN CASE WHEN has_records THEN 'tenant_has_data' END;
END $$;
REVOKE ALL ON FUNCTION platform_tenant_removal_refusal(UUID) FROM PUBLIC;

CREATE OR REPLACE FUNCTION platform_tenant_facts(p_id UUID)
RETURNS TABLE(removable BOOLEAN, removal_refusal TEXT, lifecycle TEXT, code_issued_count BIGINT, passkey_registered_count BIGINT)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public, pg_temp SET row_security = off ROWS 1
AS $$
 WITH facts AS MATERIALIZED (
 SELECT
 platform_tenant_removal_refusal(p_id) refusal,
 platform_tenant_admin_enrolled(p_id) enrolled,
 EXISTS(SELECT 1 FROM tenant_phase WHERE org_id=p_id AND go_live_at IS NOT NULL) operating,
 EXISTS(SELECT 1 FROM tenant_phase WHERE org_id=p_id) setup,
 (SELECT count(*) FROM person_accounts_current u WHERE u.org_id=p_id AND u.is_active
  AND EXISTS(SELECT 1 FROM auth_bootstrap_credentials c WHERE c.user_id=u.id AND c.consumed_at IS NULL AND c.revoked_at IS NULL AND c.expires_at>statement_timestamp() AND c.redeemed_at IS NULL)
  AND NOT EXISTS(SELECT 1 FROM auth_webauthn_credentials c WHERE c.user_id=u.id)) issued,
 (SELECT count(*) FROM person_accounts_current u WHERE u.org_id=p_id AND u.is_active
  AND EXISTS(SELECT 1 FROM auth_webauthn_credentials c WHERE c.user_id=u.id)) registered
 )
 SELECT refusal IS NULL, refusal,
 CASE WHEN operating THEN 'OPERATING' WHEN enrolled AND setup THEN 'SETUP' WHEN enrolled THEN 'ENROLLED' WHEN issued>0 THEN 'CODE_ISSUED' ELSE 'OPENED' END,
 issued, registered FROM facts
$$;

CREATE OR REPLACE FUNCTION platform_remove_organization(p_id UUID)
RETURNS TEXT
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
DECLARE
    refusal TEXT;
    marker  TEXT;
BEGIN
    IF p_id = '00000000-0000-0000-0000-00000000face'::uuid THEN
        RETURN 'not_found';
    END IF;

    SET LOCAL row_security = off;
    IF platform_lock_organization_accounts_for_removal(p_id) IS NULL THEN
        SET LOCAL row_security = on;
        RETURN 'not_found';
    END IF;

    refusal := platform_tenant_removal_refusal(p_id);
    IF refusal IS NOT NULL THEN
        SET LOCAL row_security = on;
        RETURN CASE refusal WHEN 'tenant_has_data' THEN 'blocked_has_data' ELSE refusal END;
    END IF;

    PERFORM auth_security.retire_company_accounts(p_id);
    FOREACH marker IN ARRAY ARRAY['app.platform_force_remove_org', 'app.audit_rehome'] LOOP
        PERFORM set_config(marker, 'on', true);
    END LOOP;
    PERFORM platform_delete_company_rows(p_id, platform_tenant_start_tables());
    DELETE FROM organizations WHERE id = p_id;
    FOREACH marker IN ARRAY ARRAY['app.platform_force_remove_org', 'app.audit_rehome'] LOOP
        PERFORM set_config(marker, 'off', true);
    END LOOP;

    SET LOCAL row_security = on;
    RETURN 'removed';
EXCEPTION WHEN foreign_key_violation OR restrict_violation THEN
    -- A record that restricts the deletion still belongs to the tenant; nothing was removed.
    RAISE LOG 'tenant % is not empty: %', p_id, SQLERRM;
    RETURN 'blocked_has_data';
END;
$$;

-- An erasure that is already due failed without a word, so nobody expects it any more. Its second
-- approval is taken back; the request waits until an operator approves it again.
SELECT set_config('row_security', 'off', true);
INSERT INTO audit_events (org_id, action, target_type, target_id, before_snap, after_snap, trace_id, span_id,
        occurred_at, principal_type, actor_kind, source)
SELECT org_id, 'platform.tenant.erase.approval_withdrawn', 'tenant_erase_request', id::text,
        jsonb_build_object('approved_by', approved_by, 'approved_at', approved_at,
            'approve_assertion', approve_assertion, 'cooling_until', cooling_until),
        jsonb_build_object('target_org_id', target_org_id, 'reason_code', 'overdue_at_upgrade'),
        replace(gen_random_uuid()::text, '-', ''), left(replace(gen_random_uuid()::text, '-', ''), 16),
        clock_timestamp(), 'SYSTEM', 'SYSTEM', 'SYSTEM'
  FROM tenant_erase_requests
 WHERE approved_by IS NOT NULL AND cancelled_at IS NULL AND erased_at IS NULL AND cooling_until <= clock_timestamp();
ALTER TABLE tenant_erase_requests DISABLE TRIGGER tenant_erase_request_guard;
UPDATE tenant_erase_requests
   SET approved_by = NULL, approved_at = NULL, approve_assertion = NULL, cooling_until = NULL,
       failed_at = clock_timestamp(), failure = 'approval_withdrawn'
 WHERE approved_by IS NOT NULL AND cancelled_at IS NULL AND erased_at IS NULL AND cooling_until <= clock_timestamp();
ALTER TABLE tenant_erase_requests ENABLE TRIGGER tenant_erase_request_guard;
