// SPDX-License-Identifier: LicenseRef-Proprietary
//! A person another record was merged into stays, one by one and with a removed place. Synthetic.

use console_hr_adapter_postgres::registration_void::SetupDeleteRequest;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use crate::harness::{Importer, importer};
use crate::setup_removal::staffed;
use crate::setup_removal_holds::{avery, cancel, standing, workplace};

/// Merges `from` into `into`, as a confirmed identity resolution does.
pub(crate) async fn merge(i: &Importer, from: Uuid, into: Uuid) {
    sqlx::query(
        "WITH merge AS (INSERT INTO employee_identity_resolutions (org_id, employee_id, verdict, \
           merged_into_employee_id, reason_code, resolved_by, step_up_assertion_id) \
           VALUES ($1, $2, 'SAME', $3, 'DUPLICATE', $4, gen_random_uuid())) \
         UPDATE employees SET merged_into_employee_id = $3 WHERE org_id = $1 AND id = $2",
    )
    .bind(i.org())
    .bind(from)
    .bind(into)
    .bind(*i.f.principal.user_id.as_uuid())
    .execute(&i.owner)
    .await
    .unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_person_merged_into_is_not_cancelled(pool: PgPool) {
    let i = importer(pool).await;
    let (w, team) = staffed(&i).await;
    let kept = avery(&i, team).await;
    merge(&i, i.person("Blair Hart").await.0, kept).await;
    let hr = &i.f.hr;
    let refused = hr
        .setup_remove_place(i.f.principal.clone(), cancel(workplace(w), 3))
        .await;
    assert_eq!(refused.unwrap_err().code, "employee_merged_into");
    let at: time::OffsetDateTime =
        sqlx::query_scalar("SELECT updated_at FROM employees WHERE id = $1")
            .bind(kept)
            .fetch_one(&i.owner)
            .await
            .unwrap();
    let version = at
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap();
    let one: SetupDeleteRequest =
        serde_json::from_value(json!({ "expected_updated_at": version })).unwrap();
    let refused = hr
        .setup_delete_employee(i.f.principal.clone(), kept, one)
        .await;
    assert_eq!(refused.unwrap_err().code, "employee_merged_into");
    assert_eq!(standing(&i, kept).await, ("ACTIVE".to_owned(), Some(w)));
}
