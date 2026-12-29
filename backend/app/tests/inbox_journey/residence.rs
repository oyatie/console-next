// SPDX-License-Identifier: LicenseRef-Proprietary
//! A stay about to end is a task for whoever manages the record, from 60 days before its last day.

use console_hr_domain::text::parse_yyyy_mm_dd;
use sqlx::PgPool;
use time::{Date, Duration};
use uuid::Uuid;

use super::{assert_denied_source, followup_person, http, inbox, items_of};

async fn stay(pool: &PgPool, org: Uuid, name: &str, status: Option<&str>, end: Date) -> Uuid {
    let employee = followup_person(pool, org, name).await;
    sqlx::query(
        "INSERT INTO employee_personal_facts (org_id, employee_id, nationality, residence_status, residence_end_date) \
         VALUES ($1, $2, 'VN', $3, $4)",
    )
    .bind(org)
    .bind(employee)
    .bind(status)
    .bind(end)
    .execute(pool)
    .await
    .unwrap();
    employee
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_stay_ending_within_sixty_days_is_a_task_until_a_later_day_is_recorded(pool: PgPool) {
    let (org, user) = http::tenant(&pool, &["SUPER_ADMIN"]).await;
    let ctx = http::ctx(&pool, org, user, &["SUPER_ADMIN"], None).await;
    let today = parse_yyyy_mm_dd(&http::today_kst()).unwrap();
    let near = stay(&pool, org, "near", Some("E-9"), today + Duration::days(60)).await;
    let past = stay(&pool, org, "past", Some("E-9"), today - Duration::days(1)).await;
    stay(&pool, org, "later", Some("E-9"), today + Duration::days(61)).await;
    // The date counts without a status too: end dates may be entered first.
    let bare = stay(&pool, org, "no-status", None, today).await;
    // Somebody who has left is nobody's task.
    let left = stay(&pool, org, "left", Some("E-9"), today).await;
    sqlx::query("UPDATE employees SET employment_status='EXITED',exit_date=(entity_today()-1)::text WHERE id=$1")
        .bind(left)
        .execute(&pool)
        .await
        .unwrap();
    // Another company's people stay theirs.
    let (other, other_user) = http::tenant(&pool, &["SUPER_ADMIN"]).await;
    let theirs = stay(&pool, other, "theirs", Some("E-9"), today).await;

    let page = inbox(&ctx).await;
    let rows = items_of(&page, "residence_ending");
    let ids: Vec<_> = rows.iter().map(|row| row["id"].clone()).collect();
    assert_eq!(
        ids,
        [
            format!("hr_residence:{past}"),
            format!("hr_residence:{bare}"),
            format!("hr_residence:{near}")
        ],
        "{page}"
    );
    assert_eq!(rows[2]["days_remaining"], 60);
    assert_eq!(rows[2]["links"][0]["id"], near.to_string());
    let foreign = http::ctx(&pool, other, other_user, &["SUPER_ADMIN"], None).await;
    let page = inbox(&foreign).await;
    let rows = items_of(&page, "residence_ending");
    assert_eq!(rows.len(), 1, "{page}");
    assert_eq!(rows[0]["id"], format!("hr_residence:{theirs}"));
    assert_denied_source(&pool, org, "residence_ending").await;

    sqlx::query("UPDATE employee_personal_facts SET residence_end_date = $1 WHERE org_id = $2")
        .bind(today + Duration::days(400))
        .bind(org)
        .execute(&pool)
        .await
        .unwrap();
    assert!(items_of(&inbox(&ctx).await, "residence_ending").is_empty());
}
