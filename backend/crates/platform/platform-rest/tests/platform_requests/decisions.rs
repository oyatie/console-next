// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn product_decisions_are_vendor_only_versioned_and_separate_from_closure(owner: PgPool) {
    let h = Support::new(owner).await;
    let queue = format!("/api/platform/requests?org_id={}", h.org);
    let request = Uuid::new_v4();
    let mut open = message(request, 0, "OPEN");
    open["disposition"] = json!("DELIVERED");
    assert!(
        h.send("POST", MINE, open.clone(), &h.reader)
            .await
            .0
            .is_client_error()
    );
    open.as_object_mut().unwrap().remove("disposition");
    assert_eq!(
        h.send("POST", MINE, open, &h.reader).await.0,
        StatusCode::OK
    );
    let mut decision = message(request, 1, "REPLY");
    decision["disposition"] = json!("PLANNED");
    assert!(
        h.send("POST", MINE, decision.clone(), &h.reader)
            .await
            .0
            .is_client_error()
    );
    let reply = h.send("POST", &queue, decision.clone(), &h.a.token).await;
    assert_eq!(reply.0, StatusCode::OK, "{reply:?}");
    assert_eq!(
        h.send("POST", &queue, decision.clone(), &h.a.token).await,
        reply
    );
    decision["disposition"] = json!("NOT_PLANNED");
    assert_eq!(
        h.send("POST", &queue, decision.clone(), &h.a.token).await.0,
        StatusCode::CONFLICT
    );
    decision.as_object_mut().unwrap().remove("disposition");
    assert_eq!(
        h.send("POST", &queue, decision, &h.a.token).await.0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        h.send("POST", MINE, message(request, 2, "REPLY"), &h.reader)
            .await
            .0,
        StatusCode::OK
    );
    let list = h.send("GET", MINE, Value::Null, &h.reader).await.1;
    assert_eq!(list["items"][0]["last_disposition"], "PLANNED");
    assert_eq!(list["items"][0]["disposition"], Value::Null);
    assert_eq!(
        h.send("GET", MINE, Value::Null, &h.tenant).await.1["items"],
        json!([])
    );
    let mut complete = message(request, 3, "RESOLVE");
    complete["disposition"] = json!("DELIVERED");
    assert_eq!(
        h.send("POST", &queue, complete, &h.b.token).await.0,
        StatusCode::OK
    );
    assert_eq!(
        h.send("POST", MINE, message(request, 4, "REOPEN"), &h.reader)
            .await
            .0,
        StatusCode::OK
    );
    let path = format!("{MINE}?request_id={request}");
    let history = h.send("GET", &path, Value::Null, &h.reader).await.1;
    assert_eq!(history["items"][0]["action"], "REOPEN");
    assert_eq!(history["items"][0]["last_disposition"], "DELIVERED");
    assert_eq!(history["items"][1]["disposition"], "DELIVERED");
    assert_eq!(history["items"][2]["last_disposition"], "PLANNED");
    assert_eq!(history["items"][3]["disposition"], "PLANNED");
    assert!(history["items"][4]["last_disposition"].is_null());
    let decisions: Vec<String> = sqlx::query_scalar(
        "SELECT after_snap->>'disposition' FROM audit_events WHERE org_id=$1
         AND action='platform.request.event' AND target_id=$2 AND after_snap->>'disposition' IS NOT NULL
         ORDER BY (after_snap->>'revision')::int")
        .bind(h.org).bind(request.to_string()).fetch_all(&h.owner).await.unwrap();
    assert_eq!(decisions, ["PLANNED", "DELIVERED"]);
}

/// A resolved request still moves from planned to delivered; nothing else may be added to it.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_resolved_feature_request_takes_later_decisions_only(owner: PgPool) {
    let h = Support::new(owner).await;
    let queue = format!("/api/platform/requests?org_id={}", h.org);
    let request = Uuid::new_v4();
    let decide = |revision: i32, action: &str, decision: Option<&str>| {
        let mut body = message(request, revision, action);
        if let Some(decision) = decision {
            body["disposition"] = json!(decision);
        }
        body
    };
    let opened = h
        .send("POST", MINE, message(request, 0, "OPEN"), &h.reader)
        .await;
    assert_eq!(opened.0, StatusCode::OK);
    let planned = decide(1, "RESOLVE", Some("PLANNED"));
    assert_eq!(
        h.send("POST", &queue, planned, &h.a.token).await.0,
        StatusCode::OK
    );
    // Without a decision, or as an ordinary reply, a closed request stays closed to staff.
    for refused in [
        decide(2, "RESOLVE", None),
        decide(2, "REPLY", None),
        decide(2, "REPLY", Some("DELIVERED")),
    ] {
        assert_eq!(
            h.send("POST", &queue, refused, &h.a.token).await.0,
            StatusCode::CONFLICT
        );
    }
    assert_eq!(
        h.send("POST", MINE, message(request, 2, "RESOLVE"), &h.reader)
            .await
            .0,
        StatusCode::CONFLICT
    );
    // Two operators deciding at once: one is recorded, the other reloads.
    let (left, right) = tokio::join!(
        h.send(
            "POST",
            &queue,
            decide(2, "RESOLVE", Some("DELIVERED")),
            &h.a.token
        ),
        h.send(
            "POST",
            &queue,
            decide(2, "RESOLVE", Some("DELIVERED")),
            &h.b.token
        ),
    );
    let mut statuses = [left.0, right.0];
    statuses.sort();
    assert_eq!(statuses, [StatusCode::OK, StatusCode::CONFLICT]);

    let path = format!("{MINE}?request_id={request}");
    let history = h.send("GET", &path, Value::Null, &h.reader).await.1;
    assert_eq!(history["items"].as_array().unwrap().len(), 3);
    assert_eq!(history["items"][0]["disposition"], "DELIVERED");
    assert_eq!(history["items"][1]["disposition"], "PLANNED");
    let (notices, waiting): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM notifications WHERE org_id=$1 AND category='platform.request.update'),
                (SELECT count(*) FROM platform_request_waiting WHERE customer_id=$1)",
    )
    .bind(h.org)
    .fetch_one(&h.owner)
    .await
    .unwrap();
    assert_eq!((notices, waiting), (2, 0), "told twice, and never requeued");
    assert_eq!(
        h.send("POST", MINE, message(request, 3, "REOPEN"), &h.reader)
            .await
            .0,
        StatusCode::OK
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn ordinary_support_rejects_decisions_and_old_messages_stay_readable(owner: PgPool) {
    let h = Support::new(owner).await;
    let queue = format!("/api/platform/requests?org_id={}", h.org);
    let request = Uuid::new_v4();
    let mut open = message(request, 0, "OPEN");
    open["category"] = json!("SUPPORT");
    assert_eq!(
        h.send("POST", MINE, open, &h.reader).await.0,
        StatusCode::OK
    );
    let mut reply = message(request, 1, "REPLY");
    reply["category"] = json!("SUPPORT");
    reply["disposition"] = json!("IN_REVIEW");
    assert!(
        h.send("POST", &queue, reply.clone(), &h.a.token)
            .await
            .0
            .is_client_error()
    );
    reply.as_object_mut().unwrap().remove("disposition");
    assert_eq!(
        h.send("POST", &queue, reply, &h.a.token).await.0,
        StatusCode::OK
    );
    let ordinary = h.send("GET", MINE, Value::Null, &h.reader).await.1;
    assert!(ordinary["items"][0].get("disposition").is_none());
    assert!(ordinary["items"][0].get("last_disposition").is_none());
}
