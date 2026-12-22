// SPDX-License-Identifier: LicenseRef-Proprietary
//! The time a line put back takes: the whole of the current close, never the part a close held
//! while a wrong date was recorded.
use super::*;

/// Recalculates and commits: the lines taken out and the lines put back.
async fn recalculate(pool: &PgPool, run: Uuid) -> (Vec<Uuid>, Vec<Uuid>) {
    let mut tx = pool.begin().await.unwrap();
    let attendance = calculate_run_in_tx(&mut tx, run).await.unwrap().attendance;
    tx.commit().await.unwrap();
    (attendance.retracted, attendance.restored)
}

async fn line_id(pool: &PgPool, run: Uuid, employee: Uuid) -> Uuid {
    sqlx::query_scalar("SELECT id FROM payroll_draft_lines WHERE run_id = $1 AND employee_id = $2")
        .bind(run)
        .bind(employee)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn regular_minutes(pool: &PgPool, run: Uuid, employee: Uuid) -> Option<i64> {
    sqlx::query_scalar(
        "SELECT regular_minutes FROM payroll_draft_lines WHERE run_id = $1 AND employee_id = $2",
    )
    .bind(run)
    .bind(employee)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// Moved to another legal entity by mistake while the company-wide close kept all their days,
/// and back: the line returns with the close's full time, and the outcome names it.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_line_back_from_another_legal_entity_takes_the_whole_close(pool: PgPool) {
    let d = closed_again_without_one(&pool).await;
    closed_days(&pool, d.f.org, d.second, d.dropped, JUNE).await;
    let whole = regular_minutes(&pool, d.f.run, d.dropped).await;
    let own = line_id(&pool, d.f.run, d.dropped).await;
    let (le, _) = run_group(&pool, d.f.run).await;
    let site = workplace(&pool, d.f.org, le).await;
    let elsewhere = entity(&pool, d.f.org).await;
    let far = workplace(&pool, d.f.org, elsewhere).await;
    reassign(&pool, d.f.org, d.dropped, (elsewhere, far), LONG_AGO).await;
    assert_eq!(recalculate(&pool, d.f.run).await, (vec![own], vec![]));
    reassign(&pool, d.f.org, d.dropped, (le, site), LONG_AGO).await;
    assert_eq!(recalculate(&pool, d.f.run).await, (vec![], vec![own]));
    let (_, blockers, snapshots) = line(&pool, d.f.run, d.dropped).await;
    assert!(!not_closed(&blockers), "{blockers}");
    assert_eq!(snapshots, vec![d.second]);
    assert_eq!(regular_minutes(&pool, d.f.run, d.dropped).await, whole);
}

/// A June run paid on May's attendance, whose May was closed again up to a wrong last day: the
/// person leaves the run, and once the exit is reversed their line waits for a close that holds
/// the whole of May, then takes it. It is never calculated on the days before the wrong date.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_line_back_after_a_wrong_exit_date_never_keeps_the_part_closed(pool: PgPool) {
    let may = (date!(2026 - 05 - 01), date!(2026 - 05 - 31));
    let wrong = date!(2026 - 05 - 20);
    let (f, le, site) = single_group_run(&pool, "REGULAR").await;
    sqlx::query(
        "UPDATE payroll_draft_runs SET variable_period_start = $2, variable_period_end = $3 WHERE id = $1",
    )
    .bind(f.run)
    .bind(may.0)
    .bind(may.1)
    .execute(&pool)
    .await
    .unwrap();
    let person = member(&pool, &f, "member", (le, site)).await;
    let first = closed_month(&pool, f.org, may.0, may.1).await;
    closed_days(&pool, f.org, first, person, may).await;
    lock_period(&pool, f.org, JUNE).await;
    assert_eq!(close(&pool, &f).await, Ok(()));
    let whole = regular_minutes(&pool, f.run, person).await;
    let own = line_id(&pool, f.run, person).await;

    exit(&pool, person, Some(wrong), "EXITED").await;
    let second = closed_again(&pool, f.org, first).await;
    closed_days(&pool, f.org, second, person, (may.0, wrong)).await;
    assert_eq!(recalculate(&pool, f.run).await, (vec![own], vec![]));

    exit(&pool, person, None, "ACTIVE").await;
    assert_eq!(recalculate(&pool, f.run).await, (vec![], vec![own]));
    let (status, blockers, _) = line(&pool, f.run, person).await;
    assert_eq!(status, "BLOCKED_LEGAL_GATE");
    assert!(not_closed(&blockers), "{blockers}");

    let third = closed_again(&pool, f.org, second).await;
    closed_days(&pool, f.org, third, person, may).await;
    assert_eq!(recalculate(&pool, f.run).await, (vec![], vec![]));
    let (_, blockers, snapshots) = line(&pool, f.run, person).await;
    assert!(!not_closed(&blockers), "{blockers}");
    assert_eq!(snapshots, vec![third]);
    assert_eq!(regular_minutes(&pool, f.run, person).await, whole);
}

/// While the month a leaver's line read is open, the calculation refuses and takes nobody out,
/// even with no other line reading that month.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_open_month_keeps_the_leaver_on_the_run(pool: PgPool) {
    let d = closed_again_without_one(&pool).await;
    exit(&pool, d.dropped, Some(date!(2026 - 05 - 31)), "EXITED").await;
    sqlx::query("UPDATE attendance_close_snapshots SET superseded_at = now() WHERE id = $1")
        .bind(d.second)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM payroll_draft_lines WHERE run_id = $1 AND employee_id = $2")
        .bind(d.f.run)
        .bind(d.kept)
        .execute(&pool)
        .await
        .unwrap();
    let refused = calculate(&pool, d.f.run).await.unwrap_err();
    assert!(refused.contains("attendance_changed"), "{refused}");
    assert_ne!(line(&pool, d.f.run, d.dropped).await.0, "VOID");
}
