// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a run does with closed attendance after it reads it: overtime the close holds opens
//! the overtime review and reaches the wage ledger; a month closed again is taken on the next
//! calculation and refused before then; a read of the close judges on the snapshots the
//! close would take and retire; and a close that only workplaces made is locked for the pay
//! group.
use super::{closed_days, closed_month};
use crate::pay_group::{JUNE, member, single_group_run};
use crate::places::*;
use console_payroll_adapter_postgres::lifecycle::close::PendingSnapshots;
use console_payroll_adapter_postgres::lifecycle::{
    calculate_run_in_tx, close_preflight_pending_in_tx,
};
use sqlx::PgPool;
use time::macros::date;
use uuid::Uuid;

async fn status(pool: &PgPool, run: Uuid, to: &str) {
    sqlx::query("UPDATE payroll_draft_runs SET status = $2 WHERE id = $1")
        .bind(run)
        .bind(to)
        .execute(pool)
        .await
        .unwrap();
}

/// The calculation as the runtime role runs it, committed when it succeeds.
async fn calculate_as_runtime(
    pool: &PgPool,
    org: Uuid,
    run: Uuid,
) -> Result<(), console_payroll_adapter_postgres::lifecycle::LifecycleError> {
    let rt = console_platform_test_support::runtime_role_pool(pool).await;
    let mut tx = rt.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_org', $1, true)")
        .bind(org.to_string())
        .execute(tx.as_mut())
        .await
        .unwrap();
    calculate_run_in_tx(&mut tx, run).await?;
    tx.commit().await.unwrap();
    Ok(())
}

