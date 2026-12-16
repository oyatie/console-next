-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — the account trigger gives an unlinked account its own person, and existing unlinked accounts get theirs.
-- contract-of: 20261023090000000
--
-- Rollback rehearsal (an older release on this schema): its writers unlink by writing employee_id = NULL,
-- which now also gives the account its own person, and its readers take users.person_id as they find it.
-- Restoring the previous function leaves the accounts with the persons they were given.
SET LOCAL lock_timeout = '2s';

-- A sign-in account unlinked from its employee becomes its own person, with the name and phone it
-- showed (its person's facts then), as the self-binding revoke already does. Otherwise the account kept the employee's person,
-- and an HR delete of that employee erased the live account's name and phone with the person.
-- Every unlink path writes employee_id = NULL, so the account trigger covers them all; a path that
-- names the account's person itself (the self-binding revoke) is left as it chose.
CREATE OR REPLACE FUNCTION console_account_binding() RETURNS TRIGGER
LANGUAGE plpgsql SET search_path=pg_catalog AS $$
DECLARE linked UUID; attrs JSONB;
BEGIN
    IF TG_OP='UPDATE' AND public.console_person_erasing() THEN RETURN NEW; END IF;
    IF NEW.is_tenant_ops THEN NEW.principal_kind:='OPERATIONS';
    ELSIF EXISTS(SELECT 1 FROM public.organizations WHERE id=NEW.org_id AND slug='platform') THEN NEW.principal_kind:='VENDOR';
    ELSE NEW.principal_kind:='TENANT_PERSON'; END IF;
    -- Unlinked from its employee, an account (a tenant person, or the operations account the sole operator
    -- bound to their own record) keeps its profile as its own person.
    IF TG_OP='UPDATE' AND NEW.employee_id IS NULL AND OLD.employee_id IS NOT NULL
       AND (NEW.principal_kind='TENANT_PERSON' OR (NEW.principal_kind='OPERATIONS' AND OLD.is_tenant_ops))
       AND NEW.person_id IS NOT DISTINCT FROM OLD.person_id
       AND NEW.person_id=public.console_employee_person(NEW.org_id,OLD.employee_id) THEN
        INSERT INTO public.persons(org_id,id) VALUES(NEW.org_id,NEW.id) ON CONFLICT DO NOTHING;
        IF public.console_person_facts(NEW.org_id,NEW.id) IS NULL THEN
            attrs:=public.console_person_facts(NEW.org_id,OLD.person_id);
            PERFORM public.console_revise_person_facts(NEW.org_id,NEW.id,jsonb_build_object(
                'legal_name',coalesce(attrs->>'display_name',attrs->>'legal_name',OLD.display_name),
                'phone',coalesce(attrs->>'phone',OLD.phone)),NEW.id);
        END IF;
        NEW.person_id:=NEW.id;
    END IF;
    IF NEW.principal_kind<>'TENANT_PERSON' THEN
        IF NEW.principal_kind='VENDOR' OR (TG_OP='UPDATE' AND NOT OLD.is_tenant_ops) THEN
            NEW.person_id:=NULL;
        ELSIF TG_OP='UPDATE' AND OLD.person_id IS NOT NULL AND NEW.person_id IS NULL THEN
            NEW.person_id:=OLD.person_id;
        END IF;
        RETURN NEW;
    END IF;
    IF TG_OP='INSERT' OR NEW.employee_id IS DISTINCT FROM OLD.employee_id
      OR OLD.principal_kind<>'TENANT_PERSON' THEN
        IF NEW.employee_id IS NOT NULL THEN
            linked:=public.console_bind_employee_person(NEW.org_id,NEW.employee_id,NULL);
            NEW.person_id:=linked;
        ELSIF TG_OP='INSERT' AND NEW.person_id IS NOT NULL THEN
            IF NOT EXISTS(SELECT 1 FROM public.persons WHERE org_id=NEW.org_id AND id=NEW.person_id) THEN
                RAISE EXCEPTION USING ERRCODE='23503', MESSAGE='person binding is not in this tenant';
            END IF;
        END IF;
        IF NEW.person_id IS NULL THEN NEW.person_id:=NEW.id; END IF;
        attrs:=public.console_person_facts(NEW.org_id,NEW.person_id);
        IF attrs IS NOT NULL THEN
            NEW.display_name:=coalesce(attrs->>'display_name',attrs->>'legal_name',NEW.display_name);
        END IF;
    END IF;
    RETURN NEW;
END $$;

-- Accounts unlinked before this release still share an employee's person: each gets its own.
-- Migration execution arms one tenant at a time.
DO $$ DECLARE o RECORD; u RECORD; previous TEXT:=current_setting('app.current_org',true); BEGIN
    FOR o IN SELECT id FROM organizations ORDER BY id LOOP
        PERFORM set_config('app.current_org',o.id::TEXT,true);
        FOR u IN SELECT a.id,a.org_id,a.display_name,a.phone,
                        console_person_facts(a.org_id,a.person_id) AS facts FROM users a
            WHERE a.org_id=o.id AND a.principal_kind IN ('TENANT_PERSON','OPERATIONS') AND a.employee_id IS NULL
              AND a.person_id IS NOT NULL AND a.person_id<>a.id
              AND EXISTS (SELECT 1 FROM employee_person_bindings b
                           WHERE b.org_id=a.org_id AND b.person_id=a.person_id)
            ORDER BY a.id FOR UPDATE LOOP
            INSERT INTO persons(org_id,id) VALUES(u.org_id,u.id) ON CONFLICT DO NOTHING;
            IF console_person_facts(u.org_id,u.id) IS NULL THEN
                PERFORM console_revise_person_facts(u.org_id,u.id,jsonb_build_object(
                    'legal_name',coalesce(u.facts->>'display_name',u.facts->>'legal_name',u.display_name),
                    'phone',coalesce(u.facts->>'phone',u.phone)),u.id);
            END IF;
            UPDATE users SET person_id=u.id WHERE org_id=u.org_id AND id=u.id;
        END LOOP;
    END LOOP;
    PERFORM set_config('app.current_org',coalesce(previous,''),true);
END $$;
