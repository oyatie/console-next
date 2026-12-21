// SPDX-License-Identifier: LicenseRef-Proprietary
#[path = "../../../test-support/org_change_scope.rs"]
mod local;
use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_department_reviewer_can_act_only_on_the_document_offered_in_their_inbox(pool: PgPool) {
    let (org, maker, _) = fixtures::setup(&pool).await;
    sqlx::query("UPDATE users SET display_name='Outside drafter' WHERE id=$1")
        .bind(maker.as_uuid())
        .execute(&pool)
        .await
        .unwrap();
    let actor = http::add_user(&pool, org, &["MEMBER"]).await;
    people::bind_user_to_distinct_person(&pool, actor).await;
    grants::grant_org_approve(&pool, actor).await;
    let (inside, _) = local::department(&pool, org, maker).await;
    let (outside, _) = local::department(&pool, org, maker).await;
    local::narrow(&pool, maker, actor, inside, false).await;
    let own = fixtures::document(&pool, org, maker, "OC-2026-0001").await;
    let mixed = fixtures::document(&pool, org, maker, "OC-2026-0002").await;
    for (id, parent) in [(own, inside), (mixed, outside)] {
        sqlx::query("UPDATE org_change_requests SET target_kind='ORG_UNIT',target_ref=$2,proposal=$3 WHERE id=$1")
            .bind(id).bind(inside.to_string())
            .bind(json!([{"op":"CREATE_ORG_UNIT","kind":"DEPARTMENT","parentId":parent,"name":"Projects"}]))
            .execute(&pool).await.unwrap();
    }
    let ctx = fixtures::ctx(&pool, org, actor, &["MEMBER"], None).await;
    let uri = format!("/api/v1/approvals/org_change:{own}");
    let hidden = format!("/api/v1/approvals/org_change:{mixed}");
    for path in [
        "/api/v1/approvals?box=pending",
        "/api/v1/me/action-inbox?filter=turn",
    ] {
        let (status, page) = ctx.call("GET", path, None).await;
        assert_eq!(status, StatusCode::OK, "{page}");
        assert!(!page.to_string().contains("Outside drafter"), "{page}");
        assert!(!page.to_string().contains(&maker.to_string()), "{page}");
        let ids: Vec<_> = page["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|item| item["id"].as_str())
            .filter(|id| id.starts_with("org_change:"))
            .collect();
        assert_eq!(ids, vec![format!("org_change:{own}")], "{page}");
    }
    let (status, doc) = ctx.call("GET", &uri, None).await;
    assert_eq!(status, StatusCode::OK, "{doc}");
    assert_eq!(doc["my_actions"]["kind"], "approve");
    assert_eq!(doc["requester"], json!({"id": Uuid::nil(),"name":""}));
    let admin = fixtures::ctx(&pool, org, maker, &["SUPER_ADMIN"], None).await;
    let (status, full) = admin.call("GET", &uri, None).await;
    assert_eq!(status, StatusCode::OK, "{full}");
    assert_eq!(full["requester"]["id"], maker.to_string());
    assert_eq!(full["fingerprint"], doc["fingerprint"]);
    assert_eq!(
        ctx.call("GET", &hidden, None).await.0,
        StatusCode::NOT_FOUND
    );
    let body = decision(&doc, "APPROVE", json!({}));
    let (status, refusal) = ctx
        .call("POST", &format!("{hidden}/decision"), Some(body.clone()))
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{refusal}");
    assert_eq!(first_step(&pool, mixed).await.0, "PENDING");
    let (status, receipt) = ctx
        .call("POST", &format!("{uri}/decision"), Some(body))
        .await;
    assert_eq!(status, StatusCode::OK, "{receipt}");
    assert_eq!(first_step(&pool, own).await.0, "APPROVED");
}

/// An error answer without the per-request fields every answer differs in.
fn opaque(mut body: Value) -> Value {
    if let Some(error) = body["error"].as_object_mut() {
        for field in ["trace_id", "support_ref", "support_ref_at", "operation_id"] {
            error.remove(field);
        }
    }
    body
}

async fn named(pool: &PgPool, user: console_kernel_core::UserId, name: &str) {
    sqlx::query("UPDATE users SET display_name=$2 WHERE id=$1")
        .bind(user.as_uuid())
        .bind(name)
        .execute(pool)
        .await
        .unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_department_reviewer_never_learns_outside_participants_from_any_door(pool: PgPool) {
    let (org, maker, _) = fixtures::setup(&pool).await;
    named(&pool, maker, "Outside drafter").await;
    let actor = http::add_user(&pool, org, &["MEMBER"]).await;
    people::bind_user_to_distinct_person(&pool, actor).await;
    grants::grant_org_approve(&pool, actor).await;
    named(&pool, actor, "Local reviewer").await;
    let (inside, _) = local::department(&pool, org, maker).await;
    let (outside, _) = local::department(&pool, org, maker).await;
    local::narrow(&pool, maker, actor, inside, false).await;
    let own = fixtures::document(&pool, org, maker, "OC-2026-0011").await;
    let foreign = fixtures::document(&pool, org, maker, "OC-2026-0012").await;
    for (id, unit) in [(own, inside), (foreign, outside)] {
        sqlx::query(
            "UPDATE org_change_requests SET target_kind='ORG_UNIT',target_ref=$2 WHERE id=$1",
        )
        .bind(id)
        .bind(unit.to_string())
        .execute(&pool)
        .await
        .unwrap();
    }
    let item = format!("org_change:{own}");
    for (who, action) in [(maker, "org_change.submit"), (actor, "org_change.update")] {
        sqlx::query(
            "INSERT INTO audit_events (id,actor,action,target_type,target_id,before_snap,after_snap,trace_id,span_id,occurred_at,org_id) \
             VALUES (gen_random_uuid(),$1,$2,'org_change_request',$3,'{}','{}','0123456789abcdef0123456789abcdef','0123456789abcdef',now(),$4)",
        )
        .bind(who.as_uuid()).bind(action).bind(own.to_string()).bind(org)
        .execute(&pool).await.unwrap();
    }
    sqlx::query("INSERT INTO action_inbox_comments (id,org_id,item_id,author_id,body) VALUES (gen_random_uuid(),$1,$2,$3,'Please check the headcount')")
        .bind(org).bind(&item).bind(maker.as_uuid()).execute(&pool).await.unwrap();
    let ctx = fixtures::released(
        &pool,
        org,
        actor,
        &["MEMBER"],
        None,
        "approvals,inbox-comments",
    )
    .await;
    let (status, posted) = ctx
        .call(
            "POST",
            &format!("/api/v1/me/action-inbox/items/{item}/comments"),
            Some(json!({ "body": "Checked" })),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{posted}");

    let (status, activity) = ctx
        .call(
            "GET",
            &format!("/api/v1/me/action-inbox/items/{item}/activity"),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{activity}");
    assert_eq!(activity["items"].as_array().unwrap().len(), 2, "{activity}");
    let actors: Vec<_> = activity["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["actor_name"].clone())
        .collect();
    assert!(actors.contains(&json!("Local reviewer")), "{activity}");
    assert!(
        !activity.to_string().contains("Outside drafter"),
        "{activity}"
    );

    let (status, comments) = ctx
        .call(
            "GET",
            &format!("/api/v1/me/action-inbox/items/{item}/comments"),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{comments}");
    let rows = comments["items"].as_array().unwrap();
    assert_eq!(rows.len(), 2, "{comments}");
    assert!(
        !comments.to_string().contains("Outside drafter"),
        "{comments}"
    );
    assert!(
        !comments.to_string().contains(&maker.to_string()),
        "{comments}"
    );
    let mine = rows.iter().find(|row| row["body"] == "Checked").unwrap();
    assert_eq!(mine["author_id"], actor.to_string());
    assert_eq!(mine["author_name"], "Local reviewer");

    // The tenant-wide drafter still sees every participant.
    let admin = fixtures::ctx(&pool, org, maker, &["SUPER_ADMIN"], None).await;
    let (status, full) = admin
        .call(
            "GET",
            &format!("/api/v1/me/action-inbox/items/{item}/comments"),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{full}");
    assert!(full.to_string().contains("Outside drafter"), "{full}");
    // So does a built-in role alone, which reads every request without a grant: here the
    // drafter of a request the local reviewer commented on.
    let exec = http::add_user(&pool, org, &["EXECUTIVE"]).await;
    people::bind_user_to_distinct_person(&pool, exec).await;
    let theirs = fixtures::document(&pool, org, exec, "OC-2026-0013").await;
    sqlx::query("UPDATE org_change_requests SET target_kind='ORG_UNIT',target_ref=$2 WHERE id=$1")
        .bind(theirs)
        .bind(inside.to_string())
        .execute(&pool)
        .await
        .unwrap();
    let thread = format!("org_change:{theirs}");
    sqlx::query(
        "INSERT INTO audit_events (id,actor,action,target_type,target_id,before_snap,after_snap,trace_id,span_id,occurred_at,org_id) \
         VALUES (gen_random_uuid(),$1,'org_change.update','org_change_request',$2,'{}','{}','0123456789abcdef0123456789abcdef','0123456789abcdef',now(),$3)",
    )
    .bind(actor.as_uuid()).bind(theirs.to_string()).bind(org)
    .execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO action_inbox_comments (id,org_id,item_id,author_id,body) VALUES (gen_random_uuid(),$1,$2,$3,'Looks right')")
        .bind(org).bind(&thread).bind(actor.as_uuid()).execute(&pool).await.unwrap();
    let executive = fixtures::released(
        &pool,
        org,
        exec,
        &["EXECUTIVE"],
        None,
        "approvals,inbox-comments",
    )
    .await;
    for door in ["comments", "activity"] {
        let (status, full) = executive
            .call(
                "GET",
                &format!("/api/v1/me/action-inbox/items/{thread}/{door}"),
                None,
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{door}: {full}");
        assert!(
            full.to_string().contains("Local reviewer"),
            "{door}: {full}"
        );
    }

    // Deciding a request outside the grant answers exactly as an unknown id does.
    let step: Uuid = sqlx::query_scalar(
        "SELECT id FROM org_change_approval_steps WHERE request_id=$1 AND step_order=1",
    )
    .bind(foreign)
    .fetch_one(&pool)
    .await
    .unwrap();
    let body = json!({ "decision": "APPROVED" });
    let (status, refused) = ctx
        .call(
            "POST",
            &format!("/api/v1/org-changes/{foreign}/approval-steps/{step}/decision"),
            Some(body.clone()),
        )
        .await;
    let (random_status, random) = ctx
        .call(
            "POST",
            &format!(
                "/api/v1/org-changes/{}/approval-steps/{}/decision",
                Uuid::new_v4(),
                Uuid::new_v4()
            ),
            Some(body),
        )
        .await;
    assert_eq!(random_status, StatusCode::NOT_FOUND, "{random}");
    assert_eq!((status, opaque(refused)), (random_status, opaque(random)));
    assert_eq!(first_step(&pool, foreign).await.0, "PENDING");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn concealment_keeps_the_viewers_own_delegator_steps_and_requests(pool: PgPool) {
    let (org, maker, _) = fixtures::setup(&pool).await;
    named(&pool, maker, "Outside drafter").await;
    let head = http::add_user(&pool, org, &["MEMBER"]).await;
    let cover = http::add_user(&pool, org, &["MEMBER"]).await;
    for (user, name) in [(head, "Local head"), (cover, "Leave cover")] {
        people::bind_user_to_distinct_person(&pool, user).await;
        named(&pool, user, name).await;
    }
    grants::grant_org_approve(&pool, head).await;
    let (inside, _) = local::department(&pool, org, maker).await;
    local::narrow(&pool, maker, head, inside, false).await;
    fixtures::delegate(&pool, org, *head.as_uuid(), *cover.as_uuid()).await;
    let theirs = fixtures::document(&pool, org, maker, "OC-2026-0021").await;
    let mine = fixtures::document(&pool, org, head, "OC-2026-0022").await;
    for id in [theirs, mine] {
        sqlx::query(
            "UPDATE org_change_requests SET target_kind='ORG_UNIT',target_ref=$2 WHERE id=$1",
        )
        .bind(id)
        .bind(inside.to_string())
        .execute(&pool)
        .await
        .unwrap();
    }
    let ctx = fixtures::released(&pool, org, cover, &["MEMBER"], None, RETURNS).await;
    let uri = format!("/api/v1/approvals/org_change:{theirs}");
    let (status, doc) = ctx.call("GET", &uri, None).await;
    assert_eq!(status, StatusCode::OK, "{doc}");
    assert_eq!(
        doc["requester"],
        json!({"id": Uuid::nil(), "name": ""}),
        "{doc}"
    );
    assert_eq!(doc["delegated_from"]["id"], head.to_string(), "{doc}");
    assert_eq!(doc["delegated_from"]["name"], "Local head", "{doc}");
    let (status, receipt) = ctx
        .call(
            "POST",
            &format!("{uri}/decision"),
            Some(decision(&doc, "APPROVE", json!({}))),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{receipt}");
    let (status, doc) = ctx.call("GET", &uri, None).await;
    assert_eq!(status, StatusCode::OK, "{doc}");
    let decided = &doc["route"][0];
    assert_eq!(decided["assignee"], "Leave cover", "{doc}");
    assert_eq!(
        decided["acted_as_delegate_for"]["id"],
        head.to_string(),
        "{doc}"
    );
    assert!(!doc.to_string().contains("Outside drafter"), "{doc}");

    let own = fixtures::ctx(&pool, org, head, &["MEMBER"], None).await;
    let (status, doc) = own
        .call("GET", &format!("/api/v1/approvals/org_change:{mine}"), None)
        .await;
    assert_eq!(status, StatusCode::OK, "{doc}");
    assert_eq!(doc["requester"]["id"], head.to_string(), "{doc}");
    assert_eq!(doc["requester"]["name"], "Local head", "{doc}");
}
