// SPDX-License-Identifier: LicenseRef-Proprietary
//! A leaver the close left off because a settlement paid them, whose settlement no longer
//! stands: the next calculation puts their line back, with the time a close holds for them.
use super::*;
use crate::pay_group_settled::{LAST_DAY, leaver, own_group, set, settle, settle_case};
use console_payroll_adapter_postgres::lifecycle::list_exceptions_in_tx;

const REJECT: &str = "UPDATE payroll_draft_runs SET status = 'REJECTED' WHERE id = $1";

/// A June run closed without a leaver whose final pay was submitted after the run was created,
/// before its month was closed (their line then has no time) or `after_the_month`. Returns the
/// run, the leaver, their settlement run and the month's snapshot, which holds their own days.
async fn closed_without_the_leaver(
    pool: &PgPool,
    after_the_month: bool,
) -> (Fixture, (Uuid, Uuid), Uuid, Uuid, Uuid) {
    let (f, le, site) = single_group_run(pool, "REGULAR").await;
    let kept = member(pool, &f, "kept", (le, site)).await;
    let gone = leaver(pool, f.org, "gone", (le, site)).await;
    if !after_the_month {
        materialise_for(pool, &f, JUNE).await;
    }
    let snapshot = closed_month(pool, f.org, JUNE.0, JUNE.1).await;
    closed_days(pool, f.org, snapshot, kept, JUNE).await;
    closed_days(pool, f.org, snapshot, gone, (JUNE.0, LAST_DAY)).await;
    if after_the_month {
        materialise_for(pool, &f, JUNE).await;
    }
    let group = own_group(pool, f.run).await;
    let settlement = settle(pool, f.org, gone, group, "FINAL_PAY").await;
    assert_eq!(close(pool, &f).await, Ok(()));
    let (status, blockers, _) = line(pool, f.run, gone).await;
    assert_eq!(
        (status.as_str(), blockers),
        ("VOID", serde_json::json!(["LEFT_ROSTER_AFTER_CLOSE"]))
    );
    // While the settlement stands they stay off, and the run waits for nothing.
    assert_eq!(calculate(pool, f.run).await, Ok(()));
    assert_eq!(line(pool, f.run, gone).await.0, "VOID");
    (f, (le, site), gone, settlement, snapshot)
}

/// The line's blockers say that no close holds its whole attendance period.
async fn waits(pool: &PgPool, run: Uuid, employee: Uuid) -> bool {
    let (status, blockers, _) = line(pool, run, employee).await;
    assert_ne!(status, "VOID");
    blockers
        .as_array()
        .unwrap()
        .contains(&serde_json::json!("ATTENDANCE_NOT_CLOSED"))
}

/// Submits the run as if its lines had pay calculated, or says why not, and leaves it as it was.
async fn submitted(pool: &PgPool, f: &Fixture) -> Result<(), String> {
    let actor = user(pool, f.org).await;
    let mut tx = pool.begin().await.unwrap();
    sqlx::query(
        "WITH ready AS (UPDATE payroll_draft_lines SET calculation_status = 'READY_FOR_REVIEW' \
           WHERE run_id = $1 AND calculation_status <> 'VOID' RETURNING org_id, run_id, id) \
         INSERT INTO payroll_line_calculations (org_id, run_id, line_id, version, gross_won, deductions, \
           total_deductions_won, net_won, tax_table_version) \
         SELECT org_id, run_id, id, 99, 1000, '[]', 0, 1000, 'test' FROM ready",
    )
    .bind(f.run)
    .execute(&mut *tx)
    .await
    .unwrap();
    let outcome = submit_run_in_tx(&mut tx, f.run, actor).await;
    outcome.map(|_| ()).map_err(|error| format!("{error:?}"))
}

/// A rejected settlement is replaced from its exit case while the exit stands, so the leaver
/// stays off a run that waits for nothing, and the replacement alone pays them.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_rejected_settlement_is_replaced_and_never_paid_by_the_run_as_well(pool: PgPool) {
    let (f, _, gone, settlement, _) = closed_without_the_leaver(&pool, false).await;
    assert_eq!(submitted(&pool, &f).await, Ok(()));
    set(&pool, REJECT, settlement).await;
    assert_eq!(submitted(&pool, &f).await, Ok(()));
    assert_eq!(calculate(&pool, f.run).await, Ok(()));
    assert_eq!(line(&pool, f.run, gone).await.0, "VOID");
    assert_eq!(submitted(&pool, &f).await, Ok(()));

    let (case, actor): (Uuid, Uuid) = sqlx::query_as(
        "UPDATE payroll_exit_payment_statements SET superseded_at = now() WHERE run_id = $1 RETURNING case_id, verified_by",
    )
    .bind(settlement)
    .fetch_one(&pool)
    .await
    .unwrap();
    let group = own_group(&pool, f.run).await;
    let replacement = settle_case(&pool, f.org, (gone, case, actor), group, "FINAL_PAY").await;
    assert_eq!(calculate(&pool, f.run).await, Ok(()));
    assert_eq!(submitted(&pool, &f).await, Ok(()));
    let paying: Vec<Uuid> = sqlx::query_scalar(
        "SELECT l.run_id FROM payroll_draft_lines l JOIN payroll_draft_runs r ON r.id = l.run_id \
         WHERE l.employee_id = $1 AND l.calculation_status <> 'VOID' AND r.status NOT IN ('VOID', 'REJECTED')",
    )
    .bind(gone)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(paying, vec![replacement]);
}

