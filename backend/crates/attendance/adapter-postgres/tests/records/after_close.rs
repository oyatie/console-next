// SPDX-License-Identifier: LicenseRef-Proprietary
//! Clock events that came once their day was closed: the person, HR and payroll see them as such
//! until a record holds the day.
use console_attendance_adapter_postgres::{GridQuery, closed_to_clocks, payroll_late_clocks};
use console_attendance_application::overtime::LateClockRow;
use console_attendance_application::records_read::MonthGrid;
use sqlx::PgPool;
use time::{Date, Duration, OffsetDateTime, macros::date};
use uuid::Uuid;

use super::closed_month::{lock_september, unlock};
use super::own_month::{linked, on, read, record};
use super::own_uncounted::clocks;
use super::save::cell;
use super::support::{TestReads, World, seed};
use super::thresholds::seed_override;

const FRIDAY: Date = date!(2026 - 09 - 25);
const MONDAY: Date = date!(2026 - 09 - 28);

fn later(days: i64) -> Date {
    MONDAY + Duration::days(days)
}

/// September as the board shows it, and the marked days of everyone on it.
async fn board(w: &World) -> (MonthGrid, Vec<(Uuid, Date)>) {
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

    let lock = lock_september(&w).await;
    let locked =
        format!("UPDATE period_locks SET locked_at='2026-09-28 08:00+09' WHERE id='{lock}'");
    seed(&w.owner, locked).await;
    let own = read(&w, me, "2026-09").await;
    let late = [FRIDAY, MONDAY, later(1), later(2)].map(|day| on(&own, day).after_close);
    assert_eq!(late, [false, true, true, true]);
    let person = w.people[0];
    let all: Vec<_> = (0..3).map(|n| (person, later(n))).collect();
    let (grid, marked) = board(&w).await;
    assert_eq!((counted(grid), marked), ((1, 3), all.clone()));

    // Payroll asks for money where the clock runs past the schedule by more than the company
    // takes notice of, and where nobody knows.
    seed_override(&w, "attendance.excess.notice_minutes", None, 10, false).await;
    let mut tx = org_tx(&w).await;
    let (first, last) = (date!(2026 - 08 - 01), date!(2026 - 09 - 30));
    let mut rows = payroll_late_clocks(&mut tx, w.org, &w.people, first, last)
        .await
        .unwrap();
    rows.sort_by_key(|r| r.work_date);
    let row = |n, in_minutes, out_minutes, owed| LateClockRow {
        employee_id: person,
        work_date: later(n),
        in_minutes: Some(in_minutes),
        out_minutes,
        owed,
    };
    let asked = [
        row(0, 535, Some(1082), false),
        row(1, 540, Some(1200), true),
        row(2, 540, None, true),
    ];
    assert_eq!(rows, asked);
    drop(tx);

    // Reopened, they still wait for a record; the one recorded is a day like any other.
    unlock(&w, lock, OffsetDateTime::now_utc() + Duration::hours(1)).await;
    let (grid, marked) = board(&w).await;
    assert_eq!((counted(grid), marked), ((1, 3), all.clone()));
    seed(
        &w.owner,
        format!("UPDATE users SET employee_id=NULL WHERE id='{}'", w.admin),
    )
    .await;
    record(&w, vec![cell(&w, 0, MONDAY, "=")]).await;
    let (grid, marked) = board(&w).await;
    assert_eq!((counted(grid), marked), ((1, 2), all[1..].to_vec()));
    assert!(!on(&read(&w, me, "2026-09").await, MONDAY).after_close);
}

/// A workplace's close makes no payroll lock and closes only the days of the people placed there.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_workplace_close_covers_the_people_of_that_workplace(owner: PgPool) {
    let (w, me) = linked(owner).await;
    clocks(&w, 0, MONDAY, &[("CLOCK_IN", 540), ("CLOCK_OUT", 1080)]).await;
    let close = format!(
        "INSERT INTO attendance_month_closes (org_id, month, branch_id, checks, attested_by, closed_at) \
         VALUES ('{}', '2026-09-01', '{}', '{{}}', '{}', '2026-09-28 08:00+09')",
        w.org, w.branches[0], w.admin
    );
    seed(&w.owner, close).await;
    assert!(on(&read(&w, me, "2026-09").await, MONDAY).after_close);
    let mut tx = org_tx(&w).await;
    for (who, day, expected) in [(0, MONDAY, true), (0, FRIDAY, false), (2, MONDAY, false)] {
        let closed = closed_to_clocks(&mut tx, w.org, w.people[who], day).await;
        assert_eq!(closed.unwrap(), expected, "person {who} on {day}");
    }
}
