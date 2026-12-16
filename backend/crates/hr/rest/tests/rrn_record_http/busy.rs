// SPDX-License-Identifier: LicenseRef-Proprietary
//! The form while an import holds the tenant's recording lock.

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use serde_json::Value;
use sqlx::PgPool;
use tower::ServiceExt;

use super::{app, body, fixture, put};

/// An import holding the tenant's recording lock past the form's wait: the form is told to retry,
/// with Retry-After, and nothing is written; once the lock is free the same number records.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_busy_recording_lock_asks_the_form_to_retry_and_writes_nothing(pool: PgPool) {
    let mut f = fixture(&pool).await;
    let id = f.ids[0];
    let mut holder = pool.begin().await.unwrap();
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("employee_rrn:{}", f.principal.org_id.as_uuid()))
        .execute(holder.as_mut())
        .await
        .unwrap();
    let valid = body(&pool, &mut f, id).await;
    let response = app(&f, true)
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(format!("/api/v1/employees/{id}/rrn"))
                .header("content-type", "application/json")
                .body(Body::from(valid.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(response.headers()["retry-after"], "5");
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let refused: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(refused["error"]["code"], "recording_busy");
    let written: i64 =
        sqlx::query_scalar("SELECT count(*) FROM employee_rrn WHERE employee_id = $1")
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(written, 0);
    holder.rollback().await.unwrap();
    let valid = body(&pool, &mut f, id).await;
    let (status, _) = put(app(&f, true), id, valid).await;
    assert_eq!(status, StatusCode::CREATED);
}
