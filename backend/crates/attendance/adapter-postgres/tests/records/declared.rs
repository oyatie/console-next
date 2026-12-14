// SPDX-License-Identifier: LicenseRef-Proprietary
//! Hours without clock times: written only once released, stored as typed, classified by
//! the day's plan on every read, never with invented clock times.

use console_attendance_adapter_postgres::{BoardReadAccess, BoardReadTarget, ScheduleStoreError};
use console_attendance_application::records::PreviewInput;
use console_attendance_domain::records::{Declared, EntryKind, Hours, Mark};
use serde_json::json;
use sqlx::{PgPool, Postgres, Transaction};
use time::macros::date;
use uuid::Uuid;

use super::save::{cell, save, scheduled};
use super::support::{TestAccessFuture, TestReads, World, key};

pub(super) const TUE: time::Date = date!(2026 - 10 - 06);
pub(super) const WED: time::Date = date!(2026 - 10 - 07);
pub(super) const THU: time::Date = date!(2026 - 10 - 08);
pub(super) const SAT: time::Date = date!(2026 - 10 - 10);

pub(super) fn allow<'a>(_: &'a mut Transaction<'_, Postgres>) -> TestAccessFuture<'a> {
    Box::pin(async { Ok(Box::new(|_| Ok(true)) as BoardReadAccess) })
}
pub(super) fn deny<'a>(_: &'a mut Transaction<'_, Postgres>) -> TestAccessFuture<'a> {
    Box::pin(async { Ok(Box::new(|_| Ok(false)) as BoardReadAccess) })
}
pub(super) fn no_grant<'a>(_: &'a mut Transaction<'_, Postgres>) -> TestAccessFuture<'a> {
    Box::pin(async { Err(ScheduleStoreError::Forbidden) })
}
/// May decide overtime for the people of one workplace only.
pub(super) fn only(
    workplace: Uuid,
) -> impl for<'a> FnOnce(&'a mut Transaction<'_, Postgres>) -> TestAccessFuture<'a> + Send + 'static
{
    move |_| {
        Box::pin(async move {
            Ok(Box::new(move |target| {
                Ok(
                    matches!(target, BoardReadTarget::Person { workplace: Some(w) } if w == workplace),
                )
            }) as BoardReadAccess)
        })
    }
}

/// The day's open and approved typed overtime, its marks and current entry.
pub(super) async fn day(w: &World, person: usize, date: time::Date) -> (u32, u32, Vec<Mark>, Uuid) {
    let month = w
        .store
        .person_month(&w.hr(), w.people[person], "2026-10".into())
        .await
        .unwrap();
    let d = month.days.into_iter().find(|d| d.date == date).unwrap();
    let r = d.recognition;
    (r.excess_open, r.post_approved, d.marks, d.entry.unwrap().id)
}

/// A Korean word of the entry grammar, from the word list both grammars read.
pub(super) fn word(reading: &str, i: usize) -> String {
    let words: serde_json::Value =
        serde_json::from_str(include_str!("../../../domain/data/entry-words.json")).unwrap();
    words["words"][reading][i].as_str().unwrap().to_owned()
}

