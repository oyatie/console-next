// SPDX-License-Identifier: LicenseRef-Proprietary
//! A month closed again whose new snapshot no longer holds someone the run read it for: the
//! calculation goes on. A person no longer employed in the period leaves the run, as the roster
//! retracts a leaver; a person still employed is refused line by line until a close holds them.
use super::{closed_days, closed_month};
use crate::pay_group::{JUNE, member, single_group_run};
use crate::places::*;
use crate::seed::Fixture;
use console_payroll_adapter_postgres::lifecycle::{calculate_run_in_tx, submit_run_in_tx};
use sqlx::PgPool;
use time::Date;
use time::macros::date;
use uuid::Uuid;

#[path = "closed_attendance_open_dates.rs"]
mod open_dates;
#[path = "closed_attendance_overtime.rs"]
mod overtime;
#[path = "closed_attendance_returned.rs"]
mod returned;
#[path = "closed_attendance_settled.rs"]
mod settled;

struct Dropped {
    f: Fixture,
    kept: Uuid,
    dropped: Uuid,
    second: Uuid,
}

/// A closed June run of two members whose month was closed again, its new snapshot holding
/// only `kept`.
async fn closed_again_without_one(pool: &PgPool) -> Dropped {
    let (f, le, site) = single_group_run(pool, "REGULAR").await;
    let kept = member(pool, &f, "kept", (le, site)).await;
    let dropped = member(pool, &f, "dropped", (le, site)).await;
    let first = closed_month(pool, f.org, JUNE.0, JUNE.1).await;
    closed_days(pool, f.org, first, kept, JUNE).await;
    closed_days(pool, f.org, first, dropped, JUNE).await;
    assert_eq!(close(pool, &f).await, Ok(()));
    let second = closed_again(pool, f.org, first).await;
    closed_days(pool, f.org, second, kept, JUNE).await;
    Dropped {
        f,
        kept,
        dropped,
        second,
    }
}

