//! Placement counts and the unplaced queue use the same as-of assignment view.
use crate::PgOnboardingError;
use console_onboarding_domain::{Breakdown, Record, Records};
use sqlx::{Postgres, Row, Transaction};

macro_rules! current { () => { "WITH RECURSIVE today AS (SELECT entity_today() AS d), \
 people AS (SELECT e.id, e.org_id, entity_employed_on(entity_today(), e.hire_on, e.exit_on, e.employment_status) AS employed, e.org_unit_id, e.source_metadata, a.workplace_id IS NULL AS unplaced, a.legal_entity_id, a.workplace_id \
 FROM (SELECT id,org_id,hire_on,exit_on,employment_status,org_unit_id,source_metadata,merged_into_employee_id FROM employees) e LEFT JOIN employment_resolved_assignments a ON a.employee_id=e.id AND a.org_id=e.org_id \
 WHERE entity_employment_status_on(entity_today(), e.hire_on, e.exit_on, e.employment_status) NOT IN ('EXITED','VOIDED') \
 AND e.merged_into_employee_id IS NULL) " }; }

pub(crate) async fn records(
    tx: &mut Transaction<'_, Postgres>,
) -> Result<Records, PgOnboardingError> {
    let sql = concat!(
        current!(),
        ", reviewed AS (SELECT *, employed AND (org_unit_id IS NULL OR org_unit_id NOT IN (SELECT department_unit_ids())) AND id NOT IN (SELECT supervised_without_department_employee_ids()) AS no_department FROM people) \
        SELECT id::text, (SELECT p.name FROM person_employees_current p WHERE p.org_id=reviewed.org_id AND p.id=reviewed.id) AS name, legal_entity_id::text AS entity, employed, no_department, \
        unplaced, \
        (org_unit_id IS NULL AND source_metadata ? 'unresolved_org_unit') AS department_missing \
        FROM reviewed WHERE no_department OR legal_entity_id IS NULL OR unplaced \
        OR (org_unit_id IS NULL AND source_metadata ? 'unresolved_org_unit') ORDER BY name, id"
    );
    let rows = sqlx::query(sql).fetch_all(tx.as_mut()).await?;
    let mut out = Records::new();
    for r in rows {
        let entity: Option<String> = r.try_get("entity")?;
        // The people the headline counts: someone starting later is not on payroll yet.
        let unknown = entity.is_none() && r.try_get::<bool, _>("employed")?;
        let record = Record {
            kind: "employee".into(),
            id: r.try_get("id")?,
            name: r.try_get("name")?,
            legal_entity_id: entity.unwrap_or_else(|| uuid::Uuid::nil().to_string()),
        };
        if r.try_get::<bool, _>("unplaced")? {
            out.entry("unplaced_people".into())
                .or_default()
                .push(record.clone());
        }
        if r.try_get::<bool, _>("department_missing")? {
            out.entry("unresolved_departments".into())
                .or_default()
                .push(record.clone());
        }
        if r.try_get::<bool, _>("no_department")? {
            out.entry("people_without_department".into())
                .or_default()
                .push(record.clone());
        }
        if unknown {
            out.entry("entity_unknown_people".into())
                .or_default()
                .push(record);
        }
    }
    Ok(out)
}

