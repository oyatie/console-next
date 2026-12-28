-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: expand — The function keeps its signature and result; it also moves the version of the records it changes.
SET LOCAL lock_timeout = '2s';

-- A person's name, birth date and phone are written onto each of their employment records. A record's
-- updated_at is what a save is judged by, so without moving it a page opened before took the new value
-- for the old one and wrote over it. The running release calls the function as before.
CREATE OR REPLACE FUNCTION public.console_project_person_facts(p_org UUID,p_person UUID) RETURNS VOID
LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$
DECLARE attrs JSONB; phone_moved BOOLEAN;
BEGIN
    attrs:=public.console_person_facts(p_org,p_person);
    IF attrs IS NULL THEN RETURN; END IF;
    -- A record without an employment profile shows the person's phone and stores none, so the revision tells.
    SELECT r.created_at=now() AND r.before IS NOT NULL AND r.before->'phone' IS DISTINCT FROM attrs->'phone' INTO phone_moved
    FROM (SELECT v.version,v.created_at,lag(v.attributes) OVER (ORDER BY v.version) AS before
          FROM public.person_revisions v WHERE v.org_id=p_org AND v.person_id=p_person) r
    ORDER BY r.version DESC LIMIT 1;
    -- The employment records before their profiles, in the order every other writer takes them.
    UPDATE public.employees e SET name=coalesce(attrs->>'legal_name',e.name),
        birth_date=CASE WHEN attrs ? 'birth_date' THEN (attrs->>'birth_date')::DATE ELSE e.birth_date END,
        updated_at=now()
    FROM public.employee_person_bindings b
        LEFT JOIN public.employee_employment_profiles p ON p.org_id=b.org_id AND p.employee_id=b.employee_id
    WHERE b.org_id=p_org AND b.person_id=p_person AND e.org_id=b.org_id AND e.id=b.employee_id
      AND e.pii_destroyed_at IS NULL
      AND (e.name IS DISTINCT FROM coalesce(attrs->>'legal_name',e.name)
        OR (attrs ? 'birth_date' AND e.birth_date IS DISTINCT FROM (attrs->>'birth_date')::DATE)
        OR phone_moved
        OR (attrs ? 'phone' AND p.employee_id IS NOT NULL AND p.phone_e164 IS DISTINCT FROM attrs->>'phone'));
    UPDATE public.employee_employment_profiles p SET phone_e164=attrs->>'phone'
    FROM public.employee_person_bindings b JOIN public.employees e ON e.org_id=b.org_id AND e.id=b.employee_id
    WHERE b.org_id=p_org AND b.person_id=p_person AND p.org_id=b.org_id AND p.employee_id=b.employee_id
      AND e.pii_destroyed_at IS NULL AND attrs ? 'phone' AND p.phone_e164 IS DISTINCT FROM attrs->>'phone';
    -- Account contact/sign-in phones have their own global uniqueness contract.
    UPDATE public.users u SET display_name=coalesce(attrs->>'display_name',attrs->>'legal_name',u.display_name)
    WHERE u.org_id=p_org AND u.person_id=p_person
      AND u.display_name IS DISTINCT FROM coalesce(attrs->>'display_name',attrs->>'legal_name',u.display_name);
END $$;
