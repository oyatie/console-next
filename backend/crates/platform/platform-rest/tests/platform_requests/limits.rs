// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

async fn reader(h: &Support) -> Uuid {
    sqlx::query_scalar("SELECT id FROM users WHERE org_id=$1 AND display_name='Tenant reader'")
        .bind(h.org)
        .fetch_one(&h.owner)
        .await
        .unwrap()
}

async fn open(h: &Support, token: &str) -> Uuid {
    let id = Uuid::new_v4();
    let (code, body) = h.send("POST", MINE, message(id, 0, "OPEN"), token).await;
    assert_eq!(code, StatusCode::OK, "{body}");
    id
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn staff_need_a_fresh_passkey_and_a_reason_to_remove_a_customers_text(owner: PgPool) {
    let mut h = Support::new(owner).await;
    let id = open(&h, &h.reader).await;
    let staff = format!("/api/platform/requests?org_id={}&request_id={id}", h.org);
    for body in [
        Value::Null,
        json!({"reason_code": "SHARED_IN_ERROR"}),
        json!({"step_up": h.a.key.step_up(&h.owner).await}),
        json!({"step_up": h.a.key.step_up(&h.owner).await, "reason_code": "BECAUSE"}),
    ] {
        let (code, refused) = h.send("DELETE", &staff, body.clone(), &h.a.token).await;
        assert!(code.is_client_error(), "{body}: {code} {refused}");
    }
    let stored: String =
        sqlx::query_scalar("SELECT message FROM platform_request_events WHERE id=$1")
            .bind(id)
            .fetch_one(&h.owner)
            .await
            .unwrap();
    assert_ne!(
        stored, "[redacted]",
        "nothing changed without a proof and a reason"
    );
    let proof =
        json!({"step_up": h.a.key.step_up(&h.owner).await, "reason_code": "SHARED_IN_ERROR"});
    let (code, removed) = h.send("DELETE", &staff, proof, &h.a.token).await;
    assert_eq!(code, StatusCode::OK, "{removed}");
    assert_eq!(removed["redacted"], 1);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn one_account_cannot_flood_a_conversation_with_messages(owner: PgPool) {
    let h = Support::new(owner).await;
    let id = open(&h, &h.reader).await;
    // 199 more of the requester's own messages today, the cap of 200 with the opening one.
    sqlx::query(
        "INSERT INTO platform_request_events
         (org_id,id,request_id,revision,requester_id,actor_id,vendor,category,action,message)
         SELECT $1, gen_random_uuid(), $2, r, $3, $3, false, 'FEATURE', 'REPLY', 'One more detail'
         FROM generate_series(2, 200) r",
    )
    .bind(h.org)
    .bind(id)
    .bind(reader(&h).await)
    .execute(&h.owner)
    .await
    .unwrap();
    let (code, refused) = h
        .send("POST", MINE, message(id, 200, "REPLY"), &h.reader)
        .await;
    assert_eq!(code, StatusCode::TOO_MANY_REQUESTS, "{refused}");
    assert_eq!(refused["error"]["code"], "too_many_requests");
    // Staff answers are never capped.
    let customer = format!("/api/platform/requests?org_id={}", h.org);
    assert_eq!(
        h.send("POST", &customer, message(id, 200, "REPLY"), &h.a.token)
            .await
            .0,
        StatusCode::OK
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_redaction_function_reaches_only_the_named_requesters_conversation(owner: PgPool) {
    let h = Support::new(owner).await;
    let id = open(&h, &h.reader).await;
    let asker = reader(&h).await;
    for (requester, changed) in [(Uuid::new_v4(), 0), (asker, 1)] {
        let mut tx = h.owner.begin().await.unwrap();
        sqlx::query("SET LOCAL ROLE console_rt")
            .execute(tx.as_mut())
            .await
            .unwrap();
        sqlx::query(
            "SELECT set_config('app.current_org',$1,true), set_config('app.redact_request',$2,true),
                    set_config('app.redact_requester',$3,true), set_config('app.redact_actor',$4,true)",
        )
        .bind(h.org.to_string())
        .bind(id.to_string())
        .bind(requester.to_string())
        .bind(requester.to_string())
        .execute(tx.as_mut())
        .await
        .unwrap();
        let removed: i32 = sqlx::query_scalar("SELECT platform_request_redact()")
            .fetch_one(tx.as_mut())
            .await
            .unwrap();
        assert_eq!(removed, changed, "{requester}");
        tx.rollback().await.unwrap();
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_conversation_waiting_over_a_day_joins_the_first_turn(owner: PgPool) {
    let h = Support::new(owner).await;
    let other = Support::new(h.owner.clone()).await;
    let older = open(&h, &h.reader).await;
    let second = open(&h, &h.reader).await;
    let fresh = open(&other, &other.reader).await;
    for (request, days) in [(older, 3), (second, 2)] {
        sqlx::query(
            "UPDATE platform_request_waiting SET waiting_since = now() - make_interval(days => $2)
             WHERE request_id = $1",
        )
        .bind(request)
        .bind(days)
        .execute(&h.owner)
        .await
        .unwrap();
    }
    let list = h
        .send(
            "GET",
            "/api/platform/requests/waiting",
            Value::Null,
            &h.a.token,
        )
        .await
        .1;
    let order: Vec<&str> = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["request_id"].as_str().unwrap())
        .collect();
    let expected = [older.to_string(), second.to_string(), fresh.to_string()];
    assert_eq!(
        order,
        expected.iter().map(String::as_str).collect::<Vec<_>>()
    );
}
