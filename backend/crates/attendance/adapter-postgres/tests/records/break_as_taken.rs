// SPDX-License-Identifier: LicenseRef-Proprietary
//! A break typed with the clock times, or shown by the gap between them, is the break of that
//! day. An entry saved before that keeps the reading it was saved under.

use console_attendance_application::overtime::{OvertimeAction, OvertimeDecisionInput};
use console_attendance_application::punch_import::ParsedPunchRow;
use console_attendance_application::records::{CellInput, PreviewInput};
use console_attendance_domain::records::Mark;
use console_attendance_domain::schedule::{DayKind, Level, Window};
use sqlx::PgPool;
use time::macros::date;
use uuid::Uuid;

use super::half_leave::half_day;
use super::overtime::allow;
use super::save::{cell, save, scheduled};
use super::support::{World, assign, key, office};
use super::typed_buckets::{TUE, read};

const WED: time::Date = date!(2026 - 10 - 14);
const THU: time::Date = date!(2026 - 10 - 15);

/// Minutes paid, overtime nobody has decided, and time away of a day.
async fn figures(w: &World, who: usize, date: time::Date) -> (u32, u32, u32) {
    let r = read(w, who, date).await.recognition;
    (r.recognised, r.excess_open, r.away)
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_typed_break_is_paid_shown_and_decided_as_taken(owner: PgPool) {
    let w = scheduled(owner).await;
    let cells = || {
        vec![
            cell(&w, 0, TUE, "9-18/60"),
            cell(&w, 0, WED, "9-12,12:30-18"),
            cell(&w, 0, THU, "9-18/0"),
        ]
    };
    let preview = w
        .store
        .preview_entries(&w.hr(), PreviewInput { cells: cells() })
        .await
        .unwrap();
    w.store
        .save_entries(&w.hr(), &key(), save(cells()))
        .await
        .unwrap();
    let expected = [
        (TUE, (480, 0, 0), Some(60)),
        (WED, (510, 30, 0), None),
        (THU, (540, 60, 0), Some(0)),
    ];
    for ((date, day, typed), shown) in expected.into_iter().zip(&preview.cells) {
        assert_eq!(figures(&w, 0, date).await, day, "{date}");
        let after = shown.after.as_ref().unwrap();
        assert_eq!(
            (after.recognition.recognised, after.recognition.excess_open),
            (day.0, day.1),
            "the preview of {date}"
        );
        let stored = read(&w, 0, date).await;
        assert_eq!(stored.entry.as_ref().unwrap().break_minutes, typed);
        let asks = stored.marks.contains(&Mark::UnapprovedExcess);
        assert_eq!(asks, day.1 > 0, "{date}");
    }
    // The times stay as typed.
    let nine_to_six = Window {
        start: 540,
        end: 1080,
    };
    assert_eq!(
        read(&w, 0, TUE).await.entry.unwrap().segments,
        [nine_to_six]
    );
    // A gap at another time that stands for the planned break is named with it.
    let early = w
        .store
        .preview_entries(
            &w.hr(),
            PreviewInput {
                cells: vec![cell(&w, 1, TUE, "9-10:30,11:30-18")],
            },
        )
        .await
        .unwrap();
    let day = early.cells[0].after.as_ref().unwrap();
    let named: Vec<_> = day
        .moved_breaks
        .iter()
        .map(|m| (m.planned.start, m.taken.start))
        .collect();
    assert_eq!((day.recognition.recognised, named), (480, vec![(720, 630)]));
    // The half hour worked in the break is decided like any other overtime, by somebody who is an
    // employee and not the one it is about.
    // rls-arming: ok owner links the HR account to the second person's employee record.
    sqlx::query("UPDATE users SET employee_id=$1 WHERE org_id=$2 AND id=$3")
        .bind(w.people[1])
        .bind(w.org)
        .bind(w.admin)
        .execute(&w.owner)
        .await
        .unwrap();
    let half_hour = OvertimeDecisionInput {
        work_date: WED,
        from_minutes: 750,
        to_minutes: 780,
        reason: "Line kept running".to_owned(),
        action: OvertimeAction::PostApproved,
        non_work: None,
        cancels_id: None,
    };
    w.store
        .decide_overtime(&w.hr(), w.people[0], &key(), half_hour, allow)
        .await
        .unwrap();
    let r = read(&w, 0, WED).await.recognition;
    assert_eq!((r.recognised, r.excess_open, r.approved), (510, 0, 30));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_entry_saved_before_keeps_its_reading_until_it_is_saved_again(owner: PgPool) {
    let w = scheduled(owner).await;
    let shorter = older(&w, TUE, "[[540,720],[750,1080]]").await;
    let whole = older(&w, WED, "[[540,720],[780,1080]]").await;
    assert_eq!(figures(&w, 0, TUE).await, (480, 0, 0));
    assert_eq!(figures(&w, 0, WED).await, (480, 0, 0));
    let again = |base: Uuid, date, value: &str| CellInput {
        base_entry_id: Some(base),
        ..cell(&w, 0, date, value)
    };
    let (receipt, _) = w
        .store
        .save_entries(
            &w.hr(),
            &key(),
            save(vec![
                again(shorter, TUE, "9-12,12:30-18"),
                again(whole, WED, "9-12,13-18"),
            ]),
        )
        .await
        .unwrap();
    // The hour that was taken counts the same either way: nothing to write.
    assert_eq!((receipt.saved, receipt.unchanged), (1, 1));
    assert_eq!(figures(&w, 0, TUE).await, (510, 30, 0));
    assert_eq!(read(&w, 0, WED).await.entry.unwrap().id, whole);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_typed_break_replaces_the_break_of_a_schedule_assigned_later(owner: PgPool) {
    let w = scheduled(owner).await;
    let store = w.store.clone().with_declared_hours(true);
    let (receipt, _) = store
        .save_entries(&w.hr(), &key(), save(vec![cell(&w, 2, TUE, "9-18/30")]))
        .await
        .unwrap();
    // The typed half hour is the break of that day: the save adds none to it.
    assert!(receipt.adjusted.is_empty());
    let before = read(&w, 2, TUE).await;
    assert_eq!(before.plan.kind, DayKind::NoSchedule);
    assert_eq!(before.recognition.recognised, 510);
    let (pattern, _) = store
        .create_pattern(&w.hr(), &key(), office("Seoul office"))
        .await
        .unwrap();
    let from = date!(2026 - 10 - 01);
    store
        .assign_schedule(
            &w.hr(),
            &key(),
            assign(Level::Workplace, w.workplaces[1], pattern.id, from),
        )
        .await
        .unwrap();
    assert_eq!(figures(&w, 2, TUE).await, (510, 30, 0));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_device_file_with_the_same_times_keeps_the_break_typed_with_them(owner: PgPool) {
    let w = scheduled(owner).await;
    let typed = vec![cell(&w, 0, TUE, "9-18/0"), cell(&w, 0, WED, "9-18/0")];
    w.store
        .save_entries(&w.hr(), &key(), save(typed))
        .await
        .unwrap();
    let kept = read(&w, 0, TUE).await.entry.unwrap().id;
    let punch = |row_number, work_date, out| ParsedPunchRow {
        row_number,
        employee_id: Some(w.people[0]),
        employee_number: None,
        employee_name: None,
        work_date,
        clock_in_minutes: 540,
        clock_out_minutes: Some(out),
    };
    for dry_run in [true, false] {
        let rows = vec![punch(2, TUE, 1080), punch(3, WED, 1140)];
        let (receipt, _) = w
            .store
            .import_punch_batch(
                &w.hr(),
                &key(),
                "device.csv".into(),
                None,
                dry_run,
                rows,
                Vec::new(),
                Vec::new(),
            )
            .await
            .unwrap();
        assert_eq!((receipt.imported_cells, receipt.unchanged_cells), (1, 1));
    }
    assert_eq!(read(&w, 0, TUE).await.entry.unwrap().id, kept);
    assert_eq!(figures(&w, 0, TUE).await, (540, 60, 0));
    // Other times are another day: their break is the planned one again.
    assert_eq!(figures(&w, 0, WED).await, (540, 60, 0));
    // A person may still take the typed break back.
    let again = CellInput {
        base_entry_id: Some(kept),
        ..cell(&w, 0, TUE, "9-18")
    };
    w.store
        .save_entries(&w.hr(), &key(), save(vec![again]))
        .await
        .unwrap();
    assert_eq!(figures(&w, 0, TUE).await, (480, 0, 0));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_afternoon_of_leave_takes_the_worked_break_before_overtime(owner: PgPool) {
    let w = scheduled(owner).await;
    let days = [
        (TUE, "9-13:30/30"),
        (WED, "9-13/0"),
        (THU, "9-12,12:30-13:30"),
    ];
    let mut cells = Vec::new();
    for (date, value) in days {
        half_day(&w, date, "pm", "approved").await;
        cells.push(cell(&w, 0, date, value));
    }
    w.store
        .save_entries(&w.hr(), &key(), save(cells))
        .await
        .unwrap();
    for (date, value) in days {
        let day = read(&w, 0, date).await;
        let r = day.recognition;
        assert_eq!((r.regular, r.excess_open), (240, 0), "{value}");
        assert_eq!((r.late_in, r.early_out, r.away), (0, 0, 0), "{value}");
        assert!(day.marks.is_empty(), "{value}: {:?}", day.marks);
    }
}

/// An entry of the first person as a release before this one stored it.
async fn older(w: &World, date: time::Date, spans: &str) -> Uuid {
    let (receipt, _) = w
        .store
        .save_entries(&w.hr(), &key(), save(vec![cell(w, 1, date, "9-18")]))
        .await
        .unwrap();
    let spans: Vec<[u16; 2]> = serde_json::from_str(spans).unwrap();
    let segments: Vec<Window> = spans
        .into_iter()
        .map(|[start, end]| Window { start, end })
        .collect();
    sqlx::query_scalar(
        "INSERT INTO attendance_entries (org_id, batch_id, employee_id, work_date, kind, segments, created_by) \
         SELECT org_id, id, $2, $3, 'TIMES', $4, created_by FROM attendance_batches WHERE id = $1 RETURNING id",
    )
    .bind(receipt.batch_id)
    .bind(w.people[0])
    .bind(date)
    .bind(serde_json::to_value(segments).unwrap())
    .fetch_one(&w.owner)
    .await
    .unwrap()
}
