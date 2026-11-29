// SPDX-License-Identifier: LicenseRef-Proprietary
#![cfg(feature = "inspection")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use harness::{Caller, keys, router, token, user};
use http::StatusCode;
use sqlx::PgPool;
use uuid::Uuid;

#[path = "settings_support/mod.rs"]
mod settings_support;

#[path = "support/go_live.rs"]
mod go_live;
#[path = "emp_ui_routes/harness.rs"]
mod harness;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn equipment_and_mechanic_selection_follow_current_inspection_enrollment(pool: PgPool) {
    let org = Uuid::new_v4();
    go_live::live_org(
        &pool,
        org,
        format!("insp-{}", &org.simple().to_string()[..10]),
        "Inspections",
    )
    .await;
    let keys = keys();
    let service = router(&pool, &keys).await;
    let admin = user(&pool, org, "SUPER_ADMIN").await;
    let manager = Caller {
        service: service.clone(),
        token: Some(token(&pool, &keys, org, admin, "SUPER_ADMIN").await),
    };
    let id = user(&pool, org, "MEMBER").await;
    let ordinary = Caller {
        service,
        token: Some(token(&pool, &keys, org, id, "MEMBER").await),
    };
    let options = "/api/v1/inspections/schedule-options?kind=equipment";
    let schedules = "/api/v1/inspections/schedules?due_start=2026-11-01&due_end=2026-12-01";
    for enrolled in [false, true, false] {
        sqlx::query("INSERT INTO tenant_module_enrollments(org_id,module_key,enabled,change_ref) VALUES($1,'inspections',$2,$3)")
            .bind(org).bind(enrolled).bind(Uuid::new_v4().to_string()).execute(&pool).await.unwrap();
        for (caller, active) in [(&manager, enrolled), (&ordinary, false)] {
            let (status, body) = caller.call("GET", "/api/v1/me/authz", None).await;
            assert_eq!(status, StatusCode::OK, "{body}");
            assert_eq!(
                body["capabilities"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|c| c["feature"] == "served_inspection_schedules"),
                active
            );
            for path in [options, schedules] {
                let (status, body) = caller.call("GET", path, None).await;
                assert_eq!(
                    status,
                    if active {
                        StatusCode::OK
                    } else {
                        StatusCode::FORBIDDEN
                    },
                    "{body}"
                );
                if active {
                    assert!(body["items"].as_array().unwrap().is_empty());
                }
            }
        }
    }
    sqlx::query("INSERT INTO tenant_module_enrollments(org_id,module_key,enabled,change_ref) VALUES($1,'inspections',true,$2)")
        .bind(org).bind(Uuid::new_v4().to_string()).execute(&pool).await.unwrap();
    let rounds = "/api/v1/inspections/my-schedules?due_start=2026-11-01&due_end=2026-12-01";
    let grant = settings_support::seed_grant_with_line(
        &pool,
        org,
        admin,
        id,
        ("TENANT", None),
        ("inspection_rounds", &["edit"]),
    )
    .await;
    assert_eq!(ordinary.call("GET", rounds, None).await.0, StatusCode::OK);
    assert_eq!(
        ordinary.call("GET", options, None).await.0,
        StatusCode::FORBIDDEN
    );
    sqlx::query("UPDATE access_grants SET valid_to=now()-interval '1 second' WHERE id=$1")
        .bind(grant)
        .execute(&pool)
        .await
        .unwrap();
    settings_support::seed_grant_with_line(
        &pool,
        org,
        admin,
        id,
        ("TENANT", None),
        ("inspection_scheduling", &["edit"]),
    )
    .await;
    assert_eq!(
        ordinary.call("GET", rounds, None).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(ordinary.call("GET", options, None).await.0, StatusCode::OK);
}
