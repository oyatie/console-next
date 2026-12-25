// SPDX-License-Identifier: LicenseRef-Proprietary
//! Clock-ins and clock-outs no record of the day has taken in yet: the person sees them on the
//! day, and no figure of the week passes for complete while there are any.
use console_attendance_application::Week52Tone;
use console_attendance_application::own_month::{OwnClock, OwnOvertimeStatus};
use sqlx::PgPool;
use time::{Date, Duration, macros::date};

use super::own_limits::own_week;
use super::own_month::{linked, on, read, record};
use super::save::cell;
use super::support::{World, seed, today};

/// Clock events of `who` at minutes after midnight of `day`, each on the date it happened.
pub(super) async fn clocks(w: &World, who: usize, day: Date, events: &[(&str, i64)]) {
    clocks_stored(w, who, day, events, 0).await;
}

/// The same, each stored `after` minutes after it happened.
pub(super) async fn clocks_stored(
    w: &World,
    who: usize,
    day: Date,
    events: &[(&str, i64)],
    after: i64,
) {
    for (kind, minute) in events {
        let date = day + Duration::days(minute / 1440);
        let (hour, minute) = (minute % 1440 / 60, minute % 60);
        let state = match *kind {
            "CLOCK_OUT" => "OFF_DUTY",
            "BUSINESS_TRIP" => "BUSINESS_TRIP",
            _ => "CLOCKED_IN",
        };
        let sql = format!(
            "INSERT INTO employee_attendance_records (org_id, employee_id, actor_user_id, kind, occurred_at, work_date, state_after, idempotency_key, created_at) \
             SELECT '{}', '{}', '{}', '{kind}', at, '{date}', '{state}', gen_random_uuid()::text, at + interval '{after} minutes' \
             FROM (SELECT timestamptz '{date} {hour:02}:{minute:02}:30+09' AS at) e",
            w.org, w.people[who], w.admin
        );
        seed(&w.owner, sql).await;
    }
}

pub(super) fn times(in_minutes: u16, out_minutes: u16, clocked: u32) -> Option<OwnClock> {
    Some(OwnClock {
        in_minutes: Some(in_minutes),
        out_minutes: Some(out_minutes),
        clocked_minutes: clocked,
        again_minutes: None,
    })
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_day_with_only_clock_times_shows_them_and_leaves_the_week_incomplete(owner: PgPool) {
    let (w, me) = linked(owner).await;
    let monday = date!(2026 - 10 - 12);
    let day = |n: i64| monday + Duration::days(n);
    record(&w, vec![cell(&w, 0, day(0), "=")]).await;
    clocks(&w, 0, day(0), &[("CLOCK_IN", 535), ("CLOCK_OUT", 1085)]).await;
    let lunch_out = [
        ("CLOCK_IN", 475),
        ("CLOCK_OUT", 720),
        ("CLOCK_IN", 780),
        ("CLOCK_OUT", 1148),
    ];
    clocks(&w, 0, day(1), &lunch_out).await;
    // Out after midnight: both belong to the night's own work date.
    clocks(&w, 0, day(2), &[("CLOCK_IN", 1320), ("CLOCK_OUT", 1800)]).await;
    clocks(&w, 0, day(4), &[("BUSINESS_TRIP", 540)]).await;

    let own = read(&w, me, "2026-10").await;
    let shown: Vec<_> = (0..5).map(|n| on(&own, day(n)).clock).collect();
    assert_eq!(
        shown,
        [
            None,
            times(475, 1148, 613),
            times(1320, 1800, 480),
            None,
            Some(OwnClock::default())
        ],
        "a recorded day shows its record instead"
    );
    let week = own.weeks.iter().find(|x| x.week_start == monday).unwrap();
    assert_eq!((week.worked_minutes, week.uncounted_days), (480, 3));
    assert_eq!(
        week.tone,
        Week52Tone::Unknown,
        "eight hours is not all of it"
    );
    let watch = own_week(&w, me, monday).await;
    assert_eq!(
        (watch.current_minutes, watch.uncounted_days, watch.tone),
        (480, 3, Week52Tone::Unknown)
    );

    let records = [1, 2, 4].map(|n| cell(&w, 0, day(n), "="));
    record(&w, records.into()).await;
    let own = read(&w, me, "2026-10").await;
    let week = own.weeks.iter().find(|x| x.week_start == monday).unwrap();
    assert_eq!((week.worked_minutes, week.uncounted_days), (1920, 0));
    assert_eq!(week.tone, Week52Tone::Ok);
}

/// Being at work now is no fault of the timeline: the week still reads, and says it is not all.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_week_reads_while_the_person_is_clocked_in(owner: PgPool) {
    let (w, me) = linked(owner).await;
    let now = today();
    let monday = now - Duration::days(now.weekday().number_days_from_monday().into());
    clocks(&w, 0, now, &[("CLOCK_IN", 0)]).await;
    let week = own_week(&w, me, monday).await;
    assert_eq!((week.current_minutes, week.uncounted_days), (0, 1));
    assert_eq!(week.tone, Week52Tone::Ok, "today is projected as scheduled");
    let own = read(&w, me, &now.to_string()[..7]).await;
    let today = on(&own, now);
    assert_eq!(
        today.clock,
        Some(OwnClock {
            in_minutes: Some(0),
            ..OwnClock::default()
        })
    );
}

