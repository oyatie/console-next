// SPDX-License-Identifier: LicenseRef-Proprietary
//! The manager's weekly list counts each person's week as the person's own month counts it, and
//! one person's odd day changes nothing on the other rows.
use console_attendance_adapter_postgres::BoardReadAccess;
use console_attendance_application::own_month::OwnClock;
use console_attendance_application::{AcknowledgeWeek52, UncountedDay, Week52Read, Week52Tone};
use console_attendance_domain::records::Mark;
use sqlx::PgPool;
use time::{Date, Duration, OffsetDateTime, macros::date};
use uuid::Uuid;

use super::own_limits::own_week;
use super::own_month::{linked, record, unlink_hr};
use super::own_uncounted::clocks;
use super::save::cell;
use super::support::{World, future, seed, today};

/// One person's row of the manager's list.
pub(super) async fn watched(w: &World, who: Uuid, monday: Date) -> Week52Read {
    let rows = w
        .store
        .week52_inputs(&w.hr(), monday, None, |_| {
            Box::pin(async { Ok(Box::new(|_| Ok(true)) as BoardReadAccess) })
        })
        .await;
    let mut rows = rows.unwrap().into_iter();
    rows.find(|r| r.employee_id == who).unwrap()
}

pub(super) fn monday_of(date: Date) -> Date {
    date - Duration::days(date.weekday().number_days_from_monday().into())
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_managers_row_is_the_persons_own_week(owner: PgPool) {
    let (w, me) = linked(owner).await;
    let past = date!(2026 - 10 - 26);
    let nine_to_six = [("CLOCK_IN", 540), ("CLOCK_OUT", 1080)];
    record(&w, vec![cell(&w, 0, past, "=")]).await;
    clocks(&w, 0, past, &nine_to_six).await;
    let coming = monday_of(future());
    for (monday, current) in [(past, 480), (coming, 0)] {
        let (own, row) = (
            own_week(&w, me, monday).await,
            watched(&w, w.people[0], monday).await,
        );
        assert_eq!(row.current_minutes, current, "no break is counted");
        assert_eq!(
            (row.current_minutes, row.projected_minutes, row.tone),
            (own.current_minutes, own.projected_minutes, own.tone),
            "{monday}"
        );
    }
    let ahead = watched(&w, w.people[0], coming).await.projected_minutes;
    assert!(ahead > 0, "the schedule is still to come");

    let sql = format!(
        "UPDATE employees SET home_branch_id = '{}' WHERE id = '{}'",
        w.branches[0], w.people[0]
    );
    seed(&w.owner, sql).await;
    let command = AcknowledgeWeek52 {
        employee_id: w.people[0],
        week_start: past,
    };
    let done = w.store.acknowledge_week52(&w.hr(), command).await.unwrap();
    for (monday, at) in [(past, Some(done.acknowledged_at)), (coming, None)] {
        let row = watched(&w, w.people[0], monday).await;
        assert_eq!(row.acknowledged_at, at, "{monday}");
    }
}

/// Being at work now is no fault: it is neither named nor doubted.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn someone_at_work_now_is_an_ordinary_row(owner: PgPool) {
    let (w, _) = linked(owner).await;
    // Clocked in this minute, whatever the plan says of it.
    let now = OffsetDateTime::now_utc() + Duration::hours(9);
    let minute = i64::from(now.hour()) * 60 + i64::from(now.minute());
    clocks(&w, 0, today(), &[("CLOCK_IN", minute)]).await;
    let row = watched(&w, w.people[0], monday_of(today())).await;
    assert_eq!((row.tone, row.uncounted), (Week52Tone::Ok, vec![]));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_odd_day_is_named_on_its_own_row_and_the_others_stand(owner: PgPool) {
    let (w, _) = linked(owner).await;
    unlink_hr(&w).await;
    let monday = date!(2026 - 10 - 12);
    let day = |n| monday + Duration::days(n);
    record(
        &w,
        vec![cell(&w, 0, day(0), "="), cell(&w, 1, day(4), "9-")],
    )
    .await;
    // In twice, in and never out, and out alone: none of them pairs up.
    clocks(&w, 1, day(0), &[("CLOCK_IN", 540), ("CLOCK_IN", 541)]).await;
    clocks(&w, 1, day(2), &[("CLOCK_IN", 540), ("CLOCK_OUT", 1080)]).await;
    clocks(&w, 1, day(3), &[("CLOCK_OUT", 1080)]).await;
    // Placed nowhere until Wednesday.
    let sql = format!(
        "UPDATE employment_assignments SET valid_from = '{}' WHERE employee_id = '{}'",
        day(2),
        w.people[2]
    );
    seed(&w.owner, sql).await;
    clocks(&w, 2, day(1), &[("CLOCK_IN", 540), ("CLOCK_OUT", 1080)]).await;

    let clocked = |in_minutes, out_minutes, clocked_minutes| OwnClock {
        in_minutes,
        out_minutes,
        clocked_minutes,
        ..OwnClock::default()
    };
    let nine_to_six = clocked(Some(540), Some(1080), 540);
    let named = |days: &[(i64, Mark, OwnClock)]| -> Vec<UncountedDay> {
        let days = days.iter();
        days.map(|(n, mark, clock)| UncountedDay {
            date: day(*n),
            mark: *mark,
            clock: *clock,
        })
        .collect()
    };
    for (who, current, tone, uncounted) in [
        (0, 480, Week52Tone::Ok, named(&[])),
        (
            1,
            0,
            Week52Tone::Unknown,
            named(&[
                (0, Mark::MissingOut, clocked(Some(540), None, 0)),
                (2, Mark::NoRecord, nine_to_six),
                (3, Mark::NoRecord, clocked(None, Some(1080), 0)),
                (4, Mark::MissingOut, clocked(Some(540), None, 0)),
            ]),
        ),
        (
            2,
            0,
            Week52Tone::Unknown,
            named(&[(1, Mark::NoRecord, nine_to_six)]),
        ),
    ] {
        let row = watched(&w, w.people[who], monday).await;
        assert_eq!(
            (row.current_minutes, row.tone, row.uncounted),
            (current, tone, uncounted),
            "{who}"
        );
    }
}
