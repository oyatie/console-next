// SPDX-License-Identifier: LicenseRef-Proprietary
//! Owner rule: during SETUP a bulk correction asks no reason; the job records SETUP_ENTRY.
//! After go-live the same request without a reason is refused as before.
use super::*;
use support::{go_live::go_live, setup_world};

fn reasonless() -> Value {
    json!({ "selection": { "filter": {}, "exclude_ids": [] }, "changes": { "job": "engineer" } })
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_setup_bulk_correction_without_a_reason_records_the_setup_reason(pool: PgPool) {
    let w = setup_world(&pool).await;
    let body = reasonless();
    let p = preview(&w, &body, SECOND).await;
    commit(&w, &body, &p.preview_digest, "setup-1", SECOND)
        .await
        .unwrap();
    let reasons: Vec<String> =
        sqlx::query_scalar("SELECT reason_code FROM employee_correction_batches WHERE id = $1")
            .bind(p.preview_id)
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(reasons, ["SETUP_ENTRY"]);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn after_go_live_a_bulk_correction_without_a_reason_is_refused(pool: PgPool) {
    let w = setup_world(&pool).await;
    go_live(&pool, w.org).await;
    let refused =
        w.hr.preview_bulk_correction(w.hr(w.hr_one), request(reasonless()), SECOND)
            .await
            .unwrap_err();
    assert_eq!(refused.status, StatusCode::UNPROCESSABLE_ENTITY);
}
