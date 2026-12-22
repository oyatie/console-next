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
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn clock_recovery_binds_both_operators_and_exposes_only_counts(owner: PgPool) {
    let mut r = Recovery::new(owner).await;
    // An enrolled SUPER_ADMIN whose passkey is valid but who holds no recovery grant.
    let (id, key, token) = recovery::operator(&r.h).await;
    let mut ungranted = Operator { id, key, token };
    let (_, _, tenant) = recovery::tenant(&r.h, r.org).await;
    let rid = Uuid::new_v4();
    let uri = r.uri(rid);
    let step_up = proof(
        &r.h,
        r.org,
        rid,
        &mut r.a,
        &format!("open:{}:2026-12-01", r.employee),
    )
    .await;
    let request = json!({"employee_id":r.employee,"work_date":"2026-12-01","step_up":step_up});
    assert_eq!(
        r.h.send_as("POST", &uri, request.clone(), &r.a.token)
            .await
            .0,
        StatusCode::NO_CONTENT
    );
    // A spent proof fails the step-up; a fresh one still cannot open the same request twice.
    let replay = r.h.send_as("POST", &uri, request, &r.a.token).await;
    assert_eq!(replay.0, StatusCode::UNAUTHORIZED, "{}", replay.1);
    assert_eq!(replay.1["error"]["code"], "passkey_step_up_failed");
    refused(r.open(rid, r.employee).await);
    let reviewed = r.review(rid).await;
    let tenant_read = r.h.send_as("GET", &uri, Value::Null, &tenant).await;
    assert_eq!(tenant_read.0, StatusCode::FORBIDDEN, "{}", tenant_read.1);
    assert_eq!(tenant_read.1["error"]["code"], "forbidden");
    // Another real tenant: the request is found only under the org it names.
    let other = r.h.onboard("clock-recovery-other").await;
    let other = format!("/api/platform/orgs/{other}/clock-recovery/{rid}");
    refused(r.h.send_as("GET", &other, Value::Null, &r.b.token).await);
    let (status, counts) = r.h.send_as("GET", &uri, Value::Null, &r.b.token).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        counts,
        json!({"missing_events":2,"material_refs":2,"preview_lines":1,"review_hash":reviewed,
                              "approved":false,"applied":false,"invalidated_lines":null})
    );
    refused(
        r.h.send_as("GET", &uri, Value::Null, &ungranted.token)
            .await,
    );
    refused(approve(&r.h, r.org, rid, &mut ungranted, &reviewed).await);
    refused(approve(&r.h, r.org, rid, &mut r.a, &reviewed).await);
    // A proof bound to another digest passes the step-up and still names the wrong review.
    refused(approve(&r.h, r.org, rid, &mut r.b, &"b".repeat(64)).await);
    assert_eq!(
        approve(&r.h, r.org, rid, &mut r.b, &reviewed).await.0,
        StatusCode::NO_CONTENT
    );
    let approved: Uuid =
        sqlx::query_scalar("SELECT approved_by FROM clock_recovery_requests WHERE id=$1")
            .bind(rid)
            .fetch_one(&r.h.owner)
            .await
            .unwrap();
    assert_eq!(approved, *r.b.id.as_uuid());
    sqlx::query("DELETE FROM clock_recovery_grants WHERE user_id=$1")
        .bind(r.b.id.as_uuid())
        .execute(&r.h.owner)
        .await
        .unwrap();
    assert_eq!(
        guard_refusal(&r.h, rid).await,
        "independent operator grant required"
    );
    // The same application succeeds once the approver's grant is back, inside the window.
    grant(&r.h, r.b.id).await;
    // A platform command context in the same transaction does not claim the tenant's row.
    let mut tx = r.h.owner.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.audit_command',$1,true)")
        .bind(json!({"org_id":"00000000-0000-0000-0000-00000000face"}).to_string())
        .execute(tx.as_mut())
        .await
        .unwrap();
    // The host's apply may run for minutes, so the row must not carry the transaction's start:
    // the audit chain may already have sealed past it.
    outlast_start(&mut tx).await;
    sqlx::query(APPLY)
        .bind(rid)
        .execute(tx.as_mut())
        .await
        .unwrap();
    assert_eq!(stamped_when_written(&mut tx, rid, "apply").await, [true]);
    tx.commit().await.unwrap();
    assert_eq!(
        tenant_audit(&r.h.owner, r.org, rid).await,
        [
            row("open", Some(&r.a), "API", None),
            row("approve", Some(&r.b), "API", None),
            row(
                "apply",
                None,
                "SYSTEM",
                Some(json!({"restored_events":2,"invalidated_lines":1}))
            ),
        ]
    );
    // An applied request is the receipt and outlives the 24 hours.
    backdate(&r.h, rid, true, "25 hours").await;
    let rt = runtime(&r.h.owner).await;
    assert_eq!(
        console_platform_rest::purge_expired_clock_recovery(&rt)
            .await
            .unwrap(),
        0
    );
    assert_eq!(
        r.scope(rid).await,
        (Some(r.employee), Some(time::macros::date!(2026 - 12 - 01)))
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_approval_is_applied_only_within_15_minutes(owner: PgPool) {
    let mut r = Recovery::new(owner).await;
    let rid = Uuid::new_v4();
    assert_eq!(r.open(rid, r.employee).await.0, StatusCode::NO_CONTENT);
    let reviewed = r.review(rid).await;
    assert_eq!(
        approve(&r.h, r.org, rid, &mut r.b, &reviewed).await.0,
        StatusCode::NO_CONTENT
    );
    backdate(&r.h, rid, false, "15 minutes").await;
    assert_eq!(
        guard_refusal(&r.h, rid).await,
        "invalid recovery application"
    );
}
