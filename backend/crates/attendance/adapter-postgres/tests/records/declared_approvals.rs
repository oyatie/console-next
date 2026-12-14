// SPDX-License-Identifier: LicenseRef-Proprietary
//! Typed overtime approved as typed only by an approver of the person, within scope.

use console_attendance_adapter_postgres::ScheduleStoreError;
use console_attendance_application::overtime::DeclaredOvertimeDecisionInput;
use console_attendance_application::records::{CellInput, CorrectInput, PreviewInput};
use console_attendance_domain::records::Mark;
use sqlx::{PgPool, Postgres, Transaction};
use time::macros::date;
use uuid::Uuid;

use super::declared::{THU, TUE, WED, allow, day, deny, no_grant, only};
use super::save::{cell, paper, save, scheduled};
use super::support::{TestAccessFuture, TestReads, World, key};

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn typed_overtime_is_approved_only_when_an_approver_of_the_person_types_it(owner: PgPool) {
    let mut w = scheduled(owner).await;
    w.store = w.store.clone().with_declared_hours(true);
    let typed = |date| save(vec![cell(&w, 0, date, "8h+2")]);

    // A typist who is no employee cannot approve, whatever their grants.
    let second = save(vec![cell(&w, 0, THU, "8h+2"), cell(&w, 1, TUE, "8h+2")]);
    w.store
        .save_entries_approving(&w.hr(), &key(), second, allow)
        .await
        .unwrap();
    assert_eq!(day(&w, 0, THU).await.0, 120);
    assert_eq!(day(&w, 1, TUE).await.0, 120);

    // rls-arming: ok owner links the HR account to the second person's employee record.
    sqlx::query("UPDATE users SET employee_id=$1 WHERE org_id=$2 AND id=$3")
        .bind(w.people[1])
        .bind(w.org)
        .bind(w.admin)
        .execute(&w.owner)
        .await
        .unwrap();

    // An approver of the person: approved as typed, in the typist's name, audited.
    w.store
        .save_entries_approving(&w.hr(), &key(), typed(TUE), allow)
        .await
        .unwrap();
    let (open, approved, marks, entry) = day(&w, 0, TUE).await;
    assert_eq!((open, approved), (0, 120));
    assert!(!marks.contains(&Mark::UnapprovedExcess));
    let (id, approver, minutes, reason, by): (Uuid, Uuid, i32, String, Uuid) = sqlx::query_as(
        "SELECT id, approver_employee_id, minutes, reason, recorded_by
         FROM attendance_declared_overtime_approvals WHERE entry_id = $1",
    )
    .bind(entry)
    .fetch_one(&w.owner)
    .await
    .unwrap();
    assert_eq!(
        (approver, minutes, reason.as_str(), by),
        (w.people[1], 120, "entered by approver", w.admin)
    );
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE org_id=$1 AND action='attendance.overtime.decide' AND target_id=$2",
    )
    .bind(w.org)
    .bind(id.to_string())
    .fetch_one(&w.owner)
    .await
    .unwrap();
    assert_eq!(audited, 1);

    // The person cannot type their own day at all; an editor without approve over the person,
    // and one with no approve grant at all, leave the overtime open for a decision, and the
    // save still succeeds.
    let mut own = cell(&w, 1, TUE, "8h+3");
    own.base_entry_id = Some(day(&w, 1, TUE).await.3);
    assert!(matches!(
        w.store
            .save_entries_approving(&w.hr(), &key(), save(vec![own]), allow)
            .await,
        Err(ScheduleStoreError::CellsRefused(c)) if c[0].code == Some("own_row")
    ));
    assert_eq!(day(&w, 1, TUE).await.0, 120);
    w.store
        .save_entries_approving(&w.hr(), &key(), typed(WED), deny)
        .await
        .unwrap();
    assert_eq!(day(&w, 0, WED).await.0, 120);
    let mon = date!(2026 - 10 - 12);
    w.store
        .save_entries_approving(&w.hr(), &key(), typed(mon), no_grant)
        .await
        .unwrap();
    assert_eq!(day(&w, 0, mon).await.0, 120);

    // The open overtime is then decided in minutes, once per intent, and can be cancelled.
    let (_, _, marks, entry) = day(&w, 0, WED).await;
    assert!(marks.contains(&Mark::UnapprovedExcess));
    let decide = |entry_id, cancels_id| DeclaredOvertimeDecisionInput {
        work_date: WED,
        entry_id,
        reason: "Supervisor confirmed the sheet".to_owned(),
        cancels_id,
    };
    assert!(matches!(
        w.store
            .decide_declared_overtime(&w.hr(), w.people[0], &key(), decide(entry, None), deny)
            .await,
        Err(ScheduleStoreError::Forbidden)
    ));
    assert!(matches!(
        w.store
            .decide_declared_overtime(
                &w.hr(),
                w.people[1],
                &key(),
                decide(day(&w, 1, TUE).await.3, None),
                allow
            )
            .await,
        Err(ScheduleStoreError::Forbidden)
    ));
    let once = key();
    let (approval, fresh) = w
        .store
        .decide_declared_overtime(&w.hr(), w.people[0], &once, decide(entry, None), allow)
        .await
        .unwrap();
    assert!(fresh);
    assert_eq!(
        w.store
            .decide_declared_overtime(&w.hr(), w.people[0], &once, decide(entry, None), allow)
            .await
            .unwrap(),
        (approval, false)
    );
    let (open, approved, marks, _) = day(&w, 0, WED).await;
    assert_eq!((open, approved), (0, 120));
    // The day's register names each approval, so a client can cancel it by id.
    let listed = |w: &World| {
        let (store, hr, who) = (w.store.clone(), w.hr(), w.people[0]);
        async move {
            let register = store
                .overtime_decisions(&hr, who, WED, allow)
                .await
                .unwrap();
            register
                .minutes_approvals
                .iter()
                .map(|a| (a.minutes, a.cancels_id.is_some(), a.cancelled))
                .collect::<Vec<_>>()
        }
    };
    assert_eq!(listed(&w).await, vec![(120, false, false)]);
    assert!(!marks.contains(&Mark::UnapprovedExcess));
    assert!(matches!(
        w.store
            .decide_declared_overtime(&w.hr(), w.people[0], &key(), decide(entry, None), allow)
            .await,
        Err(ScheduleStoreError::Conflict("overtime_declared_not_open"))
    ));
    w.store
        .decide_declared_overtime(
            &w.hr(),
            w.people[0],
            &key(),
            decide(entry, Some(approval)),
            allow,
        )
        .await
        .unwrap();
    assert_eq!(day(&w, 0, WED).await.0, 120);
    assert_eq!(
        listed(&w).await,
        vec![(120, true, false), (120, false, true)]
    );
    assert!(matches!(
        w.store
            .decide_declared_overtime(
                &w.hr(),
                w.people[0],
                &key(),
                decide(entry, Some(approval)),
                allow
            )
            .await,
        Err(ScheduleStoreError::Conflict("overtime_decision_not_active"))
    ));

    // A later entry for the day leaves the earlier approval unused, and a decision naming the
    // replaced entry approves nothing.
    let replaced = day(&w, 0, TUE).await.3;
    let mut again = cell(&w, 0, TUE, "8h+3");
    again.base_entry_id = Some(replaced);
    w.store
        .save_entries(&w.hr(), &key(), save(vec![again]))
        .await
        .unwrap();
    assert_eq!(day(&w, 0, TUE).await.0, 180);
    let stale = DeclaredOvertimeDecisionInput {
        work_date: TUE,
        ..decide(replaced, None)
    };
    assert!(matches!(
        w.store
            .decide_declared_overtime(&w.hr(), w.people[0], &key(), stale, allow)
            .await,
        Err(ScheduleStoreError::Conflict("overtime_declared_not_open"))
    ));
    assert_eq!(day(&w, 0, TUE).await.0, 180);
}

