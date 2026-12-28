// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

/// The only holder of its ops account has a confirmed last day: we see it before nobody can sign in there any more.
pub(super) async fn is_listed(h: &Harness, pool: &PgPool, org: Uuid, token: &str) {
    sqlx::query(
        "WITH job AS (INSERT INTO employees (org_id, company, name, source_filename, source_sheet, source_row, source_key) \
              VALUES ($1, 'Co', 'Holder', 'f', 's', 1, 'holder') RETURNING id), \
         holder AS (UPDATE users SET employee_id = (SELECT id FROM job) WHERE org_id = $1 AND is_tenant_ops RETURNING id) \
         INSERT INTO employee_lifecycle_events (org_id, employee_id, event_type, from_status, to_status, effective_date, \
              comment, created_by, state) \
         SELECT $1, job.id, 'TERMINATE', 'ACTIVE', 'EXITED', '2099-12-31', 'leaves', holder.id, 'SCHEDULED' FROM job, holder",
    )
    .bind(org)
    .execute(pool)
    .await
    .unwrap();
    let (_, body) = get(&h.service(), "/api/platform/orgs", token).await;
    let row = body
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == org.to_string())
        .unwrap();
    assert_eq!(row["ops_handover_due"], true);
}
