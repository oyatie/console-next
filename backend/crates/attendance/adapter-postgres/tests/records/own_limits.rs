// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a person's own week is held to: their contract's hours and the overtime the law adds,
//! the same for them and for whoever watches the week.
use console_attendance_application::overtime::OvertimeAction;
use console_attendance_application::own_month::OwnOvertimeStatus;
use console_attendance_application::{
    OwnWeek52Read, ReadOwnWeek52, SelfAttendanceScope, Week52Tone,
};
use console_attendance_domain::schedule::DayKind;
use sqlx::PgPool;
use time::{Date, Duration, macros::date};
use uuid::Uuid;

use super::own_month::{decide, linked, on, read, record, unlink_hr};
use super::own_uncounted::clocks;
use super::save::cell;
use super::support::{World, future, seed};
use super::watched_week::watched;

const MONDAY: Date = date!(2026 - 10 - 26);

pub(super) async fn own_week(w: &World, me: SelfAttendanceScope, monday: Date) -> OwnWeek52Read {
    let query = ReadOwnWeek52::new(monday).unwrap();
    w.store.read_own_week52(me, query).await.unwrap().unwrap()
}

async fn part_time(w: &World, who: Uuid, from: Date, weekly: u32) {
    let sql = format!(
        "INSERT INTO employee_contracts (org_id, employee_id, command_id, kind, start_date, wage_won, pay_unit, weekly_minutes, created_by) \
         VALUES ('{}', '{who}', gen_random_uuid(), 'PART_TIME', '{from}', 12000, 'HOURLY', {weekly}, '{}')",
        w.org, w.admin
    );
    seed(&w.owner, sql).await;
}

