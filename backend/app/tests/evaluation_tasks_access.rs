// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used)]
#[path = "support/http.rs"]
mod http;

use ::http::StatusCode;
use sqlx::PgPool;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_review_list_answers_every_account_and_the_entry_waits_for_an_enrollment(pool: PgPool) {
    let (org, admin) = http::tenant(&pool, &["ADMIN"]).await;
    enroll(&pool, org).await;
    let member = http::add_user(&pool, org, &["MEMBER"]).await;
    let branchless = http::add_user(&pool, org, &["ADMIN"]).await;
    let branch: uuid::Uuid = sqlx::query_scalar("WITH r AS (INSERT INTO regions (org_id,name) VALUES ($1,'North') RETURNING id) INSERT INTO branches (org_id,region_id,name) SELECT $1,id,'Harbor' FROM r RETURNING id")
        .bind(org).fetch_one(&pool).await.unwrap();
    for user in [admin, member] {
        sqlx::query("INSERT INTO user_branches (user_id,branch_id,org_id) VALUES ($1,$2,$3)")
            .bind(user.as_uuid())
            .bind(branch)
            .bind(org)
            .execute(&pool)
            .await
            .unwrap();
    }
    // Personal reviews need no grant and no workplace: every account acting as itself
    // reads its list, empty until an enrollment names it, and the entry waits for one.
    for (user, role) in [(admin, "ADMIN"), (branchless, "ADMIN"), (member, "MEMBER")] {
        let ctx = http::ctx(&pool, org, user, &[role], None).await;
        assert!(
            !advertised(&ctx).await,
            "{role}: no enrollment names this account"
        );
        let (status, page) = ctx.call("GET", "/api/v1/evaluation/my-tasks", None).await;
        let expected = if cfg!(feature = "evaluation") {
            StatusCode::OK
        } else {
            StatusCode::NOT_FOUND
        };
        assert_eq!(status, expected, "{page}");
        if status == StatusCode::OK {
            assert_eq!(page["items"], serde_json::json!([]), "{page}");
        }
        // Every review door is the same door: past it, a subject the caller is not enrolled with does not exist.
        let nil = uuid::Uuid::nil();
        for (method, uri, body) in [
            ("GET", format!("/api/v1/evaluation/subjects/{nil}"), None),
            (
                "PUT",
                format!("/api/v1/evaluation/subjects/{nil}/goals"),
                Some(serde_json::json!({ "goals": [] })),
            ),
            (
                "PUT",
                format!("/api/v1/evaluation/subjects/{nil}/reviews/self"),
                Some(serde_json::json!({ "evidence_links": [] })),
            ),
            (
                "POST",
                format!("/api/v1/evaluation/subjects/{nil}/reviews/self/submit"),
                None,
            ),
        ] {
            let (status, refused) = ctx.call(method, &uri, body).await;
            assert_eq!(
                status,
                StatusCode::NOT_FOUND,
                "{role} {method} {uri}: {refused}"
            );
        }
    }
}

