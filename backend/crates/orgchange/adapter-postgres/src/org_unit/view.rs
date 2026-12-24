use crate::*;
use console_platform_authz::{
    Feature,
    cedar_pbac::visible::{DecisionFacts, EmployeePlacement, EmployeeVisibility},
};
use sqlx::QueryBuilder;

pub(crate) fn head_view(head: UnitHead, org: OrgId, headcount: i64) -> OrgUnitHeadView {
    OrgUnitHeadView {
        id: head.id,
        kind: head.kind.into(),
        name: head.name,
        // A SITE hangs off the Company root on the wire; stored parent is null.
        parent_id: head
            .parent_id
            .or_else(|| (head.kind == OrgUnitKind::Site).then_some(*org.as_uuid())),
        status: if head.dissolved {
            OrgUnitStatus::Dissolved
        } else {
            OrgUnitStatus::Active
        },
        effective_from: head.effective_from,
        headcount,
        updated_at: head.updated_at,
    }
}

/// The tenant root has its own display name, independent of its legal entities.
pub(crate) async fn company_root(
    tx: Tx<'_, '_>,
    org: OrgId,
) -> Result<Option<OrgUnitHeadView>, PgOrgChangeError> {
    let Some(row) =
        sqlx::query("SELECT name, created_at, updated_at FROM organizations WHERE id=$1")
            .bind(org.as_uuid())
            .fetch_optional(tx.as_mut())
            .await?
    else {
        return Ok(None);
    };
    let name: String = row.try_get("name")?;
    let created_at: OffsetDateTime = row.try_get("created_at")?;
    let updated_at: OffsetDateTime = row.try_get("updated_at")?;
    let headcount: i64 =
        sqlx::query_scalar("SELECT count(*) FROM employees WHERE entity_employed_on(entity_today(), hire_on, exit_on, employment_status)")
            .fetch_one(tx.as_mut())
            .await?;
    Ok(Some(OrgUnitHeadView {
        id: *org.as_uuid(),
        kind: OrgTreeNodeKind::Company,
        name,
        parent_id: None,
        status: OrgUnitStatus::Active,
        effective_from: created_at.to_offset(offset!(+9)).date(),
        headcount,
        updated_at,
    }))
}

pub(crate) async fn unit_headcounts(
    tx: Tx<'_, '_>,
) -> Result<BTreeMap<Uuid, i64>, PgOrgChangeError> {
    let rows: Vec<(Uuid, i64)> = sqlx::query_as(
        "SELECT org_unit_id, count(*) FROM employees \
         WHERE entity_employed_on(entity_today(), hire_on, exit_on, employment_status) AND org_unit_id IS NOT NULL \
         GROUP BY org_unit_id",
    )
    .fetch_all(tx.as_mut())
    .await?;
    Ok(rows.into_iter().collect())
}

/// Each unit's stored order among its siblings: a department's `org_unit_positions`
/// row, a SITE's place in the legal-entity-then-workplace order the chart shows.
pub(crate) async fn unit_positions(
    tx: Tx<'_, '_>,
) -> Result<BTreeMap<Uuid, i32>, PgOrgChangeError> {
    let rows: Vec<(Uuid, i32)> = sqlx::query_as(
        "SELECT org_unit_id, position FROM (\
           SELECT org_unit_id, position, 0 AS site FROM org_unit_positions \
           UNION ALL SELECT p.org_unit_id, (row_number() OVER (ORDER BY e.sort_order NULLS LAST, e.created_at, e.id, \
             w.sort_order NULLS LAST, w.created_at, w.id) - 1)::int, 1 \
           FROM org_unit_placements p JOIN workplaces w ON w.id = p.workplace_id \
           JOIN legal_entities e ON e.id = w.legal_entity_id \
           WHERE p.represents_workplace AND w.voided_at IS NULL AND e.voided_at IS NULL \
             AND p.valid_from <= (now() AT TIME ZONE 'Asia/Seoul')::date \
             AND (p.valid_to IS NULL OR p.valid_to > (now() AT TIME ZONE 'Asia/Seoul')::date)) o \
         ORDER BY site",
    )
    .fetch_all(tx.as_mut())
    .await?;
    // A SITE's rank is read last, so it wins over any stray department row.
    Ok(rows.into_iter().collect())
}

/// `heads` in the chart's tree order (`tree_order`).
pub(crate) fn in_tree_order(
    heads: Vec<UnitHead>,
    positions: &BTreeMap<Uuid, i32>,
) -> Vec<UnitHead> {
    let order = {
        let entries: Vec<TreeEntry<'_>> = heads
            .iter()
            .map(|h| TreeEntry {
                id: h.id,
                parent: h.parent_id,
                position: positions.get(&h.id).copied(),
                name: &h.name,
            })
            .collect();
        tree_order(&entries)
    };
    let mut by_id: BTreeMap<Uuid, UnitHead> = heads.into_iter().map(|h| (h.id, h)).collect();
    order
        .into_iter()
        .filter_map(|id| by_id.remove(&id))
        .collect()
}