pub(crate) async fn breakdown(
    tx: &mut Transaction<'_, Postgres>,
) -> Result<Vec<Breakdown>, PgOnboardingError> {
    let sql = concat!(
        current!(),
        ", heads AS (SELECT DISTINCT ON (org_unit_id) org_unit_id, attributes \
         FROM org_unit_revisions ORDER BY org_unit_id, version DESC), \
        up AS (SELECT h.org_unit_id AS unit, h.org_unit_id, h.attributes, 0 AS depth FROM heads h \
          WHERE h.org_unit_id IN (SELECT department_unit_ids()) \
          UNION ALL SELECT u.unit, h.org_unit_id, h.attributes, u.depth + 1 FROM heads h JOIN up u \
            ON h.org_unit_id::text = u.attributes->>'parent_id' \
          WHERE u.depth < 64 AND h.attributes->>'status' IS DISTINCT FROM 'dissolved'), \
        units AS (SELECT DISTINCT ON (u.unit) u.unit, p.legal_entity_id, p.workplace_id \
          FROM up u JOIN org_unit_placements p ON p.org_unit_id = u.org_unit_id \
          WHERE p.valid_from <= (SELECT d FROM today) \
            AND (p.valid_to IS NULL OR p.valid_to > (SELECT d FROM today)) ORDER BY u.unit, u.depth), nodes AS ( \
        SELECT 'legal_entity' AS kind, e.id, e.id AS entity, e.sort_order AS e_order, e.created_at AS e_created, \
          NULL::int AS w_order, NULL::timestamptz AS w_created, \
          COALESCE((SELECT name FROM legal_entity_revisions r WHERE r.legal_entity_id = e.id ORDER BY version DESC LIMIT 1), '') AS name, \
          (SELECT count(*) FROM people WHERE employed AND legal_entity_id = e.id) AS people, \
          (SELECT count(*) FROM units WHERE legal_entity_id = e.id) AS units \
          FROM legal_entities e WHERE voided_at IS NULL AND closed_on IS NULL \
        UNION ALL SELECT 'workplace', w.id, w.legal_entity_id, le.sort_order, le.created_at, w.sort_order, w.created_at, \
          COALESCE((SELECT name FROM workplace_revisions r WHERE r.workplace_id = w.id ORDER BY version DESC LIMIT 1), ''), \
          (SELECT count(*) FROM people WHERE employed AND workplace_id = w.id), (SELECT count(*) FROM units WHERE workplace_id = w.id) \
          FROM workplaces w LEFT JOIN legal_entities le ON le.id = w.legal_entity_id \
          WHERE w.voided_at IS NULL AND w.closed_on IS NULL \
        UNION ALL SELECT 'legal_entity_unknown', '00000000-0000-0000-0000-000000000000'::uuid, '00000000-0000-0000-0000-000000000000'::uuid, \
          NULL::int, 'infinity'::timestamptz, NULL::int, NULL::timestamptz, '', count(*), 0::bigint \
          FROM people WHERE employed AND legal_entity_id IS NULL HAVING count(*) > 0) \
        SELECT kind, id::text, entity::text, name, people, units FROM nodes \
        ORDER BY e_order NULLS LAST, e_created, entity, kind, w_order NULLS LAST, w_created, id"
    );
    sqlx::query(sql)
        .fetch_all(tx.as_mut())
        .await?
        .iter()
        .map(|r| {
            Ok(Breakdown {
                kind: r.try_get("kind")?,
                id: r.try_get("id")?,
                name: r.try_get("name")?,
                legal_entity_id: r.try_get("entity")?,
                people: r.try_get("people")?,
                units: r.try_get("units")?,
            })
        })
        .collect()
}

/// The checklist needs counts, without preview records or personal display facts.
pub(crate) async fn counts(
    tx: &mut Transaction<'_, Postgres>,
) -> Result<[i64; 4], PgOnboardingError> {
    let row: (i64,i64,i64,i64) = sqlx::query_as(concat!(current!(),
        "SELECT count(*) FILTER (WHERE unplaced), \
         count(*) FILTER (WHERE org_unit_id IS NULL AND source_metadata ? 'unresolved_org_unit'), \
         count(*) FILTER (WHERE employed AND (org_unit_id IS NULL OR org_unit_id NOT IN (SELECT department_unit_ids())) AND id NOT IN (SELECT supervised_without_department_employee_ids())), \
         count(*) FILTER (WHERE employed AND legal_entity_id IS NULL) FROM people"))
        .fetch_one(tx.as_mut()).await?;
    Ok([row.0, row.1, row.2, row.3])
}