/// Typed hours as the quick entry stores them: work, overtime, holiday, night.
pub(super) fn hours(work: u16, overtime: u16, holiday: u16, night: u16) -> Declared {
    let typed = Hours {
        work: Some(work.max(holiday)),
        overtime,
        holiday: holiday > 0,
        night,
    };
    Declared::of(typed, work.max(holiday))
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn hours_are_refused_as_before_until_released(owner: PgPool) {
    let w = scheduled(owner).await;
    let preview = w
        .store
        .preview_entries(
            &w.hr(),
            PreviewInput {
                cells: vec![cell(&w, 0, TUE, "8h+2"), cell(&w, 1, TUE, "8")],
            },
        )
        .await
        .unwrap();
    assert_eq!(preview.cells[0].code, Some("overtime_typed"));
    assert_eq!(preview.cells[1].code, Some("hours_without_times"));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn hours_are_stored_as_typed_and_the_plan_classifies_them(owner: PgPool) {
    let w = scheduled(owner).await;
    let store = w.store.clone().with_declared_hours(true);
    let preview = store
        .preview_entries(
            &w.hr(),
            PreviewInput {
                cells: vec![
                    cell(&w, 0, TUE, &format!("8 {}", word("holiday", 1))),
                    cell(&w, 0, SAT, "+2"),
                ],
            },
        )
        .await
        .unwrap();
    assert_eq!(
        preview.cells.iter().map(|c| c.code).collect::<Vec<_>>(),
        vec![Some("declared_contradicts_plan"), Some("no_shift_to_copy")]
    );
    // Person 2 works at Seoul, which has no work schedule.
    let (receipt, _) = store
        .save_entries(
            &w.hr(),
            &key(),
            save(vec![
                cell(
                    &w,
                    0,
                    TUE,
                    &format!("8h + 2h {} {} 1h", word("overtime", 0), word("night", 0)),
                ),
                cell(&w, 1, TUE, "+30m"),
                cell(&w, 2, TUE, "10h"),
                cell(&w, 0, SAT, &format!("5 {}", word("holiday", 0))),
            ]),
        )
        .await
        .unwrap();
    assert_eq!(receipt.saved, 4);
    let stored: Vec<(String, serde_json::Value, Option<serde_json::Value>)> = sqlx::query_as(
        "SELECT kind, segments, declared FROM attendance_entries WHERE employee_id = $1 ORDER BY work_date",
    )
    .bind(w.people[0])
    .fetch_all(&w.owner)
    .await
    .unwrap();
    assert_eq!(
        stored,
        vec![
            (
                "DECLARED".into(),
                json!([]),
                Some(json!({"plain": 480, "overtime": 60, "overtime_night": 60}))
            ),
            ("DECLARED".into(), json!([]), Some(json!({"holiday": 300}))),
        ]
    );

    let month = store
        .person_month(&w.hr(), w.people[0], "2026-10".into())
        .await
        .unwrap();
    let day = month.days.iter().find(|d| d.date == TUE).unwrap();
    let entry = day.entry.as_ref().unwrap();
    assert_eq!(
        (entry.kind, entry.declared, entry.segments.len()),
        (EntryKind::Declared, Some(hours(480, 120, 0, 60)), 0)
    );
    let r = day.recognition;
    assert_eq!(
        (r.recorded, r.regular, r.outside_scheduled, r.excess_open),
        (600, 480, 120, 120)
    );
    assert!(day.intervals.is_empty(), "no clock times are invented");
    assert_eq!(day.marks, vec![Mark::UnapprovedExcess]);
    let pva = day.planned_vs_actual.as_ref().unwrap();
    assert_eq!(
        (pva.overtime_minutes, pva.night_minutes, pva.holiday_minutes),
        (120, 60, 0)
    );
    let sat = month.days.iter().find(|d| d.date == SAT).unwrap();
    assert_eq!(sat.marks, vec![Mark::WorkOnRestDay]);
    // A rest day is not a holiday: the hours typed as holiday work count as plain work.
    let sat_pva = sat.planned_vs_actual.as_ref().unwrap();
    assert_eq!(
        (sat_pva.holiday_minutes, sat_pva.buckets["plain"]),
        (0, 300)
    );

    // `+30m` alone is the planned 8 hours and half an hour more.
    let other = store
        .person_month(&w.hr(), w.people[1], "2026-10".into())
        .await
        .unwrap();
    let day = other.days.iter().find(|d| d.date == TUE).unwrap();
    assert_eq!(
        day.entry.as_ref().unwrap().declared,
        Some(hours(480, 30, 0, 0))
    );

    // No schedule: 8 hours are regular, the rest is overtime, and the missing schedule
    // only informs.
    let grid = store
        .month_grid(
            &w.hr(),
            console_attendance_adapter_postgres::GridQuery {
                month: "2026-10".into(),
                limit: 100,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let seoul = grid
        .rows
        .iter()
        .find(|r| r.employee_id == w.people[2])
        .unwrap();
    let tue = seoul.cells.iter().find(|c| c.date == TUE).unwrap();
    assert_eq!(tue.declared, Some(hours(600, 0, 0, 0)));
    assert_eq!(tue.marks, vec![Mark::NoSchedule, Mark::UnapprovedExcess]);
    assert_eq!((tue.recognised, tue.unrecognised), (600, 120));
    let unrecorded = seoul
        .cells
        .iter()
        .filter(|c| c.date != TUE && c.marks.contains(&Mark::NoSchedule))
        .count();
    assert_eq!(
        seoul.totals.blocking,
        i64::try_from(unrecorded).unwrap(),
        "the declared day's missing schedule is not blocking"
    );

    // The same value again changes nothing.
    let mut again = cell(&w, 2, TUE, "10h");
    again.base_entry_id = tue.entry_id;
    let preview = store
        .preview_entries(&w.hr(), PreviewInput { cells: vec![again] })
        .await
        .unwrap();
    assert_eq!(preview.unchanged, 1);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_database_keeps_declared_hours_to_their_shape(owner: PgPool) {
    let w = scheduled(owner).await;
    let store = w.store.clone().with_declared_hours(true);
    store
        .save_entries(&w.hr(), &key(), save(vec![cell(&w, 0, TUE, "8")]))
        .await
        .unwrap();
    for (kind, segments, declared) in [
        ("DECLARED", json!([]), None),
        (
            "TIMES",
            json!([{"start": 540, "end": 1080}]),
            Some(json!({"work": 1, "overtime": 0, "holiday": 0, "night": 0})),
        ),
        (
            "DECLARED",
            json!([]),
            Some(json!({"work": 240, "overtime": 0, "holiday": 240, "night": 0})),
        ),
        (
            "DECLARED",
            json!([]),
            Some(json!({"work": 1440, "overtime": 1, "holiday": 0, "night": 0})),
        ),
        (
            "DECLARED",
            json!([]),
            Some(json!({"work": 60, "overtime": 0, "holiday": 0, "night": 61})),
        ),
        (
            "DECLARED",
            json!([]),
            Some(json!({"work": 0, "overtime": 0, "holiday": 0, "night": 0})),
        ),
        (
            "DECLARED",
            json!([]),
            Some(json!({"work": 60.5, "overtime": 0, "holiday": 0, "night": 0})),
        ),
        (
            "DECLARED",
            json!([]),
            Some(json!({"work": 60, "overtime": 0, "holiday": 0})),
        ),
        (
            "DECLARED",
            json!([]),
            Some(json!({"work": 60, "overtime": 0, "holiday": 0, "night": 0, "extra": 1})),
        ),
    ] {
        let err = sqlx::query(
            "INSERT INTO attendance_entries (org_id, batch_id, employee_id, work_date, kind, segments, declared, created_by) \
             SELECT org_id, batch_id, employee_id, work_date + 30, $1, $2, $3, created_by FROM attendance_entries LIMIT 1",
        )
        .bind(kind)
        .bind(&segments)
        .bind(&declared)
        .execute(&w.owner)
        .await
        .unwrap_err();
        assert!(
            err.to_string()
                .contains("attendance_entries_declared_check"),
            "{kind} {declared:?}: {err}"
        );
    }
}
