// SPDX-License-Identifier: LicenseRef-Proprietary
//! Hours entered by field land in minute buckets the plan classifies on read; clock
//! times on a day with no schedule take the least legal break when none is given; a
//! closed month keeps its classification when the schedule changes.

use std::collections::BTreeMap;

use console_attendance_application::records::{CellInput, CorrectInput};
use console_attendance_application::records_read::{AdjustmentKind, DayRead, SaveAdjustment};
use console_attendance_domain::records::{BUCKET_KEYS, Declared, HOLIDAY, NIGHT, OVERTIME};
use console_attendance_domain::schedule::{DayKind, Window};
use sqlx::PgPool;
use time::macros::date;

use super::closed_month::cells_refused;
use super::save::{cell, paper, save, scheduled};
use super::support::{TestReads, World, key};
use AdjustmentKind::{BreakAdded, RestDayNotHoliday, Split};

const SAT: time::Date = date!(2026 - 10 - 10);
const SUN: time::Date = date!(2026 - 10 - 11);
pub(super) const TUE: time::Date = date!(2026 - 10 - 13);
const WED: time::Date = date!(2026 - 10 - 14);
const THU: time::Date = date!(2026 - 10 - 15);
pub(super) const SEPT: time::Date = date!(2026 - 09 - 15);

/// Buckets as entered: `(flags, minutes)` pairs.
pub(super) fn entered(lines: &[(usize, u16)]) -> Declared {
    let mut d = Declared::default();
    for (flags, minutes) in lines {
        d.work[*flags] += minutes;
    }
    d
}

pub(super) fn by_field(w: &World, who: usize, date: time::Date, d: Declared) -> CellInput {
    CellInput {
        hours: Some(d),
        ..cell(w, who, date, "")
    }
}

pub(super) async fn read(w: &World, who: usize, date: time::Date) -> DayRead {
    let month = format!("{:04}-{:02}", date.year(), u8::from(date.month()));
    w.store
        .person_month(&w.hr(), w.people[who], month)
        .await
        .unwrap()
        .days
        .into_iter()
        .find(|d| d.date == date)
        .unwrap()
}

/// The day's non-zero classified buckets, by key.
pub(super) fn buckets(d: &DayRead) -> BTreeMap<&'static str, u32> {
    let pva = d.planned_vs_actual.as_ref().unwrap();
    assert_eq!(pva.buckets.len(), BUCKET_KEYS.len(), "every bucket is read");
    pva.buckets
        .iter()
        .filter(|(_, m)| **m > 0)
        .map(|(k, m)| (*k, *m))
        .collect()
}

