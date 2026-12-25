// SPDX-License-Identifier: LicenseRef-Proprietary
//! What payroll reads of the days clocked after their close, on every calculation and over years.
use console_attendance_adapter_postgres::LateDays;
use sqlx::PgPool;
use time::macros::date;
use time::{Duration, OffsetDateTime};

use super::after_close::{MONDAY, at, board, late_day, later, locked_on_monday, payroll};
use super::close_snapshot::ensure;
use super::closed_month::{lock_september, unlock};
use super::own_month::{linked, record, unlink_hr};
use super::own_uncounted::{clocks, clocks_stored};
use super::save::cell;
use super::support::seed;

/// Closing the month again answers nothing. HR has done its part once a record holds the day, but
/// no pay has the minutes until a close takes that record in.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn payroll_keeps_a_day_until_a_close_takes_its_record_in(owner: PgPool) {
    let (w, _) = linked(owner).await;
    unlink_hr(&w).await;
    let (planned, bare) = (MONDAY, later(1));
    record(&w, vec![cell(&w, 0, planned, "=")]).await;
    let september = (date!(2026 - 09 - 01), date!(2026 - 09 - 30));
    let lock = locked_on_monday(&w).await;
    seed(
        &w.owner,
        format!(
            "UPDATE attendance_entries SET created_at = '2026-09-28 07:00+09'; \
             INSERT INTO attendance_month_closes (org_id, month, checks, attested_by, period_lock_id, closed_at) \
             VALUES ('{}', '2026-09-01', '{{}}', '{}', '{lock}', '2026-09-28 08:00+09')",
            w.org, w.admin
        ),
    )
    .await;
    ensure(&w, september.0, september.1).await;
    for day in [planned, bare] {
        clocks(&w, 0, day, &[("CLOCK_IN", 540), ("CLOCK_OUT", 1260)]).await;
    }
    let left = async || {
        let days = payroll(&w, september).await;
        days.into_iter()
            .map(|(day, late)| (day, late.recorded))
            .collect::<Vec<_>>()
    };
    let hours = |n| OffsetDateTime::now_utc() + Duration::hours(n);
    assert_eq!(left().await, [(planned, false), (bare, false)]);

    unlock(&w, lock, hours(1)).await;
    let lock = lock_september(&w).await;
    ensure(&w, september.0, september.1).await;
    assert_eq!(left().await, [(planned, false), (bare, false)]);

    unlock(&w, lock, hours(1)).await;
    record(&w, vec![cell(&w, 0, bare, "9:00-21:00")]).await;
    assert_eq!(board(&w).await.1, [(w.people[0], planned)]);
    assert_eq!(left().await, [(planned, false), (bare, true)]);
    lock_september(&w).await;
    assert_eq!(left().await, [(planned, false), (bare, true)]);
    ensure(&w, september.0, september.1).await;
    assert_eq!(left().await, [(planned, false)]);
}

/// Two years of months closed two days after their end, a day worked in each: only the day whose
/// clock-out was stored after its close is found.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_range_of_years_finds_its_one_late_day(owner: PgPool) {
    let (w, _) = linked(owner).await;
    let mut month = date!(2024 - 10 - 01);
    let (first, last) = (month, date!(2026 - 09 - 30));
    let late = date!(2025 - 03 - 12);
    while month < last {
        let next = (month + Duration::days(31)).replace_day(1).unwrap();
        let end = next - Duration::days(1);
        let lock = format!(
            "INSERT INTO period_locks (org_id, domain, period_start, period_end, reason, locked_by, locked_at) \
             VALUES ('{}', 'payroll', '{month}', '{end}', 'close', '{}', '{}')",
            w.org,
            w.admin,
            at(end, 3 * 1440)
        );
        seed(&w.owner, lock).await;
        let day = month + Duration::days(11);
        let after = if day == late { 60 * 1440 } else { 0 };
        clocks_stored(&w, 0, day, &[("CLOCK_IN", 540)], 0).await;
        clocks_stored(&w, 0, day, &[("CLOCK_OUT", 1080)], after).await;
        month = next;
    }
    // Nothing says what was planned before the schedule began.
    let day = late_day(540, Some(1080), at(late, 1080 + 60 * 1440), true);
    let found = payroll(&w, (first, last)).await;
    assert_eq!(found, LateDays::from([(late, day)]));
}
