// SPDX-License-Identifier: LicenseRef-Proprietary
#![cfg(feature = "workorder")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use console_kernel_core::UserId;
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

async fn member(pool: &PgPool, org: Uuid, id: UserId, branch: Uuid) {
    sqlx::query("INSERT INTO user_branches(org_id,user_id,branch_id) VALUES($1,$2,$3)")
        .bind(org)
        .bind(*id.as_uuid())
        .bind(branch)
        .execute(pool)
        .await
        .unwrap();
}
async fn seed_jobs(
    pool: &PgPool,
    org: Uuid,
    branch: Uuid,
    owner: UserId,
    workers: [UserId; 2],
) -> Vec<Uuid> {
    let asset:Uuid=sqlx::query_scalar("WITH customer AS (INSERT INTO registry_customers(branch_id,name,org_id) VALUES($2,'Depot',$1) RETURNING id), site AS (INSERT INTO registry_sites(branch_id,customer_id,name,org_id) SELECT $2,id,'East',$1 FROM customer RETURNING customer_id,id) INSERT INTO registry_equipment(branch_id,customer_id,site_id,equipment_no,management_no,manufacturer_code,kind_code,power_code,status,specification,ton_text,model,source_sheet,source_row,org_id) SELECT $2,customer_id,id,'XYZ12-0291','291','A','B','C',$3,'lift','2.5','X','source',1,$1 FROM site RETURNING id").bind(org).bind(branch).bind(console_registry_domain::EquipmentStatus::Rented.as_db_str()).fetch_one(pool).await.unwrap();
    let mut ids = Vec::new();
    for (i, worker) in workers.into_iter().enumerate() {
        let job:Uuid=sqlx::query_scalar("INSERT INTO work_orders(org_id,branch_id,requested_by,equipment_id,site_id,customer_id,request_no,status,symptom) SELECT $1,$2,$3,id,site_id,customer_id,$5,'ASSIGNED','Inspect' FROM registry_equipment WHERE id=$4 RETURNING id").bind(org).bind(branch).bind(*owner.as_uuid()).bind(asset).bind(format!("20261130-00{}",i+1)).fetch_one(pool).await.unwrap();
        sqlx::query("INSERT INTO work_order_assignments(org_id,work_order_id,mechanic_id,role,assigned_at) VALUES($1,$2,$3,'PRIMARY',now())").bind(org).bind(job).bind(*worker.as_uuid()).execute(pool).await.unwrap();
        ids.push(job);
    }
    ids
}
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn operator_sees_assigned_orders_and_own_plans_only_in_enrolled_module(pool: PgPool) {
    let org = Uuid::new_v4();
    go_live::live_org(
        &pool,
        org,
        format!("field-{}", &org.simple().to_string()[..10]),
        "Field",
    )
    .await;
    let branch:Uuid=sqlx::query_scalar("WITH region AS (INSERT INTO regions(org_id,name) VALUES($1,'East') RETURNING id) INSERT INTO branches(org_id,region_id,name) SELECT $1,id,'Dock' FROM region RETURNING id").bind(org).fetch_one(&pool).await.unwrap();
    let keys = keys();
    let svc = router(&pool, &keys).await;
    let owner = user(&pool, org, "SUPER_ADMIN").await;
    let worker = user(&pool, org, "MEMBER").await;
    let colleague = user(&pool, org, "MEMBER").await;
    for w in [owner, worker, colleague] {
        member(&pool, org, w, branch).await;
    }
    let jobs = seed_jobs(&pool, org, branch, owner, [worker, colleague]).await;
    for domain in ["order_work", "plan_request"] {
        settings_support::seed_grant_with_line(
            &pool,
            org,
            owner,
            worker,
            ("TENANT", None),
            (domain, &["edit"]),
        )
        .await;
    }
    let me = Caller {
        service: svc.clone(),
        token: Some(token(&pool, &keys, org, worker, "MEMBER").await),
    };
    let admin = Caller {
        service: svc,
        token: Some(token(&pool, &keys, org, owner, "SUPER_ADMIN").await),
    };
    for enabled in [false, true] {
        sqlx::query("INSERT INTO tenant_module_enrollments(org_id,module_key,enabled,change_ref) VALUES($1,'work_orders',$2,$3)").bind(org).bind(enabled).bind(Uuid::new_v4().to_string()).execute(&pool).await.unwrap();
        let (s, auth) = me.call("GET", "/api/v1/me/authz", None).await;
        assert_eq!(s, StatusCode::OK, "{auth}");
        for name in ["served_work_orders", "served_work_plans"] {
            assert_eq!(
                auth["capabilities"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|g| g["feature"] == name),
                enabled,
                "{auth}"
            );
        }
        let (s, list) = me.call("GET", "/api/v1/work-orders", None).await;
        assert_eq!(
            s,
            if enabled {
                StatusCode::OK
            } else {
                StatusCode::FORBIDDEN
            },
            "{list}"
        );
        if enabled {
            assert_eq!(list["total"], 1);
            assert_eq!(list["items"][0]["id"], jobs[0].to_string());
        }
    }
    for path in [
        format!("/api/v1/work-orders/{}", jobs[1]),
        format!("/api/v1/work-orders?around_work_order_id={}", jobs[1]),
        format!("/api/v1/work-orders/{}/related", jobs[1]),
        format!(
            "/api/v1/workflow-runs/for-object?object_type=work_order&object_id={}",
            jobs[1]
        ),
    ] {
        let (s, r) = me.call("GET", &path, None).await;
        assert_eq!(s, StatusCode::NOT_FOUND, "{path}: {r}");
    }
    for path in [
        format!("/api/v1/work-orders/{}/related", jobs[0]),
        format!(
            "/api/v1/workflow-runs/for-object?object_type=work_order&object_id={}",
            jobs[0]
        ),
    ] {
        let (s, r) = me.call("GET", &path, None).await;
        assert_eq!(s, StatusCode::OK, "{path}: {r}");
    }
    let opts = |kind: &str| format!("/api/v1/work-order-options?kind={kind}&branch_id={branch}");
    for (kind, expected) in [("mechanic", *worker.as_uuid()), ("plan_order", jobs[0])] {
        let (s, rows) = me.call("GET", &opts(kind), None).await;
        assert_eq!(s, StatusCode::OK, "{rows}");
        assert_eq!(rows.as_array().unwrap().len(), 1, "{rows}");
        assert_eq!(rows[0]["id"], expected.to_string());
    }
    let body = |mechanic: UserId, job: Uuid| json!({"branch_id":branch,"mechanic_id":mechanic,"plan_date":"2026-11-30","items":[{"work_order_id":job,"description":"Repair seal"}]});
    assert_eq!(
        me.call("POST", "/api/daily-work-plans", Some(body(worker, jobs[1])))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        me.call(
            "POST",
            "/api/daily-work-plans",
            Some(body(colleague, jobs[1]))
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    let (s, mine) = me
        .call("POST", "/api/daily-work-plans", Some(body(worker, jobs[0])))
        .await;
    assert_eq!(s, StatusCode::CREATED, "{mine}");
    assert_eq!(mine["mechanic_name"], "U");
    let (s, other) = admin
        .call(
            "POST",
            "/api/daily-work-plans",
            Some(body(colleague, jobs[1])),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{other}");
    let their = other["id"].as_str().unwrap();
    let (s, rows) = me
        .call("GET", "/api/daily-work-plans?limit=25&offset=0", None)
        .await;
    assert_eq!(s, StatusCode::OK, "{rows}");
    assert_eq!(rows["items"].as_array().unwrap().len(), 1);
    for (method, suffix) in [("GET", ""), ("POST", "/request-review")] {
        let (s, r) = me
            .call(
                method,
                &format!("/api/daily-work-plans/{their}{suffix}"),
                None,
            )
            .await;
        assert_eq!(s, StatusCode::NOT_FOUND, "{r}");
    }
    let path = format!("/api/daily-work-plans/{}", mine["id"].as_str().unwrap());
    let (s, r) = me
        .call("POST", &format!("{path}/request-review"), None)
        .await;
    assert_eq!(s, StatusCode::OK, "{r}");
    let (s, r) = admin
        .call(
            "POST",
            &format!("{path}/review"),
            Some(json!({"decision":"APPROVED","memo":"Confirmed availability"})),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{r}");
    let (s, r) = me.call("POST", &format!("{path}/confirm"), None).await;
    assert_eq!(s, StatusCode::OK, "{r}");
    assert_eq!(r["status"], "FINAL_CONFIRMED");
    let detail = format!("/api/v1/work-orders/{}", jobs[0]);
    let (_, before) = admin.call("GET", &detail, None).await;
    let revision = before["updated_at"].as_str().unwrap();
    let command = format!("/api/work-orders/{}/priority", jobs[0]);
    for (priority, expected) in [("P2", StatusCode::OK), ("P1", StatusCode::CONFLICT)] {
        use tower::ServiceExt;
        let req = http::Request::builder()
            .method("PATCH")
            .uri(&command)
            .header(
                "authorization",
                format!("Bearer {}", admin.token.as_deref().unwrap()),
            )
            .header("content-type", "application/json")
            .header("if-match", format!("\"{revision}\""))
            .body(axum::body::Body::from(
                json!({"priority":priority}).to_string(),
            ))
            .unwrap();
        let result = admin.service.clone().oneshot(req).await.unwrap();
        assert_eq!(result.status(), expected);
    }
    let (_, after) = admin.call("GET", &detail, None).await;
    assert_eq!(after["priority"], "P2");
    if !cfg!(feature = "dispatch") {
        assert_eq!(
            admin
                .call("GET", "/api/v1/console/dispatch/queue", None)
                .await
                .0,
            StatusCode::NOT_FOUND
        );
    }
}
