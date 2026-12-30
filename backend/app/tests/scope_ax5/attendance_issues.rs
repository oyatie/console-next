// SPDX-License-Identifier: LicenseRef-Proprietary
//! An issue belongs to the workplace the person had on its day, named by whoever raises it or not.
use super::super::support::{Ctx, add_user, ctx};
use super::super::world::{World, opaque, world};
use http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;

async fn raise(by: &Ctx, person: &str, day: &str, branch: Option<&str>) -> (StatusCode, Value) {
    let body = json!({"kind": "LATE", "employee_id": person, "branch_id": branch,
        "work_date": day, "detail": "Came in late"});
    by.call("POST", "/api/v1/attendance/exceptions", Some(body))
        .await
}

/// Raises issues at `workplace` and only reads the staff records of `read`.
async fn editor(w: &mut World, workplace: &str, read: &str) -> Ctx {
    let view = json!({ "domain": "hr_basic", "levels": ["view"] });
    let edits = json!([view, { "domain": "attendance", "levels": ["view", "edit"] }]);
    let edits = w.role("Attendance of one workplace", edits).await;
    let reads = w
        .role("Staff records of one workplace", json!([view]))
        .await;
    let user = add_user(&w.pool, w.org, &[]).await;
    w.grant(user, &edits, "WORKPLACE", Some(workplace)).await;
    w.grant(user, &reads, "WORKPLACE", Some(read)).await;
    ctx(&w.pool, w.org, user, &[], None).await
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_issue_belongs_to_the_workplace_the_person_had_on_its_day(pool: PgPool) {
    let mut w = world(pool).await;
    let (plant_id, _, moved) = w.sibling().await;
    // At the head office until yesterday, at the sibling plant from today.
    let mut tx = w.pool.begin().await.unwrap();
    for sql in [
        "SET LOCAL session_replication_role = replica",
        "INSERT INTO employment_assignments (org_id, employee_id, legal_entity_id, workplace_id, valid_from, valid_to, cause, command_id, actor_id) \
         SELECT org_id, employee_id, legal_entity_id, $2::uuid, valid_from, entity_today(), 'SETUP_BIND', gen_random_uuid(), actor_id \
         FROM employment_assignments WHERE employee_id = $1::uuid AND superseded_at IS NULL",
        "UPDATE employment_assignments SET valid_from = entity_today() \
         WHERE employee_id = $1::uuid AND superseded_at IS NULL AND workplace_id <> $2::uuid",
        "UPDATE employees SET hire_on = '2026-01-02', hire_date = '2026-01-02' WHERE id = $1::uuid",
    ] {
        let mut query = sqlx::query(sql);
        if sql.contains("$1") {
            query = query.bind(&moved);
        }
        if sql.contains("$2") {
            query = query.bind(&w.wp_a);
        }
        query.execute(&mut *tx).await.unwrap();
    }
    let (today, yesterday, plant): (String, String, String) = sqlx::query_as(
        "SELECT entity_today()::text, (entity_today() - 1)::text, home_branch_id::text FROM employees WHERE id = $1::uuid",
    )
    .bind(&moved)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    for (person, day, branch) in [
        (&w.a1, &today, &w.branch_a),
        (&w.b1, &today, &w.branch_b),
        (&moved, &today, &plant),
        (&moved, &yesterday, &w.branch_a),
    ] {
        for named in [None, Some(branch.as_str())] {
            let (status, issue) = raise(&w.ops, person, day, named).await;
            assert_eq!(status, StatusCode::CREATED, "{day} {named:?}: {issue}");
            assert_eq!(issue["branch_id"], json!(branch), "{day} {named:?}");
        }
    }
    // Naming another workplace is still refused, the one they moved to included.
    for (person, day, other) in [(&w.a1, &today, &w.branch_b), (&moved, &yesterday, &plant)] {
        let (status, body) = raise(&w.ops, person, day, Some(other)).await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
    }

    let wp_a = w.wp_a.clone();
    let of_a = editor(&mut w, &wp_a, &plant_id).await;
    let mut unsaid = Vec::new();
    for (person, day, expected) in [
        (&w.a1, &today, StatusCode::CREATED),
        (&moved, &yesterday, StatusCode::CREATED),
        // Read there but not raised there, elsewhere altogether, or nowhere that day: told alike.
        (&moved, &today, StatusCode::NOT_FOUND),
        (&w.b1, &today, StatusCode::NOT_FOUND),
        (&w.a1, &"2001-01-01".to_owned(), StatusCode::NOT_FOUND),
        (&w.a2, &today, StatusCode::NOT_FOUND),
    ] {
        let (status, body) = raise(&of_a, person, day, None).await;
        assert_eq!(status, expected, "{day}: {body}");
        if status != StatusCode::CREATED {
            unsaid.push(opaque(body));
        }
    }
    assert!(unsaid.windows(2).all(|two| two[0] == two[1]), "{unsaid:?}");
}
