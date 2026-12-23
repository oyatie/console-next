// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

const WAITING: &str = "/api/platform/requests/waiting";

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn reply_ownership_is_exclusive_private_and_expires_with_the_wait(owner: PgPool) {
    let h = Support::new(owner).await;
    let request = Uuid::new_v4();
    assert_eq!(
        h.send("POST", MINE, message(request, 0, "OPEN"), &h.reader)
            .await
            .0,
        StatusCode::OK
    );
    let initial = h.send("GET", WAITING, Value::Null, &h.a.token).await.1;
    let row = &initial["items"][0];
    let change = |version: i32, claim: bool| {
        json!({
            "org_id": h.org, "request_id": request, "position": row["position"],
            "expected_version": version, "claim": claim,
        })
    };
    for token in [&h.reader, &h.tenant] {
        assert!(
            !h.send("PUT", WAITING, change(0, true), token)
                .await
                .0
                .is_success()
        );
    }
    for (field, invalid) in [
        ("org_id", json!(Uuid::new_v4())),
        ("request_id", json!(Uuid::new_v4())),
        ("position", json!("01")),
        ("expected_version", json!(-1)),
        ("assignment_actor", json!(h.a.id.as_uuid())),
    ] {
        let mut body = change(0, true);
        body[field] = invalid;
        assert!(
            h.send("PUT", WAITING, body, &h.a.token)
                .await
                .0
                .is_client_error()
        );
    }
    let (left, right) = tokio::join!(
        h.send("PUT", WAITING, change(0, true), &h.a.token),
        h.send("PUT", WAITING, change(0, true), &h.b.token),
    );
    let (winner, other, receipt, refused) = if left.0.is_success() {
        (&h.a, &h.b, left, right)
    } else {
        (&h.b, &h.a, right, left)
    };
    assert_eq!(receipt.0, StatusCode::OK, "{receipt:?} {refused:?}");
    assert_eq!(refused.0, StatusCode::CONFLICT);
    assert_eq!(
        h.send("PUT", WAITING, change(0, true), &winner.token).await,
        receipt
    );
    assert_eq!(
        h.send("PUT", WAITING, change(1, false), &other.token)
            .await
            .0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        h.send("POST", MINE, message(request, 1, "REPLY"), &h.reader)
            .await
            .0,
        StatusCode::OK
    );

    for (operator, status) in [(winner, "MINE"), (other, "TAKEN")] {
        let list = h.send("GET", WAITING, Value::Null, &operator.token).await.1;
        let item = &list["items"][0];
        assert_eq!(item["assignment"], status);
        assert_eq!(item["assignment_version"], 1);
        assert_eq!(item["waiting_since"], row["waiting_since"]);
        assert_eq!(item["position"], row["position"]);
        assert!(!list.to_string().contains(&winner.id.to_string()));
    }
    let mut customer = h.rt.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_org',$1,true)")
        .bind(h.org.to_string())
        .execute(customer.as_mut())
        .await
        .unwrap();
    let visible: i64 = sqlx::query_scalar("SELECT count(*) FROM platform_request_assignments")
        .fetch_one(customer.as_mut())
        .await
        .unwrap();
    assert_eq!(visible, 0);
    customer.rollback().await.unwrap();
    let tenant = h.send("GET", MINE, Value::Null, &h.reader).await.1;
    assert!(!tenant.to_string().contains("assignment"));
    assert!(!tenant.to_string().contains(&winner.id.to_string()));
    for _ in 0..2 {
        assert_eq!(
            h.send("PUT", WAITING, change(1, false), &winner.token)
                .await
                .0,
            StatusCode::OK
        );
    }
    assert_eq!(
        h.send("PUT", WAITING, change(0, true), &winner.token)
            .await
            .0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        h.send("PUT", WAITING, change(2, true), &other.token)
            .await
            .0,
        StatusCode::OK
    );
    let audit: Vec<Value> = sqlx::query_scalar(
        "SELECT after_snap FROM audit_events WHERE action='platform.request.assignment'
         AND target_id=$1 ORDER BY (after_snap->>'version')::integer",
    )
    .bind(request.to_string())
    .fetch_all(&h.owner)
    .await
    .unwrap();
    assert_eq!(audit.len(), 3);
    for (index, claimed) in [true, false, true].into_iter().enumerate() {
        assert_eq!(
            audit[index],
            json!({"customer_id":h.org,"position":row["position"],"version":index+1,"claimed":claimed})
        );
    }

    // Losing authority prevents even a replay. A different authorized operator
    // can still resolve an assigned case and no stale claim can affect a reopen.
    sqlx::query("UPDATE users SET is_active=false WHERE id=$1")
        .bind(other.id.as_uuid())
        .execute(&h.owner)
        .await
        .unwrap();
    assert!(
        !h.send("PUT", WAITING, change(2, true), &other.token)
            .await
            .0
            .is_success()
    );
    let vendor = format!("/api/platform/requests?org_id={}", h.org);
    assert_eq!(
        h.send(
            "POST",
            &vendor,
            message(request, 2, "RESOLVE"),
            &winner.token
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        h.send("POST", MINE, message(request, 3, "REOPEN"), &h.reader)
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(
        h.send("PUT", WAITING, change(0, true), &winner.token)
            .await
            .0,
        StatusCode::CONFLICT
    );
    let retained: i64 = sqlx::query_scalar("SELECT count(*) FROM platform_request_assignments")
        .fetch_one(&h.owner)
        .await
        .unwrap();
    assert_eq!(retained, 0);
    let reopened = h.send("GET", WAITING, Value::Null, &winner.token).await.1;
    assert_ne!(reopened["items"][0]["position"], row["position"]);
    assert_eq!(reopened["items"][0]["assignment"], "AVAILABLE");
    assert_eq!(reopened["items"][0]["assignment_version"], 0);
}

/// Both ways an operator stops being one free their reply; an active colleague's reply stays theirs.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_departed_operators_reply_is_taken_over_once_and_audited(owner: PgPool) {
    let h = Support::new(owner).await;
    for (case, departure) in [
        ("left", "UPDATE users SET is_active=false WHERE id=$1"),
        ("access removed", "UPDATE users SET roles='{}' WHERE id=$1"),
    ] {
        let request = Uuid::new_v4();
        assert_eq!(
            h.send("POST", MINE, message(request, 0, "OPEN"), &h.reader)
                .await
                .0,
            StatusCode::OK
        );
        let gone = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO users(id,org_id,display_name,roles)
             SELECT $1,org_id,'Departing operator',roles FROM users WHERE id=$2",
        )
        .bind(gone)
        .bind(h.a.id.as_uuid())
        .execute(&h.owner)
        .await
        .unwrap();
        let position: i64 = sqlx::query_scalar(
            "INSERT INTO platform_request_assignments(position,revision,actor_id,claimed)
             SELECT position,1,$2,true FROM platform_request_waiting WHERE request_id=$1
             RETURNING position",
        )
        .bind(request)
        .bind(gone)
        .fetch_one(&h.owner)
        .await
        .unwrap();
        let claim = |version: i32| {
            json!({
                "org_id": h.org, "request_id": request, "position": position.to_string(),
                "expected_version": version, "claim": true,
            })
        };
        let state = async |token: &str| {
            let list = h.send("GET", WAITING, Value::Null, token).await.1;
            let rows = list["items"].as_array().unwrap();
            let row = rows.iter().find(|r| r["request_id"] == json!(request));
            row.unwrap()["assignment"].clone()
        };

        assert_eq!(state(&h.a.token).await, "TAKEN", "{case}");
        assert_eq!(
            h.send("PUT", WAITING, claim(1), &h.a.token).await.0,
            StatusCode::CONFLICT,
            "{case}: an active operator keeps the reply"
        );
        sqlx::query(departure)
            .bind(gone)
            .execute(&h.owner)
            .await
            .unwrap();
        assert_eq!(state(&h.a.token).await, "AVAILABLE", "{case}");
        let free = format!("{WAITING}?assignment=AVAILABLE");
        let listed = h.send("GET", &free, Value::Null, &h.b.token).await.1;
        assert!(
            listed.to_string().contains(&request.to_string()),
            "{case}: filters agree with the list"
        );

        let (left, right) = tokio::join!(
            h.send("PUT", WAITING, claim(1), &h.a.token),
            h.send("PUT", WAITING, claim(1), &h.b.token),
        );
        let (winner, loser, receipt, refused) = if left.0.is_success() {
            (&h.a, &h.b, left, right)
        } else {
            (&h.b, &h.a, right, left)
        };
        assert_eq!(receipt.0, StatusCode::OK, "{case}: {receipt:?} {refused:?}");
        assert_eq!(refused.0, StatusCode::CONFLICT, "{case}");
        assert_eq!(refused.1["error"]["code"], "conflict");
        assert_eq!(state(&winner.token).await, "MINE", "{case}");
        assert_eq!(state(&loser.token).await, "TAKEN", "{case}");
        assert_eq!(
            h.send("PUT", WAITING, claim(2), &loser.token).await.0,
            StatusCode::CONFLICT,
            "{case}: the new operator is active"
        );

        let audit: Vec<(Uuid, Option<Value>, Value)> = sqlx::query_as(
            "SELECT actor,before_snap,after_snap FROM audit_events
             WHERE action='platform.request.assignment' AND target_id=$1",
        )
        .bind(request.to_string())
        .fetch_all(&h.owner)
        .await
        .unwrap();
        assert_eq!(
            audit,
            [(
                *winner.id.as_uuid(),
                Some(json!({"claimed":true,"operator_id":gone})),
                json!({"customer_id":h.org,"position":position.to_string(),"version":2,"claimed":true}),
            )],
            "{case}: one record of who took it from whom"
        );
    }
}
