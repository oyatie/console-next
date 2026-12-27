// SPDX-License-Identifier: LicenseRef-Proprietary
//! Clock events that came once their day was closed: HR sees them until a record holds the day, and
//! the person where pay may change by them.
use console_attendance_adapter_postgres::{GridQuery, waits_for_hr};
use console_attendance_application::records_read::{ClockDifference, MonthGrid};
use console_attendance_domain::records::Mark;
use sqlx::PgPool;
use time::macros::{date, offset};
use time::{Date, Duration, OffsetDateTime};
use uuid::Uuid;

use super::after_close_pay::paid_monthly;
use super::closed_month::{lock_september, unlock};
use super::own_month::{linked, on, read, record, unlink_hr};
use super::own_uncounted::{clocks, clocks_stored};
use super::save::cell;
use super::support::{TestReads, World, seed};
use super::thresholds::{seed_override, seed_override_from};

const FRIDAY: Date = date!(2026 - 09 - 25);
pub(super) const MONDAY: Date = date!(2026 - 09 - 28);

pub(super) fn later(days: i64) -> Date {
    MONDAY + Duration::days(days)
}

/// September as the board shows it, and the days of everyone on it that were clocked after a close.
pub(super) async fn board(w: &World) -> (MonthGrid, Vec<(Uuid, Date, ClockDifference)>) {
    let query = GridQuery {
        month: "2026-09".into(),
        limit: 100,
        ..Default::default()
    };
    let grid = w.store.month_grid(&w.hr(), query).await.unwrap();
    let marked = grid.rows.iter().flat_map(|r| {
        r.cells.iter().filter_map(|c| {
            let late = unnamed(c.clock_difference?, c.entry_id);
            Some((r.employee_id, c.date, late))
        })
    });
    let marked = marked.collect();
    (grid, marked)
}

/// Without the id of the record that leaves minutes out, which is the day's own.
fn unnamed(late: ClockDifference, entry: Option<Uuid>) -> ClockDifference {
    assert!(late.entry_id.is_none() || late.entry_id == entry);
    ClockDifference {
        entry_id: None,
        ..late
    }
}

pub(super) async fn org_tx(w: &World) -> sqlx::Transaction<'static, sqlx::Postgres> {
    let mut tx = w.owner.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_org', $1, true)")
        .bind(w.org.to_string())
        .execute(tx.as_mut())
        .await
        .unwrap();
    tx
}

/// September closed for the whole company, with the payroll lock that comes with it.
pub(super) async fn close_september(w: &World) -> Uuid {
    let lock = lock_september(w).await;
    let close = format!(
        "INSERT INTO attendance_month_closes (org_id, month, checks, attested_by, period_lock_id) \
         VALUES ('{}', '2026-09-01', '{{}}', '{}', '{lock}')",
        w.org, w.admin
    );
    seed(&w.owner, close).await;
    lock
}

/// September closed at 08:00 on the 28th.
pub(super) async fn locked_on_monday(w: &World) -> Uuid {
    let lock = close_september(w).await;
    let locked =
        format!("UPDATE period_locks SET locked_at='2026-09-28 08:00+09' WHERE id='{lock}'");
    seed(&w.owner, locked).await;
    lock
}

pub(super) fn at(day: Date, minute: i64) -> OffsetDateTime {
    (day.midnight() + Duration::minutes(minute)).assume_offset(offset!(+9))
}