async fn overtime_minutes(pool: &PgPool, run: Uuid, employee: Uuid) -> Option<i64> {
    sqlx::query_scalar(
        "SELECT overtime_minutes FROM payroll_draft_lines WHERE run_id = $1 AND employee_id = $2",
    )
    .bind(run)
    .bind(employee)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn closed_overtime_opens_the_overtime_review_and_reaches_the_wage_ledger(pool: PgPool) {
    let (f, le, site) = single_group_run(&pool, "REGULAR").await;
    let person = member(&pool, &f, "emp-1", (le, site)).await;
    let snapshot = closed_month(&pool, f.org, JUNE.0, JUNE.1).await;
    closed_days(&pool, f.org, snapshot, person, JUNE).await;
    // A week past 40 hours: the weekly limit made a day's 8 hours overtime.
    sqlx::query("UPDATE attendance_close_snapshot_days SET plain = 0, overtime = 480 WHERE employee_id = $1 AND work_date = $2")
        .bind(person).bind(date!(2026 - 06 - 05)).execute(&pool).await.unwrap();
    assert_eq!(close(&pool, &f).await, Ok(()));
    let mut tx = pool.begin().await.unwrap();
    calculate_run_in_tx(&mut tx, f.run).await.unwrap();
    tx.commit().await.unwrap();
    let detail: serde_json::Value = sqlx::query_scalar(
        "SELECT detail FROM payroll_run_exceptions WHERE run_id = $1 AND kind = 'OVERTIME_ALLOWANCE'",
    )
    .bind(f.run)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        detail["overtime_minutes"],
        serde_json::json!(480),
        "{detail}"
    );
    status(&pool, f.run, "APPROVED").await;
    let mut tx = pool.begin().await.unwrap();
    let ledger = console_payroll_adapter_postgres::exports::wage_ledger::load_wage_ledger_in_tx(
        &mut tx, f.run,
    )
    .await
    .unwrap();
    let row = ledger
        .rows
        .iter()
        .find(|r| r.employee_id == Some(person))
        .unwrap();
    assert_eq!(row.overtime_minutes, Some(480));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_month_closed_again_is_taken_on_the_next_calculation_and_refused_while_open(
    pool: PgPool,
) {
    let (f, le, site) = single_group_run(&pool, "REGULAR").await;
    let person = member(&pool, &f, "emp-1", (le, site)).await;
    let first = closed_month(&pool, f.org, JUNE.0, JUNE.1).await;
    closed_days(&pool, f.org, first, person, JUNE).await;
    assert_eq!(close(&pool, &f).await, Ok(()));
    assert_eq!(overtime_minutes(&pool, f.run, person).await, Some(0));
    // The month is reopened: the snapshot the line read is retired, and nothing replaces it.
    sqlx::query("UPDATE attendance_close_snapshots SET superseded_at = now() WHERE id = $1")
        .bind(first)
        .execute(&pool)
        .await
        .unwrap();
    let refused = calculate_as_runtime(&pool, f.org, f.run).await;
    assert!(
        format!("{refused:?}").contains("attendance_changed"),
        "{refused:?}"
    );
    // Closed again, with an hour of overtime decided meanwhile: the calculation takes it.
    let close_id: Uuid =
        sqlx::query_scalar("SELECT close_id FROM attendance_close_snapshots WHERE id = $1")
            .bind(first)
            .fetch_one(&pool)
            .await
            .unwrap();
    let actor = user(&pool, f.org).await;
    let second: Uuid = sqlx::query_scalar(
        "INSERT INTO attendance_close_snapshots (org_id,close_id,month,generation,rule_version,backfill,taken_by) \
         VALUES ($1,$2,$3,2,'ATTENDANCE_RECOGNITION_V2',false,$4) RETURNING id",
    )
    .bind(f.org).bind(close_id).bind(JUNE.0).bind(actor)
    .fetch_one(&pool).await.unwrap();
    closed_days(&pool, f.org, second, person, JUNE).await;
    sqlx::query("UPDATE attendance_close_snapshot_days SET overtime = 60 WHERE snapshot_id = $1 AND work_date = $2")
        .bind(second).bind(date!(2026 - 06 - 03)).execute(&pool).await.unwrap();
    calculate_as_runtime(&pool, f.org, f.run).await.unwrap();
    assert_eq!(overtime_minutes(&pool, f.run, person).await, Some(60));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_close_that_only_workplaces_made_is_locked_for_the_pay_group(pool: PgPool) {
    let (f, le, site) = single_group_run(&pool, "REGULAR").await;
    let person = member(&pool, &f, "emp-1", (le, site)).await;
    let actor = user(&pool, f.org).await;
    let region: Uuid =
        sqlx::query_scalar("INSERT INTO regions (name, org_id) VALUES ('Region', $1) RETURNING id")
            .bind(f.org)
            .fetch_one(&pool)
            .await
            .unwrap();
    let branch: Uuid = sqlx::query_scalar(
        "INSERT INTO branches (region_id, name, org_id) VALUES ($1, 'Branch', $2) RETURNING id",
    )
    .bind(region)
    .bind(f.org)
    .fetch_one(&pool)
    .await
    .unwrap();
    let close_id: Uuid = sqlx::query_scalar(
        "INSERT INTO attendance_month_closes (org_id,month,branch_id,checks,attested_by) \
         VALUES ($1,$2,$3,'{}'::jsonb,$4) RETURNING id",
    )
    .bind(f.org)
    .bind(JUNE.0)
    .bind(branch)
    .bind(actor)
    .fetch_one(&pool)
    .await
    .unwrap();
    let snapshot: Uuid = sqlx::query_scalar(
        "INSERT INTO attendance_close_snapshots (org_id,close_id,month,generation,rule_version,backfill,taken_by) \
         VALUES ($1,$2,$3,1,'ATTENDANCE_RECOGNITION_V2',false,$4) RETURNING id",
    )
    .bind(f.org).bind(close_id).bind(JUNE.0).bind(actor)
    .fetch_one(&pool).await.unwrap();
    closed_days(&pool, f.org, snapshot, person, JUNE).await;
    materialise_for(&pool, &f, JUNE).await;

    // A read names the lock the close makes; it makes none.
    let verdict = preflight(&pool, &f).await;
    let lock = verdict
        .checks
        .iter()
        .find(|c| c.key == "period_lock")
        .unwrap();
    assert_eq!(
        (verdict.can_close, lock.ok, lock.warn, lock.note.as_deref()),
        (true, true, true, Some("pay_group_lock_at_close"))
    );
    let locks = || {
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM period_locks WHERE org_id = $1 AND pay_group_id IS NOT NULL",
        )
        .bind(f.org)
        .fetch_one(&pool)
    };
    assert_eq!(locks().await.unwrap(), 0);
    assert_eq!(close(&pool, &f).await, Ok(()));
    let made: (Option<Uuid>, time::Date, time::Date) = sqlx::query_as(
        "SELECT pay_group_id, period_start, period_end FROM period_locks WHERE org_id = $1 AND pay_group_id IS NOT NULL",
    )
    .bind(f.org).fetch_one(&pool).await.unwrap();
    let group: Option<Uuid> =
        sqlx::query_scalar("SELECT pay_group_id FROM payroll_draft_runs WHERE id = $1")
            .bind(f.run)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(made, (group, JUNE.0, JUNE.1));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_read_judges_on_the_snapshots_the_close_would_take_and_retire(pool: PgPool) {
    let (f, le, site) = single_group_run(&pool, "REGULAR").await;
    let person = member(&pool, &f, "emp-1", (le, site)).await;
    let snapshot = closed_month(&pool, f.org, JUNE.0, JUNE.1).await;
    closed_days(&pool, f.org, snapshot, person, JUNE).await;
    materialise_for(&pool, &f, JUNE).await;
    let june: Vec<time::Date> = (0..30).map(|d| JUNE.0 + time::Duration::days(d)).collect();
    let current = PendingSnapshots::default();
    // The close would replace the snapshot with one holding the same days.
    let replaced = PendingSnapshots {
        months: vec![JUNE.0],
        retired: vec![snapshot],
        employees: vec![person; june.len()],
        dates: june,
    };
    // The month was reopened: the close would retire the snapshot and take none.
    let retired = PendingSnapshots {
        retired: vec![snapshot],
        ..PendingSnapshots::default()
    };
    // The snapshot note, when the check names the months the close would snapshot.
    for (pending, expected) in [
        (&current, (true, true, false, None)),
        (
            &replaced,
            (true, true, true, Some("snapshot_pending:2026-06")),
        ),
        (&retired, (false, false, false, None)),
    ] {
        let mut tx = pool.begin().await.unwrap();
        let verdict = close_preflight_pending_in_tx(&mut tx, f.run, pending)
            .await
            .unwrap()
            .unwrap();
        tx.rollback().await.unwrap();
        let attendance = &verdict.checks[0];
        assert_eq!(
            (
                verdict.can_close,
                attendance.ok,
                attendance.warn,
                attendance
                    .note
                    .as_deref()
                    .filter(|n| n.starts_with("snapshot_pending"))
            ),
            expected,
            "{pending:?} {:?}",
            attendance.note
        );
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn imported_figures_alone_never_make_their_own_lock(pool: PgPool) {
    use crate::exact_time::REGULAR;
    let (f, le, site) = single_group_run(&pool, "REGULAR").await;
    member(&pool, &f, "emp-1", (le, site)).await;
    let row = serde_json::json!({ REGULAR: "160" });
    crate::seed::seed_import(&pool, f.org, "APPLIED", "CANDIDATE", JUNE, "emp-1", row).await;
    materialise_for(&pool, &f, JUNE).await;
    let verdict = preflight(&pool, &f).await;
    let lock = verdict
        .checks
        .iter()
        .find(|c| c.key == "period_lock")
        .unwrap();
    assert_eq!(
        (verdict.can_close, lock.ok, lock.warn),
        (false, false, false)
    );
}
