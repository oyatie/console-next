// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#[allow(dead_code)]
#[path = "fixtures/rename.rs"]
mod fixture;
#[path = "fixtures/operator_proof.rs"]
mod operator_proof;
#[allow(dead_code)]
#[path = "fixtures/ops_recovery.rs"]
mod recovery;

use http::StatusCode;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn clock_recovery_binds_both_operators_and_exposes_only_counts(owner: PgPool) {
    let h = fixture::Harness::new(owner).await;
    let org = h.onboard("clock-recovery").await;
    let (a, mut ak, at) = recovery::operator(&h).await;
    let (b, mut bk, bt) = recovery::operator(&h).await;
    let (other_admin, mut untrusted, no_grant) = recovery::operator(&h).await;
    let (_, _, tenant) = recovery::tenant(&h, org).await;
    let grant = "INSERT INTO clock_recovery_grants(person_ref,user_id,credential_row_id,expires_at)
        SELECT gen_random_uuid(),user_id,id,now()+interval '1 hour' FROM auth_webauthn_credentials WHERE user_id=$1";
    for operator in [a, b] {
        assert_eq!(
            sqlx::query(grant)
                .bind(operator.as_uuid())
                .execute(&h.owner)
                .await
                .unwrap()
                .rows_affected(),
            1
        );
    }
    let rid = Uuid::new_v4();
    let employee: Uuid = sqlx::query_scalar(
        "INSERT INTO employees(org_id, company, name, source_filename, source_sheet, source_row, source_key, employment_status)
         VALUES ($1,'Fixture','Fixture','test','test',1,'clock-test','ACTIVE') RETURNING id",
    )
    .bind(org)
    .fetch_one(&h.owner)
    .await
    .unwrap();
    let uri = format!("/api/platform/orgs/{org}/clock-recovery/{rid}");
    let binding = |action: &str| {
        Sha256::digest(format!("clock_recovery:{org}:{rid}:{action}"))
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
    };
    let open = operator_proof::proof(
        &h.owner,
        *a.as_uuid(),
        &mut ak,
        rid,
        binding(&format!("open:{employee}:2026-12-01")),
    )
    .await;
    let request = json!({"employee_id":employee,"work_date":"2026-12-01","step_up":open});
    assert_eq!(
        h.send_as("POST", &uri, request.clone(), &at).await.0,
        StatusCode::NO_CONTENT
    );
    assert!(!h.send_as("POST", &uri, request, &at).await.0.is_success());
    let reviewed = "a".repeat(64);
    sqlx::query("UPDATE clock_recovery_requests SET review_hash=$2,missing_events=2,preview_lines=1,reviewed_at=clock_timestamp() WHERE id=$1")
        .bind(rid).bind(&reviewed).execute(&h.owner).await.unwrap();
    assert!(
        !h.send_as("GET", &uri, Value::Null, &tenant)
            .await
            .0
            .is_success()
    );
    let other = format!("/api/platform/orgs/{}/clock-recovery/{rid}", Uuid::new_v4());
    assert!(
        !h.send_as("GET", &other, Value::Null, &bt)
            .await
            .0
            .is_success()
    );
    let (status, counts) = h.send_as("GET", &uri, Value::Null, &bt).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        counts,
        json!({"missing_events":2,"material_refs":2,"preview_lines":1,"review_hash":reviewed,
                              "approved":false,"applied":false,"invalidated_lines":null})
    );
    assert!(
        !h.send_as("GET", &uri, Value::Null, &no_grant)
            .await
            .0
            .is_success()
    );
    let approval_uri = format!("{uri}/approve");
    let approve = binding(&format!("approve:{reviewed}"));
    // Even a valid passkey from another newly enrolled SUPER_ADMIN cannot approve.
    let unsigned = operator_proof::proof(
        &h.owner,
        *other_admin.as_uuid(),
        &mut untrusted,
        rid,
        approve.clone(),
    )
    .await;
    assert!(
        !h.send_as(
            "POST",
            &approval_uri,
            json!({"review_hash": reviewed, "step_up": unsigned}),
            &no_grant
        )
        .await
        .0
        .is_success()
    );
    let own = operator_proof::proof(&h.owner, *a.as_uuid(), &mut ak, rid, approve.clone()).await;
    let decision = |hash: &str, proof: &Value| json!({"review_hash":hash,"step_up":proof});
    assert!(
        !h.send_as("POST", &approval_uri, decision(&reviewed, &own), &at)
            .await
            .0
            .is_success()
    );
    let second = operator_proof::proof(&h.owner, *b.as_uuid(), &mut bk, rid, approve).await;
    assert!(
        !h.send_as(
            "POST",
            &approval_uri,
            decision(&"b".repeat(64), &second),
            &bt
        )
        .await
        .0
        .is_success()
    );
    let fresh = operator_proof::proof(
        &h.owner,
        *b.as_uuid(),
        &mut bk,
        rid,
        binding(&format!("approve:{reviewed}")),
    )
    .await;
    assert_eq!(
        h.send_as("POST", &approval_uri, decision(&reviewed, &fresh), &bt)
            .await
            .0,
        StatusCode::NO_CONTENT
    );
    let approved: Uuid =
        sqlx::query_scalar("SELECT approved_by FROM clock_recovery_requests WHERE id=$1")
            .bind(rid)
            .fetch_one(&h.owner)
            .await
            .unwrap();
    assert_eq!(approved, *b.as_uuid());
    sqlx::query("DELETE FROM clock_recovery_grants WHERE user_id=$1")
        .bind(b.as_uuid())
        .execute(&h.owner)
        .await
        .unwrap();
    assert!(sqlx::query("UPDATE clock_recovery_requests SET applied_at=now(), invalidated_lines=preview_lines WHERE id=$1")
        .bind(rid).execute(&h.owner).await.is_err());
}
