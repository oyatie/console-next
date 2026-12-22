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
