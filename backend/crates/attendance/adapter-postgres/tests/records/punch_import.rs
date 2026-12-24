// SPDX-License-Identifier: LicenseRef-Proprietary
//! Integration tests for punch batch import: fallible grouping (open punches),
//! explicit per-day long-span confirmations, honest audit trail, and exact 1-based source rows.

use console_attendance_adapter_postgres::ScheduleStoreError;
use console_attendance_application::punch_import::{LongSpanConfirmationKey, ParsedPunchRow};
use console_attendance_domain::records::EntryKind;
use serde_json::Value;
use sqlx::PgPool;
use time::macros::date;

use super::save::scheduled;
use super::support::{TestReads, key, rows};

const TUE: time::Date = date!(2026 - 10 - 06);
const WED: time::Date = date!(2026 - 10 - 07);

fn punch(
    row_number: usize,
    employee_id: uuid::Uuid,
    work_date: time::Date,
    clock_in_minutes: u16,
    clock_out_minutes: Option<u16>,
) -> ParsedPunchRow {
    ParsedPunchRow {
        row_number,
        employee_id: Some(employee_id),
        employee_number: None,
        employee_name: None,
        work_date,
        clock_in_minutes,
        clock_out_minutes,
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn punch_import_preserves_open_punches_and_refuses_conflicts_atomically(owner: PgPool) {
    let w = scheduled(owner).await;

    // Closed + open on same day must be refused without partial writes.
    let (refused_mixed, fresh) = w
        .store
        .import_punch_batch(
            &w.hr(),
            &key(),
            "mixed.csv".into(),
            None,
            false,
            vec![
                punch(4, w.people[0], TUE, 540, Some(720)),
                punch(9, w.people[0], TUE, 780, None),
            ],
            Vec::new(),
            Vec::new(),
        )
        .await
        .unwrap();
    assert!(!fresh);
    assert!(!refused_mixed.committed);
    assert!(refused_mixed.batch_id.is_none());
    assert_eq!(refused_mixed.errors.len(), 1);
    assert_eq!(refused_mixed.errors[0].row_number, 9);
    assert_eq!(refused_mixed.errors[0].source_rows, vec![9]);
    assert_eq!(
        refused_mixed.errors[0].code,
        "incomplete_punch_with_closed_segments"
    );
    assert_eq!(rows(&w, "attendance_entries").await, 0);

    // Multiple open punches on same day must surface all conflicting rows.
    let (refused_multi, _) = w
        .store
        .import_punch_batch(
            &w.hr(),
            &key(),
            "multi-open.csv".into(),
            None,
            false,
            vec![
                punch(3, w.people[0], TUE, 530, None),
                punch(8, w.people[0], TUE, 590, None),
            ],
            Vec::new(),
            Vec::new(),
        )
        .await
        .unwrap();
    assert!(!refused_multi.committed);
    assert_eq!(refused_multi.errors.len(), 2);
    assert_eq!(refused_multi.errors[0].row_number, 3);
    assert_eq!(refused_multi.errors[1].row_number, 8);
    assert!(
        refused_multi
            .errors
            .iter()
            .all(|e| e.code == "multiple_open_punches")
    );
    assert_eq!(rows(&w, "attendance_entries").await, 0);

    // Single open punch persists cleanly as EntryKind::ClockInOnly.
    let (saved, fresh) = w
        .store
        .import_punch_batch(
            &w.hr(),
            &key(),
            "open-only.csv".into(),
            None,
            false,
            vec![punch(5, w.people[0], TUE, 530, None)],
            Vec::new(),
            Vec::new(),
        )
        .await
        .unwrap();
    assert!(fresh);
    assert!(saved.committed);
    assert!(saved.batch_id.is_some());
    assert_eq!(saved.imported_cells, 1);

    let month = w
        .store
        .person_month(&w.hr(), w.people[0], "2026-10".into())
        .await
        .unwrap();
    assert_eq!(month.history[0].entry.kind, EntryKind::ClockInOnly);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn punch_import_long_spans_require_confirmation_report_exact_rows_and_audit_honestly(
    owner: PgPool,
) {
    let w = scheduled(owner).await;
    let batch_rows = vec![
        punch(3, w.people[0], TUE, 540, Some(1080)),
        punch(12, w.people[1], WED, 300, Some(1380)),
    ];

    // Dry-run without confirmation detects row 12 long span cleanly.
    let (preview, _) = w
        .store
        .import_punch_batch(
            &w.hr(),
            &key(),
            "long.csv".into(),
            None,
            true,
            batch_rows.clone(),
            Vec::new(),
            Vec::new(),
        )
        .await
        .unwrap();
    assert!(!preview.committed);
    assert_eq!(preview.imported_cells, 1);
    assert_eq!(preview.error_count, 1);
    assert_eq!(preview.errors[0].row_number, 12);
    assert_eq!(preview.errors[0].source_rows, vec![12]);
    assert_eq!(preview.errors[0].code, "span_too_long");
    assert_eq!(preview.long_spans.len(), 1);
    assert_eq!(preview.long_spans[0].employee_id, w.people[1]);
    assert_eq!(preview.long_spans[0].work_date, WED);
    assert_eq!(preview.long_spans[0].span_minutes, 1080);
    assert_eq!(preview.long_spans[0].threshold_minutes, 960);
    assert_eq!(preview.long_spans[0].source_rows, vec![12]);
    assert!(!preview.long_spans[0].confirmed);

    // Unconfirmed commit writes nothing and returns committed=false.
    let (refused, fresh) = w
        .store
        .import_punch_batch(
            &w.hr(),
            &key(),
            "long.csv".into(),
            None,
            false,
            batch_rows.clone(),
            Vec::new(),
            Vec::new(),
        )
        .await
        .unwrap();
    assert!(!fresh);
    assert!(!refused.committed);
    assert!(refused.batch_id.is_none());
    assert_eq!(refused.errors[0].row_number, 12);
    assert_eq!(rows(&w, "attendance_entries").await, 0);

    // Confirming both the normal shift and the long shift must only audit the real long shift.
    let commit_key = key();
    let confirmations = vec![
        LongSpanConfirmationKey {
            employee_id: w.people[0],
            work_date: TUE,
        },
        LongSpanConfirmationKey {
            employee_id: w.people[1],
            work_date: WED,
        },
    ];
    let (applied, fresh) = w
        .store
        .import_punch_batch(
            &w.hr(),
            &commit_key,
            "long.csv".into(),
            None,
            false,
            batch_rows.clone(),
            Vec::new(),
            confirmations.clone(),
        )
        .await
        .unwrap();
    assert!(fresh);
    assert!(applied.committed);
    assert!(applied.batch_id.is_some());
    assert_eq!(applied.imported_cells, 2);
    assert_eq!(applied.long_spans.len(), 1);
    assert!(applied.long_spans[0].confirmed);

    let snap: Value = sqlx::query_scalar(
        "SELECT after_snap FROM audit_events WHERE org_id=$1 AND action='attendance.entries.save'",
    )
    .bind(w.org)
    .fetch_one(&w.owner)
    .await
    .unwrap();
    let audited = snap["long_span_confirmations"].as_array().unwrap();
    assert_eq!(audited.len(), 1);
    assert_eq!(audited[0]["employee_id"], w.people[1].to_string());
    assert_eq!(audited[0]["work_date"], WED.to_string());
    assert_eq!(audited[0]["threshold_minutes"], 960);

    // Identical replay returns committed=true with the same batch_id.
    let (replay, fresh) = w
        .store
        .import_punch_batch(
            &w.hr(),
            &commit_key,
            "long.csv".into(),
            None,
            false,
            batch_rows.clone(),
            Vec::new(),
            confirmations,
        )
        .await
        .unwrap();
    assert!(!fresh);
    assert!(replay.committed);
    assert_eq!(replay.batch_id, applied.batch_id);

    // Different confirmations under the same key conflict on fingerprint.
    let mismatch = w
        .store
        .import_punch_batch(
            &w.hr(),
            &commit_key,
            "long.csv".into(),
            None,
            false,
            batch_rows,
            Vec::new(),
            Vec::new(),
        )
        .await;
    assert!(matches!(mismatch, Err(ScheduleStoreError::Conflict(_))));
}

/// Whether a number or a name is someone's is told only about people the caller may record.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_held_row_tells_nothing_about_someone_out_of_reach(owner: PgPool) {
    let w = scheduled(owner).await;
    let before_hire = date!(2019 - 12 - 31);
    let wrong_number = |who: usize, work_date| ParsedPunchRow {
        employee_number: Some("99999".into()),
        ..punch(2, w.people[who], work_date, 540, Some(1080))
    };
    let seoul = w.seoul_hr();
    for dry_run in [true, false] {
        for (row, told) in [
            (wrong_number(2, TUE), Ok("employee_number_mismatch")),
            (wrong_number(0, before_hire), Ok("not_on_roster")),
            (wrong_number(0, TUE), Err(())),
        ] {
            let answer = w
                .store
                .import_punch_batch(
                    &seoul,
                    &key(),
                    "held.csv".into(),
                    None,
                    dry_run,
                    vec![row],
                    Vec::new(),
                    Vec::new(),
                )
                .await;
            match told {
                Ok(code) => {
                    let (receipt, _) = answer.unwrap();
                    let error = &receipt.errors[0];
                    assert_eq!(error.code, code);
                    // Whose number it is stays unsaid with the reason, and the access log names
                    // only whom the answer does.
                    let named = code == "employee_number_mismatch";
                    assert_eq!(error.person.is_some(), named);
                    assert_eq!(receipt.subjects.contains(&w.people[2]), named);
                    assert_eq!(receipt.subjects.len(), usize::from(named));
                }
                Err(()) => assert!(matches!(answer, Err(ScheduleStoreError::Forbidden))),
            }
        }
    }
    assert_eq!(rows(&w, "attendance_entries").await, 0);
}