/// Five days from Monday recorded as `value` for one person.
async fn worked(w: &World, who: usize, value: &str) {
    let days = (0..5).map(|n| cell(w, who, MONDAY + Duration::days(n), value));
    record(w, days.collect()).await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_part_time_week_is_held_to_the_contract_and_the_overtime_the_law_adds(owner: PgPool) {
    let (w, me) = linked(owner).await;
    part_time(&w, w.people[0], date!(2026 - 01 - 01), 1800).await;
    // Forty hours recorded for both.
    unlink_hr(&w).await;
    worked(&w, 0, "=").await;
    worked(&w, 1, "=").await;
    let own = read(&w, me, "2026-10").await;
    let week = own.weeks.iter().find(|x| x.week_start == MONDAY).unwrap();
    // 30 contracted hours and 12 more; the warning stays four hours below the limit.
    assert_eq!(
        (week.standard_minutes, week.limit_minutes),
        (1800, Some(2520))
    );
    assert_eq!((week.worked_minutes, week.tone), (2400, Week52Tone::Warn));
    let watch = own_week(&w, me, MONDAY).await;
    assert_eq!(
        (watch.current_minutes, watch.tone),
        (2400, Week52Tone::Warn)
    );
    assert_eq!(
        watched(&w, w.people[0], MONDAY).await.tone,
        Week52Tone::Warn,
        "40 hours of the part-timer's 42"
    );
    assert_eq!(watched(&w, w.people[1], MONDAY).await.tone, Week52Tone::Ok);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_part_timer_hired_midweek_is_held_to_the_contract_from_the_first_day(owner: PgPool) {
    let (w, me) = linked(owner).await;
    let hired = MONDAY + Duration::days(2);
    let sql = format!(
        "UPDATE employment_assignments SET valid_from = '{hired}' WHERE employee_id = '{who}'; \
         UPDATE employees SET hire_date = '{hired}', hire_on = '{hired}' WHERE id = '{who}'",
        who = w.people[0]
    );
    seed(&w.owner, sql).await;
    part_time(&w, w.people[0], hired, 1800).await;
    let own = read(&w, me, "2026-10").await;
    let week = own.weeks.iter().find(|x| x.week_start == MONDAY).unwrap();
    assert_eq!(week.limit_minutes, Some(2520));
    let days = (2..5).map(|n| cell(&w, 0, MONDAY + Duration::days(n), "6-21"));
    record(&w, days.collect()).await;
    let row = watched(&w, w.people[0], MONDAY).await;
    assert_eq!((row.current_minutes, row.tone), (2520, Week52Tone::Danger));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_recorded_week_leaves_out_breaks(owner: PgPool) {
    let (w, me) = linked(owner).await;
    record(&w, vec![cell(&w, 0, MONDAY, "=")]).await;
    clocks(&w, 0, MONDAY, &[("CLOCK_IN", 540), ("CLOCK_OUT", 1080)]).await;
    let week = own_week(&w, me, MONDAY).await;
    assert_eq!(week.current_minutes, 480, "nine hours there, eight worked");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_coming_week_holds_its_schedule(owner: PgPool) {
    let (w, me) = linked(owner).await;
    let first = future();
    let monday = first - Duration::days(first.weekday().number_days_from_monday().into());
    let coming = own_week(&w, me, monday).await;
    let month = read(&w, me, &first.to_string()[..7]).await;
    let shown = month.weeks.iter().find(|x| x.week_start == monday).unwrap();
    assert_eq!(coming.current_minutes, 0);
    assert_eq!(coming.projected_minutes, i64::from(shown.projected_minutes));
    assert!(
        coming.projected_minutes > 0,
        "the schedule is still to come"
    );
}

/// The register's hours and the tenant's warning in force on the week's Monday decide the tone,
/// and a missing or impossible one never reports a safe week.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_own_week_takes_the_limits_in_force_on_its_monday(owner: PgPool) {
    let (w, me) = linked(owner).await;
    worked(&w, 0, "9-19").await;
    let tone = || async {
        let own = own_week(&w, me, MONDAY).await.tone;
        assert_eq!(watched(&w, w.people[0], MONDAY).await.tone, own);
        own
    };
    assert_eq!(tone().await, Week52Tone::Ok, "45 hours of 52");
    // Monday 00:00 in Korea is in force; the next second belongs to a later warning.
    let warn = |hours: u8, from: &str| {
        format!(
            "INSERT INTO tenant_setting_overrides(org_id,key,value,effective_from,set_by,reason_code,direction) \
             VALUES('{}','attendance.week52.warn_hours','{hours}','{from}','{}','X','tighten');",
            w.org, w.admin
        )
    };
    let later = warn(46, "2026-10-25T15:00:01Z");
    seed(&w.owner, warn(45, "2026-10-25T15:00:00Z") + &later).await;
    assert_eq!(tone().await, Week52Tone::Warn);
    for (standard, overtime, expected) in [
        (40_i64, 5_i64, Week52Tone::Danger),
        (0, 100, Week52Tone::Unknown),
        (46, 12, Week52Tone::Unknown),
        (40, 12, Week52Tone::Warn),
    ] {
        sqlx::query("UPDATE statutory_rules SET value_num=CASE code WHEN 'WEEKLY_STANDARD_HOURS' THEN $1 ELSE $2 END WHERE code IN ('WEEKLY_STANDARD_HOURS','WEEKLY_OVERTIME_MAX_HOURS') AND effective_from='2026-10-08'")
            .bind(standard).bind(overtime).execute(&w.owner).await.unwrap();
        assert_eq!(tone().await, expected, "{standard} and {overtime}");
    }
    let later = own_week(&w, me, date!(2028 - 01 - 03)).await;
    assert_eq!(later.tone, Week52Tone::Unknown, "past the register's dates");
    for code in ["WEEKLY_OVERTIME_MAX_HOURS", "WEEKLY_STANDARD_HOURS"] {
        let gone: Vec<serde_json::Value> = sqlx::query_scalar(
            "DELETE FROM statutory_rules WHERE code=$1 RETURNING to_jsonb(statutory_rules.*)",
        )
        .bind(code)
        .fetch_all(&w.owner)
        .await
        .unwrap();
        assert_eq!(tone().await, Week52Tone::Unknown, "no {code}");
        sqlx::query("INSERT INTO statutory_rules SELECT * FROM jsonb_populate_recordset(NULL::statutory_rules,$1)")
            .bind(serde_json::json!(gone)).execute(&w.owner).await.unwrap();
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_coming_week_projects_the_schedule_and_the_overtime_approved_for_it(owner: PgPool) {
    let (w, me) = linked(owner).await;
    let month = future();
    let name = month.to_string()[..7].to_owned();
    let mut days = read(&w, me, &name)
        .await
        .days
        .into_iter()
        .filter(|d| d.date >= month && d.plan.kind == DayKind::Work)
        .map(|d| d.date);
    let (first, second) = (days.next().unwrap(), days.next().unwrap());
    decide(
        &w,
        first,
        OvertimeAction::PriorApproved,
        (1080, 1200),
        "Month-end close",
        None,
    )
    .await;
    decide(
        &w,
        second,
        OvertimeAction::PriorRejected,
        (1080, 1140),
        "No work order",
        None,
    )
    .await;
    part_time(&w, w.people[0], date!(2026 - 01 - 01), 1800).await;

    let own = read(&w, me, &name).await;
    let day = on(&own, first);
    assert_eq!(
        (day.expected_minutes, day.planned_overtime_minutes),
        (600, 120)
    );
    assert_eq!(on(&own, second).expected_minutes, 480);
    for week in &own.weeks {
        let last = week.week_start + Duration::days(6);
        let expected: u32 = own
            .days
            .iter()
            .filter(|d| (week.week_start..=last).contains(&d.date))
            .map(|d| d.expected_minutes)
            .sum();
        assert_eq!((week.worked_minutes, week.projected_minutes), (0, expected));
        assert_eq!(
            week.standard_minutes, 1800,
            "a part-time contract's own hours"
        );
    }
    let rows: Vec<_> = own
        .overtime
        .iter()
        .map(|o| (o.date, o.status, o.reason.as_deref()))
        .collect();
    use OwnOvertimeStatus as S;
    assert_eq!(
        rows,
        [
            (second, S::Rejected, Some("No work order")),
            (first, S::Approved, Some("Month-end close")),
        ]
    );
}
