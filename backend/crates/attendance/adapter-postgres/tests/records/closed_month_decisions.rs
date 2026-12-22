// SPDX-License-Identifier: LicenseRef-Proprietary
//! A closed month is frozen for decisions too: typed overtime approved after the fact, and an
//! exception resolved into the month, are refused and write nothing until it is reopened.

use console_attendance_adapter_postgres::{AttendanceStoreError, ScheduleStoreError};
use console_attendance_application::ResolveException;
use console_attendance_application::overtime::DeclaredOvertimeDecisionInput;
use console_attendance_domain::ResolutionAction;
use sqlx::PgPool;
use uuid::Uuid;

use super::declared::{TUE, WED, allow, day, deny};
use super::save::{cell, save, scheduled};
use super::support::{World, key};

/// October closed for the whole company, as the close leaves it.
async fn close_october(w: &World) {
    let lock: Uuid = sqlx::query_scalar(
        "INSERT INTO period_locks (org_id, domain, period_start, period_end, reason, locked_by) \
         VALUES ($1, 'payroll', '2026-10-01', '2026-10-31', 'attendance close 2026-10', $2) RETURNING id",
    )
    .bind(w.org)
    .bind(w.admin)
    .fetch_one(&w.owner)
    .await
    .unwrap();
    sqlx::query("INSERT INTO attendance_month_closes (org_id, month, checks, attested_by, period_lock_id) VALUES ($1, '2026-10-01', '{}', $2, $3)")
        .bind(w.org)
        .bind(w.admin)
        .bind(lock)
        .execute(&w.owner)
        .await
        .unwrap();
}

async fn count(w: &World, sql: &'static str) -> i64 {
    sqlx::query_scalar(sql)
        .bind(w.org)
        .fetch_one(&w.owner)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn typed_overtime_into_a_closed_month_is_not_approved(owner: PgPool) {
    let mut w = scheduled(owner).await;
    w.store = w.store.clone().with_declared_hours(true);
    // Typed by an editor who may not approve: the two hours wait for a decision.
    w.store
        .save_entries_approving(&w.hr(), &key(), save(vec![cell(&w, 0, WED, "8h+2")]), deny)
        .await
        .unwrap();
    let (open, _, _, entry) = day(&w, 0, WED).await;
    assert_eq!(open, 120);
    close_october(&w).await;
    let decision = DeclaredOvertimeDecisionInput {
        work_date: WED,
        entry_id: entry,
        reason: "Supervisor confirmed the sheet".to_owned(),
        cancels_id: None,
    };
    let refused = w
        .store
        .decide_declared_overtime(&w.hr(), w.people[0], &key(), decision, allow)
        .await;
    assert!(
        matches!(refused, Err(ScheduleStoreError::Conflict("month_closed"))),
        "{refused:?}"
    );
    let approvals = "SELECT count(*) FROM attendance_declared_overtime_approvals WHERE org_id = $1";
    assert_eq!(count(&w, approvals).await, 0);
    assert_eq!(day(&w, 0, WED).await.0, 120);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_exception_in_a_closed_month_is_not_resolved(owner: PgPool) {
    let w = scheduled(owner).await;
    let id = super::decision_reads::exception(&w, 1080, 1140).await;
    w.store
        .save_entries(&w.hr(), &key(), save(vec![cell(&w, 0, TUE, "9-19")]))
        .await
        .unwrap();
    close_october(&w).await;
    let command = ResolveException {
        exception_id: id,
        action: ResolutionAction::ApproveOvertime,
        linked_work_ref: Some("verified job".into()),
        reason: "Shift coverage".into(),
        overtime_minutes: Some(60),
    };
    let refused = w
        .store
        .resolve_exception_with_access(&w.hr(), command, allow)
        .await;
    assert!(
        matches!(
            refused,
            Err(AttendanceStoreError::Schedule(
                ScheduleStoreError::Conflict("month_closed")
            ))
        ),
        "{refused:?}"
    );
    let open = "SELECT count(*) FROM attendance_exceptions WHERE org_id = $1 AND status = 'OPEN'";
    assert_eq!(count(&w, open).await, 1);
    let approvals = "SELECT count(*) FROM attendance_overtime_approvals WHERE org_id = $1";
    assert_eq!(count(&w, approvals).await, 0);
}
