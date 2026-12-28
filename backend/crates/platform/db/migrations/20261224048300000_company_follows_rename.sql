-- SPDX-License-Identifier: LicenseRef-Proprietary
-- migration-class: contract — a new trigger on legal_entity_revisions gives the people of a renamed legal entity its new name; every write of the previous release is accepted as before.
-- contract-of: 0257
-- migration-backfill: give people whose stored company is an earlier name of their legal entity the name it has now.
-- What reads the stored name: the undo of a move, the staff list's company filter, and the count of a legal entity's people
-- an organisation change shows (see 20261224048000000).
-- Rollback: drop the trigger legal_entity_revisions_name_people, its function and employee_companies_follow. The names
-- already given are right and stay; after a later rename the previous release keeps the old name on people's records, and
-- running this again gives them the new one.
SET LOCAL lock_timeout = '2s';

-- The company stored beside a person is a copy of their legal entity's name. It follows the name the entity has today, or
-- had when the person left; a text that never was the entity's name is somebody's own and stays.
CREATE FUNCTION employee_companies_follow(tenant UUID, entity UUID) RETURNS BIGINT
LANGUAGE sql SET search_path = pg_catalog, public AS $$
    WITH moved AS (
        UPDATE employees e SET company = named.name
          FROM employment_resolved_assignments a
          JOIN employees p ON p.org_id = a.org_id AND p.id = a.employee_id
          CROSS JOIN LATERAL (SELECT LEAST(entity_today(), p.exit_on) AS on_day) d
          CROSS JOIN LATERAL (SELECT x.name FROM legal_entity_revisions x
                 WHERE x.org_id = a.org_id AND x.legal_entity_id = a.legal_entity_id
                 ORDER BY x.effective_from > d.on_day, abs(x.effective_from - d.on_day), x.version DESC
                 LIMIT 1) named
         WHERE a.org_id = tenant AND a.legal_entity_id = entity
           AND e.org_id = tenant AND e.id = a.employee_id AND e.company <> named.name
           AND e.company IN (SELECT x.name FROM legal_entity_revisions x WHERE x.org_id = tenant AND x.legal_entity_id = entity)
           AND (SELECT count(DISTINCT x.name) > 1 FROM legal_entity_revisions x WHERE x.org_id = tenant AND x.legal_entity_id = entity)
        RETURNING 1
    ) SELECT count(*) FROM moved
$$;
REVOKE ALL ON FUNCTION employee_companies_follow(UUID, UUID) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION employee_companies_follow(UUID, UUID) TO console_rt;

-- A name dated ahead changes nothing yet: the scheduled lifecycle run applies it on its day.
CREATE FUNCTION legal_entity_revisions_name_people() RETURNS trigger
LANGUAGE plpgsql SET search_path = pg_catalog, public AS $$
BEGIN
    PERFORM employee_companies_follow(NEW.org_id, NEW.legal_entity_id);
    RETURN NULL;
END $$;
REVOKE ALL ON FUNCTION legal_entity_revisions_name_people() FROM PUBLIC;
CREATE TRIGGER legal_entity_revisions_name_people AFTER INSERT ON legal_entity_revisions
    FOR EACH ROW WHEN (NEW.version > 1) EXECUTE FUNCTION legal_entity_revisions_name_people();

-- Migrations may run as a non-bypass owner against forced RLS.
DO $$
DECLARE
    tenant UUID;
    previous_org TEXT := current_setting('app.current_org', true);
BEGIN
    FOR tenant IN SELECT id FROM platform_list_organizations() LOOP
        PERFORM set_config('app.current_org', tenant::text, true);
        PERFORM employee_companies_follow(tenant, e.id) FROM legal_entities e WHERE e.org_id = tenant;
    END LOOP;
    PERFORM set_config('app.current_org', coalesce(previous_org, ''), true);
END $$;
