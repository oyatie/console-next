// SPDX-License-Identifier: LicenseRef-Proprietary
use super::save::{cell, save, scheduled};
use super::support::{TestAccessFuture, TestReads, World, key};
use console_attendance_adapter_postgres::{BoardReadAccess, ScheduleStoreError};
use console_attendance_application::overtime::{OvertimeAction, OvertimeDecisionInput};
use sqlx::{PgPool, Postgres, Transaction};
use time::{Date, Duration, OffsetDateTime, macros::date};
use uuid::Uuid;

pub(super) fn allow<'a>(_: &'a mut Transaction<'_, Postgres>) -> TestAccessFuture<'a> {
    Box::pin(async { Ok(Box::new(|_| Ok(true)) as BoardReadAccess) })
}
fn deny<'a>(_: &'a mut Transaction<'_, Postgres>) -> TestAccessFuture<'a> {
    Box::pin(async { Ok(Box::new(|_| Ok(false)) as BoardReadAccess) })
}
fn request(date: Date, action: OvertimeAction, cancels_id: Option<Uuid>) -> OvertimeDecisionInput {
    OvertimeDecisionInput {
        work_date: date,
        from_minutes: 1080,
        to_minutes: 1140,
        reason: "Signed shift evidence".to_owned(),
        action,
        non_work: None,
        cancels_id,
    }
}
async fn world(pool: PgPool) -> World {
    let w = scheduled(pool).await;
    // rls-arming: ok owner links the authenticated manager to their own employee record.
    sqlx::query("UPDATE users SET employee_id=$1 WHERE org_id=$2 AND id=$3")
        .bind(w.people[1])
        .bind(w.org)
        .bind(w.admin)
        .execute(&w.owner)
        .await
        .unwrap();
    w
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn signed_post_decision_retries_once_and_reverses_without_losing_work(pool: PgPool) {
    let w = world(pool).await;
    let date = date!(2026 - 10 - 06);
    let employee = w.people[0];
    w.store
        .save_entries(&w.hr(), &key(), save(vec![cell(&w, 0, date, "9-20")]))
        .await
        .unwrap();
    let intent = request(date, OvertimeAction::PostApproved, None);
    let id_key = key();
    assert!(matches!(
        w.store
            .decide_overtime(&w.hr(), employee, &id_key, intent.clone(), deny)
            .await,
        Err(ScheduleStoreError::Forbidden)
    ));
    assert!(matches!(
        w.store
            .decide_overtime(&w.hr(), w.people[1], &id_key, intent.clone(), allow)
            .await,
        Err(ScheduleStoreError::Forbidden)
    ));
    let caller = w.hr();
    let (one, two) = tokio::join!(
        w.store
            .decide_overtime(&caller, employee, &id_key, intent.clone(), allow),
        w.store
            .decide_overtime(&caller, employee, &id_key, intent.clone(), allow)
    );
    let ((id, fresh), (again, fresh_again)) = (one.unwrap(), two.unwrap());
    assert_eq!(id, again);
    assert_ne!(fresh, fresh_again);
    let mut changed = intent.clone();
    changed.reason = "changed".into();
    assert!(matches!(
        w.store
            .decide_overtime(&caller, employee, &id_key, changed, allow)
            .await,
        Err(ScheduleStoreError::Conflict(_))
    ));
    assert!(matches!(
        w.store
            .decide_overtime(&caller, employee, &key(), intent, allow)
            .await,
        Err(ScheduleStoreError::Conflict(
            "overtime_window_not_open_work"
        ))
    ));
    let month = w
        .store
        .person_month(&caller, employee, "2026-10".into())
        .await
        .unwrap();
    assert_eq!((month.totals.recognised, month.totals.approved), (600, 60));
    let reverse = request(date, OvertimeAction::Cancel, Some(id));
    let (cancel, _) = w
        .store
        .decide_overtime(&caller, employee, &key(), reverse.clone(), allow)
        .await
        .unwrap();
    assert!(matches!(
        w.store
            .decide_overtime(&caller, employee, &key(), reverse, allow)
            .await,
        Err(ScheduleStoreError::Conflict("overtime_decision_not_active"))
    ));
    let history = w
        .store
        .overtime_decisions(&caller, employee, date, allow)
        .await
        .unwrap();
    let history = history.decisions;
    assert_eq!(history.len(), 2);
    assert!(history.iter().any(|h| h.id == id && h.cancelled));
    assert!(
        history
            .iter()
            .any(|h| h.id == cancel && h.cancels_id == Some(id) && h.recorded_by == w.admin)
    );
    let month = w
        .store
        .person_month(&caller, employee, "2026-10".into())
        .await
        .unwrap();
    assert_eq!((month.totals.recognised, month.totals.approved), (600, 0));
    // rls-arming: ok owner verifies committed audit events for this tenant.
    let events:i64=sqlx::query_scalar("SELECT count(*) FROM audit_events WHERE org_id=$1 AND action='attendance.overtime.decide' AND target_id=ANY($2)")
        .bind(w.org).bind([id.to_string(),cancel.to_string()].as_slice()).fetch_one(&w.owner).await.unwrap();
    assert_eq!(events, 2);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn prior_rejection_preserves_work_and_blocks_conflicting_prior_approval(pool: PgPool) {
    let w = world(pool).await;
    let future = OffsetDateTime::now_utc().date() + Duration::days(3);
    let employee = w.people[0];
    let caller = w.hr();
    let reject = request(future, OvertimeAction::PriorRejected, None);
    let (id, _) = w
        .store
        .decide_overtime(&caller, employee, &key(), reject, allow)
        .await
        .unwrap();
    let approve = request(future, OvertimeAction::PriorApproved, None);
    assert!(matches!(
        w.store
            .decide_overtime(&caller, employee, &key(), approve.clone(), allow)
            .await,
        Err(ScheduleStoreError::Conflict("overtime_decision_overlap"))
    ));
    w.store
        .decide_overtime(
            &caller,
            employee,
            &key(),
            request(future, OvertimeAction::Cancel, Some(id)),
            allow,
        )
        .await
        .unwrap();
    w.store
        .decide_overtime(&caller, employee, &key(), approve, allow)
        .await
        .unwrap();
    assert!(matches!(
        w.store
            .decide_overtime(
                &caller,
                employee,
                &key(),
                request(future, OvertimeAction::PostApproved, None),
                allow
            )
            .await,
        Err(ScheduleStoreError::Invalid("overtime_window_not_finished"))
    ));
    let old = date!(2026 - 10 - 06);
    assert!(matches!(
        w.store
            .decide_overtime(
                &caller,
                employee,
                &key(),
                request(old, OvertimeAction::PriorApproved, None),
                allow
            )
            .await,
        Err(ScheduleStoreError::Invalid("overtime_prior_window_started"))
    ));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn bounded_legacy_command_requires_scoped_approval_and_verified_complete_work(pool: PgPool) {
    use console_attendance_application::ResolveException;
    use console_attendance_domain::ResolutionAction;
    let w = world(pool).await;
    let date = date!(2026 - 10 - 06);
    let caller = w.hr();
    let id = super::decision_reads::exception(&w, 1080, 1140).await;
    let command = |minutes| ResolveException {
        exception_id: id,
        action: ResolutionAction::ApproveOvertime,
        linked_work_ref: Some("verified job".into()),
        reason: "Shift coverage".into(),
        overtime_minutes: Some(minutes),
    };
    assert!(
        w.store
            .resolve_exception(&caller, command(60))
            .await
            .is_err()
    );
    assert!(
        w.store
            .resolve_exception_with_access(&caller, command(60), deny)
            .await
            .is_err()
    );
    assert!(
        w.store
            .resolve_exception_with_access(&caller, command(60), allow)
            .await
            .is_err()
    );
    w.store
        .save_entries(&caller, &key(), save(vec![cell(&w, 0, date, "9-19")]))
        .await
        .unwrap();
    assert!(
        w.store
            .resolve_exception_with_access(&caller, command(30), allow)
            .await
            .is_err()
    );
    w.store
        .resolve_exception_with_access(&caller, command(60), allow)
        .await
        .unwrap();
    let register = w
        .store
        .overtime_decisions(&caller, w.people[0], date, allow)
        .await
        .unwrap();
    let source = register
        .sources
        .iter()
        .find(|s| s.from_minutes == 1080)
        .unwrap();
    assert_eq!(
        source.evidence_kind,
        Some(console_attendance_application::overtime::OvertimeEvidenceKind::ExceptionResolution)
    );
    assert_eq!(source.settlement_state, "APPROVED");
}

/// A closed month is frozen: an overtime decision into it is refused and writes nothing,
/// until the month is reopened.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_decision_into_a_closed_month_is_refused_and_writes_nothing(pool: PgPool) {
    let w = world(pool).await;
    let date = date!(2026 - 10 - 06);
    w.store
        .save_entries(&w.hr(), &key(), save(vec![cell(&w, 0, date, "9-20")]))
        .await
        .unwrap();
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
    let refused = w
        .store
        .decide_overtime(
            &w.hr(),
            w.people[0],
            &key(),
            request(date, OvertimeAction::PostApproved, None),
            allow,
        )
        .await;
    assert!(
        matches!(refused, Err(ScheduleStoreError::Conflict("month_closed"))),
        "{refused:?}"
    );
    let written: i64 =
        sqlx::query_scalar("SELECT count(*) FROM attendance_overtime_approvals WHERE org_id = $1")
            .bind(w.org)
            .fetch_one(&w.owner)
            .await
            .unwrap();
    assert_eq!(written, 0);
}
