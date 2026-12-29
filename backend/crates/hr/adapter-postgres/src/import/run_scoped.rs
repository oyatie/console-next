// SPDX-License-Identifier: LicenseRef-Proprietary
//! A scoped receipt only counts confirmed inserts. Other outcomes have no
//! durable owning placement. Never return the file or the rollback ledger.
use super::{EmployeeImportRun, HrError, RunRollback, policy_in_tx};
use crate::authz::{HrReach, HrScope, push_reach};
use serde_json::json;
use sqlx::{Postgres, QueryBuilder, Row, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

pub(super) async fn read(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    scope: HrScope,
    run: Option<Uuid>,
    after: Option<(OffsetDateTime, Uuid)>,
    limit: i64,
) -> Result<Vec<EmployeeImportRun>, HrError> {
    // The apply snapshot binds each employee to the dry-run placement the
    // operator accepted. Only an explicit workplace or entity grant can
    // follow a transfer. A department reader also needs the same department
    // and site on the live assignment. Missing evidence never widens access.
    let mut query = QueryBuilder::<Postgres>::new(
        "SELECT r.id,r.created_at,r.applied_at,v.inserted
         FROM data_import_runs r CROSS JOIN LATERAL (
           SELECT count(DISTINCT s.employee_id) AS inserted
           FROM jsonb_array_elements(r.dry_run_summary->'rows') plan(item)
           JOIN import_run_row_snapshots s ON s.org_id=r.org_id AND s.run_id=r.id
             AND s.outcome='INSERTED' AND s.source_key=plan.item->>'source_key'
           JOIN workplaces owner ON owner.org_id=s.org_id AND owner.voided_at IS NULL
             AND owner.id::text=plan.item#>>'{new_person,workplace_id}'
           JOIN person_employees_current e ON e.org_id=s.org_id AND e.id=s.employee_id
           JOIN employment_assignments ea ON ea.org_id=e.org_id AND ea.employee_id=e.id
             AND ea.superseded_at IS NULL AND ea.valid_from<=entity_today()
             AND (ea.valid_to IS NULL OR ea.valid_to>entity_today())
           JOIN workplaces live ON (live.org_id,live.id,live.legal_entity_id)=
             (ea.org_id,ea.workplace_id,ea.legal_entity_id) AND live.voided_at IS NULL
           WHERE plan.item->>'outcome'='insert' AND (owner.id=ANY(",
    );
    query.push_bind(scope.workplaces.clone());
    query.push(") OR owner.legal_entity_id=ANY(");
    query.push_bind(scope.entities.clone());
    query.push(") OR (owner.id=ea.workplace_id AND e.org_unit_id::text=plan.item#>>'{new_person,org_unit_id}')) AND ");
    push_reach(
        &mut query,
        &HrReach::Within {
            scope,
            branches: None,
        },
    );
    query
        .push(") v WHERE v.inserted>0 AND r.org_id=")
        .push_bind(org);
    query.push(
        " AND r.entity_type='employee_hr' AND r.status='APPLIED' AND r.applied_at IS NOT NULL
                AND COALESCE(r.apply_job->>'state','done')='done'",
    );
    if let Some(id) = run {
        query.push(" AND r.id=").push_bind(id);
    }
    if let Some((at, id)) = after {
        query
            .push(" AND (r.applied_at,r.id)<(")
            .push_bind(at)
            .push(",")
            .push_bind(id)
            .push(")");
    }
    query
        .push(" ORDER BY r.applied_at DESC,r.id DESC LIMIT ")
        .push_bind(limit);
    let rows = query.build().fetch_all(tx.as_mut()).await?;
    let policy = policy_in_tx(tx, org).await?;
    rows.iter().map(|row| {
        let count: i64 = row.try_get("inserted")?;
        Ok(EmployeeImportRun {
            id: row.try_get("id")?,
            scope_limited: true,
            source_filename: String::new(),
            status: "APPLIED".into(),
            apply_job_state: None,
            created_at: row.try_get("created_at")?,
            applied_at: row.try_get("applied_at")?,
            applied_by: None,
            apply_summary: Some(json!({
                "input_rows": count, "inserted": count, "updated": 0, "skipped": 0, "companies": []
            })),
            sheets: None,
            rolled_back_at: None,
            rolled_back_by: None,
            rollback_reason_code: None,
            rollback_note: None,
            rollback: RunRollback {
                mode: if policy.setup { "SETUP" } else { "GOVERNED" },
                refusal_code: Some("scope_tenant_wide_only"),
                window_days: policy.window_days,
                window_until: None,
                pending_request: None,
                job: None,
                left: Vec::new(),
            },
            allowed: Vec::new(),
        })
    }).collect()
}
