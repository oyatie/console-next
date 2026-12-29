// SPDX-License-Identifier: LicenseRef-Proprietary
use super::pay_group::{member, single_group_run};
use super::places::{preflight, user};
use sqlx::PgPool;
use uuid::Uuid;

/// Leave after a person's last day of work waits on nobody, so the close does not warn about it.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_close_does_not_wait_for_leave_after_the_last_day_of_work(pool: PgPool) {
    let (f, le, site) = single_group_run(&pool, "REGULAR").await;
    let actor = user(&pool, f.org).await;
    let employee = member(&pool, &f, "leaver", (le, site)).await;
    let branch: Uuid = sqlx::query_scalar(
        "WITH region AS (INSERT INTO regions (name, org_id) VALUES ('Region', $1) RETURNING id) \
         INSERT INTO branches (region_id, name, org_id) SELECT id, 'Branch', $1 FROM region RETURNING id",
    )
    .bind(f.org)
    .fetch_one(&pool)
    .await
    .unwrap();
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SET LOCAL ROLE console_leave_definer")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("SELECT set_config('app.current_org', $1::uuid::text, true)")
        .bind(f.org)
        .execute(&mut *tx)
        .await
        .unwrap();
    let leave: Uuid = sqlx::query_scalar(
        "INSERT INTO leave_requests (org_id, branch_id, requester_user_id, subject_employee_id, leave_type, days, start_date, end_date, status) \
         VALUES ($1, $2, $3, $4, 'annual', 2, '2026-06-18', '2026-06-19', 'pending') RETURNING id",
    )
    .bind(f.org)
    .bind(branch)
    .bind(actor)
    .bind(employee)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let warned = async || {
        let checks = preflight(&pool, &f).await.checks;
        let check = checks.into_iter().find(|c| c.key == "pending_leave");
        check.unwrap().blocking_refs
    };
    for (exit, waits) in [
        (None, vec![leave]),
        (Some("2026-06-18"), vec![leave]),
        (Some("2026-06-17"), vec![]),
    ] {
        sqlx::query("UPDATE employees SET employment_status = CASE WHEN $2::text IS NULL THEN 'ACTIVE' ELSE 'EXITED' END, exit_on = $2::text::date WHERE id = $1")
            .bind(employee)
            .bind(exit)
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(warned().await, waits, "{exit:?}");
    }
}
