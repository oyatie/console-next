// SPDX-License-Identifier: LicenseRef-Proprietary
//! The organisation a setup run's rollback removes, named for its preview.

use serde_json::Value;
use sqlx::Postgres;
use uuid::Uuid;

use super::rollback::{Named, SetupRemovals};
use crate::HrError;

/// What the rollback of a setup run removes with the people who are `going`: the records its
/// apply created that still stand and that nobody who stays is placed in.
pub(crate) async fn setup_removals(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org: Uuid,
    run: Uuid,
    going: &[Uuid],
) -> Result<Option<SetupRemovals>, HrError> {
    let created: Option<Value> = sqlx::query_scalar(
        "SELECT dry_run_summary->'setup_created' FROM data_import_runs WHERE org_id = $1 AND id = $2",
    )
    .bind(org)
    .bind(run)
    .fetch_one(tx.as_mut())
    .await?;
    let Some(created) = created.filter(|c| !c.is_null()) else {
        return Ok(None);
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
        // The departments go back as one batch or not at all; a workplace takes its own with it.
        "WITH here AS MATERIALIZED (SELECT DISTINCT at.id FROM employment_assignments a \
             CROSS JOIN LATERAL (VALUES (a.workplace_id), (a.legal_entity_id)) at(id) \
            WHERE a.org_id = $1 AND a.superseded_at IS NULL AND a.employee_id <> ALL($5)), \
         units AS MATERIALIZED (SELECT DISTINCT ON (s.unit) s.unit AS id, r.attributes \
             FROM org_setup_batches b CROSS JOIN LATERAL jsonb_array_elements(b.steps) st(step) \
             CROSS JOIN LATERAL (SELECT (st.step->>'org_unit_id')::uuid AS unit) s \
             JOIN org_unit_revisions r ON r.org_id = b.org_id AND r.org_unit_id = s.unit \
            WHERE b.org_id = $1 AND b.id = $4 AND b.undone_by IS NULL \
              AND jsonb_typeof(st.step->'before') IS DISTINCT FROM 'object' \
            ORDER BY s.unit, r.version DESC), \
         batch AS MATERIALIZED (SELECT EXISTS (SELECT 1 FROM employees e JOIN units u ON u.id = e.org_unit_id \
            WHERE e.org_id = $1 AND e.id <> ALL($5) \
              AND entity_employed_on(entity_today(), e.hire_on, e.exit_on, e.employment_status)) AS stays) \
         SELECT 'entity', h.id, (SELECT r.name FROM legal_entity_revisions r \
                 WHERE r.legal_entity_id = h.id ORDER BY r.version DESC LIMIT 1) AS name \
           FROM legal_entities h WHERE h.org_id = $1 AND h.id = ANY($2) AND h.voided_at IS NULL \
             AND NOT EXISTS (SELECT 1 FROM here WHERE here.id = h.id) \
         UNION ALL \
         SELECT 'workplace', w.id, (SELECT r.name FROM workplace_revisions r \
                 WHERE r.workplace_id = w.id ORDER BY r.version DESC LIMIT 1) \
           FROM workplaces w WHERE w.org_id = $1 AND w.id = ANY($3) AND w.voided_at IS NULL \
             AND NOT EXISTS (SELECT 1 FROM here WHERE here.id = w.id) \
         UNION ALL \
         SELECT 'department', u.id, u.attributes->>'name' FROM units u CROSS JOIN batch \
          WHERE u.attributes->>'status' = 'active' AND u.attributes->>'name' IS NOT NULL \
            AND (NOT batch.stays OR EXISTS (SELECT 1 FROM placement_unit_workplaces($1, u.id) p \
                 WHERE p.workplace_id = ANY($3) AND NOT EXISTS (SELECT 1 FROM here WHERE here.id = p.workplace_id))) \
         ORDER BY 1, 3",
    )
    .bind(org)
    .bind(ids("legal_entities"))
    .bind(ids("workplaces"))
    .bind(batch)
    .bind(going)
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
    Ok(Some(removes))
}
