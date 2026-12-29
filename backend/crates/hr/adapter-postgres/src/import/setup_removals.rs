// SPDX-License-Identifier: LicenseRef-Proprietary
//! The organisation a setup run's rollback removes, and what it leaves, named for its preview.

use console_entity_adapter_postgres::org_setup_batch_changed_in_tx;
use console_kernel_core::OrgId;
use serde_json::Value;
use sqlx::Postgres;
use uuid::Uuid;

use super::rollback::{Named, SetupRemovals, SetupStay};
use super::setup_create::entity_error;
use crate::HrError;

/// What the rollback of a setup run removes with its people: the records its apply created that
/// still stand and that nobody it leaves is placed in; and what stays for those who are. `leaving`
/// is who loses the place, and whether their department goes with it.
pub(crate) async fn setup_removals(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org_id: OrgId,
    run: Uuid,
    leaving: &[(Uuid, bool)],
) -> Result<(Option<SetupRemovals>, Vec<SetupStay>), HrError> {
    let org = *org_id.as_uuid();
    let created: Option<Value> = sqlx::query_scalar(
        "SELECT dry_run_summary->'setup_created' FROM data_import_runs WHERE org_id = $1 AND id = $2",
    )
    .bind(org)
    .bind(run)
    .fetch_one(tx.as_mut())
    .await?;
    let Some(created) = created.filter(|c| !c.is_null()) else {
        return Ok((None, Vec::new()));
    };
    let ids = |key: &str| -> Vec<Uuid> {
        (created[key].as_array().into_iter().flatten())
            .filter_map(|id| id.as_str().and_then(|id| Uuid::parse_str(id).ok()))
            .collect()
    };
    let batch = created["department_batch"]
        .as_str()
        .and_then(|id| Uuid::parse_str(id).ok());
    let standing: Vec<(String, Uuid, String)> = sqlx::query_as(
        "SELECT 'entity', h.id, (SELECT r.name FROM legal_entity_revisions r \
                 WHERE r.legal_entity_id = h.id ORDER BY r.version DESC LIMIT 1) AS name \
           FROM legal_entities h WHERE h.org_id = $1 AND h.id = ANY($2) AND h.voided_at IS NULL \
         UNION ALL \
         SELECT 'workplace', w.id, (SELECT r.name FROM workplace_revisions r \
                 WHERE r.workplace_id = w.id ORDER BY r.version DESC LIMIT 1) \
           FROM workplaces w WHERE w.org_id = $1 AND w.id = ANY($3) AND w.voided_at IS NULL \
         UNION ALL \
         SELECT 'department', u.id, u.attributes->>'name' FROM ( \
           SELECT DISTINCT ON (s.unit) s.unit AS id, r.attributes \
             FROM org_setup_batches b CROSS JOIN LATERAL jsonb_array_elements(b.steps) st(step) \
             CROSS JOIN LATERAL (SELECT (st.step->>'org_unit_id')::uuid AS unit) s \
             JOIN org_unit_revisions r ON r.org_id = b.org_id AND r.org_unit_id = s.unit \
            WHERE b.org_id = $1 AND b.id = $4 AND b.undone_by IS NULL \
              AND jsonb_typeof(st.step->'before') IS DISTINCT FROM 'object' \
            ORDER BY s.unit, r.version DESC) u \
          WHERE u.attributes->>'status' = 'active' AND u.attributes->>'name' IS NOT NULL \
         ORDER BY 1, 3",
    )
    .bind(org)
    .bind(ids("legal_entities"))
    .bind(ids("workplaces"))
    .bind(batch)
    .fetch_all(tx.as_mut())
    .await?;
    let mut removes = SetupRemovals::default();
    for (kind, id, name) in standing {
        let list = match kind.as_str() {
            "entity" => &mut removes.legal_entities,
            "workplace" => &mut removes.workplaces,
            _ => &mut removes.departments,
        };
        list.push(Named { id, name });
    }
    // The departments' own change is one batch: undone whole, or not at all.
    let changed = match batch.filter(|_| !removes.departments.is_empty()) {
        Some(batch) => org_setup_batch_changed_in_tx(tx, org_id, batch)
            .await
            .map_err(entity_error)?,
        None => false,
    };
    let holds = holds(tx, org, &removes, leaving).await?;
    let of = |kind: &str| holds.iter().find(|h| h.kind == kind);
    let freed = of("freed").map_or_else(Vec::new, |h| h.records.clone());
    let mut stays = Vec::new();
    for (kind, list) in [
        ("legal_entity", &mut removes.legal_entities),
        ("workplace", &mut removes.workplaces),
        ("department", &mut removes.departments),
    ] {
        let held = of(kind);
        let (records, gone): (Vec<_>, Vec<_>) = list.drain(..).partition(|record| match kind {
            "department" => (changed || held.is_some()) && !freed.contains(&record.id),
            _ => held.is_some_and(|h| h.records.contains(&record.id)),
        });
        *list = gone;
        if !records.is_empty() {
            stays.push(SetupStay {
                kind,
                records,
                people: held.map_or(0, |h| h.people),
                held_by: held.map(|h| h.names.clone()).unwrap_or_default(),
            });
        }
    }
    Ok((Some(removes), stays))
}