/// The approvals a typed batch or correction recorded for a person, in minutes, by day.
async fn approved(w: &World, person: usize) -> Vec<(time::Date, i32)> {
    sqlx::query_as(
        "SELECT work_date, minutes FROM attendance_declared_overtime_approvals
         WHERE org_id = $1 AND employee_id = $2 AND cancels_id IS NULL ORDER BY work_date, minutes",
    )
    .bind(w.org)
    .bind(w.people[person])
    .fetch_all(&w.owner)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn typed_overtime_is_approved_only_within_the_approvers_scope_in_batches_and_corrections(
    owner: PgPool,
) {
    let mut w = scheduled(owner).await;
    w.store = w.store.clone().with_declared_hours(true);
    // rls-arming: ok owner links the HR account to the second person's employee record.
    sqlx::query("UPDATE users SET employee_id=$1 WHERE org_id=$2 AND id=$3")
        .bind(w.people[1])
        .bind(w.org)
        .bind(w.admin)
        .execute(&w.owner)
        .await
        .unwrap();
    // One batch, two days of a Pyeongtaek person and a day of the Seoul person, typed by an
    // approver for Pyeongtaek only: each Pyeongtaek day is approved as typed, Seoul stays open.
    let batch = vec![
        cell(&w, 0, TUE, "8h+2"),
        cell(&w, 0, WED, "8h+1"),
        cell(&w, 2, TUE, "8h+2"),
    ];
    // The preview says beforehand what the save approves in the typist's name, by the same rule.
    assert_eq!(
        previewed(&w, batch.clone(), only(w.workplaces[0])).await,
        vec![120, 60, 0]
    );
    w.store
        .save_entries_approving(&w.hr(), &key(), save(batch), only(w.workplaces[0]))
        .await
        .unwrap();
    assert_eq!(approved(&w, 0).await, vec![(TUE, 120), (WED, 60)]);
    let typed = w
        .store
        .overtime_decisions(&w.hr(), w.people[0], TUE, allow)
        .await
        .unwrap()
        .minutes_approvals;
    assert_eq!(
        typed.iter().map(|a| a.minutes).collect::<Vec<_>>(),
        vec![120]
    );
    assert!(approved(&w, 2).await.is_empty());
    let seoul = w
        .store
        .person_month(&w.hr(), w.people[2], "2026-10".into())
        .await
        .unwrap();
    let seoul_tue = seoul.days.iter().find(|d| d.date == TUE).unwrap();
    assert!(seoul_tue.recognition.excess_open > 0);

    // A correction by an approver approves what the new entry leaves open; one by an editor
    // who may not approve leaves it open, and the earlier approval stays with its entry.
    let fix = |value: &str| CorrectInput {
        value: value.into(),
        long_span_confirmed: false,
        reason: "Checked against the paper sheet".into(),
        evidence: paper(),
        hours: None,
    };
    let tue = day(&w, 0, TUE).await.3;
    let mut again = cell(&w, 0, TUE, "8h+3");
    again.base_entry_id = Some(tue);
    assert_eq!(previewed(&w, vec![again.clone()], allow).await, vec![180]);
    assert_eq!(previewed(&w, vec![again], deny).await, vec![0]);
    w.store
        .correct_entry_approving(&w.hr(), &key(), tue, fix("8h+3"), allow)
        .await
        .unwrap();
    let (open, approved_now, _, corrected) = day(&w, 0, TUE).await;
    assert_eq!((open, approved_now), (0, 180));
    w.store
        .correct_entry_approving(&w.hr(), &key(), corrected, fix("8h+4"), deny)
        .await
        .unwrap();
    assert_eq!(day(&w, 0, TUE).await.0, 240);
    assert_eq!(
        approved(&w, 0).await,
        vec![(TUE, 120), (TUE, 180), (WED, 60)]
    );
    // Two cells for one day in a batch approve the day once, as its last write leaves it, and
    // only when that write is typed hours.
    let twice = vec![cell(&w, 0, THU, "8h+1"), cell(&w, 0, THU, "8h+2")];
    assert_eq!(previewed(&w, twice.clone(), allow).await, vec![0, 120]);
    let to_clock = vec![cell(&w, 0, THU, "8h+2"), cell(&w, 0, THU, "9-18")];
    assert_eq!(previewed(&w, to_clock, allow).await, vec![0, 0]);
    w.store
        .save_entries_approving(&w.hr(), &key(), save(twice), allow)
        .await
        .unwrap();
    assert_eq!(day(&w, 0, THU).await.0, 0);
    let thu = approved(&w, 0).await;
    assert_eq!(thu.iter().filter(|(d, _)| *d == THU).count(), 1);
}

/// What a preview says the save of `cells` would approve in the typist's name, cell by cell.
async fn previewed(
    w: &World,
    cells: Vec<CellInput>,
    access: impl for<'a> FnOnce(&'a mut Transaction<'_, Postgres>) -> TestAccessFuture<'a>
    + Send
    + 'static,
) -> Vec<u32> {
    let preview = w
        .store
        .preview_entries_approving(&w.hr(), PreviewInput { cells }, access)
        .await
        .unwrap();
    preview.cells.iter().map(|c| c.approves_minutes).collect()
}
