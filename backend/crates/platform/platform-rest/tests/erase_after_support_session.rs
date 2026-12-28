// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#[allow(dead_code)]
#[path = "fixtures/rename.rs"]
mod fixture;
use console_platform_test_support::governed_erase;
#[allow(dead_code)]
#[path = "fixtures/support_sessions.rs"]
mod support;

use console_kernel_core::OrgId;
use http::StatusCode;
use serde_json::{Value, json};
use sqlx::{PgPool, postgres::PgPoolOptions};
use support::{READ, Support, ok};

async fn command_role_pool(owner: &PgPool) -> PgPool {
    let options = owner.connect_options().as_ref().clone();
    PgPoolOptions::new()
        .max_connections(4)
        .after_connect(|conn, _| {
            Box::pin(async move {
                sqlx::query("SET ROLE console_platform_force_cmd")
                    .execute(conn)
                    .await?;
                Ok(())
            })
        })
        .connect_with(options)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn tenant_with_support_session_can_be_archived_and_erased(owner: PgPool) {
    let mut h = Support::new(owner.clone()).await;
    let (session_id, token) = h.active().await;

    // Exercise an audited support read, then end the session cleanly.
    ok(
        h.send("GET", READ, Value::Null, &token).await,
        StatusCode::OK,
    );
    ok(
        h.send(
            "POST",
            &format!("/api/platform/support-sessions/{session_id}/end"),
            json!({ "org_id": h.org }),
            &h.a.token,
        )
        .await,
        StatusCode::OK,
    );

    let session_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM support_sessions WHERE org_id = $1")
            .bind(h.org)
            .fetch_one(&owner)
            .await
            .unwrap();
    assert_eq!(session_count, 1);

    let decision_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM support_session_decisions WHERE org_id = $1")
            .bind(h.org)
            .fetch_one(&owner)
            .await
            .unwrap();
    assert!(
        decision_count >= 3,
        "expected request/approve/decide/end decisions"
    );

    // Leave an unanswered request behind. Its platform worklist entry must not
    // block the governed erase or survive its source conversation.
    let id = uuid::Uuid::new_v4();
    ok(
        h.send(
            "POST",
            "/api/v1/tenant/platform-requests",
            json!({ "id":id,"request_id":id,"expected_revision":0,"category":"SUPPORT","action":"OPEN","message":"A customer question" }),
            &h.reader,
        )
        .await,
        StatusCode::OK,
    );
    let pending = "/api/platform/requests/waiting";
    let before = h.send("GET", pending, Value::Null, &h.a.token).await;
    assert_eq!(before.1["items"][0]["request_id"], id.to_string());

    // Archive and fulfill dual-control cooling erasure.
    ok(
        h.send(
            "PATCH",
            &format!("/api/platform/orgs/{}", h.org),
            json!({ "status": "ARCHIVED" }),
            &h.a.token,
        )
        .await,
        StatusCode::OK,
    );
    let archived = h.send("GET", pending, Value::Null, &h.a.token).await;
    assert_eq!(archived.1["items"], json!([]));
    let saved_link = format!("/api/platform/requests?org_id={}&request_id={id}", h.org);
    assert_eq!(
        h.send("GET", &saved_link, Value::Null, &h.a.token).await.0,
        StatusCode::NOT_FOUND
    );
    governed_erase::due(&owner, h.org, *h.b.id.as_uuid()).await;

    let force_pool = command_role_pool(&owner).await;
    let erased: i64 =
        sqlx::query_scalar("SELECT platform_run_tenant_erase(platform_claim_due_tenant_erase())")
            .fetch_one(&force_pool)
            .await
            .unwrap();
    assert_eq!(erased, 1);

    // Organization and direct support-session child rows are removed; what our operators did stays on the platform's record.
    let mut tx = owner.begin().await.unwrap();
    sqlx::query("SET LOCAL row_security = off")
        .execute(&mut *tx)
        .await
        .unwrap();
    for sql in [
        "SELECT count(*) FROM platform_request_events WHERE org_id=$1",
        "SELECT count(*) FROM platform_request_waiting WHERE customer_id=$1",
    ] {
        let left: i64 = sqlx::query_scalar(sql)
            .bind(h.org)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        assert_eq!(left, 0);
    }
    let org_left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM organizations WHERE id = $1")
        .bind(h.org)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let sessions_left: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM support_sessions WHERE org_id = $1")
            .bind(h.org)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    let decisions_left: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM support_session_decisions WHERE org_id = $1")
            .bind(h.org)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    let kept: Vec<(String, uuid::Uuid)> = sqlx::query_as(
        "SELECT act.after_snap->>'action', act.actor FROM audit_events act
           JOIN audit_events original ON original.id::text = act.after_snap->>'event_id' AND original.org_id IS NULL
          WHERE act.org_id = $1 AND act.action = 'platform.tenant.operator_act' AND act.target_id = $2
            AND act.after_snap->>'target_id' = $3 ORDER BY act.occurred_at",
    )
    .bind(OrgId::platform().as_uuid())
    .bind(h.org.to_string())
    .bind(session_id.to_string())
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    assert_eq!(org_left, 0);
    assert_eq!(sessions_left, 0);
    assert_eq!(decisions_left, 0);
    let (asked, agreed) = (*h.a.id.as_uuid(), *h.b.id.as_uuid());
    assert_eq!(
        kept,
        [
            ("support.request".to_owned(), asked),
            ("support.operator_approve".to_owned(), agreed),
            ("support.start".to_owned(), asked),
            ("support.access".to_owned(), asked),
            ("support.end".to_owned(), asked),
        ]
    );
}
