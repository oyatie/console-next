// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#[allow(dead_code)]
#[path = "fixtures/rename.rs"]
mod fixture;
#[allow(dead_code)]
#[path = "fixtures/support_sessions.rs"]
mod support;

use http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;
use support::Support;
use uuid::Uuid;

const MINE: &str = "/api/v1/tenant/platform-requests";

fn message(request: Uuid, rev: i32, action: &str) -> Value {
    let id = if rev == 0 { request } else { Uuid::new_v4() };
    json!({"id":id,"request_id":request,"category":"FEATURE","expected_revision":rev,"action":action,"message":"Include a printable summary"})
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn requests_are_personal_idempotent_and_reopenable(owner: PgPool) {
    let h = Support::new(owner).await;
    let id = Uuid::new_v4();
    let queue = format!("/api/platform/requests?org_id={}", h.org);
    let open = message(id, 0, "OPEN");
    let (code, receipt) = h.send("POST", MINE, open.clone(), &h.reader).await;
    assert_eq!(code, StatusCode::OK, "{receipt}");
    assert_eq!(receipt["request_id"], id.to_string());
    assert_eq!(
        h.send("POST", MINE, open.clone(), &h.reader).await.1,
        receipt
    );
    let mut different = open.clone();
    different["message"] = json!("not the original");
    assert_eq!(
        h.send("POST", MINE, different, &h.reader).await.0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        h.send("GET", MINE, Value::Null, &h.tenant).await.1["items"],
        json!([])
    );
    assert_eq!(
        h.send("POST", MINE, message(id, 1, "REPLY"), &h.tenant)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert!(
        !h.send("GET", &queue, Value::Null, &h.tenant)
            .await
            .0
            .is_success()
    );
    let (code, events) = h.send("GET", &queue, Value::Null, &h.a.token).await;
    assert_eq!(code, StatusCode::OK, "{events}");
    assert_eq!(events["items"][0]["category"], "FEATURE");
    assert!(!events.to_string().contains("actor_id"));
    assert_eq!(
        h.send("POST", &queue, open, &h.a.token).await.0,
        StatusCode::FORBIDDEN
    );
    let (a, b) = tokio::join!(
        h.send("POST", &queue, message(id, 1, "REPLY"), &h.a.token),
        h.send("POST", &queue, message(id, 1, "REPLY"), &h.b.token)
    );
    assert!(
        matches!(
            (a.0, b.0),
            (StatusCode::OK, StatusCode::CONFLICT) | (StatusCode::CONFLICT, StatusCode::OK)
        ),
        "{a:?} {b:?}"
    );
    let resolution = message(id, 2, "RESOLVE");
    for _ in 0..2 {
        assert_eq!(
            h.send("POST", &queue, resolution.clone(), &h.a.token)
                .await
                .0,
            StatusCode::OK
        );
    }
    assert_eq!(
        h.send("POST", MINE, message(id, 3, "REPLY"), &h.reader)
            .await
            .0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        h.send("POST", MINE, message(id, 3, "REOPEN"), &h.reader)
            .await
            .0,
        StatusCode::OK
    );
    let list = h.send("GET", MINE, Value::Null, &h.reader).await.1;
    assert_eq!(list["items"].as_array().unwrap().len(), 1);
    assert_eq!(list["items"][0]["revision"], 4);
    let history = h
        .send(
            "GET",
            &format!("{MINE}?request_id={id}"),
            Value::Null,
            &h.reader,
        )
        .await
        .1;
    assert_eq!(history["items"].as_array().unwrap().len(), 4);
    assert_eq!(history["items"][2]["vendor"], true);
    let audit: Vec<Value> = sqlx::query_scalar(
        "SELECT after_snap FROM audit_events WHERE org_id=$1
         AND action='platform.request.event' AND target_id=$2",
    )
    .bind(h.org)
    .bind(id.to_string())
    .fetch_all(&h.owner)
    .await
    .unwrap();
    assert_eq!(audit.len(), 4);
    assert!(!json!(audit).to_string().contains("printable"));
    // The customer has no account for staff, so its audit names them as other support records do.
    let staff: Vec<Option<String>> = sqlx::query_scalar(
        "SELECT DISTINCT actor_display FROM audit_events WHERE org_id=$1
         AND action LIKE 'platform.request.%' AND actor_kind='SUPPORT_OPERATOR'",
    )
    .bind(h.org)
    .fetch_all(&h.owner)
    .await
    .unwrap();
    assert!(!staff.is_empty());
    assert!(
        staff
            .iter()
            .all(|name| name.as_deref().is_some_and(|n| n.contains(" · "))),
        "{staff:?}"
    );
    // The winning reply and one resolution each notify only the original requester.
    // Neither replay, the losing write, opening the case nor reopening it creates a notice.
    let notices: Vec<(bool, String, Value)> = sqlx::query_as(
        "SELECT n.recipient_user_id=e.requester_id,n.body,n.link
         FROM notifications n LEFT JOIN platform_request_events e
           ON e.org_id=n.org_id AND n.dedup_key='platform.request.update:'||e.id::text
          AND e.request_id=$2 AND e.vendor
         WHERE n.org_id=$1 AND n.category='platform.request.update'",
    )
    .bind(h.org)
    .bind(id)
    .fetch_all(&h.owner)
    .await
    .unwrap();
    assert_eq!(notices.len(), 2);
    for (is_requester, text, link) in notices {
        assert!(is_requester);
        // Its own source: muting it must not reach the account security notices.
        assert_eq!(link, json!({"type":"screen","screen":"platform-requests"}));
        assert_eq!(text, "platform_request.updated.v1");
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn tenant_cannot_spoof_sender_or_grant_access_by_requesting_help(owner: PgPool) {
    let mut h = Support::new(owner).await;
    let id = Uuid::new_v4();
    let mut body = message(id, 0, "OPEN");
    body["category"] = json!("SUPPORT");
    let mut forged = body.clone();
    forged["org_id"] = json!(Uuid::new_v4());
    assert!(
        h.send("POST", MINE, forged, &h.tenant)
            .await
            .0
            .is_client_error()
    );
    assert_eq!(
        h.send("POST", MINE, body.clone(), &h.tenant).await.0,
        StatusCode::OK
    );
    let second = Support::new(h.owner.clone()).await;
    let other = format!("/api/platform/requests?org_id={}", second.org);
    let thread = format!("{MINE}?request_id={id}");
    assert_eq!(
        second
            .send("GET", &thread, Value::Null, &second.tenant)
            .await
            .1["items"],
        json!([])
    );
    let mut reply = message(id, 1, "REPLY");
    reply["category"] = json!("SUPPORT");
    assert_eq!(
        second
            .send("POST", MINE, reply.clone(), &second.tenant)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        h.send("POST", &other, reply, &h.a.token).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        h.send("GET", &other, Value::Null, &h.a.token).await.1["items"],
        json!([])
    );
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM support_sessions WHERE org_id=$1")
        .bind(h.org)
        .fetch_one(&h.owner)
        .await
        .unwrap();
    assert_eq!(count, 0);
    let (_, temporary) = h.active().await;
    assert!(
        !h.send("GET", MINE, Value::Null, &temporary)
            .await
            .0
            .is_success()
    );
    assert!(!h.send("POST", MINE, body, &temporary).await.0.is_success());
}

#[path = "platform_requests/assignment.rs"]
mod assignment;
#[path = "platform_requests/decisions.rs"]
mod decisions;
#[path = "platform_requests/limits.rs"]
mod limits;
#[path = "platform_requests/privacy.rs"]
mod privacy;
#[path = "platform_requests/rebuild.rs"]
mod rebuild;
#[path = "platform_requests/tenant_removal.rs"]
mod tenant_removal;
#[path = "platform_requests/triage.rs"]
mod triage;
#[path = "platform_requests/waiting.rs"]
mod waiting;
