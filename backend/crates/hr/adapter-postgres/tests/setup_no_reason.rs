// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Owner rule: during SETUP an employee edit asks no reason; the server records its own.
//! After go-live the same request without a reason is refused as before.

mod support;

use console_hr_adapter_postgres::corrections::identity::ResolveIdentityRequest;
use console_hr_adapter_postgres::corrections::{CorrectEmployeeRequest, SETUP_REASON};
use console_platform_test_support::soft_passkey::passkey_service;
use http::StatusCode;
use serde_json::json;
use sqlx::PgPool;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use support::{SECOND, go_live::go_live, setup_world};

async fn reasonless(pool: &PgPool, id: Uuid, hire_date: &str) -> CorrectEmployeeRequest {
    let at: time::OffsetDateTime =
        sqlx::query_scalar("SELECT updated_at FROM employees WHERE id = $1")
            .bind(id)
            .fetch_one(pool)
            .await
            .unwrap();
    serde_json::from_value(json!({
        "expected_updated_at": at.format(&Rfc3339).unwrap(),
        "changes": { "name": "Setup Name", "hire_date": hire_date },
    }))
    .unwrap()
}

async fn ledger_reasons(pool: &PgPool, id: Uuid) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT DISTINCT reason_code FROM employee_corrections WHERE employee_id = $1",
    )
    .bind(id)
    .fetch_all(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_setup_correction_without_a_reason_records_the_setup_reason(pool: PgPool) {
    let w = setup_world(&pool).await;
    let body = reasonless(&pool, w.in_a, "2024-03-01").await;
    let done =
        w.hr.correct_employee(w.hr(w.hr_one), &passkey_service(), w.in_a, body, SECOND)
            .await
            .unwrap();
    assert!(done.pending_request.is_none() && !done.review_required);
    assert_eq!(ledger_reasons(&pool, w.in_a).await, vec![SETUP_REASON]);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn after_go_live_a_correction_without_a_reason_is_refused(pool: PgPool) {
    let w = setup_world(&pool).await;
    go_live(&pool, w.org).await;
    let body = reasonless(&pool, w.in_a, "2024-03-01").await;
    let err =
        w.hr.correct_employee(w.hr(w.hr_one), &passkey_service(), w.in_a, body, SECOND)
            .await
            .unwrap_err();
    assert_eq!(err.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(ledger_reasons(&pool, w.in_a).await.is_empty());
}

fn merge(keep: Uuid) -> ResolveIdentityRequest {
    serde_json::from_value(json!({ "verdict": "SAME", "keep_employee_id": keep })).unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_setup_merge_applies_with_no_step_up_reason_or_review_flag(pool: PgPool) {
    let w = setup_world(&pool).await;
    let done =
        w.hr.resolve_identity(
            w.hr(w.hr_one),
            &passkey_service(),
            w.in_a,
            merge(w.in_b),
            SECOND,
        )
        .await
        .unwrap();
    assert_eq!(
        (
            done.merged_into_employee_id,
            done.review_required,
            done.pending_request.is_none()
        ),
        (Some(w.in_b), false, true)
    );
    let row: (String, bool, Option<Uuid>, String) = sqlx::query_as(
        "SELECT reason_code, review_required, step_up_assertion_id, change_mode \
         FROM employee_identity_resolutions WHERE employee_id = $1",
    )
    .bind(w.in_a)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        row,
        (SETUP_REASON.to_owned(), false, None, "SETUP".to_owned())
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn after_go_live_a_merge_without_a_reason_is_refused(pool: PgPool) {
    let w = setup_world(&pool).await;
    go_live(&pool, w.org).await;
    let err =
        w.hr.resolve_identity(
            w.hr(w.hr_one),
            &passkey_service(),
            w.in_a,
            merge(w.in_b),
            SECOND,
        )
        .await
        .unwrap_err();
    assert_eq!(err.status, StatusCode::UNPROCESSABLE_ENTITY);
    let body = ResolveIdentityRequest {
        reason_code: "DUPLICATE".into(),
        ..merge(w.in_b)
    };
    let err =
        w.hr.resolve_identity(w.hr(w.hr_one), &passkey_service(), w.in_a, body, SECOND)
            .await
            .unwrap_err();
    assert_eq!(
        (err.status, err.code),
        (StatusCode::UNAUTHORIZED, "step_up_required")
    );
}
