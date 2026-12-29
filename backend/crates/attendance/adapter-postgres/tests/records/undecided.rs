// SPDX-License-Identifier: LicenseRef-Proprietary
//! Overtime and holiday work that nobody decided holds no close; the check counts it as the month does.

use console_attendance_adapter_postgres::{GridQuery, ScheduleStoreError};
use console_attendance_application::overtime::{OvertimeAction, OvertimeDecisionInput};
use console_attendance_application::{CloseCheckRead, CloseMonth};
use console_attendance_domain::records::Mark;
use time::macros::date;
use time::{Date, Duration, OffsetDateTime};
use uuid::Uuid;

use super::close_snapshot::record_october;
use super::closed_month::unlock;
use super::declared::day;
use super::overtime::allow;
use super::save::{cell, save, scheduled};
use super::support::{TestReads, World, key, seed};

const EVENING: Date = date!(2026 - 10 - 06);
const HOLIDAY: Date = date!(2026 - 10 - 09);

fn undecided(checks: &[CloseCheckRead]) -> Vec<(bool, Option<bool>, Option<&str>)> {
    checks
        .iter()
        .filter(|c| c.key == "undecided")
        .map(|c| (c.ok, c.warn, c.note.as_deref()))
        .collect()
}

async fn decide(w: &World, date: Date, (from, to): (i32, i32)) -> Result<(), ScheduleStoreError> {
    let decision = OvertimeDecisionInput {
        work_date: date,
        from_minutes: from,
        to_minutes: to,
        reason: "Worked as asked".into(),
        action: OvertimeAction::PostApproved,
        non_work: None,
        cancels_id: None,
    };
    let decided = w
        .store
        .decide_overtime(&w.hr(), w.people[0], &key(), decision, allow)
        .await;
    decided.map(|_| ())
}

/// An evening, a Saturday and a public holiday wait. One is decided before the close, one can only
/// be decided once the month is open again.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_close_names_what_waits_for_a_decision_and_a_reopened_month_takes_it(
    owner: sqlx::PgPool,
) {
    let w = scheduled(owner).await;
    let hr = w.hr();
    let approver = format!(
        "UPDATE users SET employee_id = '{}' WHERE id = '{}'",
        w.people[2], w.admin
    );
    seed(&w.owner, approver).await;
    record_october(&w).await;
    let evening = cell_over(&w, day(&w, 0, EVENING).await.3);
    let holiday = cell(&w, 0, HOLIDAY, "9-12");
    let cells = save(vec![evening, holiday]);
    w.store.save_entries(&hr, &key(), cells).await.unwrap();
    let close = CloseMonth {
        month: "2026-10".into(),
        branch_scope: Some(w.branches[0]),
        attest: true,
    };
    let query = GridQuery {
        month: "2026-10".into(),
        limit: 100,
        ..Default::default()
    };
    let grid = w.store.month_grid(&w.hr(), query).await.unwrap();
    let marked = |mark| {
        let cells = grid.rows.iter().flat_map(|r| &r.cells);
        cells.filter(|c| c.marks.contains(&mark)).count()
    };
    assert_eq!(
        (marked(Mark::UnapprovedExcess), marked(Mark::WorkOnRestDay)),
        (1, 2)
    );
    let read = w.store.close_checks(&w.hr(), &close).await.unwrap();
    assert!(read.can_close, "{:?}", read.checks);
    assert_eq!(undecided(&read.checks), [(true, Some(true), Some("3"))]);

    decide(&w, HOLIDAY, (540, 720)).await.unwrap();
    let closed = w.store.close_month(&w.hr(), close).await.unwrap();
    assert_eq!(undecided(&closed.checks), [(true, Some(true), Some("2"))]);
    let branch = Some(w.branches[0]);
    let listed = w.store.list_closes(&hr, branch, closed.month).await;
    assert_eq!(
        undecided(&listed.unwrap()[0].checks),
        [(true, Some(true), Some("2"))]
    );

    let refused = decide(&w, EVENING, (1080, 1200)).await;
    assert!(
        matches!(refused, Err(ScheduleStoreError::Conflict("month_closed"))),
        "{refused:?}"
    );
    let lock: Uuid = sqlx::query_scalar(
        "INSERT INTO period_locks (org_id, domain, period_start, period_end, reason, locked_by) \
         VALUES ($1, 'payroll', '2026-10-01', '2026-10-31', 'payroll', $2) RETURNING id",
    )
    .bind(w.org)
    .bind(w.admin)
    .fetch_one(&w.owner)
    .await
    .unwrap();
    unlock(&w, lock, OffsetDateTime::now_utc() + Duration::days(1)).await;
    decide(&w, EVENING, (1080, 1200)).await.unwrap();
}

/// The evening's own record, corrected to two hours more.
fn cell_over(w: &World, entry: Uuid) -> console_attendance_application::records::CellInput {
    console_attendance_application::records::CellInput {
        base_entry_id: Some(entry),
        ..cell(w, 0, EVENING, "9-20")
    }
}
