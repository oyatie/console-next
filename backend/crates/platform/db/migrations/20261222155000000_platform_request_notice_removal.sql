-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
SET LOCAL lock_timeout = '2s';

-- An admin who tried the product leaves more than accounts: a support request and its notices,
-- command receipts, accepted terms, settings and access rules. All of these refer to the
-- organization or its accounts, so removing an empty tenant now clears them too, children first.
-- A row anywhere else is the tenant's own record, and the removal is refused as for other data.
CREATE OR REPLACE FUNCTION platform_remove_organization(p_id UUID)
RETURNS TEXT
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
DECLARE
    sentinel_org CONSTANT UUID := '00000000-0000-0000-0000-00000000face'::uuid;
    org_exists   BOOLEAN;
    has_data     BOOLEAN;
    shell CONSTANT TEXT[] := ARRAY[
        'access_grants', 'access_roles', 'access_requests', 'access_review_decisions',
        'access_review_items', 'access_reviews', 'approval_delegations', 'approval_policies',
        'approval_policy_steps', 'cedar_policy_catalog_entries', 'cedar_policy_drafts',
        'command_outcomes', 'employee_number_rules', 'excel_export_logs', 'notification_policies',
        'notifications', 'org_runtime_flags', 'platform_request_events', 'reason_codes',
        'roster_field_definitions', 'support_session_decisions', 'support_sessions',
        'tenant_phase', 'tenant_phase_events', 'tenant_setting_overrides',
        'tenant_setup_step_owners', 'tenant_terms_acceptances', 'user_feature_preferences',
        'workplace_kinds'
    ];
    -- Deleted with the organization or an account by their own foreign keys.
    follows CONSTANT TEXT[] := ARRAY[
        'access_grant_receipts', 'access_ops_usage', 'action_inbox_snoozes',
        'api_idempotency_keys', 'audit_chain_seals', 'authz_grant_ledger',
        'console_route_telemetry', 'group_memberships', 'me_workspace_layouts',
        'ops_account_holders', 'ops_recovery_requests', 'organization_domain_requests',
        'person_revisions', 'persons', 'platform_group_join_requests',
        'policy_assignment_preview_receipts', 'policy_role_conditions', 'policy_role_permissions',
        'policy_roles', 'policy_versions', 'recovery_codes', 'recovery_contact_challenges',
        'recovery_contacts', 'step_up_assertions', 'subject_authz_versions',
        'tenant_module_enrollments', 'user_role_assignments'
    ];
    child TEXT;
BEGIN
    IF p_id = sentinel_org THEN
        RETURN 'not_found';
    END IF;

    SET LOCAL row_security = off;

    org_exists := platform_lock_organization_accounts_for_removal(p_id) IS NOT NULL;
    IF NOT org_exists THEN
        SET LOCAL row_security = on;
        RETURN 'not_found';
    END IF;

    IF EXISTS (SELECT 1 FROM docs_evidence_legal_holds WHERE org_id = p_id AND status = 'ACTIVE') THEN
        RETURN 'blocked_legal_hold';
    END IF;

    has_data := platform_tenant_has_data(p_id);

    IF has_data THEN
        SET LOCAL row_security = on;
        RETURN 'blocked_has_data';
    END IF;

    -- Any other row that goes with the organization would be lost without a word.
    FOR child IN
        SELECT conrelid::regclass::text FROM pg_catalog.pg_constraint
        WHERE contype = 'f' AND confdeltype = 'c' AND confrelid = 'organizations'::regclass
          AND conrelid::regclass::text <> ALL (shell || follows)
    LOOP
        EXECUTE format('SELECT EXISTS (SELECT 1 FROM %s WHERE org_id = $1)', child)
            INTO has_data USING p_id;
        IF has_data THEN
            SET LOCAL row_security = on;
            RETURN 'blocked_has_data';
        END IF;
    END LOOP;

    PERFORM auth_security.retire_company_accounts(p_id);

    DELETE FROM auth_refresh_tokens         WHERE org_id = p_id;
    DELETE FROM auth_refresh_token_families WHERE org_id = p_id;
    DELETE FROM auth_webauthn_credentials   WHERE org_id = p_id;
    DELETE FROM auth_webauthn_ceremonies
        WHERE user_id IN (SELECT id FROM users WHERE org_id = p_id);
    DELETE FROM auth_bootstrap_credentials  WHERE org_id = p_id;

    DELETE FROM user_branches WHERE org_id = p_id;

    PERFORM set_config('app.audit_rehome', 'on', true);
    UPDATE audit_events
    SET org_id    = sentinel_org,
        actor     = NULL,
        branch_id = NULL
    WHERE org_id = p_id;
    PERFORM set_config('app.audit_rehome', 'off', true);

    -- Setting history is append-only for everything but a removal.
    PERFORM set_config('app.platform_force_remove_org', 'on', true);
    FOREACH child IN ARRAY shell LOOP
        EXECUTE format('DELETE FROM %I WHERE org_id = $1', child) USING p_id;
    END LOOP;
    PERFORM set_config('app.platform_force_remove_org', 'off', true);
    DELETE FROM users    WHERE org_id = p_id;
    DELETE FROM branches WHERE org_id = p_id;
    DELETE FROM regions  WHERE org_id = p_id;

    DELETE FROM organizations WHERE id = p_id;

    SET LOCAL row_security = on;
    RETURN 'removed';
EXCEPTION WHEN integrity_constraint_violation THEN
    -- A record that restricts the deletion still belongs to the tenant; nothing was removed.
    RAISE LOG 'tenant % is not empty: %', p_id, SQLERRM;
    RETURN 'blocked_has_data';
END;
$$;
