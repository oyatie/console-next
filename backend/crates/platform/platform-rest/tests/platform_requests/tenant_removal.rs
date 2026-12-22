// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

async fn remove(h: &Support) -> (StatusCode, Value) {
    let list = "/api/platform/orgs";
    let listed = h.send("GET", list, Value::Null, &h.a.token).await.1;
    let mut rows = listed.as_array().unwrap().iter();
    let row = rows.find(|row| row["id"] == h.org.to_string()).unwrap();
    let path = format!("{list}/{}", h.org);
    let removed = h.send("DELETE", &path, json!({}), &h.a.token).await;
    let gone = removed.0 == StatusCode::NO_CONTENT;
    assert_eq!(row["removable"], gone, "the list agrees: {}", removed.1);
    removed
}

async fn kept(h: &Support, why: &str) {
    let (status, body) = remove(h).await;
    assert_eq!(status, StatusCode::CONFLICT, "{why}: {body}");
    assert_eq!(body["error"]["code"], "tenant_has_data", "{why}");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_empty_tenant_is_removed_with_what_support_finished(owner: PgPool) {
    let mut h = Support::with_reader(owner, false).await;
    let queue = format!("/api/platform/requests?org_id={}", h.org);
    let waiting = "/api/platform/requests/waiting";
    // One request has a decision, and an operator is handling the other.
    let (decided, open) = (Uuid::new_v4(), Uuid::new_v4());
    for id in [decided, open] {
        let sent = h
            .send("POST", MINE, message(id, 0, "OPEN"), &h.reader)
            .await;
        support::ok(sent, StatusCode::OK);
    }
    let mut resolve = message(decided, 1, "RESOLVE");
    resolve["disposition"] = json!("PLANNED");
    support::ok(
        h.send("POST", &queue, resolve, &h.a.token).await,
        StatusCode::OK,
    );
    let row = h.send("GET", waiting, Value::Null, &h.a.token).await.1["items"][0].clone();
    let claim = json!({"org_id": h.org, "request_id": open, "position": row["position"],
        "expected_version": 0, "claim": true});
    support::ok(
        h.send("PUT", waiting, claim, &h.a.token).await,
        StatusCode::OK,
    );
    kept(&h, "an open request").await;
    let mut answer = message(open, 1, "RESOLVE");
    answer["disposition"] = json!("DELIVERED");
    support::ok(
        h.send("POST", &queue, answer, &h.a.token).await,
        StatusCode::OK,
    );
    // The customer turned this session down, so nobody saw the account.
    let id = Uuid::new_v4();
    support::ok(h.request(id).await, StatusCode::CREATED);
    kept(&h, "a requested session").await;
    support::ok(h.approve(id).await, StatusCode::OK);
    kept(&h, "a session waiting for the customer").await;
    support::ok(h.decide(id, "DENY").await, StatusCode::OK);
    let removed = remove(&h).await;
    assert_eq!(removed.0, StatusCode::NO_CONTENT, "{}", removed.1);
    for sql in [
        "SELECT count(*) FROM platform_request_events",
        "SELECT count(*) FROM platform_request_waiting",
        "SELECT count(*) FROM platform_request_assignments",
        "SELECT count(*) FROM support_sessions",
    ] {
        let left: i64 = sqlx::query_scalar(sql).fetch_one(&h.owner).await.unwrap();
        assert_eq!(left, 0, "{sql}");
    }
}

/// The session is the customer's record of who saw its account, so one operator may not delete it.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_tenant_an_operator_entered_is_kept(owner: PgPool) {
    let mut h = Support::with_reader(owner, false).await;
    let (id, _) = h.active().await;
    kept(&h, "an active session").await;
    let end = format!("{}/{id}/end", support::PLATFORM);
    let ended = h
        .send("POST", &end, json!({"org_id": h.org}), &h.a.token)
        .await;
    support::ok(ended, StatusCode::OK);
    kept(&h, "an ended session").await;
}
