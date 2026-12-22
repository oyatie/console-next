// SPDX-License-Identifier: LicenseRef-Proprietary
//! A confirmed overtime review stands for the hours it was confirmed at: a new close that
//! changes them opens it again at the new hours, and nothing else does.
use super::*;
use console_payroll_adapter_postgres::lifecycle::resolve_exception_in_tx;

/// A new close of `previous`'s month whose first day holds `overtime` minutes.
async fn overtime_close(
    pool: &PgPool,
    f: &Fixture,
    employee: Uuid,
    previous: Uuid,
    overtime: i64,
) -> Uuid {
    let snapshot = closed_again(pool, f.org, previous).await;
    closed_days(pool, f.org, snapshot, employee, JUNE).await;
    overtime_on(pool, snapshot, overtime).await;
    snapshot
}

async fn overtime_on(pool: &PgPool, snapshot: Uuid, minutes: i64) {
    sqlx::query(
        "UPDATE attendance_close_snapshot_days SET overtime = $2 / 3 + CASE work_date WHEN $3 THEN $2 % 3 ELSE 0 END \
         WHERE snapshot_id = $1 AND work_date BETWEEN $3 AND $3 + 2",
    )
    .bind(snapshot)
    .bind(minutes)
    .bind(JUNE.0)
    .execute(pool)
    .await
    .unwrap();
}

/// Recalculates: the exceptions it raised, and the review's status, minutes and summary.
async fn review(pool: &PgPool, run: Uuid) -> (i64, String, Option<i64>, String) {
    let mut tx = pool.begin().await.unwrap();
    let raised = calculate_run_in_tx(&mut tx, run)
        .await
        .unwrap()
        .exceptions_created;
    tx.commit().await.unwrap();
    let (status, minutes, summary) = sqlx::query_as(
        "SELECT status, (detail->>'overtime_minutes')::bigint, summary_ko FROM payroll_run_exceptions \
         WHERE run_id = $1 AND kind = 'OVERTIME_ALLOWANCE'",
    )
    .bind(run)
    .fetch_one(pool)
    .await
    .unwrap();
    (raised, status, minutes, summary)
}

async fn confirm(pool: &PgPool, f: &Fixture) {
    let actor = user(pool, f.org).await;
    let id: Uuid = sqlx::query_scalar("SELECT id FROM payroll_run_exceptions WHERE run_id = $1")
        .bind(f.run)
        .fetch_one(pool)
        .await
        .unwrap();
    let mut tx = pool.begin().await.unwrap();
    resolve_exception_in_tx(&mut tx, f.run, id, actor, "CONFIRM", Some("Agreed"))
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_confirmed_overtime_review_opens_again_only_when_its_hours_change(pool: PgPool) {
    let (f, le, site) = single_group_run(&pool, "REGULAR").await;
    let person = member(&pool, &f, "member", (le, site)).await;
    let first = closed_month(&pool, f.org, JUNE.0, JUNE.1).await;
    closed_days(&pool, f.org, first, person, JUNE).await;
    overtime_on(&pool, first, 600).await;
    assert_eq!(close(&pool, &f).await, Ok(()));
    let (raised, status, minutes, summary) = review(&pool, f.run).await;
    assert_eq!((raised, status.as_str(), minutes), (1, "OPEN", Some(600)));
    assert!(summary.ends_with("(10.0 h)"), "{summary}");

    // Nothing changed, nor does a close taken again with the same hours change it.
    confirm(&pool, &f).await;
    let same = overtime_close(&pool, &f, person, first, 600).await;
    for _ in 0..2 {
        let (raised, status, ..) = review(&pool, f.run).await;
        assert_eq!((raised, status.as_str()), (0, "CONFIRMED"));
    }

    // From 10 to 30 hours, and then by two minutes, which the tenths of an hour do not show.
    let more = overtime_close(&pool, &f, person, same, 1800).await;
    let (raised, status, minutes, summary) = review(&pool, f.run).await;
    assert_eq!((raised, status.as_str(), minutes), (1, "OPEN", Some(1800)));
    assert!(summary.ends_with("(30.0 h)"), "{summary}");
    confirm(&pool, &f).await;
    let last = overtime_close(&pool, &f, person, more, 1802).await;
    let (raised, status, minutes, _) = review(&pool, f.run).await;
    assert_eq!((raised, status.as_str(), minutes), (1, "OPEN", Some(1802)));

    // Detail an older release wrote without these keys is filled in, and still confirmed; the
    // next change of hours is then seen.
    confirm(&pool, &f).await;
    sqlx::query("UPDATE payroll_run_exceptions SET detail = '{}' WHERE run_id = $1")
        .bind(f.run)
        .execute(&pool)
        .await
        .unwrap();
    let (raised, status, minutes, _) = review(&pool, f.run).await;
    assert_eq!(
        (raised, status.as_str(), minutes),
        (0, "CONFIRMED", Some(1802))
    );
    overtime_close(&pool, &f, person, last, 600).await;
    let (raised, status, minutes, _) = review(&pool, f.run).await;
    assert_eq!((raised, status.as_str(), minutes), (1, "OPEN", Some(600)));
}