/// Days clocked past `minute` of a day: the clock helper stores each event half a minute after it.
pub(super) fn clock_difference(
    day: Date,
    minute: i64,
    owed: bool,
    left_out_minutes: Option<u32>,
) -> ClockDifference {
    ClockDifference {
        owed,
        clocked_at: at(day, minute) + Duration::seconds(30),
        entry_id: None,
        left_out_minutes,
        short_minutes: None,
        time_missing: left_out_minutes.is_none(),
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn days_clocked_after_the_lock_are_named_until_they_are_recorded(owner: PgPool) {
    let (w, me) = linked(owner).await;
    paid_monthly(&w).await;
    clocks(&w, 0, FRIDAY, &[("CLOCK_IN", 540), ("CLOCK_OUT", 1080)]).await;
    clocks(&w, 0, MONDAY, &[("CLOCK_IN", 535), ("CLOCK_OUT", 1082)]).await;
    clocks(&w, 0, later(1), &[("CLOCK_IN", 540), ("CLOCK_OUT", 1200)]).await;
    clocks(&w, 0, later(2), &[("CLOCK_IN", 540)]).await;
    let (grid, marked) = board(&w).await;
    let counted = |grid: MonthGrid| {
        let s = grid.summary.unwrap();
        let left = s.clock_difference_unpaid_minutes;
        let rest = (s.clock_difference_as_scheduled_days, left);
        (s.clock_difference_people, s.clock_difference_days, rest)
    };
    assert_eq!((counted(grid), marked), ((0, 0, (0, 0)), vec![]));

    // Pay may change where the clock runs past the schedule by more than the company takes notice
    // of, and where nobody knows.
    seed_override(&w, "attendance.excess.notice_minutes", None, 10, false).await;
    let lock = locked_on_monday(&w).await;
    let own = read(&w, me, "2026-09").await;
    let late = [FRIDAY, MONDAY, later(1), later(2)].map(|day| on(&own, day).waits_for_hr);
    assert_eq!(late, [false, false, true, true]);
    assert!(on(&own, MONDAY).clock.is_some());
    let person = w.people[0];
    // The minutes in nobody's pay are listed: five before the start and two past the end.
    let days = [
        (1082, false, Some(7)),
        (1200, true, Some(120)),
        (540, true, None),
    ];
    let days = days.into_iter().zip(0..).map(|((last, owed, out), n)| {
        let day = later(n);
        (person, day, clock_difference(day, last, owed, out))
    });
    let days: Vec<_> = days.collect();
    let (grid, marked) = board(&w).await;
    let marks = |grid: &MonthGrid| {
        let row = grid.rows.iter().find(|r| r.employee_id == person).unwrap();
        let of = |day| row.cells.iter().find(|c| c.date == day).unwrap();
        [MONDAY, later(1)].map(|day| of(day).marks.contains(&Mark::NoRecord))
    };
    assert_eq!(
        marks(&grid),
        [false, true],
        "nothing is left to record for one as scheduled"
    );
    assert_eq!((counted(grid), marked), ((1, 2, (1, 127)), days.clone()));

    // Reopened, they still wait for a record; the one recorded is a day like any other.
    // A number that the company sets later is for the closes after it.
    let notice = "attendance.excess.notice_minutes";
    seed_override_from(&w, notice, None, 0, "'2026-10-01'").await;
    unlock(&w, lock, OffsetDateTime::now_utc() + Duration::hours(1)).await;
    let (grid, marked) = board(&w).await;
    assert_eq!(marks(&grid), [true, true], "each can be recorded now");
    assert_eq!((counted(grid), marked), ((1, 2, (1, 127)), days.clone()));
    unlink_hr(&w).await;
    record(&w, vec![cell(&w, 0, later(1), "9:00-20:00")]).await;
    let (grid, marked) = board(&w).await;
    let left = vec![days[0], days[2]];
    assert_eq!((counted(grid), marked), ((1, 1, (1, 7)), left));
    assert!(!on(&read(&w, me, "2026-09").await, later(1)).waits_for_hr);
}

/// Fixed monthly pay takes off for time not worked, so a day clocked short of its plan is asked
/// about like one past it: gone at noon, or away in between.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_day_clocked_short_of_its_plan_is_not_as_scheduled(owner: PgPool) {
    let (w, me) = linked(owner).await;
    paid_monthly(&w).await;
    seed_override(&w, "attendance.excess.notice_minutes", None, 10, false).await;
    locked_on_monday(&w).await;
    let away = [
        ("CLOCK_IN", 540),
        ("CLOCK_OUT", 720),
        ("CLOCK_IN", 1020),
        ("CLOCK_OUT", 1080),
    ];
    clocks(&w, 0, MONDAY, &[("CLOCK_IN", 540), ("CLOCK_OUT", 720)]).await;
    clocks(&w, 0, later(1), &away).await;
    clocks(&w, 0, later(2), &[("CLOCK_IN", 550), ("CLOCK_OUT", 1080)]).await;
    let (grid, marked) = board(&w).await;
    let short = [(720, Some(300)), (1080, Some(240)), (1080, None)].into_iter();
    let days = short.zip(0..).map(|((last, short_minutes), n)| {
        let late = ClockDifference {
            short_minutes,
            ..clock_difference(later(n), last, short_minutes.is_some(), Some(0))
        };
        (w.people[0], later(n), late)
    });
    assert_eq!(marked, days.collect::<Vec<_>>());
    let row = grid.rows.iter().find(|r| r.employee_id == w.people[0]);
    let open = row.unwrap().cells.iter().filter(|c| c.date >= MONDAY);
    let open = open.map(|c| c.marks.contains(&Mark::NoRecord));
    assert_eq!(open.collect::<Vec<_>>(), [true, true, false]);
    let own = read(&w, me, "2026-09").await;
    let own = [0, 1, 2].map(|n| on(&own, later(n)).waits_for_hr);
    assert_eq!(own, [true, true, false]);
}

/// A close took in what was stored by then, whenever it happened.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_press_from_before_the_lock_that_was_stored_after_it_waits(owner: PgPool) {
    let (w, me) = linked(owner).await;
    paid_monthly(&w).await;
    let wednesday = later(-5);
    clocks(&w, 0, wednesday, &[("CLOCK_IN", 540)]).await;
    clocks_stored(&w, 0, wednesday, &[("CLOCK_OUT", 1080)], 5 * 1440).await;
    locked_on_monday(&w).await;
    let late = clock_difference(MONDAY, 1080, false, Some(0));
    assert_eq!(board(&w).await.1, [(w.people[0], wednesday, late)]);
    assert!(
        on(&read(&w, me, "2026-09").await, wednesday)
            .clock
            .is_some()
    );
}