/// The created records of one `kind` that people hold. `freed`: the departments that go with a
/// workplace or legal entity of the run nobody holds, whatever keeps the others.
#[derive(sqlx::FromRow)]
struct Holds {
    kind: String,
    records: Vec<Uuid>,
    people: i64,
    names: Vec<String>,
}

/// Who is still placed in the created records once `leaving` lost their place: the same two facts
/// a void refuses by, an open assignment there and a department under it.
async fn holds(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org: Uuid,
    created: &SetupRemovals,
    leaving: &[(Uuid, bool)],
) -> Result<Vec<Holds>, HrError> {
    let ids = |list: &[Named]| list.iter().map(|n| n.id).collect::<Vec<_>>();
    let unplaced: Vec<Uuid> = leaving.iter().map(|l| l.0).collect();
    let unseated: Vec<Uuid> = leaving.iter().filter(|l| l.1).map(|l| l.0).collect();
    Ok(sqlx::query_as(
        "WITH RECURSIVE heads AS (SELECT DISTINCT ON (r.org_unit_id) r.org_unit_id AS id, \
                r.attributes->>'parent_id' AS parent \
           FROM org_unit_revisions r WHERE r.org_id = $1 ORDER BY r.org_unit_id, r.version DESC), \
         seated AS (SELECT e.id, e.org_unit_id AS unit FROM employees e \
           WHERE e.org_id = $1 AND e.org_unit_id IS NOT NULL AND NOT e.id = ANY($3) \
             AND entity_employed_on(entity_today(), e.hire_on, e.exit_on, e.employment_status)), \
         up AS (SELECT u.unit, u.unit AS at \
             FROM (SELECT unit FROM seated UNION SELECT unnest($6::uuid[])) u \
           UNION SELECT up.unit, p.id FROM up JOIN heads h ON h.id = up.at \
             JOIN heads p ON p.id::text = h.parent), \
         reach AS (SELECT up.unit, up.at AS record FROM up \
           UNION SELECT up.unit, x.record FROM up JOIN org_unit_placements s ON s.org_id = $1 \
               AND s.org_unit_id = up.at AND s.valid_to IS NULL AND s.represents_workplace \
             CROSS JOIN LATERAL (VALUES (s.workplace_id), (s.legal_entity_id)) x(record)), \
         held AS (SELECT r.record, s.id AS person FROM reach r JOIN seated s USING (unit) \
           UNION SELECT x.record, a.employee_id FROM employment_assignments a \
             LEFT JOIN workplaces w ON w.org_id = a.org_id AND w.id = a.workplace_id \
             CROSS JOIN LATERAL (VALUES (a.workplace_id), (a.legal_entity_id), (w.legal_entity_id)) x(record) \
             WHERE a.org_id = $1 AND a.superseded_at IS NULL AND NOT a.employee_id = ANY($2)), \
         by_kind AS (SELECT CASE WHEN h.record = ANY($4) THEN 'legal_entity' \
               WHEN h.record = ANY($5) THEN 'workplace' ELSE 'department' END AS kind, h.record, h.person \
             FROM held h WHERE h.record = ANY($4 || $5 || $6)) \
         SELECT k.kind, array_agg(DISTINCT k.record) AS records, count(DISTINCT k.person) AS people, \
             COALESCE((array_agg(DISTINCT n.name) FILTER (WHERE n.name IS NOT NULL))[1:3], '{}') AS names \
           FROM by_kind k LEFT JOIN person_employees_current n ON n.org_id = $1 AND n.id = k.person \
           GROUP BY k.kind \
         UNION ALL SELECT 'freed', COALESCE(array_agg(DISTINCT r.unit), '{}'), 0, '{}' FROM reach r \
           WHERE r.unit = ANY($6) AND r.record = ANY($4 || $5) \
             AND NOT EXISTS (SELECT 1 FROM held h WHERE h.record = r.record)",
    )
    .bind(org)
    .bind(unplaced)
    .bind(unseated)
    .bind(ids(&created.legal_entities))
    .bind(ids(&created.workplaces))
    .bind(ids(&created.departments))
    .fetch_all(tx.as_mut())
    .await?)
}
