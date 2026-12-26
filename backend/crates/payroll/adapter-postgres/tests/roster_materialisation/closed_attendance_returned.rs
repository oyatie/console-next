// SPDX-License-Identifier: LicenseRef-Proprietary
//! Someone a changed close took out of the run who belongs on it again, once their exit date or
//! assignment is corrected: the next calculation puts their line back, never a line that left
//! for another reason, and never one another run or settlement pays.
use super::*;
use crate::pay_group::MONTHLY;

#[path = "closed_attendance_returned_questions.rs"]
mod questions;
#[path = "closed_attendance_returned_time.rs"]
mod time_taken;

/// The dropped person taken out of the run as a leaver.
async fn left(pool: &PgPool) -> Dropped {
    let d = closed_again_without_one(pool).await;
    exit(pool, d.dropped, Some(date!(2026 - 05 - 31)), "EXITED").await;
    assert_eq!(calculate(pool, d.f.run).await, Ok(()));
    assert_eq!(line(pool, d.f.run, d.dropped).await.0, "VOID");
    d
}

/// The same, and then their exit date cleared.
async fn left_and_corrected(pool: &PgPool) -> Dropped {
    let d = left(pool).await;
    exit(pool, d.dropped, None, "ACTIVE").await;
    d
}

async fn exit(pool: &PgPool, employee: Uuid, on: Option<Date>, status: &str) {
    sqlx::query("UPDATE employees SET exit_on = $2, employment_status = $3 WHERE id = $1")
        .bind(employee)
        .bind(on)
        .bind(status)
        .execute(pool)
        .await
        .unwrap();
}

fn not_closed(blockers: &serde_json::Value) -> bool {
    blockers
        .as_array()
        .unwrap()
        .contains(&serde_json::json!("ATTENDANCE_NOT_CLOSED"))
}

async fn submit(pool: &PgPool, d: &Dropped) -> String {
    let actor = user(pool, d.f.org).await;
    let mut tx = pool.begin().await.unwrap();
    format!("{:?}", submit_run_in_tx(&mut tx, d.f.run, actor).await)
}

/// The legal entity and pay group of the run.
async fn run_group(pool: &PgPool, run: Uuid) -> (Uuid, Uuid) {
    sqlx::query_as(
        "SELECT g.legal_entity_id, g.id FROM payroll_draft_runs r JOIN pay_groups g ON g.id = r.pay_group_id \
         WHERE r.id = $1",
    )
    .bind(run)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// A run of another pay group of `entity` listing the dropped person: its kind, status and period.
async fn other_run(
    pool: &PgPool,
    d: &Dropped,
    entity: Uuid,
    (kind, status, period): (&str, &str, (Date, Date)),
) -> Uuid {
    let group = pay_group(pool, d.f.org, entity, MONTHLY).await;
    let run: Uuid = sqlx::query_scalar(
        "INSERT INTO payroll_draft_runs (org_id, pay_group_id, kind, attribution_month, pay_date, period_start, \
           period_end, variable_period_start, variable_period_end, source_label, status) \
         SELECT org_id, $6, $2, date_trunc('month', $4::date)::date, pay_date, $4, $5, $4, $5, \
           gen_random_uuid()::text, $3 FROM payroll_draft_runs WHERE id = $1 RETURNING id",
    )
    .bind(d.f.run)
    .bind(kind)
    .bind(status)
    .bind(period.0)
    .bind(period.1)
    .bind(group)
    .fetch_one(pool)
    .await
    .unwrap();
    another_line(pool, d, run).await;
    run
}

/// A second line of the dropped person, on `run`.
async fn another_line(pool: &PgPool, d: &Dropped, run: Uuid) {
    sqlx::query(
        "INSERT INTO payroll_draft_lines (org_id, run_id, employee_id, employee_source_key, employee_display_name, \
           employee_company, calculation_status) \
         VALUES ($1, $2, $3, 'other-line', 'dropped', 'SAE', 'READY_FOR_REVIEW')",
    )
    .bind(d.f.org)
    .bind(run)
    .bind(d.dropped)
    .execute(pool)
    .await
    .unwrap();
}

/// The exit date corrected but the month not closed again: the run waits for a calculation,
/// which puts the line back, refused until a close holds the person. Closed again over them, it
/// takes their time.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_corrected_exit_date_puts_the_line_back(pool: PgPool) {
    let d = left_and_corrected(&pool).await;
    let refused = submit(&pool, &d).await;
    assert!(refused.contains("attendance_changed"), "{refused}");
    assert_eq!(calculate(&pool, d.f.run).await, Ok(()));
    let (status, blockers, _) = line(&pool, d.f.run, d.dropped).await;
    assert_eq!(status, "BLOCKED_LEGAL_GATE");
    assert!(not_closed(&blockers), "{blockers}");
    let third = closed_again(&pool, d.f.org, d.second).await;
    closed_days(&pool, d.f.org, third, d.kept, JUNE).await;
    closed_days(&pool, d.f.org, third, d.dropped, JUNE).await;
    assert_eq!(calculate(&pool, d.f.run).await, Ok(()));
    let (_, blockers, snapshots) = line(&pool, d.f.run, d.dropped).await;
    assert!(!not_closed(&blockers), "{blockers}");
    assert_eq!(snapshots, vec![third]);
}

