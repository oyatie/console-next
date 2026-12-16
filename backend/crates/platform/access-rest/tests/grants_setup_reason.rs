// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Owner rule: during SETUP a grant, change or revoke, and a role's change or retire, asks no
//! reason; each records SETUP_ENTRY. After go-live the same request without a reason is refused.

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

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_setup_role_change_and_retire_need_no_reason(pool: PgPool) {
    let mut w = world(pool).await;
    let role = w
        .role(
            "Setup attendance",
            json!([{ "domain": "attendance", "levels": ["edit"] }]),
        )
        .await;
    let granted = w
        .grant(json!([grant_op(w.hr, role, "TENANT", None, true)]))
        .await;
    let uri = format!("/api/v1/access/roles/{role}");
    // A held role's change keeps its passkey in setup; only the reason goes.
    let mut widen = json!({ "expected_version": 1, "lines": [{ "domain": "attendance", "levels": ["edit", "approve"] }] });
    widen["step_up"] = w.ops_key.step_up(&w.owner).await;
    let (status, body) = w.call(Method::PATCH, &uri, w.ops, Some(widen)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    w.grant(json!([{ "op": "revoke", "grant_id": granted[0]["id"] }]))
        .await;
    let retire = json!({ "expected_version": 2, "status": "RETIRED" });
    let (status, body) = w
        .call(Method::POST, &format!("{uri}/status"), w.ops, Some(retire))
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let reasons: Vec<Option<String>> = sqlx::query_scalar(
        "SELECT reason_code FROM access_role_versions WHERE role_id = $1 AND version > 1 ORDER BY version",
    )
    .bind(role)
    .fetch_all(&w.owner)
    .await
    .unwrap();
    assert_eq!(
        reasons,
        [
            Some("SETUP_ENTRY".to_owned()),
            Some("SETUP_ENTRY".to_owned())
        ]
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn after_go_live_a_held_role_change_or_a_retire_without_a_reason_is_refused(pool: PgPool) {
    let mut w = world(pool).await;
    let held = w
        .role(
            "Live attendance",
            json!([{ "domain": "attendance", "levels": ["edit", "approve"] }]),
        )
        .await;
    w.grant(json!([grant_op(w.hr, held, "TENANT", None, true)]))
        .await;
    let unheld = w
        .role(
            "Live leave",
            json!([{ "domain": "attendance", "levels": ["edit"] }]),
        )
        .await;
    w.go_live().await;
    let mut narrow =
        json!({ "expected_version": 1, "lines": [{ "domain": "attendance", "levels": ["edit"] }] });
    narrow["step_up"] = w.ops_key.step_up(&w.owner).await;
    let (status, body) = w
        .call(
            Method::PATCH,
            &format!("/api/v1/access/roles/{held}"),
            w.ops,
            Some(narrow),
        )
        .await;
    assert_eq!(
        (status, body["error"]["code"].clone()),
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            json!("reason_code_invalid")
        ),
        "{body}"
    );
    let retire = json!({ "expected_version": 1, "status": "RETIRED" });
    let (status, body) = w
        .call(
            Method::POST,
            &format!("/api/v1/access/roles/{unheld}/status"),
            w.ops,
            Some(retire),
        )
        .await;
    assert_eq!(
        (status, body["error"]["code"].clone()),
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            json!("reason_code_invalid")
        ),
        "{body}"
    );
    let versions: Vec<i32> = sqlx::query_scalar(
        "SELECT max(version) FROM access_role_versions WHERE role_id = ANY($1) GROUP BY role_id",
    )
    .bind([held, unheld])
    .fetch_all(&w.owner)
    .await
    .unwrap();
    assert_eq!(versions, [1, 1], "nothing was written");
}
