// SPDX-License-Identifier: LicenseRef-Proprietary
//! Owner rule: a setup delete asks no reason; the tombstone records SETUP_DELETE.

use console_hr_adapter_postgres::registration_void::{SETUP_DELETE, SetupDeleteRequest};
use serde_json::json;
use sqlx::PgPool;

use crate::fixture::fixture;
use crate::void::{register, version};

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_setup_delete_without_a_reason_records_the_setup_reason(pool: PgPool) {
    let f = fixture(pool.clone()).await;
    let id = register(&f, "sd-noreason", "2026-09-01", "S-090").await;
    let body: SetupDeleteRequest =
        serde_json::from_value(json!({ "expected_updated_at": version(&pool, id).await })).unwrap();
    let done =
        f.hr.setup_delete_employee(f.principal.clone(), id, body)
            .await
            .unwrap();
    assert_eq!(done.status, "VOIDED");
    let reason: String = sqlx::query_scalar("SELECT void_reason_code FROM employees WHERE id = $1")
        .bind(id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(reason, SETUP_DELETE);
}
