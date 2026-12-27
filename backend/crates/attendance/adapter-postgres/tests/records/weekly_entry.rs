// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a typist is shown for a day, and what a close holds for it, count the week as the board
//! does: the days before it in the same week, saved, typed in the same batch or changed later.
use console_attendance_adapter_postgres::{BoardQuery, ensure_close_snapshots};
use console_attendance_application::CloseMonth;
use console_attendance_application::overtime::{
    NonWorkEvidence, OvertimeAction, OvertimeDecisionInput,
};
use console_attendance_application::records::{CellInput, PreviewInput, UndoInput, VoidInput};
use console_attendance_application::records_read::DayRead;
use console_attendance_domain::schedule::Level;
use sqlx::PgPool;
use time::{Date, Duration, macros::date};
use uuid::Uuid;

use super::close_snapshot::{day, ensure, record_month, snapshots};
use super::overtime::allow;
use super::recognition_rule::weekly_limit_from;
use super::save::{cell, paper, save, scheduled};
use super::support::{TestReads, World, assign, key, office, seed};

const MONDAY: Date = date!(2026 - 10 - 12);
const SATURDAY: Date = date!(2026 - 10 - 17);
/// A Monday whose week runs into September, whose first Saturday is its sixth day.
const LAST_OF_AUGUST: Date = date!(2026 - 08 - 31);
const SEPTEMBER: Date = date!(2026 - 09 - 01);
const FIRST_SATURDAY: Date = date!(2026 - 09 - 05);

fn overtime(day: &DayRead) -> u32 {
    day.planned_vs_actual.as_ref().unwrap().overtime_minutes
}

/// The overtime a preview of `cells` shows, cell by cell.
async fn previewed(w: &World, cells: Vec<CellInput>) -> Vec<u32> {
    let preview = w
        .store
        .preview_entries(&w.hr(), PreviewInput { cells })
        .await
        .unwrap();
    preview
        .cells
        .iter()
        .map(|c| overtime(c.after.as_ref().unwrap()))
        .collect()
}

/// The first person's overtime on `date` as the board and their month show it.
async fn shown(w: &World, date: Date) -> u32 {
    let query = BoardQuery {
        date: Some(date),
        all_rows: true,
        ..Default::default()
    };
    let board = w.store.day_board(&w.hr(), query).await.unwrap();
    let row = board
        .groups
        .into_iter()
        .flat_map(|g| g.rows)
        .find(|r| r.employee_id == w.people[0])
        .unwrap();
    let month = format!("{:04}-{:02}", date.year(), u8::from(date.month()));
    let person = w
        .store
        .person_month(&w.hr(), w.people[0], month)
        .await
        .unwrap();
    let on_board = overtime(&row.day);
    let in_month = person.days.iter().find(|d| d.date == date).unwrap();
    assert_eq!(on_board, overtime(in_month), "the board and the month");
    on_board
}

async fn entry(w: &World, date: Date) -> Uuid {
    sqlx::query_scalar(
        "SELECT e.id FROM attendance_entries e WHERE e.employee_id = $1 AND e.work_date = $2 \
         AND NOT EXISTS (SELECT 1 FROM attendance_entries s WHERE s.supersedes_id = e.id)",
    )
    .bind(w.people[0])
    .bind(date)
    .fetch_one(&w.owner)
    .await
    .unwrap()
}

