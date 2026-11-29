// SPDX-License-Identifier: LicenseRef-Proprietary
#![cfg(feature = "support-desk")]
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
#[path = "support_desk_admission/retention.rs"]
mod retention;
#[path = "support_desk_admission/revisions.rs"]
mod revisions;

async fn call(
    c: &Caller,
    method: &str,
    uri: &str,
    data: Option<Value>,
    expected: StatusCode,
) -> Value {
    let (status, body) = c.call(method, uri, data).await;
    assert_eq!(status, expected, "{method} {uri} {body}");
    body
}
async fn enroll(pool: &PgPool, org: Uuid, enabled: bool) {
    sqlx::query("INSERT INTO tenant_module_enrollments(org_id,module_key,enabled,change_ref) VALUES($1,'support_desk',$2,$3)")
        .bind(org).bind(enabled).bind(Uuid::new_v4().to_string()).execute(pool).await.unwrap();
}
async fn branch(pool: &PgPool, org: Uuid, name: &str) -> Uuid {
    let region: Uuid =
        sqlx::query_scalar("INSERT INTO regions(org_id,name) VALUES($1,$2) RETURNING id")
            .bind(org)
            .bind(name)
            .fetch_one(pool)
            .await
            .unwrap();
    sqlx::query_scalar("INSERT INTO branches(org_id,region_id,name) VALUES($1,$2,$3) RETURNING id")
        .bind(org)
        .bind(region)
        .bind(name)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn intake_stays_in_the_authenticated_tenant_and_staff_control_the_record(pool: PgPool) {
    let org = Uuid::new_v4();
    let other = Uuid::new_v4();
    for tenant in [org, other] {
        go_live::live_org(
            &pool,
            tenant,
            format!("desk-{}", &tenant.simple().to_string()[..8]),
            "Desk",
        )
        .await;
        enroll(&pool, tenant, true).await;
    }
    let local = branch(&pool, org, "Seoul service").await;
    let foreign = branch(&pool, other, "Busan service").await;
    let key = keys();
    let service = router(&pool, &key).await;
    let mut callers = Vec::new();
    let mut users = Vec::new();
    for (tenant, role) in [
        (org, "SUPER_ADMIN"),
        (org, "MEMBER"),
        (other, "SUPER_ADMIN"),
    ] {
        let uid = user(&pool, tenant, role).await;
        callers.push(Caller {
            service: service.clone(),
            token: Some(token(&pool, &key, tenant, uid, role).await),
        });
        users.push(uid);
    }
    let [manager, member, outsider] = callers.as_slice() else {
        unreachable!()
    };
    for uid in &users[..2] {
        sqlx::query("INSERT INTO user_branches(org_id,branch_id,user_id) VALUES($1,$2,$3)")
            .bind(org)
            .bind(local)
            .bind(uid.as_uuid())
            .execute(&pool)
            .await
            .unwrap();
    }
    let intake = "/api/v1/support/customer-intake";
    let list = "/api/v1/support/tickets";
    let ok = StatusCode::OK;
    let denied = StatusCode::FORBIDDEN;
    let body = json!({"title":"Door alarm","body":"Alarm repeats at opening","requester_name":"Site lead","requester_contact":"desk@example.test","category":"OPERATIONAL","priority":"HIGH"});
    let ack = call(
        member,
        "POST",
        intake,
        Some(body.clone()),
        StatusCode::ACCEPTED,
    )
    .await;
    assert_eq!(ack, json!({"status":"received"}));
    let mut injection = body.clone();
    injection["org_id"] = json!(other);
    call(
        member,
        "POST",
        intake,
        Some(injection),
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await;
    call(member, "GET", list, None, denied).await;
    let queue = format!("{list}?include_untriaged=true");
    let rows = call(manager, "GET", &queue, None, ok).await;
    assert_eq!(rows["total"], 1);
    let external = &rows["items"][0];
    assert_eq!(external["origin"], "CUSTOMER");
    assert_eq!(
        external["routing"],
        json!({"branch_id":null,"requester_user_id":null,"assignee_user_id":null})
    );
    let path = format!("{list}/{}", external["id"].as_str().unwrap());
    call(member, "GET", &path, None, StatusCode::NOT_FOUND).await;
    assert_eq!(call(outsider, "GET", &queue, None, ok).await["total"], 0);
    call(outsider, "GET", &path, None, StatusCode::NOT_FOUND).await;
    let details = call(manager, "GET", &path, None, ok).await;
    assert_eq!(details["requester_contact"], "desk@example.test");
    assert_eq!(details["body"], body["body"]);
    let option = "/api/v1/support/options?kind=branch&q=service";
    assert_eq!(
        call(manager, "GET", option, None, ok).await["items"],
        json!([{"id":local,"branch_id":local,"label":"Seoul service"}])
    );
    assert_eq!(
        call(outsider, "GET", option, None, ok).await["items"][0]["id"],
        json!(foreign)
    );
    call(member, "GET", option, None, denied).await;
    for (kind, suffix) in [
        ("assignee", String::new()),
        ("site", String::new()),
        ("work_order", format!("&site_id={}", Uuid::new_v4())),
    ] {
        let choices = call(
            manager,
            "GET",
            &format!("/api/v1/support/options?kind={kind}&branch_id={local}{suffix}"),
            None,
            ok,
        )
        .await;
        if kind == "assignee" {
            assert!(
                choices["items"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|row| row["id"] == json!(users[1]))
            );
        } else {
            assert!(choices["items"].as_array().unwrap().is_empty());
        }
    }
    if !cfg!(feature = "support") {
        call(
            manager,
            "GET",
            "/api/v1/field/sites",
            None,
            StatusCode::NOT_FOUND,
        )
        .await;
        call(
            member,
            "POST",
            "/api/v1/support/intake",
            Some(body.clone()),
            StatusCode::NOT_FOUND,
        )
        .await;
    }
    let assigned = call(
        manager,
        "POST",
        &format!("{path}/assign"),
        Some(json!({"branch_id":local,"assignee_user_id":users[1]})),
        ok,
    )
    .await;
    assert_eq!(assigned["routing"]["branch_id"], json!(local));
    let comment = json!({"body":"Hardware under warranty","is_internal_note":true});
    call(
        manager,
        "POST",
        &format!("{path}/comments"),
        Some(comment),
        StatusCode::CREATED,
    )
    .await;
    for next in ["IN_PROGRESS", "RESOLVED"] {
        let row = call(
            manager,
            "POST",
            &format!("{path}/transition"),
            Some(json!({"to_status":next})),
            ok,
        )
        .await;
        assert_eq!(row["status"], next);
    }
    let response = json!({"kind":"CUSTOMER_DECLINED","channel":"PHONE","accepted_by":"Site lead","note":"Still audible"});
    call(
        manager,
        "POST",
        &format!("{path}/acceptance"),
        Some(response),
        StatusCode::CREATED,
    )
    .await;
    let record = call(manager, "GET", &path, None, ok).await;
    assert_eq!(record["ticket"]["status"], "IN_PROGRESS");
    assert_eq!(record["acceptances"][0]["note"], "Still audible");
    assert_eq!(record["branch_name"], "Seoul service");
    assert!(
        record["comments"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["body"] == "Hardware under warranty" && c["is_internal_note"] == true)
    );
    let colleague = user(&pool, org, "SUPER_ADMIN").await;
    sqlx::query("INSERT INTO user_branches(org_id,branch_id,user_id) VALUES($1,$2,$3)")
        .bind(org)
        .bind(local)
        .bind(colleague.as_uuid())
        .execute(&pool)
        .await
        .unwrap();
    let coworker = Caller {
        service: service.clone(),
        token: Some(token(&pool, &key, org, colleague, "SUPER_ADMIN").await),
    };
    revisions::verify(&pool, manager, member, outsider, &coworker, &path).await;
    retention::verify(&pool, org, users[0], manager, member, outsider, &path).await;
    enroll(&pool, org, false).await;
    call(manager, "GET", &path, None, denied).await;
    call(member, "POST", intake, Some(body), denied).await;
}
