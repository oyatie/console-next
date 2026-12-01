// SPDX-License-Identifier: LicenseRef-Proprietary
#![cfg(feature = "equipment-console")]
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
#[path = "settings_support/mod.rs"]
mod settings_support;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn ordinary_tenant_grants_admit_only_enrolled_equipment_actions(pool: PgPool) {
    let org = Uuid::new_v4();
    go_live::live_org(
        &pool,
        org,
        format!("eq-{}", &org.simple().to_string()[..10]),
        "Equipment",
    )
    .await;
    let keypair = keys();
    let service = router(&pool, &keypair).await;
    let owner = user(&pool, org, "SUPER_ADMIN").await;
    let actor = user(&pool, org, "MEMBER").await;
    let caller = Caller {
        service,
        token: Some(token(&pool, &keypair, org, actor, "MEMBER").await),
    };
    let list = "/api/v1/equipment/list";
    let units = "/api/v1/equipment-3r/units";
    for domain in ["equipment_register", "rental_observation"] {
        settings_support::seed_grant_with_line(
            &pool,
            org,
            owner,
            actor,
            ("TENANT", None),
            (domain, &["view"]),
        )
        .await;
    }
    for enabled in [false, true, false] {
        sqlx::query("INSERT INTO tenant_module_enrollments(org_id,module_key,enabled,change_ref) VALUES($1,'equipment',$2,$3)")
          .bind(org).bind(enabled).bind(Uuid::new_v4().to_string()).execute(&pool).await.unwrap();
        let (status, auth) = caller.call("GET", "/api/v1/me/authz", None).await;
        assert_eq!(status, StatusCode::OK, "{auth}");
        let caps = auth["capabilities"].as_array().unwrap();
        for name in ["served_equipment", "served_rentals", "served_rental_record"] {
            assert_eq!(
                caps.iter().any(|c| c["feature"] == name),
                enabled,
                "{name}: {auth}"
            );
        }
        assert!(
            !caps
                .iter()
                .any(|c| c["feature"] == "served_equipment_import")
        );
        for path in [list, units, "/api/v1/equipment?q=test"] {
            let (status, result) = caller.call("GET", path, None).await;
            assert_eq!(
                status,
                if enabled {
                    StatusCode::OK
                } else {
                    StatusCode::FORBIDDEN
                },
                "{path}: {result}"
            );
        }
        assert_eq!(caller.call("POST","/api/v1/equipment",Some(json!({
            "equipment_no":"CFO25-0290","customer_name":"Depot","site_name":"West","status":"spare","specification":"Counterbalance","ton_text":"2.5T"
        }))).await.0,StatusCode::FORBIDDEN);
        assert_eq!(
            caller.call("GET", "/api/v1/work-orders", None).await.0,
            if cfg!(feature = "workorder") {
                StatusCode::FORBIDDEN
            } else {
                StatusCode::NOT_FOUND
            }
        );
    }
}