/// Moved to another legal entity by mistake and back, to another workplace of their own: the
/// line returns at the workplace they hold now.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_corrected_assignment_puts_the_line_back_where_they_work_now(pool: PgPool) {
    let d = closed_again_without_one(&pool).await;
    let (le, _) = run_group(&pool, d.f.run).await;
    let elsewhere = entity(&pool, d.f.org).await;
    let far = workplace(&pool, d.f.org, elsewhere).await;
    reassign(&pool, d.f.org, d.dropped, (elsewhere, far), LONG_AGO).await;
    assert_eq!(calculate(&pool, d.f.run).await, Ok(()));
    assert_eq!(line(&pool, d.f.run, d.dropped).await.0, "VOID");
    let near = workplace(&pool, d.f.org, le).await;
    reassign(&pool, d.f.org, d.dropped, (le, near), LONG_AGO).await;
    assert_eq!(calculate(&pool, d.f.run).await, Ok(()));
    assert_ne!(line(&pool, d.f.run, d.dropped).await.0, "VOID");
    let placed: (Option<Uuid>, Option<Uuid>) = sqlx::query_as(
        "SELECT legal_entity_id, workplace_id FROM payroll_draft_lines WHERE run_id = $1 AND employee_id = $2",
    )
    .bind(d.f.run)
    .bind(d.dropped)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(placed, (Some(le), Some(near)));
}

/// A line the roster itself retracted before the close carries no such record, and neither does
/// one voided by hand: neither comes back.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_line_voided_for_another_reason_stays_off(pool: PgPool) {
    let d = closed_again_without_one(&pool).await;
    sqlx::query(
        "UPDATE payroll_draft_lines SET calculation_status = 'VOID', blockers = '[]' WHERE run_id = $1 AND employee_id = $2",
    )
    .bind(d.f.run)
    .bind(d.dropped)
    .execute(&pool)
    .await
    .unwrap();
    for _ in 0..2 {
        assert_eq!(calculate(&pool, d.f.run).await, Ok(()));
        assert_eq!(line(&pool, d.f.run, d.dropped).await.0, "VOID");
    }
}

