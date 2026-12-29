// SPDX-License-Identifier: LicenseRef-Proprietary
//! Who comes before the planned start is not at work yet: the minutes are listed and leave no pay
//! due, unless somebody approved them.
use console_attendance_adapter_postgres::waits_for_hr;
use sqlx::PgPool;
use time::{Date, Duration};

use super::after_close::{MONDAY, at, board, later, locked_on_monday, org_tx};
use super::after_close_pay::{paid_monthly, wage};
use super::own_month::{linked, on, read, record, unlink_hr};
use super::own_uncounted::clocks;
use super::save::cell;
use super::support::{World, seed};

/// Overtime of the first person's from 8 to 9, approved before the day, or that approval taken back.
fn from_eight(w: &World, day: Date, cancels: bool) -> String {
    let of = if cancels {
        format!("(SELECT id FROM attendance_overtime_approvals WHERE work_date='{day}')")
    } else {
        "NULL".into()
    };
    format!(
        "INSERT INTO attendance_overtime_approvals (org_id,employee_id,work_date,from_minutes,to_minutes,approver_employee_id,method_code,evidence,recorded_by,recorded_at,decision_kind,decision_reason,idempotency_key,request_fingerprint,cancels_id) \
         VALUES ('{}','{}','{day}',480,540,'{}','IN_APP','[]','{}','{day}T06:00:00+09','PRIOR_APPROVED','Delivery','overtime-{cancels}-{day}',repeat('a',64),{of});",
        w.org, w.people[0], w.people[1], w.admin
    )
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_early_start_is_listed_and_due_only_where_it_was_approved(owner: PgPool) {
    let (w, me) = linked(owner).await;
    paid_monthly(&w).await;
    unlink_hr(&w).await;
    record(&w, vec![cell(&w, 0, later(1), "=")]).await;
    locked_on_monday(&w).await;
    for day in [MONDAY, later(1)] {
        clocks(&w, 0, day, &[("CLOCK_IN", 482), ("CLOCK_OUT", 1080)]).await;
    }
    let days = [MONDAY, later(1)];
    let approved = |cancels| days.map(|day| from_eight(&w, day, cancels)).concat();
    let steps = [
        ("nobody approved it", String::new(), false),
        ("approved from 8", approved(false), true),
        ("taken back", approved(true), false),
        ("paid by the hour", wage(&w, 0, "HOURLY", MONDAY), true),
    ];
    for (name, sql, due) in steps {
        seed(&w.owner, sql).await;
        let hourly = name == "paid by the hour";
        let (grid, marked) = board(&w).await;
        let marked: Vec<_> = marked
            .iter()
            .map(|(_, day, late)| (*day, late.owed, late.left_out_minutes))
            .collect();
        // A record holds the hours of the second day, however they are paid.
        let second = due && !hourly;
        // Without a record, pay by the hour holds nothing of the day.
        let first = if hourly { 538 } else { 58 };
        let listed = [(MONDAY, due, Some(first)), (later(1), second, Some(58))];
        assert_eq!(marked, listed, "{name}");
        let summary = grid.summary.unwrap();
        let as_scheduled = [due, second].iter().filter(|due| !**due).count();
        let as_scheduled = i64::try_from(as_scheduled).unwrap();
        assert_eq!(
            (
                summary.clock_difference_as_scheduled_days,
                summary.clock_difference_unpaid_minutes
            ),
            (as_scheduled, i64::from(first) + 58),
            "{name}"
        );
        let own = read(&w, me, "2026-09").await;
        for (day, due) in days.into_iter().zip([due, second]) {
            assert_eq!(on(&own, day).waits_for_hr, due, "the person's page: {name}");
            let pressed = at(day, 1080) + Duration::seconds(30);
            let mut tx = org_tx(&w).await;
            let receipt = waits_for_hr(&mut tx, w.org, w.people[0], pressed).await;
            assert_eq!(receipt.unwrap(), due, "the receipt: {name}");
        }
    }
}

/// The record says when the day ended, so a clock-out that is missing is named and leaves nothing to
/// decide. For the person the day is what was recorded.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_missing_clock_out_beside_a_record_is_listed_without_a_figure(owner: PgPool) {
    let (w, me) = linked(owner).await;
    unlink_hr(&w).await;
    record(&w, vec![cell(&w, 0, MONDAY, "=")]).await;
    locked_on_monday(&w).await;
    clocks(&w, 0, MONDAY, &[("CLOCK_IN", 535)]).await;
    let (grid, marked) = board(&w).await;
    let late = marked[0].2;
    assert_eq!(
        (late.owed, late.left_out_minutes, late.time_missing),
        (false, None, true)
    );
    assert_eq!(grid.summary.unwrap().clock_difference_unpaid_minutes, 0);
    let own = read(&w, me, "2026-09").await;
    let own = on(&own, MONDAY);
    assert_eq!((own.waits_for_hr, own.left_out_minutes), (false, Some(0)));
}
