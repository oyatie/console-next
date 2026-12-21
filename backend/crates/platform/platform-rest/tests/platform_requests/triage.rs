// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

const WAITING: &str = "/api/platform/requests/waiting";

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn filters_apply_before_pagination_without_resetting_a_customers_wait(owner: PgPool) {
    let h = Support::new(owner).await;
    // A page of newer unassigned receipts would hide the only match if filtered in the browser.
    let last = Uuid::new_v4();
    for id in (0..25).map(|_| Uuid::new_v4()).chain([last]) {
        let result = h
            .send("POST", MINE, message(id, 0, "OPEN"), &h.reader)
            .await;
        assert_eq!(result.0, StatusCode::OK);
    }
    // rls-arming: ok owner moves one synthetic arrival into the past. All queue reads use HTTP.
    sqlx::query("UPDATE platform_request_waiting SET waiting_since=now()-interval '6 hours' WHERE request_id=$1")
        .bind(last).execute(&h.owner).await.unwrap();
    let filtered = format!("{WAITING}?min_wait_minutes=360&assignment=AVAILABLE");
    let (status, initial) = h.send("GET", &filtered, Value::Null, &h.a.token).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(initial["items"].as_array().unwrap().len(), 1);
    let row = &initial["items"][0];
    assert_eq!(row["request_id"], last.to_string());
    assert!(row["wait_minutes"].as_u64().unwrap() >= 360);
    assert!(initial["after"].is_null());
    let body = json!({"org_id": h.org, "request_id":last,"position":row["position"],"expected_version":0,"claim":true});
    assert_eq!(
        h.send("PUT", WAITING, body, &h.a.token).await.0,
        StatusCode::OK
    );
    assert_eq!(
        h.send("POST", MINE, message(last, 1, "REPLY"), &h.reader)
            .await
            .0,
        StatusCode::OK
    );
    for (token, owner, minutes, found) in [
        (&h.a.token, "MINE", 360, true),
        (&h.a.token, "TAKEN", 360, false),
        (&h.a.token, "MINE", 1440, false),
        (&h.a.token, "AVAILABLE", 360, false),
        (&h.b.token, "MINE", 360, false),
        (&h.b.token, "TAKEN", 360, true),
    ] {
        let path = format!("{WAITING}?assignment={owner}&min_wait_minutes={minutes}");
        let (status, data) = h.send("GET", &path, Value::Null, token).await;
        assert_eq!(status, StatusCode::OK);
        let rows = data["items"].as_array().unwrap();
        assert_eq!(rows.len(), usize::from(found));
        if found {
            assert_eq!(rows[0]["assignment"], owner);
            assert_eq!(rows[0]["waiting_since"], row["waiting_since"]);
            assert_eq!(rows[0]["position"], row["position"]);
            assert!(!data.to_string().contains(&h.a.id.to_string()));
        }
    }
    for query in [
        "assignment=ALL",
        "min_wait_minutes=65536",
        "min_wait_minutes=-1",
        "actor_id=test",
    ] {
        let uri = format!("{WAITING}?{query}");
        assert_eq!(
            h.send("GET", &uri, Value::Null, &h.a.token).await.0,
            StatusCode::BAD_REQUEST
        );
    }
    assert!(
        !h.send("GET", &filtered, Value::Null, &h.reader)
            .await
            .0
            .is_success()
    );
}
