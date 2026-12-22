// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! The grade, job title and position kind a directory row and detail carry, each from its own
//! catalog entry.

mod support;

use serde_json::json;
use sqlx::PgPool;
use support::{employee, principal, query, tenant, user};
use uuid::Uuid;

async fn catalog_entry(pool: &PgPool, org: Uuid, kind: &str, label: &str, by: Uuid) -> Uuid {
    sqlx::query_scalar("INSERT INTO job_titles (org_id, kind, label, created_by) VALUES ($1, $2, $3, $4) RETURNING id")
        .bind(org)
        .bind(kind)
        .bind(label)
        .bind(by)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn classify(
    pool: &PgPool,
    employee: Uuid,
    grade: Option<Uuid>,
    title: Option<Uuid>,
    kind: Option<Uuid>,
    position: Option<&str>,
) {
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query("UPDATE employees SET grade_id = $2, job_title_id = $3, position_kind_id = $4, position = $5 WHERE id = $1")
        .bind(employee)
        .bind(grade)
        .bind(title)
        .bind(kind)
        .bind(position)
        .execute(tx.as_mut())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn list_rows_carry_grade_title_and_position_kind_each_from_its_own_entry(pool: PgPool) {
    let t = tenant(&pool).await;
    let hr_user = user(&pool, t.org, None).await;
    let by = *hr_user.as_uuid();
    let grade = catalog_entry(&pool, t.org, "GRADE", "Grade 3", by).await;
    let title = catalog_entry(&pool, t.org, "TITLE", "Manager", by).await;
    let lead = catalog_entry(&pool, t.org, "POSITION", "Team lead", by).await;
    let full = employee(&pool, t.org, "Kim", "C-1", "ACTIVE").await;
    let lead_only = employee(&pool, t.org, "Lee", "C-2", "ACTIVE").await;
    let typed = employee(&pool, t.org, "Park", "C-3", "ACTIVE").await;
    // The catalog title wins over a stale text twin.
    classify(
        &pool,
        full,
        Some(grade),
        Some(title),
        Some(lead),
        Some("Staff"),
    )
    .await;
    // A position kind and nothing else: no job title, not the position kind under it.
    classify(&pool, lead_only, None, None, Some(lead), None).await;
    // An imported or free-text-promoted title has only its text, beside a catalog position kind.
    classify(&pool, typed, None, None, Some(lead), Some(" Senior ")).await;

    let page =
        t.hr.list_employees(principal(t.org, hr_user), query(json!({})))
            .await
            .unwrap();
    let row = |id| page.items.iter().find(|e| e.id == id).unwrap();
    let labels = |id| {
        (
            row(id).grade_label.as_deref(),
            row(id).job_title_label.as_deref(),
            row(id).position_kind_label.as_deref(),
        )
    };
    assert_eq!(
        labels(full),
        (Some("Grade 3"), Some("Manager"), Some("Team lead"))
    );
    assert_eq!(labels(lead_only), (None, None, Some("Team lead")));
    assert_eq!(labels(typed), (None, Some("Senior"), Some("Team lead")));

    let detail =
        t.hr.employee_detail(principal(t.org, hr_user), lead_only)
            .await
            .unwrap();
    assert_eq!(detail.employee.job_title_label, None);
    assert_eq!(
        detail.employee.position_kind_label.as_deref(),
        Some("Team lead")
    );
}
