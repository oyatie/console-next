// SPDX-License-Identifier: LicenseRef-Proprietary
#![cfg(feature = "notices")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use harness::{Caller, keys, router, token, user};
use http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;
#[path = "support/go_live.rs"]
mod go_live;
#[path = "emp_ui_routes/harness.rs"]
mod harness;

#[path = "notice_lifecycle/support.rs"]
mod support;
use support::{call, enroll};

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn revisions_preserve_original_content_receipts_and_membership(pool: PgPool) {
    let org = Uuid::new_v4();
    let other = Uuid::new_v4();
    for id in [org, other] {
        go_live::live_org(
            &pool,
            id,
            format!("notice-{}", &id.simple().to_string()[..9]),
            "Board",
        )
        .await;
    }
    let keys = keys();
    let service = router(&pool, &keys).await;
    let mut callers = Vec::new();
    for (id, role) in [
        (org, "SUPER_ADMIN"),
        (org, "MEMBER"),
        (other, "SUPER_ADMIN"),
    ] {
        let uid = user(&pool, id, role).await;
        callers.push(Caller {
            service: service.clone(),
            token: Some(token(&pool, &keys, id, uid, role).await),
        });
    }
    let [manager, member, outsider] = callers.as_slice() else {
        unreachable!()
    };
    let list = "/api/v1/notices";
    let ok = StatusCode::OK;
    let denied = StatusCode::FORBIDDEN;
    let conflict = StatusCode::CONFLICT;
    for enabled in [false, true] {
        enroll(&pool, org, enabled).await;
        for (caller, manage) in [(manager, true), (member, false)] {
            let caps = call(caller, "GET", "/api/v1/me/authz", None, ok).await["capabilities"]
                .as_array()
                .unwrap()
                .clone();
            for (key, show) in [
                ("served_notices", enabled),
                ("served_notice_manage", enabled && manage),
            ] {
                assert_eq!(
                    caps.iter().any(|cap| cap["feature"] == key),
                    show,
                    "{key}: {caps:?}"
                );
            }
            call(caller, "GET", list, None, if enabled { ok } else { denied }).await;
        }
    }
    enroll(&pool, other, true).await;
    let draft = call(
        manager,
        "POST",
        list,
        Some(json!({"title":"Timetable","body":"Leaves at nine"})),
        StatusCode::CREATED,
    )
    .await;
    let uri = format!("{list}/{}", draft["id"].as_str().unwrap());
    let draft_stamp = draft["updated_at"].clone();
    let changed = call(
        manager,
        "PATCH",
        &uri,
        Some(json!({"body":"Leaves at nine.","expected_updated_at":draft_stamp})),
        ok,
    )
    .await;
    assert_ne!(changed["updated_at"], draft_stamp);
    call(
        manager,
        "PATCH",
        &uri,
        Some(json!({"title":"Stale change","expected_updated_at":draft_stamp})),
        conflict,
    )
    .await;
    let stale_date = draft_stamp.as_str().unwrap().replace('+', "%2B");
    call(
        manager,
        "POST",
        &format!("{uri}/publish?expected_updated_at={stale_date}"),
        None,
        conflict,
    )
    .await;
    // A notification storage failure rolls back status, code, receipts and publication audit.
    sqlx::query("ALTER TABLE notifications ADD CONSTRAINT test_notice_alert_rollback CHECK (body <> 'Timetable')").execute(&pool).await.unwrap();
    let (failed, _) = manager.call("POST", &format!("{uri}/publish"), None).await;
    assert!(failed.is_server_error() || failed.is_client_error());
    let retried = call(manager, "GET", &uri, None, ok).await;
    assert_eq!(retried["status"], "draft");
    assert_eq!(retried["progress"]["total"], 0);
    sqlx::query("ALTER TABLE notifications DROP CONSTRAINT test_notice_alert_rollback")
        .execute(&pool)
        .await
        .unwrap();
    let published = call(manager, "POST", &format!("{uri}/publish"), None, ok).await;
    call(
        member,
        "POST",
        &format!("{uri}/ack"),
        None,
        StatusCode::NO_CONTENT,
    )
    .await;
    let new_user = user(&pool, org, "MEMBER").await;
    let newcomer = Caller {
        service,
        token: Some(token(&pool, &keys, org, new_user, "MEMBER").await),
    };
    let correct = json!({"title":"Timetable","body":"Leaves at ten","reason":"Corrected departure","expected_updated_at":published["updated_at"]});
    call(
        member,
        "POST",
        &format!("{uri}/correct"),
        Some(correct.clone()),
        denied,
    )
    .await;
    call(
        outsider,
        "POST",
        &format!("{uri}/correct"),
        Some(correct.clone()),
        StatusCode::NOT_FOUND,
    )
    .await;
    let next = call(
        manager,
        "POST",
        &format!("{uri}/correct"),
        Some(correct.clone()),
        ok,
    )
    .await;
    assert_eq!(next["predecessor_id"], published["id"]);
    assert_ne!(next["code"], published["code"]);
    assert_eq!(next["progress"]["total"], published["progress"]["total"]);
    assert_eq!(next["progress"]["acknowledged"], 0);
    let current = format!("{list}/{}", next["id"].as_str().unwrap());
    call(
        manager,
        "POST",
        &format!("{uri}/correct"),
        Some(correct),
        conflict,
    )
    .await;
    let old = call(member, "GET", &uri, None, ok).await;
    assert_eq!(old["status"], "published");
    assert_eq!(old["lifecycle_status"], "superseded");
    assert_eq!(old["body"], "Leaves at nine.");
    assert_eq!(old["successor_id"], next["id"]);
    assert!(old["my_receipt"]["acknowledged_at"].is_string());
    assert!(old["progress"].is_null());
    call(member, "POST", &format!("{uri}/ack"), None, conflict).await;
    call(
        &newcomer,
        "POST",
        &format!("{current}/ack"),
        None,
        StatusCode::NOT_FOUND,
    )
    .await;
    call(
        member,
        "POST",
        &format!("{current}/ack"),
        None,
        StatusCode::NO_CONTENT,
    )
    .await;
    let withdraw = json!({"reason":"Service ended","expected_updated_at":next["updated_at"]});
    let terminal = call(
        manager,
        "POST",
        &format!("{current}/withdraw"),
        Some(withdraw),
        ok,
    )
    .await;
    assert_eq!(terminal["status"], "published");
    assert_eq!(terminal["lifecycle_status"], "withdrawn");
    assert_eq!(terminal["correction_reason"], "Corrected departure");
    assert_eq!(terminal["change_reason"], "Service ended");
    assert!(
        call(member, "GET", list, None, ok)
            .await
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        call(
            member,
            "GET",
            &format!("{list}?include_history=true&limit=1&offset=1"),
            None,
            ok
        )
        .await[0]["id"],
        old["id"]
    );
    let abandoned = call(
        manager,
        "POST",
        list,
        Some(json!({"title":"Draft","body":"Private draft"})),
        StatusCode::CREATED,
    )
    .await;
    let private = format!("{list}/{}", abandoned["id"].as_str().unwrap());
    let discard = json!({"reason":"Duplicate","expected_updated_at":abandoned["updated_at"]});
    assert_eq!(
        call(
            manager,
            "POST",
            &format!("{private}/discard"),
            Some(discard),
            ok
        )
        .await["lifecycle_status"],
        "discarded"
    );
    call(member, "GET", &private, None, StatusCode::NOT_FOUND).await;
    call(
        manager,
        "POST",
        &format!("{private}/publish"),
        None,
        conflict,
    )
    .await;
    assert_eq!(
        call(
            member,
            "GET",
            &format!("{list}?include_history=true"),
            None,
            ok
        )
        .await
        .as_array()
        .unwrap()
        .len(),
        2
    );
    assert_eq!(
        call(
            manager,
            "GET",
            &format!("{list}?include_history=true"),
            None,
            ok
        )
        .await
        .as_array()
        .unwrap()
        .len(),
        3
    );
    for message in [&published, &next] {
        let count:i64=sqlx::query_scalar("SELECT count(*) FROM notifications WHERE org_id=$1 AND link->>'kind'='notice' AND link->>'id'=$2")
            .bind(org).bind(message["id"].as_str().unwrap()).fetch_one(&pool).await.unwrap();
        assert_eq!(Some(count), message["progress"]["total"].as_i64());
    }
    for on in [false, true] {
        sqlx::query("INSERT INTO tenant_setting_overrides(org_id,key,value,effective_from,set_by,reason_code) VALUES ($1,'module.notices.enabled',$2::text::jsonb,clock_timestamp(),$3,'POLICY_REVIEW')")
            .bind(org).bind(on.to_string()).bind(uuid::Uuid::parse_str(published["author_user_id"].as_str().unwrap()).unwrap()).execute(&pool).await.unwrap();
        call(member, "GET", list, None, if on { ok } else { denied }).await;
    }
    enroll(&pool, org, false).await;
    call(member, "GET", &current, None, denied).await;
    call(manager, "GET", list, None, denied).await;
}
