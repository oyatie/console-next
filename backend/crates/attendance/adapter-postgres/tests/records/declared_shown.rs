// SPDX-License-Identifier: LicenseRef-Proprietary
//! A save approves typed overtime only as its preview showed it, the preview tells what the
//! save then approves even against an approved entry, and a person-day sent twice is refused.

use console_attendance_adapter_postgres::ScheduleStoreError;
use console_attendance_application::overtime::DeclaredOvertimeDecisionInput;
use console_attendance_application::records::{CellInput, CorrectInput, PreviewInput};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use super::declared::{THU, TUE, WED, allow, day, deny};
use super::save::{cell, paper, save, scheduled};
use super::support::{TestAccessFuture, TestReads, World, key};

/// `cells` carrying the minutes the preview says their save approves in the typist's name.
pub(super) async fn shown(
    w: &World,
    mut cells: Vec<CellInput>,
    access: impl for<'a> FnOnce(&'a mut Transaction<'_, Postgres>) -> TestAccessFuture<'a>
    + Send
    + 'static,
) -> Vec<CellInput> {
    let preview = w
        .store
        .preview_entries_approving(
            &w.hr(),
            PreviewInput {
                cells: cells.clone(),
            },
            access,
        )
        .await
        .unwrap();
    for (c, p) in cells.iter_mut().zip(&preview.cells) {
        c.approves_minutes = p.approves_minutes;
    }
    cells
}

/// A cell typed over the entry `base`, as the grid sends it.
fn over(base: Uuid, c: CellInput) -> CellInput {
    CellInput {
        base_entry_id: Some(base),
        ..c
    }
}

/// A correction to `value`, carrying the approval it was shown.
fn fix(value: &str, approves_minutes: u32) -> CorrectInput {
    CorrectInput {
        value: value.into(),
        long_span_confirmed: false,
        reason: "Checked against the paper sheet".into(),
        evidence: paper(),
        hours: None,
        approves_minutes,
        clocked_at: None,
    }
}

