// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Owner rule: during SETUP a grant, change or revoke asks no reason; the grant records
//! SETUP_ENTRY. After go-live the same batch without a reason is refused as before.

mod support;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;
use support::{World, grant_op, world};

async fn preview(w: &World, ops: Value) -> (StatusCode, Value) {
    let body = json!({ "operations": ops });
    w.call(
        Method::POST,
        "/api/v1/access/grants/preview",
        w.ops,
        Some(body),
    )
    .await
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_setup_grant_without_a_reason_records_the_setup_reason(pool: PgPool) {
    let mut w = world(pool).await;
    let role = w
        .role(
            "Setup HR",
            json!([{ "domain": "hr_basic", "levels": ["edit"] }]),
        )
        .await;
    let (st, p) = preview(&w, json!([grant_op(w.hr, role, "TENANT", None, true)])).await;
    assert_eq!(
        (st, p["refused"].clone()),
        (StatusCode::OK, json!(0)),
        "{p}"
    );
    let step_up = w.ops_key.step_up(&w.owner).await;
    let apply = json!({ "receipt_id": p["receipt_id"], "step_up": step_up });
    let (st, done) = w
        .call(
            Method::POST,
            "/api/v1/access/grants/apply",
            w.ops,
            Some(apply),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{done}");
    let reasons: Vec<String> = sqlx::query_scalar(
        "SELECT reason_code FROM access_grants WHERE org_id = $1 AND role_id = $2",
    )
    .bind(w.org)
    .bind(role)
    .fetch_all(&w.owner)
    .await
    .unwrap();
    assert_eq!(reasons, ["SETUP_ENTRY"]);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn after_go_live_a_grant_without_a_reason_is_refused(pool: PgPool) {
    let w = world(pool).await;
    let role = w
        .role(
            "Live HR",
            json!([{ "domain": "hr_basic", "levels": ["edit"] }]),
        )
        .await;
    w.go_live().await;
    let (st, refused) = preview(&w, json!([grant_op(w.hr, role, "TENANT", None, false)])).await;
    assert_eq!(
        (st, refused["error"]["code"].clone()),
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            json!("reason_code_invalid")
        ),
        "{refused}"
    );
}
