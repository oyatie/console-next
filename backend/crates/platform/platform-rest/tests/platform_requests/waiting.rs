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

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn waiting_cursor_survives_the_previous_page_being_answered(owner: PgPool) {
    let h = Support::new(owner).await;
    let mut ids = Vec::new();
    for _ in 0..26 {
        let id = Uuid::new_v4();
        assert_eq!(
            h.send("POST", MINE, message(id, 0, "OPEN"), &h.reader)
                .await
                .0,
            StatusCode::OK
        );
        ids.push(id);
    }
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
    assert!(
        h.send(
            "GET",
            &format!("{WAITING}?after=-1"),
            Value::Null,
            &h.a.token
        )
        .await
        .0
        .is_client_error()
    );
}

#[sqlx::test(migrations = false)]
async fn upgrade_backfills_only_unanswered_receipts_and_handles_old_writers(owner: PgPool) {
    let migrator = &console_platform_test_support::MIGRATOR;
    migrator.run_to(20261221160000000, &owner).await.unwrap();
    let h = Support::new(owner.clone()).await;
    let customer = format!("/api/platform/requests?org_id={}", h.org);
    let first = Uuid::new_v4();
    let second = Uuid::new_v4();
    for id in [first, second] {
        assert_eq!(
            h.send("POST", MINE, message(id, 0, "OPEN"), &h.reader)
                .await
                .0,
            StatusCode::OK
        );
        assert_eq!(
            h.send("POST", &customer, message(id, 1, "REPLY"), &h.a.token)
                .await
                .0,
            StatusCode::OK
        );
    }
    for rev in [2, 3] {
        assert_eq!(
            h.send("POST", MINE, message(first, rev, "REPLY"), &h.reader)
                .await
                .0,
            StatusCode::OK
        );
    }
    let before = h
        .send(
            "GET",
            &format!("{MINE}?request_id={first}"),
            Value::Null,
            &h.reader,
        )
        .await
        .1;
    migrator.run(&owner).await.unwrap();
    let rows = h.send("GET", WAITING, Value::Null, &h.a.token).await.1;
    assert_eq!(rows["items"].as_array().unwrap().len(), 1);
    assert_eq!(rows["items"][0]["request_id"], first.to_string());
    assert_eq!(
        rows["items"][0]["waiting_since"],
        before["items"][1]["created_at"]
    );
    assert_eq!(
        h.send("POST", &customer, message(first, 4, "RESOLVE"), &h.a.token)
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(
        h.send("GET", WAITING, Value::Null, &h.a.token).await.1["items"],
        json!([])
    );
}