fn adjusted(
    w: &World,
    who: usize,
    date: time::Date,
    kind: AdjustmentKind,
    minutes: u32,
) -> SaveAdjustment {
    SaveAdjustment {
        employee_id: w.people[who],
        work_date: date,
        kind,
        minutes,
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn hours_by_field_are_classified_by_the_plan_and_the_receipt_names_the_split(owner: PgPool) {
    let w = scheduled(owner).await;
    let holiday_night = entered(&[(HOLIDAY, 480), (HOLIDAY | NIGHT, 120)]);
    // Before hours entry is released, fields are refused as typed hours are.
    let refused = w
        .store
        .save_entries(
            &w.hr(),
            &key(),
            save(vec![by_field(&w, 2, TUE, holiday_night)]),
        )
        .await;
    assert_eq!(cells_refused(refused), vec!["hours_without_times"]);
    let store = w.store.clone().with_declared_hours(true);
    // Holiday work on a planned work day is refused.
    let refused = store
        .save_entries(
            &w.hr(),
            &key(),
            save(vec![by_field(&w, 0, TUE, entered(&[(HOLIDAY, 480)]))]),
        )
        .await;
    assert_eq!(cells_refused(refused), vec!["declared_contradicts_plan"]);
    // Person 2 works at Seoul, which has no work schedule; persons 0 and 1 have a
    // five-day week whose Saturday is a rest day and Sunday the weekly holiday.
    let (receipt, _) = store
        .save_entries(
            &w.hr(),
            &key(),
            save(vec![
                by_field(&w, 2, TUE, holiday_night),
                by_field(&w, 0, SAT, entered(&[(0, 600)])),
                by_field(&w, 0, SUN, entered(&[(0, 600)])),
                by_field(&w, 1, SAT, entered(&[(HOLIDAY, 600)])),
                by_field(&w, 1, TUE, entered(&[(0, 480), (OVERTIME, 60)])),
            ]),
        )
        .await
        .unwrap();
    assert_eq!(
        receipt.adjusted,
        vec![
            adjusted(&w, 2, TUE, Split, 120),
            adjusted(&w, 0, SAT, Split, 120),
            adjusted(&w, 0, SUN, Split, 120),
            adjusted(&w, 1, SAT, Split, 120),
            adjusted(&w, 1, SAT, RestDayNotHoliday, 600),
        ],
        "overtime entered is no split; holiday work typed on a rest day is named"
    );
    // A ten-hour holiday whose last two hours are at night: 8h holiday, 2h holiday
    // overtime at night; holiday 10h, overtime 2h, night 2h in all.
    let tue = read(&w, 2, TUE).await;
    assert_eq!(tue.entry.as_ref().unwrap().declared, Some(holiday_night));
    assert_eq!(
        buckets(&tue),
        BTreeMap::from([("holiday", 480), ("holiday_overtime_night", 120)])
    );
    let pva = tue.planned_vs_actual.as_ref().unwrap();
    assert_eq!(
        (pva.holiday_minutes, pva.overtime_minutes, pva.night_minutes),
        (600, 120, 120)
    );
    // A rest day is not a holiday: 8h plain and 2h overtime, all of it to approve.
    let sat = read(&w, 0, SAT).await;
    assert_eq!(sat.plan.kind, DayKind::RestDay);
    assert_eq!(
        buckets(&sat),
        BTreeMap::from([("plain", 480), ("overtime", 120)])
    );
    assert_eq!(sat.recognition.excess_open, 600);
    // Hours typed as holiday work on a rest day are kept as typed and read as work.
    let typed_holiday = read(&w, 1, SAT).await;
    assert_eq!(
        typed_holiday.entry.as_ref().unwrap().declared,
        Some(entered(&[(HOLIDAY, 600)]))
    );
    assert_eq!(buckets(&typed_holiday), buckets(&sat));
    let sun = read(&w, 0, SUN).await;
    assert_eq!(sun.plan.kind, DayKind::WeeklyHoliday);
    assert_eq!(
        buckets(&sun),
        BTreeMap::from([("holiday", 480), ("holiday_overtime", 120)])
    );
    let mon = read(&w, 1, TUE).await;
    assert_eq!(
        buckets(&mon),
        BTreeMap::from([("plain", 480), ("overtime", 60)])
    );
    assert_eq!(mon.recognition.excess_open, 60);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn clock_times_with_no_schedule_and_no_break_take_the_least_legal_break(owner: PgPool) {
    let w = scheduled(owner).await;
    let w2 = |start, end| Window { start, end };
    // Before release a day with no schedule still counts the whole span.
    w.store
        .save_entries(&w.hr(), &key(), save(vec![cell(&w, 2, THU, "9-18")]))
        .await
        .unwrap();
    let thu = read(&w, 2, THU).await;
    let before = thu.entry.as_ref().unwrap().id;
    assert_eq!(thu.entry.as_ref().unwrap().break_minutes, None);
    assert_eq!(thu.recognition.recognised, 540);
    let store = w.store.clone().with_declared_hours(true);
    let (receipt, _) = store
        .save_entries(
            &w.hr(),
            &key(),
            save(vec![
                cell(&w, 2, TUE, "9-18"),
                cell(&w, 2, WED, "9-12,13-18"),
                cell(&w, 0, TUE, "9-18"),
            ]),
        )
        .await
        .unwrap();
    assert_eq!(receipt.adjusted, vec![adjusted(&w, 2, TUE, BreakAdded, 60)]);
    let tue = read(&w, 2, TUE).await;
    let entry = tue.entry.as_ref().unwrap();
    assert_eq!(entry.break_minutes, Some(60));
    // The times stay as entered; the break comes out of them on read.
    assert_eq!(entry.segments, vec![w2(540, 1080)]);
    assert_eq!(tue.recognition.recognised, 480);
    assert_eq!(buckets(&tue), BTreeMap::from([("plain", 480)]));
    // An hour stepped out between the spans already meets the floor.
    let wed = read(&w, 2, WED).await;
    assert_eq!(wed.entry.as_ref().unwrap().break_minutes, None);
    assert_eq!(wed.recognition.recognised, 480);
    // A scheduled day keeps the schedule's break.
    let scheduled_day = read(&w, 0, TUE).await;
    assert_eq!(scheduled_day.entry.as_ref().unwrap().break_minutes, None);
    assert_eq!(scheduled_day.recognition.recognised, 480);
    // Saving the same times again changes nothing.
    let (again, _) = store
        .save_entries(
            &w.hr(),
            &key(),
            save(vec![
                CellInput {
                    base_entry_id: Some(entry.id),
                    ..cell(&w, 2, TUE, "9-18")
                },
                CellInput {
                    base_entry_id: Some(before),
                    ..cell(&w, 2, THU, "9-18")
                },
            ]),
        )
        .await
        .unwrap();
    assert_eq!((again.saved, again.unchanged), (1, 1));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_correction_by_hours_is_classified_and_its_receipt_names_the_split(owner: PgPool) {
    let w = scheduled(owner).await;
    let store = w.store.clone().with_declared_hours(true);
    store
        .save_entries(&w.hr(), &key(), save(vec![cell(&w, 0, TUE, "9-18")]))
        .await
        .unwrap();
    let id = read(&w, 0, TUE).await.entry.unwrap().id;
    let fix = |hours| CorrectInput {
        value: String::new(),
        long_span_confirmed: false,
        reason: "timesheet checked".into(),
        evidence: paper(),
        hours: Some(hours),
        approves_minutes: 0,
        clocked_at: None,
    };
    // Each bucket fits its field, yet together they pass a day.
    let refused = store
        .correct_entry(
            &w.hr(),
            &key(),
            id,
            fix(entered(&[(0, 1440), (NIGHT, 1440)])),
        )
        .await;
    assert_eq!(cells_refused(refused), vec!["hours_over_day"]);
    // Ten hours on a planned eight-hour day: two of them past the contract, the last at night.
    let (receipt, _) = store
        .correct_entry(&w.hr(), &key(), id, fix(entered(&[(0, 540), (NIGHT, 60)])))
        .await
        .unwrap();
    assert_eq!(receipt.adjusted, vec![adjusted(&w, 0, TUE, Split, 120)]);
    let tue = read(&w, 0, TUE).await;
    let entry = tue.entry.as_ref().unwrap();
    assert_eq!(
        (entry.kind, entry.segments.len()),
        (console_attendance_domain::records::EntryKind::Declared, 0)
    );
    assert_eq!(
        buckets(&tue),
        BTreeMap::from([("plain", 480), ("overtime", 60), ("overtime_night", 60)])
    );
    assert_eq!(tue.recognition.excess_open, 120);
}