/// The typist approves for the first person: the HR account is the second person's employee.
async fn approver(owner: PgPool) -> World {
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
    w
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_preview_tells_what_the_save_approves_over_an_approved_entry(owner: PgPool) {
    let w = approver(owner).await;
    // 8h+2 on an empty day: 120 shown, 120 approved on the new entry.
    let typed = shown(&w, vec![cell(&w, 0, TUE, "8h+2")], allow).await;
    assert_eq!(typed[0].approves_minutes, 120);
    w.store
        .save_entries_approving(&w.hr(), &key(), save(typed), allow)
        .await
        .unwrap();
    let (open, approved, _, first) = day(&w, 0, TUE).await;
    assert_eq!((open, approved), (0, 120));
    // Reopened in the form and corrected to 8h+3: the new entry has no approval of its own.
    let again = shown(&w, vec![over(first, cell(&w, 0, TUE, "8h+3"))], allow).await;
    assert_eq!(again[0].approves_minutes, 180);
    w.store
        .correct_entry_approving(&w.hr(), &key(), first, fix("8h+3", 180), allow)
        .await
        .unwrap();
    let (open, approved, _, second) = day(&w, 0, TUE).await;
    assert_eq!((open, approved), (0, 180));
    // Retyped as 8h+1 in the grid over the approved entry.
    let retyped = shown(&w, vec![over(second, cell(&w, 0, TUE, "8h+1"))], allow).await;
    assert_eq!(retyped[0].approves_minutes, 60);
    w.store
        .save_entries_approving(&w.hr(), &key(), save(retyped), allow)
        .await
        .unwrap();
    let (open, approved, _, _) = day(&w, 0, TUE).await;
    assert_eq!((open, approved), (0, 60));

    // Typed by an editor who may not approve, then approved by hand.
    w.store
        .save_entries_approving(&w.hr(), &key(), save(vec![cell(&w, 0, WED, "8h+2")]), deny)
        .await
        .unwrap();
    let (open, _, _, typed) = day(&w, 0, WED).await;
    assert_eq!(open, 120);
    let decision = DeclaredOvertimeDecisionInput {
        work_date: WED,
        entry_id: typed,
        reason: "Supervisor confirmed the sheet".to_owned(),
        cancels_id: None,
    };
    w.store
        .decide_declared_overtime(&w.hr(), w.people[0], &key(), decision, allow)
        .await
        .unwrap();
    assert_eq!(day(&w, 0, WED).await.1, 120);
    let again = shown(&w, vec![over(typed, cell(&w, 0, WED, "8h+3"))], allow).await;
    assert_eq!(again[0].approves_minutes, 180);
    w.store
        .correct_entry_approving(&w.hr(), &key(), typed, fix("8h+3", 180), allow)
        .await
        .unwrap();
    let (open, approved, _, corrected) = day(&w, 0, WED).await;
    assert_eq!((open, approved), (0, 180));
    let retyped = shown(&w, vec![over(corrected, cell(&w, 0, WED, "8h+1"))], allow).await;
    assert_eq!(retyped[0].approves_minutes, 60);
    w.store
        .save_entries_approving(&w.hr(), &key(), save(retyped), allow)
        .await
        .unwrap();
    let (open, approved, _, _) = day(&w, 0, WED).await;
    assert_eq!((open, approved), (0, 60));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_save_that_would_approve_other_than_shown_is_refused_whole(owner: PgPool) {
    let w = approver(owner).await;
    let changed = |r: Result<_, ScheduleStoreError>| {
        matches!(r, Err(ScheduleStoreError::Conflict("approval_changed")))
    };
    let typed = |minutes| CellInput {
        approves_minutes: minutes,
        ..cell(&w, 0, TUE, "8h+2")
    };
    // Not shown, shown stale, or shown for a person the typist may not approve for.
    for (minutes, may) in [(0, true), (60, true), (120, false)] {
        let cells = save(vec![typed(minutes)]);
        let saved = if may {
            w.store
                .save_entries_approving(&w.hr(), &key(), cells, allow)
                .await
        } else {
            w.store
                .save_entries_approving(&w.hr(), &key(), cells, deny)
                .await
        };
        assert!(changed(saved), "{minutes} shown");
    }
    let month = w
        .store
        .person_month(&w.hr(), w.people[0], "2026-10".into())
        .await
        .unwrap();
    assert!(
        month
            .days
            .iter()
            .find(|d| d.date == TUE)
            .unwrap()
            .entry
            .is_none()
    );
    w.store
        .save_entries_approving(&w.hr(), &key(), save(vec![typed(120)]), allow)
        .await
        .unwrap();
    // A correction shown the replaced entry's figure is refused, and the entry stays.
    let first = day(&w, 0, TUE).await.3;
    let stale = w
        .store
        .correct_entry_approving(&w.hr(), &key(), first, fix("8h+3", 60), allow)
        .await;
    assert!(changed(stale));
    assert_eq!(day(&w, 0, TUE).await.3, first);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_person_day_sent_twice_in_one_save_is_refused_by_code(owner: PgPool) {
    let w = approver(owner).await;
    let twice = vec![cell(&w, 0, THU, "8h+1"), cell(&w, 0, THU, "8h+2")];
    let preview = w
        .store
        .preview_entries_approving(
            &w.hr(),
            PreviewInput {
                cells: twice.clone(),
            },
            allow,
        )
        .await
        .unwrap();
    assert!(
        preview.cells.iter().all(|c| c.status == "REFUSED"
            && c.code == Some("day_twice")
            && c.approves_minutes == 0)
    );
    let saved = w
        .store
        .save_entries_approving(&w.hr(), &key(), save(twice), allow)
        .await;
    let Err(ScheduleStoreError::CellsRefused(refused)) = saved else {
        panic!("a day sent twice is refused: {saved:?}");
    };
    assert_eq!(refused.len(), 2);
    assert!(
        refused
            .iter()
            .all(|c| c.work_date == THU && c.code == Some("day_twice"))
    );
}
