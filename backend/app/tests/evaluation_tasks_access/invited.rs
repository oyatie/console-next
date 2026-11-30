// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

/// An invited account carries no preset role and no workplace membership. Linked
/// to an employee and named by an enrollment, it reviews with no grant, as does
/// the subject it reviews; an account no enrollment names finds nothing.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn invited_employees_review_by_enrollment_alone(pool: PgPool) {
    use serde_json::json;
    let (org, admin) = http::tenant(&pool, &["SUPER_ADMIN"]).await;
    enroll(&pool, org).await;
    let (manager, manager_employee) = invited_employee(&pool, org, 1).await;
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

    // A manager without an employee link reviews nobody, so the entry leaves with the link and returns with it.
    for link in [None, Some(manager_employee)] {
        sqlx::query("UPDATE users SET employee_id = $1 WHERE id = $2")
            .bind(link)
            .bind(manager_id.as_uuid())
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(advertised(&manager).await, link.is_some(), "link {link:?}");
        assert!(advertised(&subject_user).await);
    }
    // A later cycle that has closed takes nothing from the open one; once both are
    // closed (finalized or archived) the entry leaves, and a direct visit still reads an empty list.
    let (status, later) = admin
        .call("POST", "/api/v1/evaluation/cycles", Some(json!({"name": "2026 probation review", "kind": "PROBATION", "period_label": "2026", "due_date": "2026-12-31"})))
        .await;
    assert_eq!(status, StatusCode::CREATED, "{later}");
    let enrol =
        json!({"cycle_id": later["id"], "employee_id": employee, "manager_user_id": manager_id});
    let (status, body) = admin
        .call("POST", "/api/v1/evaluation/subjects", Some(enrol))
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let close = |cycle: &serde_json::Value, stage: &'static str| {
        let id = uuid::Uuid::parse_str(cycle["id"].as_str().unwrap()).unwrap();
        sqlx::query("UPDATE evaluation_cycles SET stage = $1 WHERE id = $2")
            .bind(stage)
            .bind(id)
            .execute(&pool)
    };
    close(&later, "ARCHIVED").await.unwrap();
    for ctx in [&manager, &subject_user] {
        assert!(advertised(ctx).await, "the open cycle still names them");
    }
    close(&cycle, "FINALIZED").await.unwrap();
    for ctx in [&manager, &subject_user] {
        assert!(!advertised(ctx).await, "every cycle naming them is closed");
    }
    let (status, tasks) = subject_user
        .call("GET", "/api/v1/evaluation/my-tasks", None)
        .await;
    assert_eq!(
        (status, &tasks["items"]),
        (StatusCode::OK, &json!([])),
        "{tasks}"
    );
}

/// An account as an invite makes it: no role, no workplace membership, linked to its own employee.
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