/// The month of snapshot `first` closed again: `first` is retired and a new generation of its
/// close, holding no day yet, is current.
async fn closed_again(pool: &PgPool, org: Uuid, first: Uuid) -> Uuid {
    let actor = user(pool, org).await;
    sqlx::query_scalar(
        "WITH retired AS (UPDATE attendance_close_snapshots SET superseded_at = now() WHERE id = $1 \
           RETURNING org_id, close_id, month, generation) \
         INSERT INTO attendance_close_snapshots (org_id, close_id, month, generation, rule_version, backfill, taken_by) \
         SELECT org_id, close_id, month, generation + 1, 'ATTENDANCE_RECOGNITION_V2', false, $2 FROM retired RETURNING id",
    )
    .bind(first)
    .bind(actor)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// Supersedes the employee's assignments with one at `place` from `from`.
async fn reassign(pool: &PgPool, org: Uuid, employee: Uuid, place: (Uuid, Uuid), from: Date) {
    sqlx::query("UPDATE employment_assignments SET superseded_at = now() WHERE employee_id = $1 AND superseded_at IS NULL")
        .bind(employee)
        .execute(pool)
        .await
        .unwrap();
    assign(pool, org, employee, Some(place), (from, None)).await;
}

async fn calculate(pool: &PgPool, run: Uuid) -> Result<(), String> {
    let mut tx = pool.begin().await.unwrap();
    calculate_run_in_tx(&mut tx, run)
        .await
        .map_err(|e| format!("{e:?}"))?;
    tx.commit().await.unwrap();
    Ok(())
}

/// A line's status, blockers and the snapshots it reads.
async fn line(pool: &PgPool, run: Uuid, employee: Uuid) -> (String, serde_json::Value, Vec<Uuid>) {
    sqlx::query_as(
        "SELECT calculation_status, blockers, COALESCE(attendance_snapshot_ids, '{}') FROM payroll_draft_lines \
         WHERE run_id = $1 AND employee_id = $2",
    )
    .bind(run)
    .bind(employee)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_person_no_longer_employed_in_the_period_leaves_the_run(pool: PgPool) {
    let d = closed_again_without_one(&pool).await;
    // The correction the month was reopened for: they left at the end of May.
    sqlx::query(
        "UPDATE employees SET exit_on = DATE '2026-05-31', employment_status = 'EXITED' WHERE id = $1",
    )
    .bind(d.dropped)
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(calculate(&pool, d.f.run).await, Ok(()));
    let (status, blockers, _) = line(&pool, d.f.run, d.dropped).await;
    assert_eq!(
        (status.as_str(), blockers),
        ("VOID", serde_json::json!(["LEFT_ROSTER_AFTER_CLOSE"]))
    );
    assert_eq!(line(&pool, d.f.run, d.kept).await.2, vec![d.second]);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_person_still_employed_is_refused_line_by_line_until_a_close_holds_them(pool: PgPool) {
    let d = closed_again_without_one(&pool).await;
    assert_eq!(calculate(&pool, d.f.run).await, Ok(()));
    let (status, blockers, _) = line(&pool, d.f.run, d.dropped).await;
    assert_eq!(status, "BLOCKED_LEGAL_GATE");
    assert!(
        blockers
            .as_array()
            .unwrap()
            .contains(&serde_json::json!("ATTENDANCE_NOT_CLOSED")),
        "{blockers}"
    );
    assert_eq!(line(&pool, d.f.run, d.kept).await.2, vec![d.second]);
    let actor = user(&pool, d.f.org).await;
    let mut tx = pool.begin().await.unwrap();
    let refused = submit_run_in_tx(&mut tx, d.f.run, actor).await;
    drop(tx);
    assert!(
        format!("{refused:?}").contains("attendance_changed"),
        "{refused:?}"
    );
    // Their workplace's June is closed, and holds them: the next calculation takes it.
    let actor = user(&pool, d.f.org).await;
    let workplace_close: Uuid = sqlx::query_scalar(
        "WITH region AS (INSERT INTO regions (name, org_id) VALUES ('Region', $1) RETURNING id), \
         branch AS (INSERT INTO branches (region_id, name, org_id) SELECT id, 'Branch', $1 FROM region RETURNING id), \
         close AS (INSERT INTO attendance_month_closes (org_id, month, branch_id, checks, attested_by) \
           SELECT $1, $2, id, '{}'::jsonb, $3 FROM branch RETURNING id) \
         INSERT INTO attendance_close_snapshots (org_id, close_id, month, generation, rule_version, backfill, taken_by) \
         SELECT $1, id, $2, 1, 'ATTENDANCE_RECOGNITION_V2', false, $3 FROM close RETURNING id",
    )
    .bind(d.f.org)
    .bind(JUNE.0)
    .bind(actor)
    .fetch_one(&pool)
    .await
    .unwrap();
    closed_days(&pool, d.f.org, workplace_close, d.dropped, JUNE).await;
    assert_eq!(calculate(&pool, d.f.run).await, Ok(()));
    let (_, blockers, snapshots) = line(&pool, d.f.run, d.dropped).await;
    assert!(
        !blockers
            .as_array()
            .unwrap()
            .contains(&serde_json::json!("ATTENDANCE_NOT_CLOSED")),
        "{blockers}"
    );
    assert_eq!(snapshots, vec![workplace_close]);
}

/// A run paid in arrears (attendance 05-16..06-15) whose June was reopened to move a June
/// joiner's hire past the attendance period's end: they are still on June's roster, so the
/// recalculation keeps their line with no attendance time, and it reads June's new close. Only
/// someone the roster no longer holds leaves: here a person moved to another legal entity for
/// the whole period, even though the new close still holds their days.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_arrears_joiner_hired_after_the_attendance_period_stays_on_the_run(pool: PgPool) {
    let (f, le, site) = single_group_run(&pool, "REGULAR").await;
    sqlx::query(
        "UPDATE payroll_draft_runs SET variable_period_start = '2026-05-16', variable_period_end = '2026-06-15' \
         WHERE id = $1",
    )
    .bind(f.run)
    .execute(&pool)
    .await
    .unwrap();
    let joiner = person(&pool, f.org, "joiner", None, "ACTIVE", (Some(JUNE.0), None)).await;
    assign(&pool, f.org, joiner, Some((le, site)), (JUNE.0, None)).await;
    let mover = member(&pool, &f, "mover", (le, site)).await;
    let may = (date!(2026 - 05 - 16), date!(2026 - 05 - 31));
    let may_close = closed_month(&pool, f.org, date!(2026 - 05 - 01), may.1).await;
    closed_days(&pool, f.org, may_close, mover, may).await;
    let first = closed_month(&pool, f.org, JUNE.0, JUNE.1).await;
    closed_days(&pool, f.org, first, joiner, JUNE).await;
    closed_days(&pool, f.org, first, mover, JUNE).await;
    assert_eq!(close(&pool, &f).await, Ok(()));

    // The corrections June was reopened for, and June's close taken again over them.
    sqlx::query("UPDATE employees SET hire_on = '2026-06-20' WHERE id = $1")
        .bind(joiner)
        .execute(&pool)
        .await
        .unwrap();
    reassign(&pool, f.org, joiner, (le, site), date!(2026 - 06 - 20)).await;
    let elsewhere = entity(&pool, f.org).await;
    let far = workplace(&pool, f.org, elsewhere).await;
    reassign(&pool, f.org, mover, (elsewhere, far), LONG_AGO).await;
    let second = closed_again(&pool, f.org, first).await;
    closed_days(
        &pool,
        f.org,
        second,
        joiner,
        (date!(2026 - 06 - 20), JUNE.1),
    )
    .await;
    closed_days(&pool, f.org, second, mover, JUNE).await;

    assert_eq!(calculate(&pool, f.run).await, Ok(()));
    let (status, blockers, snapshots) = line(&pool, f.run, joiner).await;
    assert_ne!(status, "VOID");
    assert!(
        !blockers
            .as_array()
            .unwrap()
            .contains(&serde_json::json!("ATTENDANCE_NOT_CLOSED")),
        "{blockers}"
    );
    assert_eq!(snapshots, vec![second]);
    let time: (Option<i64>, Option<String>) = sqlx::query_as(
        "SELECT regular_minutes, time_source FROM payroll_draft_lines WHERE run_id = $1 AND employee_id = $2",
    )
    .bind(f.run)
    .bind(joiner)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(time, (Some(0), Some("CLOSED_ATTENDANCE".to_owned())));
    assert_eq!(line(&pool, f.run, mover).await.0, "VOID");
}

/// The next run takes over what this one held, except for someone whose line left this one and
/// who is not on the next: nobody there could act on it. Once they are, it is taken over too.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_hold_of_a_line_off_the_run_follows_only_a_person_on_the_next(pool: PgPool) {
    let d = closed_again_without_one(&pool).await;
    let actor = user(&pool, d.f.org).await;
    sqlx::query(
        "INSERT INTO payroll_run_exceptions (org_id, run_id, line_id, employee_id, employee_display_name, kind, \
           severity, summary_ko, status, resolved_by, resolved_at, resolved_reason) \
         SELECT org_id, run_id, id, employee_id, employee_source_key, 'RETRO_ADJUSTMENT', 'warn', 'amount pending', \
           'HELD', $2, now(), 'next payroll' FROM payroll_draft_lines WHERE run_id = $1",
    )
    .bind(d.f.run)
    .bind(actor)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("UPDATE payroll_draft_lines SET calculation_status = 'VOID' WHERE run_id = $1 AND employee_id = $2")
        .bind(d.f.run)
        .bind(d.dropped)
        .execute(&pool)
        .await
        .unwrap();
    let next: Uuid = sqlx::query_scalar(
        "INSERT INTO payroll_draft_runs (org_id, pay_group_id, kind, attribution_month, pay_date, period_start, \
           period_end, variable_period_start, variable_period_end, source_label, status) \
         SELECT org_id, pay_group_id, kind, '2026-07-01', '2026-07-31', '2026-07-01', '2026-07-31', '2026-07-01', \
           '2026-07-31', 'next', 'ATTENDANCE_CLOSED' FROM payroll_draft_runs WHERE id = $1 RETURNING id",
    )
    .bind(d.f.run)
    .fetch_one(&pool)
    .await
    .unwrap();
    for (joins, carried) in [
        (d.kept, vec!["kept".to_owned()]),
        (d.dropped, vec!["dropped".to_owned(), "kept".to_owned()]),
    ] {
        sqlx::query(
            "INSERT INTO payroll_draft_lines (org_id, run_id, employee_id, employee_source_key, employee_display_name, \
               employee_company, calculation_status) \
             VALUES ($1, $2, $3, $3::text, 'member', 'SAE', 'BLOCKED_LEGAL_GATE')",
        )
        .bind(d.f.org)
        .bind(next)
        .bind(joins)
        .execute(&pool)
        .await
        .unwrap();
        assert_eq!(calculate(&pool, next).await, Ok(()));
        let names: Vec<String> = sqlx::query_scalar(
            "SELECT employee_display_name FROM payroll_run_exceptions WHERE run_id = $1 AND status = 'OPEN' \
               AND kind = 'RETRO_ADJUSTMENT' ORDER BY 1",
        )
        .bind(next)
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(names, carried);
    }
}