/// An invited account carries no preset role and no workplace membership. Linked
/// to an employee and named by an enrollment, it reviews with no grant, as does
/// the subject it reviews; an account no enrollment names finds nothing.
#[cfg(feature = "evaluation")]
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn invited_employees_review_by_enrollment_alone(pool: PgPool) {
    use serde_json::json;
    let (org, admin) = http::tenant(&pool, &["SUPER_ADMIN"]).await;
    enroll(&pool, org).await;
    let (manager, _) = invited_employee(&pool, org, 1).await;
    let (subject_user, employee) = invited_employee(&pool, org, 2).await;
    let (bystander, _) = invited_employee(&pool, org, 3).await;
    let admin = http::ctx(&pool, org, admin, &["SUPER_ADMIN"], None).await;
    let (status, cycle) = admin
        .call("POST", "/api/v1/evaluation/cycles", Some(json!({"name": "2026 regular review", "kind": "REGULAR", "period_label": "2026", "due_date": "2026-12-31"})))
        .await;
    assert_eq!(status, StatusCode::CREATED, "{cycle}");
    let (status, subject) = admin
        .call("POST", "/api/v1/evaluation/subjects", Some(json!({"cycle_id": cycle["id"], "employee_id": employee, "manager_user_id": manager})))
        .await;
    assert_eq!(status, StatusCode::CREATED, "{subject}");
    let path = format!(
        "/api/v1/evaluation/subjects/{}",
        subject["id"].as_str().unwrap()
    );
    let manager_id = manager;
    let manager = http::ctx(&pool, org, manager, &[], None).await;
    assert!(advertised(&manager).await, "a draft cycle is not closed");
    let goals = json!({"goals": [{"title": "Quality", "metric_kind": "KPI", "target_label": "Defects at most 0.5%", "weight_pct": 100}]});
    let (status, body) = manager
        .call("PUT", &format!("{path}/goals"), Some(goals))
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let open = format!(
        "/api/v1/evaluation/cycles/{}/open",
        cycle["id"].as_str().unwrap()
    );
    let (status, body) = admin.call("POST", &open, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let subject_user = http::ctx(&pool, org, subject_user, &[], None).await;
    for (ctx, kind) in [(&manager, "MANAGER"), (&subject_user, "SELF")] {
        assert!(advertised(ctx).await, "{kind}");
        let (status, tasks) = ctx.call("GET", "/api/v1/evaluation/my-tasks", None).await;
        assert_eq!(status, StatusCode::OK, "{kind}: {tasks}");
        assert_eq!(tasks["items"].as_array().unwrap().len(), 1, "{tasks}");
        assert_eq!(
            (
                &tasks["items"][0]["subject_id"],
                tasks["items"][0]["kind"].as_str()
            ),
            (&subject["id"], Some(kind))
        );
        let (status, body) = ctx.call("GET", &path, None).await;
        assert_eq!(status, StatusCode::OK, "{kind}: {body}");
        let review = format!("{path}/reviews/{}", kind.to_lowercase());
        let draft = json!({"grade": "B", "note": "Basis", "evidence_links": [{"object_kind": "KPI", "object_ref": "KPI-1", "label": "Quarter KPI"}]});
        let (status, body) = ctx.call("PUT", &review, Some(draft)).await;
        assert_eq!(status, StatusCode::OK, "{kind}: {body}");
        let (status, body) = ctx.call("POST", &format!("{review}/submit"), None).await;
        assert_eq!(status, StatusCode::OK, "{kind}: {body}");
    }

    let bystander = http::ctx(&pool, org, bystander, &[], None).await;
    assert!(!advertised(&bystander).await);
    let (status, tasks) = bystander
        .call("GET", "/api/v1/evaluation/my-tasks", None)
        .await;
    assert_eq!(
        (status, &tasks["items"]),
        (StatusCode::OK, &json!([])),
        "{tasks}"
    );
    for (method, uri) in [
        ("GET", path.clone()),
        ("POST", format!("{path}/reviews/self/submit")),
    ] {
        let (status, body) = bystander.call(method, &uri, None).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{method} {uri}: {body}");
    }

    // A manager without an employee link reviews nobody, so the entry leaves with the link.
    sqlx::query("UPDATE users SET employee_id = NULL WHERE id = $1")
        .bind(manager_id.as_uuid())
        .execute(&pool)
        .await
        .unwrap();
    assert!(!advertised(&manager).await, "an unlinked manager");
    assert!(advertised(&subject_user).await);
    // Once the cycle closes the entry leaves, and a direct visit still reads an empty list.
    sqlx::query("UPDATE evaluation_cycles SET stage = 'ARCHIVED' WHERE id = $1")
        .bind(uuid::Uuid::parse_str(cycle["id"].as_str().unwrap()).unwrap())
        .execute(&pool)
        .await
        .unwrap();
    assert!(!advertised(&subject_user).await, "a closed cycle");
    let (status, tasks) = subject_user
        .call("GET", "/api/v1/evaluation/my-tasks", None)
        .await;
    assert_eq!(
        (status, &tasks["items"]),
        (StatusCode::OK, &json!([])),
        "{tasks}"
    );
}

/// Whether `/me/authz` offers this account the review list's navigation entry.
async fn advertised(ctx: &http::Ctx) -> bool {
    let (status, projection) = ctx.call("GET", "/api/v1/me/authz", None).await;
    assert_eq!(status, StatusCode::OK, "{projection}");
    let capabilities = projection["capabilities"].as_array().unwrap();
    capabilities
        .iter()
        .any(|cap| cap["feature"] == "served_evaluation_tasks")
}

/// An account as an invite makes it: no role, no workplace membership, linked to its own employee.
#[cfg(feature = "evaluation")]
async fn invited_employee(
    pool: &PgPool,
    org: uuid::Uuid,
    row: i32,
) -> (console_kernel_core::UserId, uuid::Uuid) {
    let employee: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO employees (org_id, company, name, org_unit, source_filename, source_sheet, source_row, source_key) \
         VALUES ($1, 'SAE', $2, 'Quality', 'evaluation-test.xlsx', 'Sheet1', $3, $2) RETURNING id",
    )
    .bind(org)
    .bind(format!("Reviewer {row}"))
    .bind(row)
    .fetch_one(pool)
    .await
    .unwrap();
    let user = http::add_user(pool, org, &[]).await;
    sqlx::query("UPDATE users SET employee_id = $1 WHERE id = $2")
        .bind(employee)
        .bind(user.as_uuid())
        .execute(pool)
        .await
        .unwrap();
    (user, employee)
}

