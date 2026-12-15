-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand
SET LOCAL lock_timeout = '2s';

-- Both lookups return one row per call: a tenant's facts, or the organization with that id. Planned
-- at a set-returning function's default of a thousand rows, the platform tenant reads that join them
-- laterally estimated a million rows and compiled the statement through JIT on every call. Only the
-- row estimate changes; the bodies are the current ones.
CREATE OR REPLACE FUNCTION platform_tenant_facts(p_id UUID)
RETURNS TABLE(removable BOOLEAN, removal_refusal TEXT, lifecycle TEXT, code_issued_count BIGINT, passkey_registered_count BIGINT)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public, pg_temp SET row_security = off ROWS 1
AS $$
 WITH facts AS (
 SELECT
 EXISTS(SELECT 1 FROM docs_evidence_legal_holds WHERE org_id=p_id AND status='ACTIVE') held,
 platform_tenant_has_data(p_id) has_data,
 platform_tenant_admin_enrolled(p_id) enrolled,
 EXISTS(SELECT 1 FROM tenant_phase WHERE org_id=p_id AND go_live_at IS NOT NULL) operating,
 EXISTS(SELECT 1 FROM tenant_phase WHERE org_id=p_id) setup,
 (SELECT count(*) FROM person_accounts_current u WHERE u.org_id=p_id AND u.is_active
  AND EXISTS(SELECT 1 FROM auth_bootstrap_credentials c WHERE c.user_id=u.id AND c.consumed_at IS NULL AND c.revoked_at IS NULL AND c.expires_at>statement_timestamp() AND c.redeemed_at IS NULL)
  AND NOT EXISTS(SELECT 1 FROM auth_webauthn_credentials c WHERE c.user_id=u.id)) issued,
 (SELECT count(*) FROM person_accounts_current u WHERE u.org_id=p_id AND u.is_active
  AND EXISTS(SELECT 1 FROM auth_webauthn_credentials c WHERE c.user_id=u.id)) registered
 )
 SELECT NOT held AND NOT has_data,
 CASE WHEN held THEN 'blocked_legal_hold' WHEN has_data THEN 'tenant_has_data' END,
 CASE WHEN operating THEN 'OPERATING' WHEN enrolled AND setup THEN 'SETUP' WHEN enrolled THEN 'ENROLLED' WHEN issued>0 THEN 'CODE_ISSUED' ELSE 'OPENED' END,
 issued, registered FROM facts
$$;

CREATE OR REPLACE FUNCTION platform_get_organization(p_id UUID)
RETURNS TABLE (
    id UUID,
    slug TEXT,
    name TEXT,
    status TEXT,
    created_at TIMESTAMPTZ,
    updated_at TIMESTAMPTZ,
    group_id UUID,
    group_slug TEXT,
    group_name TEXT
)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = public, pg_temp
ROWS 1
AS $$
BEGIN
    SET LOCAL row_security = off;

    RETURN QUERY
        SELECT
            o.id,
            o.slug,
            o.name,
            o.status,
            o.created_at,
            o.updated_at,
            g.id AS group_id,
            g.slug AS group_slug,
            g.name AS group_name
        FROM organizations o
        LEFT JOIN groups g ON g.id = o.group_id
        WHERE o.id = p_id
          AND o.id <> '00000000-0000-0000-0000-00000000face'::uuid;

    SET LOCAL row_security = on;
EXCEPTION WHEN OTHERS THEN
    SET LOCAL row_security = on;
    RAISE;
END;
$$;
