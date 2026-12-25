// SPDX-License-Identifier: LicenseRef-Proprietary
//! Clock events that came once their day was closed: the person, HR and payroll see them as such
//! until a record holds the day.
use console_attendance_adapter_postgres::{GridQuery, LateDays, payroll_late_days, waits_for_hr};
use console_attendance_application::own_month::{LateDay, OwnClock};
use console_attendance_application::records_read::MonthGrid;
use sqlx::PgPool;
use time::macros::{date, offset};
use time::{Date, Duration, OffsetDateTime};
use uuid::Uuid;

use super::closed_month::{lock_september, unlock};
use super::own_month::{linked, on, read, record, unlink_hr};
use super::own_uncounted::{clocks, clocks_stored};
use super::save::cell;
use super::support::{TestReads, World, seed};
use super::thresholds::seed_override;

const FRIDAY: Date = date!(2026 - 09 - 25);
pub(super) const MONDAY: Date = date!(2026 - 09 - 28);

pub(super) fn later(days: i64) -> Date {
    MONDAY + Duration::days(days)
}

/// September as the board shows it, and the marked days of everyone on it.
pub(super) async fn board(w: &World) -> (MonthGrid, Vec<(Uuid, Date)>) {
    let query = GridQuery {
        month: "2026-09".into(),
        limit: 100,
        ..Default::default()
    };
    let grid = w.store.month_grid(&w.hr(), query).await.unwrap();
    let marked = grid.rows.iter().flat_map(|r| {
        let late = r.cells.iter().filter(|c| c.after_close);
        late.map(|c| (r.employee_id, c.date))
    });
    let marked = marked.collect();
    (grid, marked)
}

async fn org_tx(w: &World) -> sqlx::Transaction<'static, sqlx::Postgres> {
    let mut tx = w.owner.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_org', $1, true)")
        .bind(w.org.to_string())
        .execute(tx.as_mut())
        .await
        .unwrap();
    tx
}

/// September locked at 08:00 on the 28th.
pub(super) async fn locked_on_monday(w: &World) -> Uuid {
    let lock = lock_september(w).await;
    let locked =
        format!("UPDATE period_locks SET locked_at='2026-09-28 08:00+09' WHERE id='{lock}'");
    seed(&w.owner, locked).await;
    lock
}

/// What payroll reads of the first person's days.
pub(super) async fn payroll(w: &World, days: (Date, Date)) -> LateDays {
    let mut tx = org_tx(w).await;
    let late = payroll_late_days(&mut tx, w.org, days).await;
    late.unwrap().remove(&w.people[0]).unwrap_or_default()
}

pub(super) fn at(day: Date, minute: i64) -> OffsetDateTime {
    (day.midnight() + Duration::minutes(minute)).assume_offset(offset!(+9))
}