/// One day of the first person's: its clock events, what was recorded for it and when, when the
/// month was locked, all in minutes after its midnight, and, if it waits for HR, whether pay may change
/// and how many minutes the record leaves out, or the schedule where there is none.
type Late = Option<(bool, u32)>;
type Case<'a> = (&'a str, Date, [i64; 2], Option<(&'a str, i64)>, i64, Late);

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_day_waits_when_a_closed_record_leaves_minutes_out(owner: PgPool) {
    let (mut w, me) = linked(owner).await;
    paid_monthly(&w).await;
    unlink_hr(&w).await;
    w.store = w.store.clone().with_declared_hours(true);
    seed_override(&w, "attendance.excess.notice_minutes", None, 10, false).await;
    let day = |n| date!(2026 - 08 - 31) + Duration::days(n);
    let (planned, late) = ([540, 1080], [540, 1260]);
    #[rustfmt::skip]
    let cases: [Case; 17] = [
        ("as planned, left late", day(1), late, Some(("=", 570)), 600, Some((true, 180))),
        ("as planned, left on time", day(2), planned, Some(("=", 570)), 600, None),
        ("as planned, within the notice", day(3), [540, 1088], Some(("=", 570)), 600, Some((false, 8))),
        ("as planned, came an hour early", day(22), [480, 1080], Some(("=", 570)), 600, Some((false, 60))),
        ("a night begun before the lock", day(4), [1320, 1860], None, 1740, Some((true, 540))),
        ("a clock-out remembered after the lock", day(7), [540, 1980], Some(("=", 1100)), 1920, Some((true, 900))),
        ("absent, came after all", day(8), [780, 1080], Some(("x", 570)), 600, Some((true, 300))),
        ("clocked in only, left later", day(9), planned, Some(("9-", 570)), 600, Some((false, 0))),
        ("eight hours typed, left on time", day(10), planned, Some(("8h", 570)), 600, None),
        ("eight hours typed, left late", day(11), late, Some(("8h", 570)), 600, Some((true, 180))),
        ("at work elsewhere, left on time", day(14), planned, Some(("o", 570)), 600, None),
        ("at work elsewhere, left late", day(15), late, Some(("o", 570)), 600, Some((true, 180))),
        ("no record, locked that evening", day(16), planned, None, 1140, Some((false, 0))),
        ("recorded since", day(17), late, Some(("=", 1300)), 600, Some((true, 180))),
        ("recorded since with all of it", day(21), late, Some(("9-21", 1300)), 600, None),
        ("left late before the lock", day(18), late, Some(("=", 570)), 1300, None),
        ("a night across the month's end", day(30), [1320, 1860], None, 1740, Some((true, 540))),
    ];
    let recorded = cases.iter().filter_map(|c| Some(cell(&w, 0, c.1, c.3?.0)));
    record(&w, recorded.collect()).await;
    let lock = close_september(&w).await;
    for (name, day, [came, left], recorded, locked, expected) in cases {
        clocks(&w, 0, day, &[("CLOCK_IN", came), ("CLOCK_OUT", left)]).await;
        let bare = recorded.is_none();
        let recorded = recorded.map_or(0, |(_, minute)| minute);
        let times = format!(
            "UPDATE attendance_entries SET created_at='{}' WHERE work_date='{day}'; \
             UPDATE period_locks SET locked_at='{}' WHERE id='{lock}'",
            at(day, recorded),
            at(day, locked)
        );
        seed(&w.owner, times).await;
        let (waits, owed) = (expected.is_some(), expected.is_some_and(|x| x.0));
        // Work at night in place of the day leaves all of the day's plan open.
        let short_minutes = (came == 1320).then_some(480);
        let expected = expected.map(|(owed, out)| ClockDifference {
            short_minutes,
            ..clock_difference(day, left, owed, Some(out))
        });
        let marked = board(&w).await.1;
        let marked = marked.iter().find(|x| (x.0, x.1) == (w.people[0], day));
        assert_eq!(marked.map(|x| x.2), expected, "HR's mark: {name}");
        let hr = w.hr();
        let month = w.store.person_month(&hr, w.people[0], "2026-09".into());
        let month = month.await.unwrap();
        let shown = month.days.iter().find(|d| d.date == day).unwrap();
        let entry = shown.entry.as_ref().map(|e| e.id);
        let late = shown.clock_difference.map(|late| unnamed(late, entry));
        assert_eq!(
            (late, shown.clock.is_some()),
            (expected, waits),
            "the day for HR: {name}"
        );
        assert_eq!(
            shown.marks.contains(&Mark::NoRecord),
            bare && owed,
            "the marks: {name}"
        );
        let own = read(&w, me, "2026-09").await;
        let own = on(&own, day);
        let shown = (own.waits_for_hr, own.clock.is_some(), own.missing_out);
        assert_eq!(shown, (owed, waits, false), "the person's page: {name}");
        let stands = entry.is_some() && !owed && name != "clocked in only, left later";
        let left_out = expected.filter(|_| stands).and_then(|x| x.left_out_minutes);
        assert_eq!(own.left_out_minutes, left_out, "left out of it: {name}");
        let mut tx = org_tx(&w).await;
        let pressed = at(day, left) + Duration::seconds(30);
        let receipt = waits_for_hr(&mut tx, w.org, w.people[0], pressed).await;
        assert_eq!(receipt.unwrap(), owed, "the receipt: {name}");
    }
}

/// A workplace's close makes no payroll lock and closes only the days of the people placed there.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_workplace_close_covers_the_people_of_that_workplace(owner: PgPool) {
    let (w, me) = linked(owner).await;
    let sunday = later(-1);
    for who in [0, 2] {
        clocks(&w, who, FRIDAY, &[("CLOCK_IN", 540), ("CLOCK_OUT", 1080)]).await;
        clocks(&w, who, sunday, &[("CLOCK_IN", 1320), ("CLOCK_OUT", 1860)]).await;
        clocks(&w, who, MONDAY, &[("CLOCK_IN", 1080)]).await;
    }
    let close = format!(
        "INSERT INTO attendance_month_closes (org_id, month, branch_id, checks, attested_by, closed_at) \
         VALUES ('{}', '2026-09-01', '{}', '{{}}', '{}', '2026-09-28 05:00+09')",
        w.org, w.branches[0], w.admin
    );
    seed(&w.owner, close).await;
    let person = w.people[0];
    let marked = board(&w).await.1.into_iter().map(|x| (x.0, x.1));
    assert_eq!(
        marked.collect::<Vec<_>>(),
        [(person, sunday), (person, MONDAY)],
        "nobody of the other workplace, and not the day before the close"
    );
    assert!(on(&read(&w, me, "2026-09").await, sunday).waits_for_hr);
}