async fn enroll(pool: &PgPool, org: uuid::Uuid) {
    sqlx::query("INSERT INTO tenant_module_enrollments (org_id,module_key,enabled,change_ref) VALUES ($1,'evaluation',true,'test-enrollment')")
        .bind(org).execute(pool).await.unwrap();
}

#[cfg(feature = "evaluation")]
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn tenant_policy_precedes_reads_and_command_replay(pool: PgPool) {
    let (org, admin) = http::tenant(&pool, &["SUPER_ADMIN"]).await;
    let (other, _) = http::tenant(&pool, &["SUPER_ADMIN"]).await;
    let ctx = http::ctx(&pool, org, admin, &["SUPER_ADMIN"], None).await;
    let path = "/api/v1/evaluation/cycles";
    let input = serde_json::json!({"name":"Scoped cycle","kind":"REGULAR","period_label":"2026","due_date":"2026-12-31"});
    enroll(&pool, other).await;
    for method in ["GET", "POST"] {
        let (status, body) = ctx
            .call(method, path, (method == "POST").then(|| input.clone()))
            .await;
        assert_eq!(
            (status, body["error"]["code"].as_str()),
            (StatusCode::FORBIDDEN, Some("module_disabled")),
            "{body}"
        );
    }
    enroll(&pool, org).await;
    let (status, body) = ctx.call("POST", path, Some(input.clone())).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let key = ctx.key.get();
    let (status, body) = ctx.retry("POST", path, Some(input.clone())).await;
    assert_eq!(
        (status, body["error"]["code"].as_str()),
        (StatusCode::CONFLICT, Some("command_applied")),
        "{body}"
    );
    sqlx::query("INSERT INTO tenant_setting_overrides(org_id,key,value,effective_from,set_by,reason_code) VALUES ($1,'module.evaluation.enabled','false',clock_timestamp(),$2,'POLICY_REVIEW')")
        .bind(org).bind(admin.as_uuid()).execute(&pool).await.unwrap();
    let (status, body) = ctx.send("POST", path, Some(input), Some(key)).await;
    assert_eq!(
        (status, body["error"]["code"].as_str()),
        (StatusCode::FORBIDDEN, Some("module_disabled")),
        "{body}"
    );
    let (status, authz) = ctx.call("GET", "/api/v1/me/authz", None).await;
    assert_eq!(status, StatusCode::OK, "{authz}");
    assert!(authz["capabilities"].as_array().unwrap().iter().all(|cap| {
        !cap["feature"]
            .as_str()
            .unwrap()
            .starts_with("served_evaluation_")
    }));
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM evaluation_cycles WHERE org_id=$1")
        .bind(org)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 1);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn tenant_role_cannot_enroll_itself_or_read_another_tenants_enrollment(pool: PgPool) {
    let (org, _) = http::tenant(&pool, &["SUPER_ADMIN"]).await;
    let (other, _) = http::tenant(&pool, &["SUPER_ADMIN"]).await;
    enroll(&pool, other).await;
    let runtime = console_platform_test_support::runtime_role_pool(&pool).await;
    let mut tx = runtime.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_org',$1,true)")
        .bind(org.to_string())
        .execute(tx.as_mut())
        .await
        .unwrap();
    let rows: i64 = sqlx::query_scalar("SELECT count(revision) FROM tenant_module_enrollments")
        .fetch_one(tx.as_mut())
        .await
        .unwrap();
    assert_eq!(rows, 0);
    let error = sqlx::query("INSERT INTO tenant_module_enrollments(org_id,module_key,enabled,change_ref) VALUES ($1,'evaluation',true,'self-grant')")
        .bind(org).execute(tx.as_mut()).await.unwrap_err();
    assert_eq!(
        error.as_database_error().and_then(|e| e.code()).as_deref(),
        Some("42501")
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn changing_enrollment_emits_a_tenant_scoped_hint_and_allows_empty_tenant_removal(
    pool: PgPool,
) {
    let org: uuid::Uuid = sqlx::query_scalar("INSERT INTO organizations (slug,name) VALUES ('evaluation-retirement','Empty enrollment') RETURNING id")
        .fetch_one(&pool).await.unwrap();
    enroll(&pool, org).await;
    let rows: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT resource_type, resource_id FROM resource_changes
         WHERE org_id=$1 AND audit_event_id IN
         (SELECT id FROM audit_events WHERE org_id=$1 AND action='module.enrollment_change')",
    )
    .bind(org)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rows, vec![("tenant_settings".to_owned(), None)]);
    let outcome: String = sqlx::query_scalar("SELECT platform_remove_organization($1)")
        .bind(org)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(outcome, "removed");
}
