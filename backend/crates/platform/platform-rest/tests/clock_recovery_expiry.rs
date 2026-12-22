// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#[allow(dead_code)]
#[path = "fixtures/clock_recovery.rs"]
mod clock;
#[allow(dead_code)]
#[path = "fixtures/rename.rs"]
mod fixture;
#[path = "fixtures/operator_proof.rs"]
mod operator_proof;
#[allow(dead_code)]
#[path = "fixtures/ops_recovery.rs"]
mod recovery;

use clock::*;
use http::StatusCode;
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_unapplied_request_expires_after_24_hours_and_is_purged(owner: PgPool) {
    let mut r = Recovery::new(owner).await;
    let (expired, fresh) = (Uuid::new_v4(), Uuid::new_v4());
    for rid in [expired, fresh] {
        assert_eq!(r.open(rid, r.employee).await.0, StatusCode::NO_CONTENT);
    }
    let reviewed = r.review(expired).await;
    backdate(&r.h, expired, true, "24 hours").await;
    refused(
        r.h.send_as("GET", &r.uri(expired), Value::Null, &r.b.token)
            .await,
    );
    refused(approve(&r.h, r.org, expired, &mut r.b, &reviewed).await);
    let rt = runtime(&r.h.owner).await;
    assert_eq!(
        console_platform_rest::purge_expired_clock_recovery(&rt)
            .await
            .unwrap(),
        1
    );
    let left: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM clock_recovery_requests")
        .fetch_all(&r.h.owner)
        .await
        .unwrap();
    assert_eq!(left, [fresh]);
    // Both trails keep the purged request's history and record its end.
    assert_eq!(
        tenant_audit(&r.h.owner, r.org, expired).await,
        [
            row("open", Some(&r.a), "API", None),
            row("expire", None, "SCHEDULER", None)
        ]
    );
    assert_eq!(
        platform_audit(&r.h.owner, expired).await,
        [
            "platform.clock_recovery.open",
            "platform.clock_recovery.expire"
        ]
    );
    assert_eq!(
        platform_audit(&r.h.owner, fresh).await,
        ["platform.clock_recovery.open"]
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn destroying_or_deleting_the_employee_clears_the_request_scope(owner: PgPool) {
    let mut r = Recovery::new(owner).await;
    let (destroyed, deleted) = (Uuid::new_v4(), Uuid::new_v4());
    assert_eq!(
        r.open(destroyed, r.employee).await.0,
        StatusCode::NO_CONTENT
    );
    let other = employee(&r.h, r.org, "clock-test-2").await;
    assert_eq!(r.open(deleted, other).await.0, StatusCode::NO_CONTENT);

    let mut tx = r.h.owner.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_org',$1,true)")
        .bind(r.org.to_string())
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query(
        "UPDATE employees SET employment_status='VOIDED', voided_at=now(), void_mode='SETUP', \
         void_reason_code='DUPLICATE_ENTRY', voided_by=(SELECT id FROM users WHERE org_id=$1 LIMIT 1) \
         WHERE org_id=$1 AND id=$2",
    )
    .bind(r.org)
    .bind(r.employee)
    .execute(tx.as_mut())
    .await
    .unwrap();
    sqlx::query("SELECT employee_void_destroy_pii($1, false)")
        .bind(r.employee)
        .execute(tx.as_mut())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(r.scope(destroyed).await, (None, None));
    assert_eq!(r.scope(deleted).await.0, Some(other));

    sqlx::query("DELETE FROM employees WHERE id=$1")
        .bind(other)
        .execute(&r.h.owner)
        .await
        .unwrap();
    assert_eq!(r.scope(deleted).await, (None, None));
    // Only the lookup goes: both requests and their tenant audit stay.
    for rid in [destroyed, deleted] {
        assert_eq!(
            tenant_audit(&r.h.owner, r.org, rid).await,
            [row("open", Some(&r.a), "API", None)]
        );
    }
}