/// Once the exit of a rejected settlement is withdrawn no replacement is owed: the run asks for
/// a calculation, which puts the person back.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_exit_withdrawn_after_its_settlement_was_rejected_puts_them_back(pool: PgPool) {
    for withdrawn in [
        "UPDATE employee_exit_cases SET status = 'REJECTED' WHERE employee_id = $1",
        "UPDATE employee_exit_cases SET status = 'CANCELLED' WHERE employee_id = $1",
    ] {
        let (f, _, gone, settlement, snapshot) = closed_without_the_leaver(&pool, false).await;
        set(&pool, REJECT, settlement).await;
        assert_eq!(calculate(&pool, f.run).await, Ok(()));
        assert_eq!(line(&pool, f.run, gone).await.0, "VOID");
        set(&pool, withdrawn, gone).await;
        let refused = submitted(&pool, &f).await.unwrap_err();
        assert!(refused.contains("attendance_changed"), "{refused}");
        assert_eq!(calculate(&pool, f.run).await, Ok(()));
        assert!(!waits(&pool, f.run, gone).await);
        assert_eq!(line(&pool, f.run, gone).await.2, vec![snapshot]);
    }
}

/// An exit withdrawn before its settlement reached the bank: the person worked on, and the close
/// holds them only to the withdrawn last day, so the line waits, at every calculation, for one
/// that holds the month.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_withdrawn_exit_puts_them_back_but_never_on_part_of_the_month(pool: PgPool) {
    for after_the_month in [false, true] {
        let (f, place, gone, _, snapshot) = closed_without_the_leaver(&pool, after_the_month).await;
        set(
            &pool,
            "UPDATE employee_exit_cases SET status = 'REJECTED' WHERE employee_id = $1",
            gone,
        )
        .await;
        set(
            &pool,
            "UPDATE employees SET employment_status = 'ACTIVE', exit_on = NULL WHERE id = $1",
            gone,
        )
        .await;
        reassign(&pool, f.org, gone, place, LONG_AGO).await;
        for _ in 0..2 {
            assert_eq!(calculate(&pool, f.run).await, Ok(()));
            assert!(waits(&pool, f.run, gone).await, "{after_the_month}");
        }
        let whole = closed_again(&pool, f.org, snapshot).await;
        closed_days(&pool, f.org, whole, gone, JUNE).await;
        assert_eq!(calculate(&pool, f.run).await, Ok(()));
        assert!(!waits(&pool, f.run, gone).await, "{after_the_month}");
        assert_eq!(line(&pool, f.run, gone).await.2, vec![whole]);
    }
}

/// Imported attendance is what the close accepts for someone no attendance close holds, so a
/// line put back with it does not wait for one.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_leaver_with_imported_attendance_returns_on_it(pool: PgPool) {
    let (f, place, gone, _, _) = closed_without_the_leaver(&pool, false).await;
    set(&pool, "UPDATE payroll_draft_lines SET attendance_source_row_count = 1 WHERE employee_id = $1 AND calculation_status = 'VOID'", gone).await;
    set(
        &pool,
        "UPDATE employee_exit_cases SET status = 'REJECTED' WHERE employee_id = $1",
        gone,
    )
    .await;
    set(
        &pool,
        "UPDATE employees SET employment_status = 'ACTIVE', exit_on = NULL WHERE id = $1",
        gone,
    )
    .await;
    reassign(&pool, f.org, gone, place, LONG_AGO).await;
    assert_eq!(calculate(&pool, f.run).await, Ok(()));
    assert!(!waits(&pool, f.run, gone).await);
}

/// The run's open exceptions, as its screen lists them.
async fn open_reviews(pool: &PgPool, run: Uuid) -> Vec<(Option<Uuid>, String)> {
    let mut tx = pool.begin().await.unwrap();
    let page = list_exceptions_in_tx(&mut tx, run, None, None)
        .await
        .unwrap()
        .unwrap();
    page.items
        .into_iter()
        .filter(|e| e.status == "OPEN")
        .map(|e| (e.employee_id, e.kind))
        .collect()
}

/// An exit withdrawn after its settlement reached the bank: the days it paid keep the person off
/// the run, which asks once for a review of the rest of their month. One whose exit stands, or
/// whose settlement never reached the bank, asks for none.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_exit_withdrawn_after_the_bank_took_its_settlement_is_shown_on_the_run(pool: PgPool) {
    let (f, place, gone, settlement, _) = closed_without_the_leaver(&pool, true).await;
    sqlx::query(
        "INSERT INTO payroll_disbursements (org_id, run_id, scheduled_at, status) VALUES ($1, $2, now(), 'SUBMITTED_TO_BANK')",
    )
    .bind(f.org)
    .bind(settlement)
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(calculate(&pool, f.run).await, Ok(()));
    assert_eq!(open_reviews(&pool, f.run).await, vec![]);
    set(
        &pool,
        "UPDATE employee_exit_cases SET status = 'REJECTED' WHERE employee_id = $1",
        gone,
    )
    .await;
    set(
        &pool,
        "UPDATE employees SET employment_status = 'ACTIVE', exit_on = NULL WHERE id = $1",
        gone,
    )
    .await;
    reassign(&pool, f.org, gone, place, LONG_AGO).await;
    for _ in 0..2 {
        assert_eq!(calculate(&pool, f.run).await, Ok(()));
        assert_eq!(line(&pool, f.run, gone).await.0, "VOID");
        assert_eq!(
            open_reviews(&pool, f.run).await,
            vec![(Some(gone), "PRORATION".to_owned())]
        );
    }
    set(&pool, "UPDATE payroll_run_exceptions SET status = 'CONFIRMED', resolved_at = now(), resolved_by = (SELECT id FROM users LIMIT 1) WHERE run_id = $1", f.run).await;
    assert_eq!(calculate(&pool, f.run).await, Ok(()));
    assert_eq!(open_reviews(&pool, f.run).await, vec![]);
}