/// Clock times on a day the person was placed nowhere are on no row, but the week still says
/// they are missing.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn clock_times_on_an_unplaced_day_are_still_said_to_be_missing(owner: PgPool) {
    let (w, me) = linked(owner).await;
    let monday = date!(2026 - 10 - 12);
    let sql = format!(
        "UPDATE employment_assignments SET valid_from = '{}' WHERE employee_id = '{}'",
        monday + Duration::days(1),
        w.people[0]
    );
    seed(&w.owner, sql).await;
    clocks(&w, 0, monday, &[("CLOCK_IN", 540), ("CLOCK_OUT", 1080)]).await;
    let own = read(&w, me, "2026-10").await;
    let week = own.weeks.iter().find(|x| x.week_start == monday).unwrap();
    assert_eq!(week.uncounted_days, 1);
    assert_eq!(own_week(&w, me, monday).await.uncounted_days, 1);
}

/// A day has one waiting row, and an hour already refused does not wait as well.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_day_waits_once_and_not_for_the_hour_already_refused(owner: PgPool) {
    let (w, me) = linked(owner).await;
    let (both_ends, refused) = (date!(2026 - 10 - 13), date!(2026 - 10 - 14));
    record(
        &w,
        vec![cell(&w, 0, both_ends, "8-20"), cell(&w, 0, refused, "9-20")],
    )
    .await;
    let sql = format!(
        "INSERT INTO attendance_overtime_approvals (org_id,employee_id,work_date,from_minutes,to_minutes,approver_employee_id,method_code,evidence,recorded_by,recorded_at,decision_kind,decision_reason,idempotency_key,request_fingerprint) \
         VALUES ('{org}','{who}','{refused}',1080,1140,'{other}','IN_APP','[]','{by}','2026-10-05T01:00:00Z','PRIOR_REJECTED','No work order','refused-before-work',repeat('a',64))",
        org = w.org,
        who = w.people[0],
        other = w.people[1],
        by = w.admin
    );
    seed(&w.owner, sql).await;
    let own = read(&w, me, "2026-10").await;
    let rows: Vec<_> = own
        .overtime
        .iter()
        .map(|o| (o.date, o.status, o.from_minutes, o.to_minutes, o.minutes))
        .collect();
    use OwnOvertimeStatus as S;
    assert_eq!(
        rows,
        [
            (both_ends, S::Waiting, None, None, 180),
            (refused, S::Waiting, Some(1140), Some(1200), 60),
            (refused, S::Rejected, Some(1080), Some(1140), 60),
        ]
    );
    let waiting = [both_ends, refused].map(|d| on(&own, d).waiting_minutes);
    assert_eq!(waiting, [180, 60]);
    assert_eq!(
        on(&own, refused).worked_minutes,
        Some(600),
        "both hours were worked"
    );
}