pub(super) fn late_day(
    came: u16,
    left: Option<u16>,
    stored_at: OffsetDateTime,
    owed: bool,
) -> LateDay {
    let clock = OwnClock {
        in_minutes: Some(came),
        out_minutes: left,
        clocked_minutes: left.map_or(0, |left| u32::from(left - came)),
        again_minutes: None,
    };
    LateDay {
        clock,
        stored_at: stored_at + Duration::seconds(30),
        owed,
        recorded: false,
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn days_clocked_after_the_lock_are_named_until_they_are_recorded(owner: PgPool) {
    let (w, me) = linked(owner).await;
    clocks(&w, 0, FRIDAY, &[("CLOCK_IN", 540), ("CLOCK_OUT", 1080)]).await;
    clocks(&w, 0, MONDAY, &[("CLOCK_IN", 535), ("CLOCK_OUT", 1082)]).await;
    clocks(&w, 0, later(1), &[("CLOCK_IN", 540), ("CLOCK_OUT", 1200)]).await;
    clocks(&w, 0, later(2), &[("CLOCK_IN", 540)]).await;
    let (grid, marked) = board(&w).await;
    let counted = |grid: MonthGrid| {
        let summary = grid.summary.unwrap();
        (summary.after_close_people, summary.after_close_days)
    };
    assert_eq!((counted(grid), marked), ((0, 0), vec![]));

    let lock = locked_on_monday(&w).await;
    let own = read(&w, me, "2026-09").await;
    let late = [FRIDAY, MONDAY, later(1), later(2)].map(|day| on(&own, day).after_close);
    assert_eq!(late, [false, true, true, true]);
    let person = w.people[0];
    let all: Vec<_> = (0..3).map(|n| (person, later(n))).collect();
    let (grid, marked) = board(&w).await;
    assert_eq!((counted(grid), marked), ((1, 3), all.clone()));

    // Money may be due where the clock runs past the schedule by more than the company takes
    // notice of, and where nobody knows.
    seed_override(&w, "attendance.excess.notice_minutes", None, 10, false).await;
    let days = [
        (535, Some(1082), 1082, false),
        (540, Some(1200), 1200, true),
        (540, None, 540, true),
    ];
    let read_by_payroll = days.into_iter().zip(0..).map(|(day, n)| {
        let (came, left, last, owed) = day;
        (later(n), late_day(came, left, at(later(n), last), owed))
    });
    let september = (date!(2026 - 09 - 01), date!(2026 - 09 - 30));
    assert_eq!(payroll(&w, september).await, read_by_payroll.collect());

    // Reopened, they still wait for a record; the one recorded is a day like any other.
    unlock(&w, lock, OffsetDateTime::now_utc() + Duration::hours(1)).await;
    let (grid, marked) = board(&w).await;
    assert_eq!((counted(grid), marked), ((1, 3), all.clone()));
    unlink_hr(&w).await;
    record(&w, vec![cell(&w, 0, MONDAY, "=")]).await;
    let (grid, marked) = board(&w).await;
    assert_eq!((counted(grid), marked), ((1, 2), all[1..].to_vec()));
    assert!(!on(&read(&w, me, "2026-09").await, MONDAY).after_close);
}

/// A close took in what was stored by then, whenever it happened.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_press_from_before_the_lock_that_was_stored_after_it_waits(owner: PgPool) {
    let (w, me) = linked(owner).await;
    let wednesday = later(-5);
    clocks(&w, 0, wednesday, &[("CLOCK_IN", 540)]).await;
    let stored = at(MONDAY, 1080);
    clocks_stored(&w, 0, wednesday, &[("CLOCK_OUT", 1080)], 5 * 1440).await;
    locked_on_monday(&w).await;
    assert_eq!(board(&w).await.1, [(w.people[0], wednesday)]);
    assert!(on(&read(&w, me, "2026-09").await, wednesday).after_close);
    let day = late_day(540, Some(1080), stored, false);
    assert_eq!(
        payroll(&w, (wednesday, wednesday)).await,
        LateDays::from([(wednesday, day)])
    );
}

/// One day of the first person's: its clock events, what was recorded for it and when, when the
/// month was locked, all in minutes after its midnight, and whether the day waits for HR.
type Case<'a> = (&'a str, Date, [i64; 2], Option<(&'a str, i64)>, i64, bool);

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_day_waits_when_its_last_press_is_in_no_closed_record(owner: PgPool) {
    let (mut w, me) = linked(owner).await;
    unlink_hr(&w).await;
    w.store = w.store.clone().with_declared_hours(true);
    seed_override(&w, "attendance.excess.notice_minutes", None, 10, false).await;
    let day = |n| date!(2026 - 08 - 31) + Duration::days(n);
    let (planned, late) = ([540, 1080], [540, 1260]);
    #[rustfmt::skip]
    let cases: [Case; 15] = [
        ("as planned, left late", day(1), late, Some(("=", 570)), 600, true),
        ("as planned, left on time", day(2), planned, Some(("=", 570)), 600, false),
        ("as planned, within the notice", day(3), [540, 1088], Some(("=", 570)), 600, false),
        ("a night begun before the lock", day(4), [1320, 1860], None, 1740, true),
        ("a clock-out remembered after the lock", day(7), [540, 1980], Some(("=", 1100)), 1920, true),
        ("absent, came after all", day(8), [780, 1080], Some(("x", 570)), 600, true),
        ("clocked in only, left later", day(9), planned, Some(("9-", 570)), 600, true),
        ("eight hours typed, left on time", day(10), planned, Some(("8h", 570)), 600, false),
        ("eight hours typed, left late", day(11), late, Some(("8h", 570)), 600, true),
        ("at work elsewhere, left on time", day(14), planned, Some(("o", 570)), 600, false),
        ("at work elsewhere, left late", day(15), late, Some(("o", 570)), 600, true),
        ("no record, locked that evening", day(16), planned, None, 1140, true),
        ("recorded since", day(17), late, Some(("=", 1300)), 600, false),
        ("left late before the lock", day(18), late, Some(("=", 570)), 1300, false),
        ("a night across the month's end", day(30), [1320, 1860], None, 1740, true),
    ];
    let recorded = cases.iter().filter_map(|c| Some(cell(&w, 0, c.1, c.3?.0)));
    record(&w, recorded.collect()).await;
    let lock = lock_september(&w).await;
    for (name, day, [came, left], recorded, locked, waits) in cases {
        clocks(&w, 0, day, &[("CLOCK_IN", came), ("CLOCK_OUT", left)]).await;
        let recorded_as = recorded.map(|(text, _)| text);
        let recorded = recorded.map_or(0, |(_, minute)| minute);
        let times = format!(
            "UPDATE attendance_entries SET created_at='{}' WHERE work_date='{day}'; \
             UPDATE period_locks SET locked_at='{}' WHERE id='{lock}'",
            at(day, recorded),
            at(day, locked)
        );
        seed(&w.owner, times).await;
        let marked = board(&w).await.1.contains(&(w.people[0], day));
        assert_eq!(marked, waits, "HR's mark: {name}");
        let hr = w.hr();
        let month = w.store.person_month(&hr, w.people[0], "2026-09".into());
        let month = month.await.unwrap();
        let shown = month.days.iter().find(|d| d.date == day).unwrap();
        assert_eq!(shown.clock.is_some(), waits, "the times for HR: {name}");
        let own = read(&w, me, "2026-09").await;
        let own = on(&own, day);
        let shown = (own.after_close, own.clock.is_some(), own.missing_out);
        assert_eq!(shown, (waits, waits, false), "the person's page: {name}");
        let asked = payroll(&w, (day, day)).await;
        // A record that says something else may have cut the pay.
        let owed = recorded_as.is_some_and(|text| text != "9-") || came > 1080;
        assert_eq!(
            asked.get(&day).filter(|l| !l.recorded).map(|l| l.owed),
            waits.then_some(owed),
            "payroll: {name}"
        );
        let mut tx = org_tx(&w).await;
        let pressed = at(day, left) + Duration::seconds(30);
        let receipt = waits_for_hr(&mut tx, w.org, w.people[0], pressed).await;
        assert_eq!(receipt.unwrap(), waits, "the receipt: {name}");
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
    assert_eq!(
        board(&w).await.1,
        [(person, sunday), (person, MONDAY)],
        "nobody of the other workplace, and not the day before the close"
    );
    assert!(on(&read(&w, me, "2026-09").await, sunday).after_close);
}
