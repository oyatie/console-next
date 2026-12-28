-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — a new trigger on employment_assignments replaces the text "legal entity undecided" of a person it places by the name of the legal entity; every write of the previous release is accepted as before.
-- contract-of: 0259
-- migration-backfill: name the legal entity of people already placed whose stored company still says it is undecided.
-- What reads the text: the undo of a move, which gives nobody "undecided" back; the staff list's company filter; and the
-- count of a legal entity's people an organisation change shows. Each finds the person under the right name from now on.
-- Rollback: drop the trigger employment_assignments_name_company and its function. The names already given are right and
-- stay; the previous release leaves "undecided" on the next person it places by hand, and running this again names them.
SET LOCAL lock_timeout = '2s';

-- The import stores a person nobody has placed as "legal entity undecided". Their first placement decides it, whichever
-- command writes it; any other company text is left to the command that wrote it.
CREATE FUNCTION employment_assignments_name_company() RETURNS trigger
LANGUAGE plpgsql SET search_path = pg_catalog, public AS $$
BEGIN
    UPDATE employees e SET company = r.name
      FROM (SELECT x.name FROM legal_entity_revisions x
             WHERE x.org_id = NEW.org_id AND x.legal_entity_id = NEW.legal_entity_id
             ORDER BY x.effective_from > entity_today(), abs(x.effective_from - entity_today()), x.version DESC
             LIMIT 1) r
     WHERE e.org_id = NEW.org_id AND e.id = NEW.employee_id AND e.company = U&'\BC95\C778 \BBF8\C815';
    RETURN NULL;
END $$;
REVOKE ALL ON FUNCTION employment_assignments_name_company() FROM PUBLIC;
CREATE TRIGGER employment_assignments_name_company AFTER INSERT ON employment_assignments
    FOR EACH ROW WHEN (NEW.legal_entity_id IS NOT NULL AND NEW.superseded_at IS NULL)
    EXECUTE FUNCTION employment_assignments_name_company();

-- Migrations may run as a non-bypass owner against forced RLS.
DO $$
DECLARE
    tenant UUID;
    previous_org TEXT := current_setting('app.current_org', true);
BEGIN
    FOR tenant IN SELECT id FROM platform_list_organizations() LOOP
        PERFORM set_config('app.current_org', tenant::text, true);
        UPDATE employees e SET company = named.name
          FROM employment_resolved_assignments a
          CROSS JOIN LATERAL (SELECT x.name FROM legal_entity_revisions x
                 WHERE x.org_id = a.org_id AND x.legal_entity_id = a.legal_entity_id
                 ORDER BY x.effective_from > entity_today(), abs(x.effective_from - entity_today()), x.version DESC
                 LIMIT 1) named
         WHERE e.org_id = tenant AND e.company = U&'\BC95\C778 \BBF8\C815'
           AND a.org_id = e.org_id AND a.employee_id = e.id;
    END LOOP;
    PERFORM set_config('app.current_org', coalesce(previous_org, ''), true);
END $$;
