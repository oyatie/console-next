// SPDX-License-Identifier: LicenseRef-Proprietary
#![cfg(feature = "sales-internal")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use harness::{Caller, keys, router, token, user};
use http::StatusCode;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

#[path = "support/go_live.rs"]
mod go_live;
#[path = "emp_ui_routes/harness.rs"]
mod harness;

async fn served(caller: &Caller) -> bool {
    let (status, body) = caller.call("GET", "/api/v1/me/authz", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["capabilities"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v["feature"] == "served_sales_manage")
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn admitted_tenants_manage_listings_and_inquiries(pool: PgPool) {
    let org = Uuid::new_v4();
    go_live::live_org(
        &pool,
        org,
        format!("sales-{}", &org.simple().to_string()[..10]),
        "Sales",
    )
    .await;
    let keys = keys();
    let svc = router(&pool, &keys).await;
    let mut callers = vec![];
    for role in ["SUPER_ADMIN", "MEMBER"] {
        let id = user(&pool, org, role).await;
        callers.push(Caller {
            service: svc.clone(),
            token: Some(token(&pool, &keys, org, id, role).await),
        });
    }
    let [manager, member] = <[Caller; 2]>::try_from(callers).ok().unwrap();
    let listings = "/api/v1/sales/listings";
    let inquiries = "/api/v1/sales/inquiries";
    let enroll = "INSERT INTO tenant_module_enrollments(org_id,module_key,enabled,change_ref) VALUES($1,'sales',$2,$3)";
    assert!(!served(&manager).await);
    assert_eq!(
        manager.call("GET", listings, None).await.0,
        StatusCode::FORBIDDEN
    );
    sqlx::query(enroll)
        .bind(org)
        .bind(true)
        .bind("admit")
        .execute(&pool)
        .await
        .unwrap();
    assert!(served(&manager).await);
    assert!(!served(&member).await);
    assert_eq!(
        member.call("GET", inquiries, None).await.0,
        StatusCode::FORBIDDEN
    );
    let input = json!({"kind":"ELECTRIC","condition":"NEW","model_name":"Model 1","listing_type":"RENTAL","status":"DRAFT","sort_weight":0});
    let key = Some(Uuid::new_v4());
    let (status, created) = manager
        .send_key("POST", listings, Some(input.clone()), key)
        .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let (replayed, receipt) = manager
        .send_key("POST", listings, Some(input.clone()), key)
        .await;
    assert_eq!(replayed, StatusCode::CONFLICT, "{receipt}");
    assert_eq!(receipt["error"]["code"], "command_applied");
    let id = created["id"].as_str().unwrap();
    let route = format!("{listings}/{id}");
    assert_eq!(
        manager
            .call("PATCH", &route, Some(json!({"location":"Dock 2"})))
            .await
            .0,
        StatusCode::NO_CONTENT
    );
    let (status, board) = manager.call("GET", listings, None).await;
    assert_eq!(status, StatusCode::OK, "{board}");
    assert_eq!(board["total"], 1);
    assert_eq!(board["items"][0]["location"], "Dock 2");
    let (status, error) = manager
        .call(
            "PATCH",
            &route,
            Some(json!({"equipment_id": Uuid::new_v4()})),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{error}");

    let other = Uuid::new_v4();
    go_live::live_org(
        &pool,
        other,
        format!("sales-{}", &other.simple().to_string()[..10]),
        "Other",
    )
    .await;
    sqlx::query(enroll)
        .bind(other)
        .bind(true)
        .bind("admit")
        .execute(&pool)
        .await
        .unwrap();
    let other_user = user(&pool, other, "SUPER_ADMIN").await;
    let other_manager = Caller {
        service: svc,
        token: Some(token(&pool, &keys, other, other_user, "SUPER_ADMIN").await),
    };
    assert!(served(&other_manager).await);
    let (status, board) = other_manager.call("GET", listings, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(board["total"], 0);
    assert_eq!(
        other_manager.call("DELETE", &route, None).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        manager.call("DELETE", &route, None).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        manager.call("GET", listings, None).await.1["items"][0]["status"],
        "WITHDRAWN"
    );
    let lead:Uuid=sqlx::query_scalar("INSERT INTO customer_inquiries(id,org_id,name,phone,topic,status) VALUES(gen_random_uuid(),$1,'Lead','01011112222','RENTAL','NEW') RETURNING id").bind(org).fetch_one(&pool).await.unwrap();
    assert_eq!(
        other_manager
            .call(
                "PATCH",
                &format!("{inquiries}/{lead}"),
                Some(json!({"status":"CLOSED"}))
            )
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    let (status, body) = manager
        .call(
            "PATCH",
            &format!("{inquiries}/{lead}"),
            Some(json!({"status":"CONTACTED"})),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    let (_, page) = manager
        .call("GET", &format!("{inquiries}?status=CONTACTED"), None)
        .await;
    assert_eq!(page["items"][0]["id"], lead.to_string());
    let opt_out = "INSERT INTO tenant_setting_overrides(org_id,key,value,effective_from,set_by,reason_code) SELECT $1,'module.sales.enabled','false',clock_timestamp(),id,'operator_option' FROM users WHERE org_id=$1 LIMIT 1";
    sqlx::query(opt_out).bind(org).execute(&pool).await.unwrap();
    assert!(!served(&manager).await);
    assert_eq!(
        manager.send_key("POST", listings, Some(input), key).await.0,
        StatusCode::FORBIDDEN
    );
    sqlx::query(enroll)
        .bind(org)
        .bind(false)
        .bind("withdraw")
        .execute(&pool)
        .await
        .unwrap();
    assert!(!served(&manager).await);
    assert_eq!(
        manager.call("GET", inquiries, None).await.0,
        StatusCode::FORBIDDEN
    );
    #[cfg(not(feature = "sales"))]
    assert_eq!(
        manager
            .call("GET", "/api/v1/storefront/listings", None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
}
