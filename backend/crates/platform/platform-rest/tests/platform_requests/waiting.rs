// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

const WAITING: &str = "/api/platform/requests/waiting";

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn waiting_is_platform_only_and_preserves_the_first_unanswered_time(owner: PgPool) {
    let mut h = Support::new(owner).await;
    let second = Support::new(h.owner.clone()).await;
    let id = Uuid::new_v4();
    let open = message(id, 0, "OPEN");
    for tenant in [&h, &second] {
        assert_eq!(
            tenant
                .send("POST", MINE, open.clone(), &tenant.reader)
                .await
                .0,
            StatusCode::OK
        );
        assert!(
            !tenant
                .send("GET", WAITING, Value::Null, &tenant.tenant)
                .await
                .0
                .is_success()
        );
        let mut tx = tenant.rt.begin().await.unwrap();
        sqlx::query("SELECT set_config('app.current_org',$1,true)")
            .bind(tenant.org.to_string())
            .execute(tx.as_mut())
            .await
            .unwrap();
        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM platform_request_waiting")
            .fetch_one(tx.as_mut())
            .await
            .unwrap();
        assert_eq!(count, 0);
    }
    let (code, list) = h.send("GET", WAITING, Value::Null, &h.a.token).await;
    assert_eq!(code, StatusCode::OK, "{list}");
    let rows = list["items"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["org_id"], h.org.to_string());
    assert_eq!(rows[1]["org_id"], second.org.to_string());
    for row in rows {
        assert_eq!(row.as_object().unwrap().len(), 7);
        assert!(row["wait_minutes"].is_u64());
        assert_eq!(row["assignment"], "AVAILABLE");
        assert_eq!(row["assignment_version"], 0);
        assert!(row["position"].is_string());
        assert_eq!(row["request_id"], id.to_string());
        assert!(row["waiting_since"].is_string());
    }
    let audit: Value = sqlx::query_scalar("SELECT after_snap FROM audit_events WHERE action='platform.request.waiting' AND org_id IS NULL").fetch_one(&h.owner).await.unwrap();
    assert_eq!(audit, json!({"count":2}));
    assert_eq!(
        h.send("POST", MINE, message(id, 1, "REPLY"), &h.reader)
            .await
            .0,
        StatusCode::OK
    );
    let assert_same_waits = |actual: Value, expected: &[Value]| {
        let current = actual["items"].as_array().unwrap();
        assert_eq!(current.len(), expected.len());
        assert_eq!(actual["after"], list["after"]);
        for (now, before) in current.iter().zip(expected) {
            assert!(
                now["wait_minutes"].as_u64().unwrap() >= before["wait_minutes"].as_u64().unwrap()
            );
            let mut aged = before.clone();
            aged["wait_minutes"] = now["wait_minutes"].clone();
            assert_eq!(now, &aged);
        }
    };
    assert_same_waits(
        h.send("GET", WAITING, Value::Null, &h.a.token).await.1,
        rows,
    );
    let customer = format!("/api/platform/requests?org_id={}", h.org);
    assert_eq!(
        h.send("POST", &customer, message(id, 2, "REPLY"), &h.a.token)
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(
        h.send("POST", MINE, open, &h.reader).await.0,
        StatusCode::OK
    );
    assert_same_waits(
        h.send("GET", WAITING, Value::Null, &h.a.token).await.1,
        &rows[1..],
    );
    assert_eq!(
        second
            .send("POST", MINE, message(id, 1, "RESOLVE"), &second.reader)
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(
        h.send("GET", WAITING, Value::Null, &h.a.token).await.1["items"],
        json!([])
    );
    assert_eq!(
        second
            .send("POST", MINE, message(id, 2, "REOPEN"), &second.reader)
            .await
            .0,
        StatusCode::OK
    );
    let reopened = h.send("GET", WAITING, Value::Null, &h.a.token).await.1;
    assert_eq!(reopened["items"][0]["org_id"], second.org.to_string());
    assert_ne!(
        reopened["items"][0]["waiting_since"],
        rows[1]["waiting_since"]
    );
    let (_, temporary) = h.active().await;
    assert!(
        !h.send("GET", WAITING, Value::Null, &temporary)
            .await
            .0
            .is_success()
    );
    sqlx::query("UPDATE users SET is_active=false WHERE id=$1")
        .bind(h.a.id.as_uuid())
        .execute(&h.owner)
        .await
        .unwrap();
    assert!(
        !h.send("GET", WAITING, Value::Null, &h.a.token)
            .await
            .0
            .is_success()
    );
}

/// More than a page, written as the requester's own writer would: one account may open only
/// ten a day through the route.
pub(super) async fn seed(h: &Support, count: usize) -> Vec<Uuid> {
    let reader: Uuid =
        sqlx::query_scalar("SELECT id FROM users WHERE org_id=$1 AND display_name='Tenant reader'")
            .bind(h.org)
            .fetch_one(&h.owner)
            .await
            .unwrap();
    let mut ids = Vec::new();
    for _ in 0..count {
        let id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO platform_request_events
             (org_id,id,request_id,revision,requester_id,actor_id,vendor,category,action,message)
             VALUES ($1,$2,$2,1,$3,$3,false,'FEATURE','OPEN','Include a printable summary')",
        )
        .bind(h.org)
        .bind(id)
        .bind(reader)
        .execute(&h.owner)
        .await
        .unwrap();
        sqlx::query("SELECT platform_request_waiting_sync($1, $2)")
            .bind(h.org)
            .bind(id)
            .execute(&h.owner)
            .await
            .unwrap();
        ids.push(id);
    }
    ids
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn waiting_cursor_survives_the_previous_page_being_answered(owner: PgPool) {
    let h = Support::new(owner).await;
    let ids = seed(&h, 26).await;
    let first = h.send("GET", WAITING, Value::Null, &h.a.token).await.1;
    assert_eq!(first["items"].as_array().unwrap().len(), 25);
    let cursor = first["after"].as_str().unwrap();
    let customer = format!("/api/platform/requests?org_id={}", h.org);
    assert_eq!(
        h.send(
            "POST",
            &customer,
            message(ids[24], 1, "RESOLVE"),
            &h.a.token
        )
        .await
        .0,
        StatusCode::OK
    );
    let second = h
        .send(
            "GET",
            &format!("{WAITING}?after={cursor}"),
            Value::Null,
            &h.a.token,
        )
        .await
        .1;
    assert_eq!(second["items"].as_array().unwrap().len(), 1);
    assert_eq!(second["items"][0]["request_id"], ids[25].to_string());
    assert_eq!(second["after"], Value::Null);
    for bad in ["-1", "26", "0.1.1"] {
        assert!(
            h.send(
                "GET",
                &format!("{WAITING}?after={bad}"),
                Value::Null,
                &h.a.token
            )
            .await
            .0
            .is_client_error(),
            "{bad}"
        );
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn each_customer_gets_a_turn_before_anyone_gets_a_second(owner: PgPool) {
    let h = Support::new(owner).await;
    let other = Support::new(h.owner.clone()).await;
    let mut busy = Vec::new();
    for _ in 0..3 {
        let id = Uuid::new_v4();
        assert_eq!(
            h.send("POST", MINE, message(id, 0, "OPEN"), &h.reader)
                .await
                .0,
            StatusCode::OK
        );
        busy.push(id);
    }
    let late = Uuid::new_v4();
    assert_eq!(
        other
            .send("POST", MINE, message(late, 0, "OPEN"), &other.reader)
            .await
            .0,
        StatusCode::OK
    );
    let list = h.send("GET", WAITING, Value::Null, &h.a.token).await.1;
    let order: Vec<&str> = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["request_id"].as_str().unwrap())
        .collect();
    let (b0, b1, b2, late) = (
        busy[0].to_string(),
        busy[1].to_string(),
        busy[2].to_string(),
        late.to_string(),
    );
    assert_eq!(
        order,
        [b0.as_str(), late.as_str(), b1.as_str(), b2.as_str()]
    );
}
