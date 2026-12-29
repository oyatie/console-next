//! Placement counts and the unplaced queue use the same as-of assignment view.
//!
//! These reads are not `persistent`: the tenant is a setting of the transaction, not a parameter, so a prepared
//! statement keeps the plan of the tenant that ran it first. The plan made for an empty company took 49 seconds
//! for one with 1,600 people, and go-live was cut off.
use crate::PgOnboardingError;
use console_onboarding_domain::{Breakdown, Record, Records};
use console_platform_authz::access::{AccessSlice, AccessSubject, NodeKind, NodePath};
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

macro_rules! current { () => { "WITH RECURSIVE today AS (SELECT entity_today() AS d), \
 people AS (SELECT e.id, e.org_id, entity_employed_on(entity_today(), e.hire_on, e.exit_on, e.employment_status) AS employed, e.org_unit_id, e.source_metadata, a.workplace_id IS NULL AS unplaced, a.legal_entity_id, a.workplace_id, e.employment_status AS status \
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
    let rows = sqlx::query(sql)
        .persistent(false)
        .fetch_all(tx.as_mut())
        .await?;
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
        .persistent(false)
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
/// Nobody is supervised by a workplace while no workplace has a head, and asking resolves everybody's placement again.
pub(crate) async fn counts(
    tx: &mut Transaction<'_, Postgres>,
) -> Result<[i64; 4], PgOnboardingError> {
    let row: (i64,i64,i64,i64) = sqlx::query_as(concat!(current!(),
        "SELECT count(*) FILTER (WHERE unplaced), \
         count(*) FILTER (WHERE org_unit_id IS NULL AND source_metadata ? 'unresolved_org_unit'), \
         count(*) FILTER (WHERE employed AND (org_unit_id IS NULL OR org_unit_id NOT IN (SELECT department_unit_ids())) \
           AND (NOT EXISTS (SELECT 1 FROM workplaces WHERE head_employee_id IS NOT NULL) OR id NOT IN (SELECT supervised_without_department_employee_ids()))), \
         count(*) FILTER (WHERE employed AND legal_entity_id IS NULL) FROM people"))
        .persistent(false).fetch_one(tx.as_mut()).await?;
    Ok([row.0, row.1, row.2, row.3])
}

/// The legal entities, workplaces and department subtrees one domain's grants reach.
#[derive(Debug, Default, Clone)]
pub(crate) struct Scope {
    entities: Vec<Uuid>,
    workplaces: Vec<Uuid>,
    units: Vec<Uuid>,
}

impl Scope {
    fn is_empty(&self) -> bool {
        self.entities.is_empty() && self.workplaces.is_empty() && self.units.is_empty()
    }
}

/// Where a viewer whose grants stop short of the tenant reads: the org structure by its org grants, people by its
/// HR basics grants (as the roster does). `None` in a field is the whole tenant.
#[derive(Debug, Default)]
pub(crate) struct Reach {
    pub(crate) org: Option<Scope>,
    pub(crate) people: Option<Scope>,
}

/// The nodes Cedar lets the viewer use `group` on, or `None` for the whole tenant (the ops account or a tenant grant).
fn scope_of(subject: &AccessSubject, slice: &AccessSlice, group: &str) -> Option<Scope> {
    if subject.is_ops || slice.allows(group, &NodePath::tenant(subject.org)) == Ok(true) {
        return None;
    }
    let mut scope = Scope::default();
    for grant in &subject.grants {
        let Some(node) = grant.scope.node() else {
            continue;
        };
        if slice.allows(group, &grant.scope) != Ok(true) {
            continue;
        }
        match node.kind {
            NodeKind::Tenant => return None,
            NodeKind::LegalEntity => scope.entities.push(node.id),
            NodeKind::Workplace => scope.workplaces.push(node.id),
            NodeKind::Department => scope.units.push(node.id),
        }
    }
    Some(scope)
}

/// The nodes of the viewer's reading grants in any domain, or `None` when one of them is the tenant.
fn reading_scope(subject: &AccessSubject) -> Option<Scope> {
    if subject.is_ops {
        return None;
    }
    let mut scope = Scope::default();
    for (kind, id) in subject.reading_nodes() {
        match kind {
            NodeKind::Tenant => return None,
            NodeKind::LegalEntity => scope.entities.push(id),
            NodeKind::Workplace => scope.workplaces.push(id),
            NodeKind::Department => scope.units.push(id),
        }
    }
    Some(scope)
}

/// The viewer's reach, or `None` when both the org structure and the people are the whole tenant.
pub(crate) fn reach(subject: &AccessSubject, slice: &AccessSlice) -> Option<Reach> {
    let mut org = scope_of(subject, slice, "org::view");
    let mut people = scope_of(subject, slice, "hr_basic::view");
    // A domain the viewer holds nowhere follows the other one, and with neither held everything follows the nodes of
    // the viewer's reading grants, rather than counting nothing.
    let held = |scope: &Option<Scope>| scope.as_ref().is_none_or(|scope| !scope.is_empty());
    match (held(&org), held(&people)) {
        (false, false) => {
            org = reading_scope(subject);
            people.clone_from(&org);
        }
        (false, true) => org.clone_from(&people),
        (true, false) => people.clone_from(&org),
        (true, true) => {}
    }
    let reach = Reach { org, people };
    (reach.org.is_some() || reach.people.is_some()).then_some(reach)
}

/// The setup counts over one reach, and the legal entities and workplaces it holds (to keep only their records).
pub(crate) struct Scoped {
    pub(crate) entities: i64,
    pub(crate) registrations: i64,
    pub(crate) workplaces: i64,
    pub(crate) org_units: i64,
    pub(crate) employees: i64,
    pub(crate) starting_later: i64,
    /// unplaced, unresolved departments, without a department, legal entity unknown (as [`counts`]).
    pub(crate) people: [i64; 4],
    /// Assignments a migration could not map, of the people in reach.
    pub(crate) unmapped: i64,
    entity_ids: Vec<Uuid>,
    workplace_ids: Vec<Uuid>,
}

impl Scoped {
    /// Whether a checklist record (a legal entity, registration or workplace) is inside the reach.
    pub(crate) fn holds(&self, record: &Record) -> bool {
        let id = if record.kind == "workplace" {
            &record.id
        } else {
            &record.legal_entity_id
        };
        let ids = if record.kind == "workplace" {
            &self.workplace_ids
        } else {
            &self.entity_ids
        };
        Uuid::parse_str(id).is_ok_and(|id| ids.contains(&id))
    }
}

/// The counts the checklist shows, over `reach`. People and departments follow the HR roster's reach: an assignment
/// inside a held legal entity or workplace, else a department placed there (or under a held department). A held
/// department also counts the legal entity and workplace it sits at (its own placement or its nearest placed
/// ancestor's), which the setup steps stand on.
pub(crate) async fn scoped(
    tx: &mut Transaction<'_, Postgres>,
    reach: &Scope,
) -> Result<Scoped, PgOnboardingError> {
    let sql = concat!(
        current!(),
        ", heads AS (SELECT DISTINCT ON (org_unit_id) org_unit_id, attributes->>'parent_id' AS parent \
           FROM org_unit_revisions ORDER BY org_unit_id, version DESC), \
        pl AS (SELECT org_unit_id, COALESCE(legal_entity_id = ANY($1) OR workplace_id = ANY($2), false) AS inside \
           FROM org_unit_placements WHERE valid_to IS NULL), \
        down AS (SELECT org_unit_id, 0 AS d FROM pl WHERE inside \
           UNION SELECT h.org_unit_id, down.d + 1 FROM heads h JOIN down ON h.parent = down.org_unit_id::text \
           WHERE down.d < 64 AND NOT EXISTS (SELECT 1 FROM pl WHERE pl.org_unit_id = h.org_unit_id AND NOT pl.inside)), \
        sub AS (SELECT org_unit_id, 0 AS d FROM heads WHERE org_unit_id = ANY($3) \
           UNION SELECT h.org_unit_id, sub.d + 1 FROM heads h JOIN sub ON h.parent = sub.org_unit_id::text WHERE sub.d < 64), \
        up AS (SELECT h.org_unit_id AS root, h.org_unit_id, h.parent, 0 AS d FROM heads h WHERE h.org_unit_id = ANY($3) \
           UNION ALL SELECT up.root, h.org_unit_id, h.parent, up.d + 1 FROM heads h JOIN up ON h.org_unit_id::text = up.parent \
           WHERE up.d < 64), \
        sits AS (SELECT DISTINCT ON (up.root) p.legal_entity_id, p.workplace_id FROM up \
           JOIN org_unit_placements p ON p.org_unit_id = up.org_unit_id AND p.valid_to IS NULL ORDER BY up.root, up.d), \
        wp AS (SELECT id FROM workplaces WHERE voided_at IS NULL AND closed_on IS NULL \
           AND (id = ANY($2) OR legal_entity_id = ANY($1) OR id IN (SELECT workplace_id FROM sits))), \
        ent AS (SELECT id FROM legal_entities WHERE voided_at IS NULL AND closed_on IS NULL \
           AND (id = ANY($1) OR id IN (SELECT legal_entity_id FROM workplaces WHERE id = ANY($2)) \
             OR id IN (SELECT legal_entity_id FROM sits))), \
        mine AS (SELECT * FROM people WHERE ((legal_entity_id IS NOT NULL OR workplace_id IS NOT NULL) \
             AND (legal_entity_id = ANY($1) OR workplace_id = ANY($2))) \
           OR (legal_entity_id IS NULL AND workplace_id IS NULL AND org_unit_id IN (SELECT org_unit_id FROM down)) \
           OR org_unit_id IN (SELECT org_unit_id FROM sub)) \
        SELECT (SELECT count(*) FROM ent) AS entities, \
          (SELECT count(*) FROM business_registrations r WHERE r.voided_at IS NULL AND r.closed_on IS NULL \
             AND r.legal_entity_id IN (SELECT id FROM ent)) AS registrations, \
          (SELECT count(*) FROM wp) AS workplaces, \
          (SELECT count(*) FROM department_unit_ids() AS u(id) \
             WHERE u.id IN (SELECT org_unit_id FROM down UNION SELECT org_unit_id FROM sub)) AS org_units, \
          (SELECT count(*) FROM mine WHERE employed) AS employees, \
          (SELECT count(*) FROM mine WHERE status = 'PRE_HIRE') AS starting_later, \
          (SELECT count(*) FROM mine WHERE unplaced) AS unplaced, \
          (SELECT count(*) FROM mine WHERE org_unit_id IS NULL AND source_metadata ? 'unresolved_org_unit') AS unresolved, \
          (SELECT count(*) FROM mine WHERE employed AND (org_unit_id IS NULL OR org_unit_id NOT IN (SELECT department_unit_ids())) \
             AND id NOT IN (SELECT supervised_without_department_employee_ids())) AS without_department, \
          (SELECT count(*) FROM mine WHERE employed AND legal_entity_id IS NULL) AS entity_unknown, \
          (SELECT count(*) FROM employment_assignments a WHERE a.superseded_at IS NULL AND a.cause = 'MIGRATION_UNMAPPED' \
             AND a.employee_id IN (SELECT id FROM mine)) AS unmapped, \
          ARRAY(SELECT id FROM ent) AS entity_ids, ARRAY(SELECT id FROM wp) AS workplace_ids"
    );
    let r = sqlx::query(sql)
        .persistent(false)
        .bind(&reach.entities)
        .bind(&reach.workplaces)
        .bind(&reach.units)
        .fetch_one(tx.as_mut())
        .await?;
    Ok(Scoped {
        entities: r.try_get("entities")?,
        registrations: r.try_get("registrations")?,
        workplaces: r.try_get("workplaces")?,
        org_units: r.try_get("org_units")?,
        employees: r.try_get("employees")?,
        starting_later: r.try_get("starting_later")?,
        people: [
            r.try_get("unplaced")?,
            r.try_get("unresolved")?,
            r.try_get("without_department")?,
            r.try_get("entity_unknown")?,
        ],
        unmapped: r.try_get("unmapped")?,
        entity_ids: r.try_get("entity_ids")?,
        workplace_ids: r.try_get("workplace_ids")?,
    })
}
