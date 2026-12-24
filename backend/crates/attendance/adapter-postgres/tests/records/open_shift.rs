// SPDX-License-Identifier: LicenseRef-Proprietary
//! A clock-in with no clock-out is judged by the planned end of its shift, and clock times nobody
//! has recorded as a day warn before the week is over the limit: the same for the person and for
//! whoever watches the week.
use console_attendance_adapter_postgres::open_shift;
use console_attendance_application::own_month::{OpenShift, OwnClock};
use console_attendance_application::{UncountedDay, Week52Tone};
use console_attendance_domain::records::Mark;
use console_kernel_core::OrgId;
use console_platform_db::with_org_conn;
use console_platform_test_support::runtime_role_pool;
use sqlx::PgPool;
use time::{Date, Duration, OffsetDateTime, macros::date};

use super::own_limits::own_week;
use super::own_month::{linked, on, read, record};
use super::own_uncounted::{clocks, times};
use super::save::cell;
use super::support::{TestReads, World, seed, today};
use super::watched_week::{monday_of, watched};

async fn open(w: &World) -> Option<OpenShift> {
    let (org, who) = (w.org, w.people[0]);
    let pool = runtime_role_pool(&w.owner).await;
    with_org_conn::<_, _, console_attendance_adapter_postgres::AttendanceStoreError>(
        &pool,
        OrgId::from_uuid(org),
        move |tx| Box::pin(async move { open_shift(tx, org, who).await }),
    )
    .await
    .unwrap()
}

fn uncounted(date: Date, mark: Mark, clock: Option<OwnClock>) -> UncountedDay {
    let clock = clock.unwrap();
    UncountedDay { date, mark, clock }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn five_long_days_nobody_recorded_warn_and_are_never_zero_hours(owner: PgPool) {
    let (w, me) = linked(owner).await;
    let monday = date!(2026 - 10 - 12);
    let days = [0, 1, 2, 3, 4].map(|n| monday + Duration::days(n));
    let eight_to_nine = times(480, 1260, 780);
    for day in days {
        clocks(&w, 0, day, &[("CLOCK_IN", 480), ("CLOCK_OUT", 1260)]).await;
        clocks(&w, 1, day, &[("CLOCK_IN", 540), ("CLOCK_OUT", 1020)]).await;
    }
    let row = watched(&w, w.people[0], monday).await;
    assert_eq!(row.tone, Week52Tone::Warn, "65 hours clocked");
    assert_eq!((row.current_minutes, row.clocked_minutes), (0, 3900));
    let named = days.map(|day| uncounted(day, Mark::NoRecord, eight_to_nine));
    assert_eq!(row.uncounted, named);
    let own = own_week(&w, me, monday).await;
    assert_eq!((own.tone, own.uncounted_days), (Week52Tone::Warn, 5));
    // Forty clocked hours could not take the week over, but nobody says it is safe either.
    let short = watched(&w, w.people[1], monday).await;
    assert_eq!(
        (short.tone, short.clocked_minutes),
        (Week52Tone::Unknown, 2400)
    );

    // The person's month shows the clock times where the day is entered, until a record takes them in.
    let month = async || {
        let hr = w.hr();
        let month = w.store.person_month(&hr, w.people[0], "2026-10".into());
        let days = month.await.unwrap().days;
        days.into_iter().find(|d| d.date == monday).unwrap()
    };
    assert_eq!(month().await.clock, eight_to_nine);
    record(&w, vec![cell(&w, 0, monday, "8-21")]).await;
    assert_eq!(month().await.clock, None);
    let row = watched(&w, w.people[0], monday).await;
    assert_eq!((row.clocked_minutes, row.uncounted.len()), (3120, 4));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn yesterdays_forgotten_clock_out_is_missing_today_for_both(owner: PgPool) {
    let (w, me) = linked(owner).await;
    let yesterday = today() - Duration::days(1);
    clocks(&w, 0, yesterday, &[("CLOCK_IN", 480)]).await;
    let row = watched(&w, w.people[0], monday_of(yesterday)).await;
    let clocked_in = Some(OwnClock {
        in_minutes: Some(480),
        ..OwnClock::default()
    });
    let forgotten = uncounted(yesterday, Mark::MissingOut, clocked_in);
    assert_eq!(row.uncounted, [forgotten]);
    let own = read(&w, me, &yesterday.to_string()[..7]).await;
    assert!(on(&own, yesterday).missing_out);
    let left = OpenShift {
        work_date: yesterday,
        missing_out: true,
        over: true,
    };
    assert_eq!(open(&w).await, Some(left));

    // Recorded for them since: nothing is missing, and the next record is a clock-in.
    record(&w, vec![cell(&w, 0, yesterday, "8-17")]).await;
    let settled = OpenShift {
        missing_out: false,
        ..left
    };
    assert_eq!(open(&w).await, Some(settled));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_second_clock_in_is_a_shift_of_its_own_whatever_the_day_has_recorded(owner: PgPool) {
    let (w, me) = linked(owner).await;
    let kst = OffsetDateTime::now_utc() + Duration::hours(9);
    let now = i64::from(kst.hour()) * 60 + i64::from(kst.minute());
    // Called in again a minute ago, or before midnight: long after the first clock-in of that date.
    let (day, again) = if now >= 900 {
        (today(), now - 1)
    } else {
        (today() - Duration::days(1), 1439)
    };
    let events = [("CLOCK_IN", 0), ("CLOCK_OUT", 1), ("CLOCK_IN", again)];
    clocks(&w, 0, day, &events).await;
    let at_work = OpenShift {
        work_date: day,
        missing_out: false,
        over: false,
    };
    assert_eq!(open(&w).await, Some(at_work));
    let own = read(&w, me, &day.to_string()[..7]).await;
    assert!(!on(&own, day).missing_out);

    // Their day was entered while they are still there.
    record(&w, vec![cell(&w, 0, day, "0:00-8")]).await;
    assert_eq!(open(&w).await, Some(at_work));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_night_planned_past_midnight_is_still_at_work(owner: PgPool) {
    let (w, me) = linked(owner).await;
    let yesterday = today() - Duration::days(1);
    // Work approved from 22:00 until the end of today, so it is under way whenever this runs.
    let sql = format!(
        "INSERT INTO attendance_overtime_approvals (org_id,employee_id,work_date,from_minutes,to_minutes,approver_employee_id,method_code,evidence,recorded_by,recorded_at,decision_kind,decision_reason,idempotency_key,request_fingerprint) \
         VALUES ('{org}','{who}','{yesterday}',1320,2880,'{other}','IN_APP','[]','{by}','2026-10-05T01:00:00Z','PRIOR_APPROVED','Night cover','night-cover-tonight',repeat('a',64))",
        org = w.org,
        who = w.people[0],
        other = w.people[1],
        by = w.admin
    );
    seed(&w.owner, sql).await;
    // Clocked in for the day shift before it: without the approval that one would have ended long ago.
    clocks(&w, 0, yesterday, &[("CLOCK_IN", 480)]).await;
    let row = watched(&w, w.people[0], monday_of(yesterday)).await;
    assert_eq!(row.uncounted[0].mark, Mark::NoRecord);
    let own = read(&w, me, &yesterday.to_string()[..7]).await;
    assert!(!on(&own, yesterday).missing_out);
    let night = OpenShift {
        work_date: yesterday,
        missing_out: false,
        over: false,
    };
    assert_eq!(open(&w).await, Some(night));
    clocks(&w, 0, yesterday, &[("CLOCK_OUT", 1441)]).await;
    assert_eq!(open(&w).await, None);
}
