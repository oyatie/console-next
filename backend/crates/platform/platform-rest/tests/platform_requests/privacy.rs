// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

async fn open(h: &Support, token: &str) -> Uuid {
    let id = Uuid::new_v4();
    let (code, body) = h.send("POST", MINE, message(id, 0, "OPEN"), token).await;
    assert_eq!(code, StatusCode::OK, "{body}");
    id
}

async fn audits(h: &Support, action: &str) -> Vec<(Uuid, Option<Uuid>, String, Value)> {
    sqlx::query_as(
        "SELECT org_id, actor, target_id, after_snap FROM audit_events WHERE action=$1 ORDER BY occurred_at, id",
    )
    .bind(action)
    .fetch_all(&h.owner)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn staff_reads_of_customer_messages_are_audited_to_the_customer(owner: PgPool) {
    let h = Support::new(owner).await;
    let id = open(&h, &h.reader).await;
    assert_eq!(
        h.send("GET", MINE, Value::Null, &h.reader).await.0,
        StatusCode::OK
    );
    assert!(
        audits(&h, "platform.request.read").await.is_empty(),
        "a requester's own read is not a cross-tenant read"
    );

    let queue = format!("/api/platform/requests?org_id={}", h.org);
    let conversation = format!("{queue}&request_id={id}");
    assert_eq!(
        h.send("GET", &queue, Value::Null, &h.a.token).await.0,
        StatusCode::OK
    );
    assert_eq!(
        h.send("GET", &conversation, Value::Null, &h.a.token)
            .await
            .0,
        StatusCode::OK
    );
    let reads = audits(&h, "platform.request.read").await;
    assert_eq!(reads.len(), 2, "{reads:?}");
    for (org, actor, _, snapshot) in &reads {
        assert_eq!(*org, h.org, "the customer's own trail shows the read");
        assert_eq!(*actor, Some(*h.a.id.as_uuid()));
        assert_eq!(snapshot["count"], 1);
        assert!(
            !snapshot.to_string().contains("printable"),
            "no message text"
        );
    }
    assert_eq!(reads[0].2, "list");
    assert_eq!(reads[1].2, id.to_string());
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_requester_or_staff_can_remove_a_conversations_text(owner: PgPool) {
    let mut h = Support::new(owner).await;
    let id = open(&h, &h.reader).await;
    let customer = format!("/api/platform/requests?org_id={}", h.org);
    assert_eq!(
        h.send("POST", &customer, message(id, 1, "REPLY"), &h.a.token)
            .await
            .0,
        StatusCode::OK
    );
    let mine = format!("{MINE}?request_id={id}");
    // Another account of the same customer cannot reach it.
    assert_eq!(
        h.send("DELETE", &mine, Value::Null, &h.tenant).await.0,
        StatusCode::NOT_FOUND
    );
    let (code, removed) = h.send("DELETE", &mine, Value::Null, &h.reader).await;
    assert_eq!(code, StatusCode::OK, "{removed}");
    assert_eq!(removed, json!({"request_id": id, "redacted": 2}));
    let history = h.send("GET", &mine, Value::Null, &h.reader).await.1;
    for event in history["items"].as_array().unwrap() {
        assert_eq!(event["redacted"], true);
        assert_eq!(event["message"], "[redacted]");
    }
    let stored: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM platform_request_events WHERE org_id=$1 AND message LIKE '%printable%'",
    )
    .bind(h.org)
    .fetch_one(&h.owner)
    .await
    .unwrap();
    assert_eq!(stored, 0, "the text is gone from storage, not hidden");
    // Repeating it changes and records nothing; the conversation goes on.
    assert_eq!(
        h.send("DELETE", &mine, Value::Null, &h.reader).await.1["redacted"],
        0
    );
    assert_eq!(
        h.send("POST", MINE, message(id, 2, "REPLY"), &h.reader)
            .await
            .0,
        StatusCode::OK
    );
    // The runtime role cannot rewrite a message, nor redact without naming the conversation;
    // another login role cannot run the redaction at all; only the tombstone carries the mark.
    for (role, sql) in [
        (
            "console_rt",
            "UPDATE platform_request_events SET message='Edited' WHERE redacted_at IS NULL",
        ),
        ("console_rt", "SELECT platform_request_redact()"),
        ("console_leave_cmd", "SELECT platform_request_redact()"),
    ] {
        let mut tx = h.owner.begin().await.unwrap();
        sqlx::query(sqlx::AssertSqlSafe(format!("SET LOCAL ROLE {role}")))
            .execute(tx.as_mut())
            .await
            .unwrap();
        sqlx::query(
            "SELECT set_config('app.current_org',$1,true), set_config('app.redact_actor',$2,true)",
        )
        .bind(h.org.to_string())
        .bind(Uuid::new_v4().to_string())
        .execute(tx.as_mut())
        .await
        .unwrap();
        if role != "console_rt" {
            sqlx::query("SELECT set_config('app.redact_request',$1,true)")
                .bind(id.to_string())
                .execute(tx.as_mut())
                .await
                .unwrap();
        }
        let refused = sqlx::query(sql).execute(tx.as_mut()).await.unwrap_err();
        assert_eq!(
            refused.as_database_error().unwrap().code().as_deref(),
            Some("42501"),
            "{role}: {sql}"
        );
        tx.rollback().await.unwrap();
    }
    let kept = sqlx::query("UPDATE platform_request_events SET redacted_at=now() WHERE org_id=$1 AND redacted_at IS NULL")
        .bind(h.org)
        .execute(&h.owner)
        .await
        .unwrap_err();
    assert_eq!(
        kept.as_database_error().unwrap().code().as_deref(),
        Some("23514")
    );
    let staff = format!("{customer}&request_id={id}");
    let proof =
        json!({"step_up": h.a.key.step_up(&h.owner).await, "reason_code": "ERASURE_REQUEST"});
    assert_eq!(
        h.send("DELETE", &staff, proof, &h.a.token).await.1["redacted"],
        1
    );
    let trail = audits(&h, "platform.request.redact").await;
    assert_eq!(trail.len(), 2, "{trail:?}");
    let reader: Uuid =
        sqlx::query_scalar("SELECT id FROM users WHERE org_id=$1 AND display_name='Tenant reader'")
            .bind(h.org)
            .fetch_one(&h.owner)
            .await
            .unwrap();
    assert_eq!(trail[0].1, Some(reader));
    assert_eq!(trail[1].1, Some(*h.a.id.as_uuid()));
    assert_eq!(trail[1].3["reason_code"], "ERASURE_REQUEST");
    assert!(
        trail
            .iter()
            .all(|(org, _, target, _)| *org == h.org && *target == id.to_string())
    );
    let unknown = format!("{MINE}?request_id={}", Uuid::new_v4());
    assert_eq!(
        h.send("DELETE", &unknown, Value::Null, &h.reader).await.0,
        StatusCode::NOT_FOUND
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn one_account_cannot_flood_the_vendor_with_new_requests(owner: PgPool) {
    let h = Support::new(owner).await;
    let mut last = Value::Null;
    for _ in 0..10 {
        let id = Uuid::new_v4();
        last = message(id, 0, "OPEN");
        assert_eq!(
            h.send("POST", MINE, last.clone(), &h.reader).await.0,
            StatusCode::OK
        );
    }
    let (code, refused) = h
        .send("POST", MINE, message(Uuid::new_v4(), 0, "OPEN"), &h.reader)
        .await;
    assert_eq!(code, StatusCode::TOO_MANY_REQUESTS, "{refused}");
    assert_eq!(refused["error"]["code"], "too_many_requests");
    // A retry of an accepted request, a reply and another account are not new floods.
    assert_eq!(
        h.send("POST", MINE, last.clone(), &h.reader).await.0,
        StatusCode::OK
    );
    let id: Uuid = serde_json::from_value(last["id"].clone()).unwrap();
    assert_eq!(
        h.send("POST", MINE, message(id, 1, "REPLY"), &h.reader)
            .await
            .0,
        StatusCode::OK
    );
    open(&h, &h.tenant).await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn staff_still_see_and_answer_a_suspended_customer(owner: PgPool) {
    let h = Support::new(owner).await;
    let id = open(&h, &h.reader).await;
    sqlx::query("UPDATE organizations SET status='SUSPENDED' WHERE id=$1")
        .bind(h.org)
        .execute(&h.owner)
        .await
        .unwrap();
    let waiting = h
        .send(
            "GET",
            "/api/platform/requests/waiting",
            Value::Null,
            &h.a.token,
        )
        .await
        .1;
    assert_eq!(
        waiting["items"][0]["request_id"],
        id.to_string(),
        "{waiting}"
    );
    let customer = format!("/api/platform/requests?org_id={}", h.org);
    let (code, history) = h
        .send(
            "GET",
            &format!("{customer}&request_id={id}"),
            Value::Null,
            &h.a.token,
        )
        .await;
    assert_eq!(code, StatusCode::OK, "{history}");
    assert_eq!(history["items"].as_array().unwrap().len(), 1);
    assert_eq!(
        h.send("POST", &customer, message(id, 1, "REPLY"), &h.a.token)
            .await
            .0,
        StatusCode::OK
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn removing_an_empty_tenant_removes_its_requests(owner: PgPool) {
    // A tenant whose first account asked for help before recording anything.
    let (org, asker, id) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    sqlx::query("INSERT INTO organizations (id, slug, name) VALUES ($1, $2, 'Empty trial')")
        .bind(org)
        .bind(format!("empty-{}", &org.simple().to_string()[..8]))
        .execute(&owner)
        .await
        .unwrap();
    sqlx::query("INSERT INTO users (id, org_id, display_name, roles, is_tenant_ops) VALUES ($1, $2, 'Trial admin', ARRAY['SUPER_ADMIN'], true)")
        .bind(asker)
        .bind(org)
        .execute(&owner)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO platform_request_events
         (org_id,id,request_id,revision,requester_id,actor_id,vendor,category,action,message)
         VALUES ($1,$2,$2,1,$3,$3,false,'SUPPORT','OPEN','How do I set up?')",
    )
    .bind(org)
    .bind(id)
    .bind(asker)
    .execute(&owner)
    .await
    .unwrap();
    sqlx::query("SELECT platform_request_waiting_sync($1, $2)")
        .bind(org)
        .bind(id)
        .execute(&owner)
        .await
        .unwrap();
    let facts: (bool, Option<String>) =
        sqlx::query_as("SELECT removable, removal_refusal FROM platform_tenant_facts($1)")
            .bind(org)
            .fetch_one(&owner)
            .await
            .unwrap();
    assert_eq!(facts, (true, None), "a request is not tenant data");
    let rt = console_platform_test_support::runtime_role_pool(&owner).await;
    let outcome: String = sqlx::query_scalar("SELECT platform_remove_organization($1)")
        .bind(org)
        .fetch_one(&rt)
        .await
        .unwrap();
    assert_eq!(outcome, "removed");
    for sql in [
        "SELECT count(*) FROM platform_request_events WHERE org_id=$1",
        "SELECT count(*) FROM platform_request_waiting WHERE customer_id=$1",
        "SELECT count(*) FROM organizations WHERE id=$1",
    ] {
        let left: i64 = sqlx::query_scalar(sql)
            .bind(org)
            .fetch_one(&owner)
            .await
            .unwrap();
        assert_eq!(left, 0, "{sql}");
    }
}
