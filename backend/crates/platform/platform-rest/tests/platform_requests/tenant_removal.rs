// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn removing_an_empty_tenant_removes_what_support_left(owner: PgPool) {
    let mut h = Support::with_reader(owner, true).await;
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
    h.active().await;
    let removed = h
        .send(
            "DELETE",
            &format!("/api/platform/orgs/{}", h.org),
            json!({}),
            &h.a.token,
        )
        .await;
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