async fn close(w: &World, month: &str) {
    let close = CloseMonth {
        month: month.into(),
        branch_scope: Some(w.branches[0]),
        attest: true,
    };
    w.store.close_month(&w.hr(), close).await.unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_preview_shows_the_overtime_the_board_the_month_and_the_close_show(owner: PgPool) {
    let w = scheduled(owner).await;
    weekly_limit_from(&w, date!(2026 - 10 - 01)).await;
    record_month(&w, "2026-10", Vec::new()).await;
    let saturday = || cell(&w, 0, SATURDAY, "9:00-17:00");
    let preview = previewed(&w, vec![saturday()]).await;
    assert_eq!(preview, [480], "the sixth 8-hour day of the week");
    w.store
        .save_entries(&w.hr(), &key(), save(vec![saturday()]))
        .await
        .unwrap();
    assert_eq!(shown(&w, SATURDAY).await, preview[0]);
    close(&w, "2026-10").await;
    assert_eq!(day(&w, 0, SATURDAY).await, (0, 480), "what the close holds");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_batch_preview_counts_the_earlier_days_it_writes(owner: PgPool) {
    let w = scheduled(owner).await;
    weekly_limit_from(&w, date!(2026 - 10 - 01)).await;
    let week = (0..5)
        .map(|i| cell(&w, 0, MONDAY + Duration::days(i), "="))
        .collect();
    w.store
        .save_entries(&w.hr(), &key(), save(week))
        .await
        .unwrap();
    // Monday cut to 4 hours leaves room for half of Saturday's 8.
    let mut monday = cell(&w, 0, MONDAY, "9:00-14:00");
    monday.base_entry_id = Some(entry(&w, MONDAY).await);
    let batch = vec![cell(&w, 0, SATURDAY, "9:00-17:00"), monday];
    assert_eq!(previewed(&w, batch.clone()).await, [240, 0]);
    w.store
        .save_entries(&w.hr(), &key(), save(batch))
        .await
        .unwrap();
    assert_eq!(shown(&w, SATURDAY).await, 240);
    // Monday alone, put back: Saturday, which nobody typed again, is all overtime.
    let mut monday = cell(&w, 0, MONDAY, "=");
    monday.base_entry_id = Some(entry(&w, MONDAY).await);
    w.store
        .save_entries(&w.hr(), &key(), save(vec![monday]))
        .await
        .unwrap();
    assert_eq!(shown(&w, SATURDAY).await, 480);
}

/// September closed with its first Saturday the sixth 8-hour day of a week that began in an
/// August still open, whose last day the first person worked as `value`; `more` is what they
/// worked in September outside their schedule.
async fn september_closed(w: &World, value: &str, more: Vec<CellInput>) {
    weekly_limit_from(w, date!(2026 - 08 - 01)).await;
    let august = vec![
        cell(w, 0, date!(2026 - 08 - 28), "="),
        cell(w, 0, LAST_OF_AUGUST, value),
    ];
    w.store
        .save_entries(&w.hr(), &key(), save(august))
        .await
        .unwrap();
    record_month(w, "2026-09", more).await;
    close(w, "2026-09").await;
    assert_eq!(day(w, 0, FIRST_SATURDAY).await, (0, 480));
}

/// Which of September's snapshots, oldest first, are superseded.
async fn superseded(w: &World) -> Vec<bool> {
    let taken = snapshots(w, SEPTEMBER).await;
    taken.into_iter().map(|s| s.3).collect()
}

/// What payroll reads: the snapshots brought up to date, then the first Saturday.
async fn paid(w: &World) -> (i32, i32) {
    ensure(w, SEPTEMBER, date!(2026 - 09 - 30)).await;
    day(w, 0, FIRST_SATURDAY).await
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_edit_in_the_month_before_a_close_gives_its_first_week_again(owner: PgPool) {
    let w = scheduled(owner).await;
    let saturday = cell(&w, 0, FIRST_SATURDAY, "9:00-17:00");
    september_closed(&w, "=", vec![saturday]).await;
    let void = |id| {
        let input = VoidInput {
            reason: "Recorded for someone else".into(),
            evidence: paper(),
        };
        let (store, caller) = (w.store.clone(), w.hr());
        async move { store.void_entry(&caller, &key(), id, input).await.unwrap() }
    };
    // The Friday of the week before is in no week of September's.
    void(entry(&w, date!(2026 - 08 - 28)).await).await;
    assert_eq!(superseded(&w).await, [false]);

    let voided = void(entry(&w, LAST_OF_AUGUST).await).await.0;
    assert_eq!(shown(&w, FIRST_SATURDAY).await, 0);
    assert_eq!(superseded(&w).await, [true], "payroll must read it again");
    assert_eq!(paid(&w).await, (480, 0));
    assert_eq!(superseded(&w).await, [true, false]);

    // An undo changes the week as a save does.
    let undo = UndoInput {
        reason: "The record was right".into(),
    };
    w.store
        .undo_batch(&w.hr(), voided.batch_id, undo)
        .await
        .unwrap();
    assert_eq!(shown(&w, FIRST_SATURDAY).await, 480);
    assert_eq!(paid(&w).await, (0, 480));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn time_found_not_worked_before_a_close_gives_its_first_week_again(owner: PgPool) {
    let w = scheduled(owner).await;
    let (approver, admin) = (w.people[2], w.admin);
    seed(
        &w.owner,
        format!("UPDATE users SET employee_id='{approver}' WHERE id='{admin}'"),
    )
    .await;
    // The first person's day off is Monday, and they worked it: 8 regular hours, not overtime.
    let mut mondays_off = office("Mondays off");
    let days = mondays_off.days.as_mut().unwrap().as_array_mut().unwrap();
    days.swap(0, 5);
    let (pattern, _) = w
        .store
        .create_pattern(&w.hr(), &key(), mondays_off)
        .await
        .unwrap();
    let from = date!(2026 - 01 - 01);
    let theirs = assign(Level::Person, w.people[0], pattern.id, from);
    w.store
        .assign_schedule(&w.hr(), &key(), theirs)
        .await
        .unwrap();
    september_closed(&w, "9:00-17:00", Vec::new()).await;
    let decide = |action, non_work, cancels_id| {
        let decision = OvertimeDecisionInput {
            work_date: LAST_OF_AUGUST,
            from_minutes: 900,
            to_minutes: 1020,
            reason: "Gate log".to_owned(),
            action,
            non_work,
            cancels_id,
        };
        let (store, caller, person) = (w.store.clone(), w.hr(), w.people[0]);
        async move {
            store
                .decide_overtime(&caller, person, &key(), decision, allow)
                .await
                .unwrap()
                .0
        }
    };
    // An approval changes no worked time.
    let approval = decide(OvertimeAction::PostApproved, None, None).await;
    decide(OvertimeAction::Cancel, None, Some(approval)).await;
    assert_eq!(superseded(&w).await, [false]);

    let proof = NonWorkEvidence {
        reason_code: Some("PERSONAL_PRESENCE".into()),
        evidence_ref: Some("Gate log 12".into()),
        written_notice_on: Some(LAST_OF_AUGUST),
        entry_id: entry(&w, LAST_OF_AUGUST).await,
    };
    decide(OvertimeAction::NotWork, Some(proof), None).await;
    assert_eq!(shown(&w, FIRST_SATURDAY).await, 360);
    assert_eq!(paid(&w).await, (120, 360));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_edit_waits_for_a_snapshot_of_the_next_month_being_taken(owner: PgPool) {
    let w = scheduled(owner).await;
    let saturday = cell(&w, 0, FIRST_SATURDAY, "9:00-17:00");
    september_closed(&w, "=", vec![saturday]).await;
    sqlx::query("UPDATE attendance_close_snapshots SET superseded_at = now()")
        .execute(&w.owner)
        .await
        .unwrap();
    let mut payroll = w.store.pool().begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_org', $1, true)")
        .bind(w.org.to_string())
        .execute(&mut *payroll)
        .await
        .unwrap();
    ensure_close_snapshots(
        &mut payroll,
        w.org,
        SEPTEMBER,
        date!(2026 - 09 - 30),
        w.admin,
    )
    .await
    .unwrap();
    let mut monday = cell(&w, 0, LAST_OF_AUGUST, "9:00-14:00");
    monday.base_entry_id = Some(entry(&w, LAST_OF_AUGUST).await);
    let (store, caller) = (w.store.clone(), w.hr());
    let edit = tokio::spawn(async move {
        store
            .save_entries(&caller, &key(), save(vec![monday]))
            .await
    });
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    assert!(!edit.is_finished(), "the snapshot is not committed yet");
    payroll.commit().await.unwrap();
    edit.await.unwrap().unwrap();
    assert_eq!(superseded(&w).await, [true, true]);
    assert_eq!(paid(&w).await, (240, 240));
}
