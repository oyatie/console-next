// SPDX-License-Identifier: LicenseRef-Proprietary
//! A person with no recorded hire or exit date is employed on every day of the attendance
//! period, whether it runs before the pay period or after it: a close that holds none of their
//! days, or only one, is not their closed attendance.
use super::*;

/// Three members of a June run whose attendance period is `month`, closed whole and then closed
/// again holding `kept` for the whole month, `one_day` for its first day and `dropped` for none.
/// `dates` are the hire and exit dates of the last two.
async fn closed_again_short(
    pool: &PgPool,
    month: (Date, Date),
    dates: (Option<Date>, Option<Date>),
) {
    let (f, le, site) = single_group_run(pool, "REGULAR").await;
    sqlx::query(
        "UPDATE payroll_draft_runs SET variable_period_start = $2, variable_period_end = $3 WHERE id = $1",
    )
    .bind(f.run)
    .bind(month.0)
    .bind(month.1)
    .execute(pool)
    .await
    .unwrap();
    let kept = member(pool, &f, "kept", (le, site)).await;
    let mut short = Vec::new();
    for key in ["one-day", "dropped"] {
        let id = person(pool, f.org, key, None, "ACTIVE", dates).await;
        assign(pool, f.org, id, Some((le, site)), (LONG_AGO, None)).await;
        short.push(id);
    }
    let first = closed_month(pool, f.org, month.0, month.1).await;
    for who in [kept, short[0], short[1]] {
        closed_days(pool, f.org, first, who, month).await;
    }
    assert_eq!(close(pool, &f).await, Ok(()));
    let second = closed_again(pool, f.org, first).await;
    closed_days(pool, f.org, second, kept, month).await;
    closed_days(pool, f.org, second, short[0], (month.0, month.0)).await;

    assert_eq!(calculate(pool, f.run).await, Ok(()));
    assert_eq!(line(pool, f.run, kept).await.2, vec![second]);
    let mut lines = Vec::new();
    for who in short {
        let (_, blockers, snapshots) = line(pool, f.run, who).await;
        let refused = blockers
            .as_array()
            .unwrap()
            .contains(&serde_json::json!("ATTENDANCE_NOT_CLOSED"));
        lines.push((refused, snapshots));
    }
    // Refused, and still reading the close that held them.
    assert_eq!(lines, vec![(true, vec![first]), (true, vec![first])]);
}

const MAY: (Date, Date) = (date!(2026 - 05 - 01), date!(2026 - 05 - 31));
const JULY: (Date, Date) = (date!(2026 - 07 - 01), date!(2026 - 07 - 31));

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn no_hire_date_is_employed_through_an_attendance_period_before_the_pay_period(pool: PgPool) {
    closed_again_short(&pool, MAY, (None, Some(date!(2026 - 12 - 31)))).await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn no_exit_date_is_employed_through_an_attendance_period_after_the_pay_period(pool: PgPool) {
    closed_again_short(&pool, JULY, (Some(LONG_AGO), None)).await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn neither_date_is_employed_through_either_attendance_period(pool: PgPool) {
    closed_again_short(&pool, MAY, (None, None)).await;
    closed_again_short(&pool, JULY, (None, None)).await;
}

/// At the first close as after it, one closed day of a longer month is not the month: the line
/// keeps its imported time.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn one_closed_day_is_not_an_arrears_month_for_someone_with_no_hire_date(pool: PgPool) {
    let (f, le, site) = single_group_run(&pool, "REGULAR").await;
    sqlx::query(
        "UPDATE payroll_draft_runs SET variable_period_start = $2, variable_period_end = $3 WHERE id = $1",
    )
    .bind(f.run)
    .bind(MAY.0)
    .bind(MAY.1)
    .execute(&pool)
    .await
    .unwrap();
    let who = member(&pool, &f, "emp-1", (le, site)).await;
    let snapshot = closed_month(&pool, f.org, MAY.0, MAY.1).await;
    closed_days(&pool, f.org, snapshot, who, (MAY.0, MAY.0)).await;
    materialise_for(&pool, &f, JUNE).await;
    let source: String = sqlx::query_scalar(
        "SELECT time_source FROM payroll_draft_lines WHERE run_id = $1 AND employee_id = $2",
    )
    .bind(f.run)
    .bind(who)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(source, "IMPORT");
}