/// The people a reader confined to its own grants may see, or `None` when its
/// `org_change_read` grants reach the whole tenant.
pub(crate) fn confined_people(
    facts: &DecisionFacts,
) -> Result<Option<EmployeeVisibility>, PgOrgChangeError> {
    let people = facts
        .visible_employees(Feature::OrgChangeRead.as_str())
        .map_err(|e| KernelError::internal(format!("org read scope unavailable: {e}")))?;
    Ok(people.reads_assignment().then_some(people))
}

/// Whether a confined reader's grants reach unit `id`. A dissolved unit has no
/// grant node of its own, so it is read where it was last placed.
pub(crate) fn sees_unit(
    facts: &DecisionFacts,
    org: OrgId,
    id: Uuid,
) -> Result<bool, PgOrgChangeError> {
    let node = EmployeePlacement {
        org_unit_id: Some(id),
        workplace_id: None,
        legal_entity_id: None,
    }
    .node(org, facts);
    Ok(facts
        .authorize(Feature::OrgChangeRead.as_str(), node)
        .map_err(|e| KernelError::internal(format!("org read scope unavailable: {e}")))?)
}

/// Active people per unit, and in all, among those `people` admits.
pub(crate) async fn visible_headcounts(
    tx: Tx<'_, '_>,
    people: &EmployeeVisibility,
) -> Result<(i64, BTreeMap<Uuid, i64>), PgOrgChangeError> {
    let mut q = QueryBuilder::<Postgres>::new(
        "SELECT e.org_unit_id, count(*) FROM employees e \
         LEFT JOIN employment_resolved_assignments ea ON ea.org_id = e.org_id AND ea.employee_id = e.id \
         WHERE entity_employed_on(entity_today(), e.hire_on, e.exit_on, e.employment_status) AND ",
    );
    people.push(&mut q);
    q.push(" GROUP BY e.org_unit_id");
    let rows: Vec<(Option<Uuid>, i64)> = q.build_query_as().fetch_all(tx.as_mut()).await?;
    let total = rows.iter().map(|(_, n)| n).sum();
    Ok((
        total,
        rows.into_iter()
            .filter_map(|(unit, n)| unit.map(|unit| (unit, n)))
            .collect(),
    ))
}

/// The ids among `ids` that `people` admits.
pub(crate) async fn visible_ids(
    tx: Tx<'_, '_>,
    people: &EmployeeVisibility,
    ids: Vec<Uuid>,
) -> Result<Vec<Uuid>, PgOrgChangeError> {
    let mut q = QueryBuilder::<Postgres>::new(
        "SELECT e.id FROM employees e \
         LEFT JOIN employment_resolved_assignments ea ON ea.org_id = e.org_id AND ea.employee_id = e.id \
         WHERE e.id = ANY(",
    );
    q.push_bind(ids);
    q.push(") AND ");
    people.push(&mut q);
    Ok(q.build_query_scalar::<Uuid>()
        .fetch_all(tx.as_mut())
        .await?)
}

/// The first few members of `units` other than `carried` whom `reader` may open, in the
/// roster's order.
pub(crate) async fn people_left(
    tx: Tx<'_, '_>,
    units: &[Uuid],
    carried: &[Uuid],
    reader: &EmployeeVisibility,
) -> Result<Vec<PreflightPerson>, PgOrgChangeError> {
    let mut q = QueryBuilder::<Postgres>::new(NAMED);
    q.push(
        "entity_employed_on(entity_today(), e.hire_on, e.exit_on, e.employment_status) \
         AND (e.org_unit_id = ANY(",
    );
    q.push_bind(units);
    q.push(") OR e.org_unit = ANY(");
    q.push_bind(units.iter().map(Uuid::to_string).collect::<Vec<_>>());
    q.push(")) AND e.id <> ALL(");
    q.push_bind(carried);
    q.push(")");
    named(tx, q, reader).await
}

/// `person`, if `reader` may open them.
pub(crate) async fn person_named(
    tx: Tx<'_, '_>,
    person: Uuid,
    reader: &EmployeeVisibility,
) -> Result<Vec<PreflightPerson>, PgOrgChangeError> {
    let mut q = QueryBuilder::<Postgres>::new(NAMED);
    q.push("e.id = ").push_bind(person);
    named(tx, q, reader).await
}

const NAMED: &str = "SELECT e.id, COALESCE(console_employee_facts(e.org_id, e.id)->>'legal_name', ''), e.employee_number FROM employees e \
     LEFT JOIN employment_resolved_assignments ea ON ea.org_id = e.org_id AND ea.employee_id = e.id WHERE ";

async fn named(
    tx: Tx<'_, '_>,
    mut q: QueryBuilder<Postgres>,
    reader: &EmployeeVisibility,
) -> Result<Vec<PreflightPerson>, PgOrgChangeError> {
    q.push(" AND ");
    reader.push(&mut q);
    q.push(" ORDER BY e.employee_number NULLS LAST, e.id LIMIT 10");
    let rows: Vec<(Uuid, String, Option<String>)> =
        q.build_query_as().fetch_all(tx.as_mut()).await?;
    Ok(rows
        .into_iter()
        .map(|(employee_id, name, employee_number)| PreflightPerson {
            employee_id,
            name,
            employee_number,
        })
        .collect())
}
