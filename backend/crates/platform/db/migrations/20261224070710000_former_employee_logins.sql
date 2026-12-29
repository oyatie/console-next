-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — Somebody who has left can sign in for their own pay slips and certificates until a set instant.
-- contract-of: 20261014021847364
SET LOCAL lock_timeout = '2s';

-- The login itself stays off (is_active = false), so a release that does not know this column refuses every sign-in.
ALTER TABLE users ADD COLUMN former_until TIMESTAMPTZ NULL;
COMMENT ON COLUMN users.former_until IS
    'pd:personal — until when a former employee may sign in for their own pay slips and certificates; combinable personal identifier';

-- A login switched on again is an ordinary one, whichever release switches it on.
CREATE FUNCTION users_end_former_login() RETURNS trigger
LANGUAGE plpgsql SET search_path = pg_catalog
AS $$ BEGIN NEW.former_until := NULL; RETURN NEW; END $$;
REVOKE ALL ON FUNCTION users_end_former_login() FROM PUBLIC;
CREATE TRIGGER trg_users_end_former_login
    BEFORE UPDATE OF is_active ON users
    FOR EACH ROW
    WHEN (NEW.is_active AND NEW.former_until IS NOT NULL)
    EXECUTE FUNCTION users_end_former_login();

-- The account that stays when its company is erased keeps no date either.
DO $$
DECLARE
    installed TEXT := pg_get_functiondef('platform_delete_company_rows(uuid, name[], uuid[])'::regprocedure);
    patched TEXT := replace(installed, 'principal_kind = ''VENDOR'', erased_at',
        'principal_kind = ''VENDOR'', former_until = NULL, erased_at');
BEGIN
    IF patched = installed THEN
        RAISE EXCEPTION 'the emptying of an account was not found';
    END IF;
    EXECUTE patched;
END $$;

-- Offers a former employee their own passkeys; the finish of a sign-in decides what the login opens.
CREATE OR REPLACE FUNCTION platform_sign_in_options(p_identifier TEXT)
RETURNS TABLE (user_id UUID, credential_ids TEXT[])
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = public, pg_temp
SET row_security = off
AS $$
DECLARE
    v_login  TEXT := split_part(p_identifier, '@', 1);
    v_domain TEXT := split_part(p_identifier, '@', 2);
    v_org    UUID;
    v_user   UUID;
    v_ids    TEXT[];
BEGIN
    -- Only the slug is a domain until domain verification ships (#33). A
    -- SUSPENDED or ARCHIVED tenant answers like an unknown one (synthetic); the
    -- platform tier's own row is ARCHIVED by design (0036) and stays usable.
    -- Session issue refuses an inactive tenant again after proof (tenant_inactive).
    SELECT s.org_id, s.user_id INTO v_org, v_user
      FROM organization_domains d
      JOIN organizations o ON o.id = d.org_id
      JOIN user_sign_in_ids s ON s.org_id = o.id AND s.login = v_login
      JOIN users u ON u.id = s.user_id AND u.org_id = s.org_id
     WHERE d.slug = v_domain AND (u.is_active OR u.former_until > now())
       AND (d.retired_at IS NULL OR d.alias_until > now())
       AND (o.status = 'ACTIVE' OR o.id = '00000000-0000-0000-0000-00000000face'::uuid)
       AND (s.retired_at IS NULL OR s.alias_until > now());
    SELECT coalesce(array_agg(c.credential_id ORDER BY c.created_at, c.id), '{}')
      INTO v_ids
      FROM auth_webauthn_credentials c
     WHERE c.org_id = v_org AND c.user_id = v_user;
    IF cardinality(v_ids) = 0 THEN
        v_user := NULL;
        SELECT ARRAY[rtrim(translate(encode(hmac(convert_to(p_identifier, 'UTF8'), p.pepper, 'sha256'),
                                            'base64'), '+/', '-_'), '=')]
          INTO v_ids
          FROM auth_security.sign_in_pepper p;
    END IF;
    RETURN QUERY SELECT v_user, v_ids;
END $$;
REVOKE ALL ON FUNCTION platform_sign_in_options(TEXT) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION platform_sign_in_options(TEXT) TO console_rt;