/// Never paid twice: another frozen run of the legal entity over the same days, a settlement of the remaining pay,
/// or a second line on this run keeps the line off, and the run does not wait for it. A run of
/// another month or legal entity, a voided or rejected settlement and a severance settlement pay
/// none of these wages.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn someone_paid_elsewhere_for_the_period_stays_off(pool: PgPool) {
    let last = (date!(2026 - 06 - 10), date!(2026 - 06 - 10));
    let july = (date!(2026 - 07 - 01), date!(2026 - 07 - 31));
    let d = left_and_corrected(&pool).await;
    let (le, _) = run_group(&pool, d.f.run).await;
    for (kind, status, period) in [
        ("REGULAR", "ATTENDANCE_CLOSED", JUNE),
        (
            "REGULAR",
            "PAID",
            (date!(2026 - 06 - 16), date!(2026 - 07 - 15)),
        ),
        ("EXIT_SETTLEMENT", "SUBMITTED", last),
        ("EXIT_SETTLEMENT", "PAID", last),
    ] {
        let other = other_run(&pool, &d, le, (kind, status, period)).await;
        let submitted = submit(&pool, &d).await;
        assert!(
            !submitted.contains("attendance_changed"),
            "{kind} {status}: {submitted}"
        );
        assert_eq!(calculate(&pool, d.f.run).await, Ok(()));
        assert_eq!(
            line(&pool, d.f.run, d.dropped).await.0,
            "VOID",
            "{kind} {status}"
        );
        sqlx::query("DELETE FROM payroll_draft_lines WHERE run_id = $1")
            .bind(other)
            .execute(&pool)
            .await
            .unwrap();
    }
    another_line(&pool, &d, d.f.run).await;
    assert!(!submit(&pool, &d).await.contains("attendance_changed"));
    sqlx::query("DELETE FROM payroll_draft_lines WHERE employee_source_key = 'other-line'")
        .execute(&pool)
        .await
        .unwrap();

    let elsewhere = entity(&pool, d.f.org).await;
    other_run(&pool, &d, elsewhere, ("REGULAR", "PAID", JUNE)).await;
    other_run(&pool, &d, le, ("REGULAR", "PAID", july)).await;
    other_run(&pool, &d, le, ("EXIT_SETTLEMENT", "REJECTED", last)).await;
    other_run(&pool, &d, elsewhere, ("EXIT_SETTLEMENT", "PAID", last)).await;
    let severance = other_run(&pool, &d, le, ("EXIT_SETTLEMENT", "PAID", last)).await;
    let mut tx = pool.begin().await.unwrap();
    // The statement alone decides here: its case and evidence rows are left out.
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO payroll_exit_payment_statements (org_id, case_id, component, run_id, statement_evidence_id, \
           destination_evidence_id, package_digest, statement, verified_by) \
         VALUES ($1, gen_random_uuid(), 'SEVERANCE_PAY', $2, gen_random_uuid(), gen_random_uuid(), 'd', '{}', gen_random_uuid())",
    )
    .bind(d.f.org)
    .bind(severance)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(calculate(&pool, d.f.run).await, Ok(()));
    assert_ne!(line(&pool, d.f.run, d.dropped).await.0, "VOID");
}

/// Only a settlement pays someone before it is closed: another group's regular run of the same
/// month still being prepared does not keep the line off.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn another_groups_run_not_closed_yet_does_not_keep_the_line_off(pool: PgPool) {
    let d = left_and_corrected(&pool).await;
    let (le, _) = run_group(&pool, d.f.run).await;
    for status in ["STAGED", "BLOCKED_LEGAL_GATE", "READY_FOR_REVIEW"] {
        other_run(&pool, &d, le, ("REGULAR", status, JUNE)).await;
    }
    assert!(submit(&pool, &d).await.contains("attendance_changed"));
    assert_eq!(calculate(&pool, d.f.run).await, Ok(()));
    assert_ne!(line(&pool, d.f.run, d.dropped).await.0, "VOID");
}

/// A line that is on the run is not put back, whatever reason it still carries: that would set
/// its calculated pay aside and make the run wait for a close.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_line_still_on_the_run_is_not_put_back(pool: PgPool) {
    let d = left_and_corrected(&pool).await;
    sqlx::query(
        "UPDATE payroll_draft_lines SET calculation_status = 'READY_FOR_REVIEW', time_source = 'IMPORT' \
         WHERE run_id = $1 AND employee_id = $2 AND blockers ? 'LEFT_ROSTER_AFTER_CLOSE'",
    )
    .bind(d.f.run)
    .bind(d.dropped)
    .execute(&pool)
    .await
    .unwrap();
    let submitted = submit(&pool, &d).await;
    assert!(!submitted.contains("attendance_changed"), "{submitted}");
}

/// Of two pay groups, the one a person belongs to first in the period pays them: a line taken
/// out does not return to the run of a group they were moved out of.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn someone_moved_to_another_pay_group_stays_off(pool: PgPool) {
    let d = left_and_corrected(&pool).await;
    let (le, own) = run_group(&pool, d.f.run).await;
    let second = pay_group(&pool, d.f.org, le, MONTHLY).await;
    for (group, status) in [(second, "VOID"), (own, "BLOCKED_LEGAL_GATE")] {
        sqlx::query(
            "WITH retired AS (UPDATE employee_pay_group_assignments SET superseded_at = now() \
               WHERE employee_id = $2 AND superseded_at IS NULL RETURNING 1) \
             INSERT INTO employee_pay_group_assignments (org_id, employee_id, pay_group_id, effective_from) \
             SELECT $1, $2, $3, $4 FROM (SELECT count(*) FROM retired) settled",
        )
        .bind(d.f.org)
        .bind(d.dropped)
        .bind(group)
        .bind(LONG_AGO)
        .execute(&pool)
        .await
        .unwrap();
        assert_eq!(calculate(&pool, d.f.run).await, Ok(()));
        assert_eq!(line(&pool, d.f.run, d.dropped).await.0, status);
    }
}
