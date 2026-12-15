// SPDX-License-Identifier: LicenseRef-Proprietary
//! A month closes only when the grid holds no blocking mark in the close's scope, and the refusal names them.

use console_attendance_adapter_postgres::AttendanceStoreError;
use console_attendance_application::CloseMonth;
use console_attendance_domain::records::Mark;
use sqlx::PgPool;

use super::save::scheduled;
use super::support::{future, rows, world};

pub(super) fn marks(
    checks: &[console_attendance_application::CloseCheckRead],
) -> Vec<(Option<Mark>, bool, Option<String>)> {
    checks
        .iter()
        .filter(|c| c.key == "blocking_marks")
        .map(|c| (c.mark, c.ok, c.note.clone()))
        .collect()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn unscheduled_people_hold_the_close_and_the_refusal_names_the_mark(owner: PgPool) {
    let w = world(owner).await;
    let close = CloseMonth {
        month: "2026-09".into(),
        branch_scope: None,
        attest: true,
    };
    let preflight = w.store.close_checks(&w.hr(), &close).await.unwrap();
    assert!(!preflight.can_close);
    // Three placed people, thirty days each, none with a schedule.
    assert_eq!(
        marks(&preflight.checks),
        [(Some(Mark::NoSchedule), false, Some("90".into()))]
    );
    let seoul = CloseMonth {
        branch_scope: Some(w.branches[1]),
        ..close.clone()
    };
    let scoped = w.store.close_checks(&w.hr(), &seoul).await.unwrap();
    assert_eq!(
        marks(&scoped.checks),
        [(Some(Mark::NoSchedule), false, Some("30".into()))],
        "a workplace close counts only the people placed there"
    );
    match w.store.close_month(&w.hr(), close).await {
        Err(AttendanceStoreError::CloseBlocked(failing)) => assert_eq!(
            marks(&failing),
            [(Some(Mark::NoSchedule), false, Some("90".into()))]
        ),
        other => panic!("expected the close to be refused, got {other:?}"),
    }
    assert_eq!(rows(&w, "attendance_month_closes").await, 0);
    assert_eq!(rows(&w, "period_locks").await, 0);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_scheduled_workplace_closes_while_an_unscheduled_one_still_blocks_the_organization(
    owner: PgPool,
) {
    let w = scheduled(owner).await;
    // A month still ahead has no missing record, so only the schedule decides.
    let month = future().to_string()[..7].to_owned();
    let pyeongtaek = CloseMonth {
        month: month.clone(),
        branch_scope: Some(w.branches[0]),
        attest: true,
    };
    let preflight = w.store.close_checks(&w.hr(), &pyeongtaek).await.unwrap();
    assert!(preflight.can_close, "{:?}", preflight.checks);
    assert_eq!(marks(&preflight.checks), [(None, true, Some("0".into()))]);
    let organization = CloseMonth {
        month,
        branch_scope: None,
        attest: true,
    };
    assert!(matches!(
        w.store.close_month(&w.hr(), organization).await,
        Err(AttendanceStoreError::CloseBlocked(_))
    ));
    let closed = w.store.close_month(&w.hr(), pyeongtaek).await.unwrap();
    assert_eq!(marks(&closed.checks), [(None, true, Some("0".into()))]);
    let listed = w
        .store
        .list_closes(&w.hr(), Some(w.branches[0]), closed.month)
        .await
        .unwrap();
    assert_eq!(marks(&listed[0].checks), [(None, true, Some("0".into()))]);
}
