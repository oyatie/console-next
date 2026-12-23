-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
SET LOCAL lock_timeout = '2s';

-- Only a newly opened customer account is empty. One that went live or accepted the terms is a
-- customer before it registers a legal entity or an employee, and so is one with a second account, a
-- support session, or a request nobody has finished. The rest of the body is the current one.
CREATE OR REPLACE FUNCTION platform_tenant_has_data(p_id UUID) RETURNS BOOLEAN
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public, pg_temp SET row_security = off
AS $$
    SELECT
        EXISTS (SELECT 1 FROM legal_entities WHERE org_id = p_id)
     OR EXISTS (SELECT 1 FROM employees WHERE org_id = p_id)
     OR EXISTS (SELECT 1 FROM employment_heads WHERE org_id = p_id)
     OR EXISTS (SELECT 1 FROM org_units WHERE org_id = p_id)
     OR EXISTS (
         SELECT 1 FROM person_revisions r WHERE r.org_id = p_id
         AND NOT (r.origin = 'binding' AND r.version = 1 AND EXISTS (
             SELECT 1 FROM users u WHERE u.org_id = r.org_id AND u.person_id = r.person_id
             AND u.is_tenant_ops AND u.employee_id IS NULL
         ))
     )
     OR EXISTS (SELECT 1 FROM docs_evidence_objects WHERE org_id = p_id)
     OR EXISTS (SELECT 1 FROM docs_evidence_legal_holds WHERE org_id = p_id)
     OR EXISTS (SELECT 1 FROM registry_equipment           WHERE org_id = p_id)
     OR EXISTS (SELECT 1 FROM work_orders                   WHERE org_id = p_id)
     OR EXISTS (SELECT 1 FROM registry_sites               WHERE org_id = p_id)
     OR EXISTS (SELECT 1 FROM registry_customers           WHERE org_id = p_id)
     OR EXISTS (SELECT 1 FROM inspection_rounds            WHERE org_id = p_id)
     OR EXISTS (SELECT 1 FROM regular_inspection_schedules WHERE org_id = p_id)
     OR EXISTS (SELECT 1 FROM sales_listings               WHERE org_id = p_id)
     OR EXISTS (SELECT 1 FROM customer_inquiries           WHERE org_id = p_id)
     OR EXISTS (SELECT 1 FROM financial_rental_quotes      WHERE org_id = p_id)
     OR EXISTS (SELECT 1 FROM financial_purchase_requests  WHERE org_id = p_id)
     OR EXISTS (SELECT 1 FROM financial_purchase_attachments WHERE org_id = p_id)
     OR EXISTS (SELECT 1 FROM financial_regular_purchase_prices WHERE org_id = p_id)
     OR EXISTS (SELECT 1 FROM financial_expense_ledger      WHERE org_id = p_id)
     OR EXISTS (SELECT 1 FROM equipment_cost_ledger        WHERE org_id = p_id)
     OR EXISTS (SELECT 1 FROM messenger_threads            WHERE org_id = p_id)
     OR EXISTS (SELECT 1 FROM location_consents            WHERE org_id = p_id)
     OR EXISTS (SELECT 1 FROM site_attendance_events       WHERE org_id = p_id)
     OR EXISTS (SELECT 1 FROM governance_findings          WHERE org_id = p_id)
     OR EXISTS (SELECT 1 FROM registered_devices rd
                JOIN users u ON u.id = rd.user_id WHERE u.org_id = p_id)
     OR EXISTS (SELECT 1 FROM tenant_phase WHERE org_id = p_id AND phase = 'OPERATING')
     OR EXISTS (SELECT 1 FROM tenant_terms_acceptances WHERE org_id = p_id)
     OR (SELECT count(*) > 1 FROM users WHERE org_id = p_id)
     -- A support session that started is the customer's record of who saw its account.
     OR EXISTS (SELECT 1 FROM support_sessions WHERE org_id = p_id
                AND (started_at IS NOT NULL OR state IN ('REQUESTED', 'OPERATOR_APPROVED')))
     OR EXISTS (SELECT 1 FROM platform_request_events e WHERE e.org_id = p_id AND e.action <> 'RESOLVE'
                AND NOT EXISTS (SELECT 1 FROM platform_request_events later WHERE later.org_id = e.org_id
                                AND later.request_id = e.request_id AND later.revision > e.revision))
     OR EXISTS (SELECT 1 FROM organization_domain_requests WHERE org_id = p_id AND resolved_at IS NULL)
     -- An access recovery nobody cancelled is under way, or is the record of who reset the account.
     OR EXISTS (SELECT 1 FROM ops_recovery_requests WHERE org_id = p_id AND cancelled_at IS NULL)
;
$$;

-- An admin who tried the product leaves more than an account: a finished support request and its
-- notices, command receipts, settings and access rules. All of these refer to the organization or
-- its account, so removing an empty tenant now clears them too, children first.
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
        'access_review_items', 'access_reviews', 'approval_policies',
        'approval_policy_steps', 'cedar_policy_catalog_entries', 'cedar_policy_drafts',
        'command_outcomes', 'employee_number_rules', 'excel_export_logs', 'notification_policies',
        'notifications', 'org_runtime_flags', 'platform_request_events', 'reason_codes',
        'roster_field_definitions', 'support_session_decisions', 'support_sessions',
        'tenant_phase', 'tenant_phase_events', 'tenant_setting_overrides',
        'tenant_setup_step_owners', 'user_feature_preferences',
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
EXCEPTION WHEN foreign_key_violation OR restrict_violation THEN
    -- A record that restricts the deletion still belongs to the tenant; nothing was removed.
    RAISE LOG 'tenant % is not empty: %', p_id, SQLERRM;
    RETURN 'blocked_has_data';
END;
$$;
