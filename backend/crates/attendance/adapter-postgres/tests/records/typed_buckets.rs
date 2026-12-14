// SPDX-License-Identifier: LicenseRef-Proprietary
//! Hours entered by field land in minute buckets the plan classifies on read; clock
//! times on a day with no schedule take the least legal break when none is given; a
//! closed month keeps its classification when the schedule changes.

use std::collections::BTreeMap;

use console_attendance_application::records::CellInput;
use console_attendance_application::records_read::{DayRead, SaveAdjustment};
use console_attendance_domain::records::{BUCKET_KEYS, Declared, HOLIDAY, NIGHT, OVERTIME};
use console_attendance_domain::schedule::{DayKind, Level, Window};
use sqlx::PgPool;
use time::macros::date;

use super::closed_month::{cells_refused, lock_september};
use super::save::{cell, save, scheduled};
use super::support::{TestReads, World, assign, code, key, office};

const SAT: time::Date = date!(2026 - 10 - 10);
const SUN: time::Date = date!(2026 - 10 - 11);
const TUE: time::Date = date!(2026 - 10 - 13);
const WED: time::Date = date!(2026 - 10 - 14);
const THU: time::Date = date!(2026 - 10 - 15);
const SEPT: time::Date = date!(2026 - 09 - 15);

/// Buckets as entered: `(flags, minutes)` pairs.
fn entered(lines: &[(usize, u16)]) -> Declared {
    let mut d = Declared::default();
    for (flags, minutes) in lines {
        d.work[*flags] += minutes;
    }
    d
}

fn by_field(w: &World, who: usize, date: time::Date, d: Declared) -> CellInput {
    CellInput {
        hours: Some(d),
        ..cell(w, who, date, "")
    }
}

async fn read(w: &World, who: usize, date: time::Date) -> DayRead {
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
fn buckets(d: &DayRead) -> BTreeMap<&'static str, u32> {
    let pva = d.planned_vs_actual.as_ref().unwrap();
    assert_eq!(pva.buckets.len(), BUCKET_KEYS.len(), "every bucket is read");
    pva.buckets
        .iter()
        .filter(|(_, m)| **m > 0)
        .map(|(k, m)| (*k, *m))
        .collect()
}

fn adjusted(w: &World, who: usize, date: time::Date, split: u32, added: u32) -> SaveAdjustment {
    SaveAdjustment {
        employee_id: w.people[who],
        work_date: date,
        split_minutes: split,
        break_added_minutes: added,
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
                by_field(&w, 1, TUE, entered(&[(0, 480), (OVERTIME, 60)])),
            ]),
        )
        .await
        .unwrap();
    assert_eq!(
        receipt.adjusted,
        vec![
            adjusted(&w, 2, TUE, 120, 0),
            adjusted(&w, 0, SAT, 120, 0),
            adjusted(&w, 0, SUN, 120, 0),
        ],
        "overtime entered is no split"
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
    assert_eq!(receipt.adjusted, vec![adjusted(&w, 2, TUE, 0, 60)]);
    let tue = read(&w, 2, TUE).await;
    let entry = tue.entry.as_ref().unwrap();
    assert_eq!(entry.break_minutes, Some(60));
    assert_eq!(entry.segments, vec![w2(540, 780), w2(840, 1080)]);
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
async fn a_closed_month_keeps_its_typed_days_when_the_schedule_changes(owner: PgPool) {
    let w = scheduled(owner).await;
    let store = w.store.clone().with_declared_hours(true);
    let holiday = entered(&[(HOLIDAY, 480)]);
    store
        .save_entries(
            &w.hr(),
            &key(),
            save(vec![
                by_field(&w, 2, SEPT, holiday),
                by_field(&w, 2, TUE, holiday),
            ]),
        )
        .await
        .unwrap();
    let lock = lock_september(&w).await;
    sqlx::query("INSERT INTO attendance_month_closes (org_id, month, checks, attested_by, period_lock_id) VALUES ($1, '2026-09-01', '{}', $2, $3)")
        .bind(w.org).bind(w.admin).bind(lock).execute(&w.owner).await.unwrap();
    let (pattern, _) = store
        .create_pattern(&w.hr(), &key(), office("Seoul office"))
        .await
        .unwrap();
    // A schedule reaching the closed month is refused, so its days stay as closed.
    let into_closed = store
        .assign_schedule(
            &w.hr(),
            &key(),
            assign(Level::Workplace, w.workplaces[1], pattern.id, SEPT),
        )
        .await;
    assert_eq!(code(into_closed), "schedule_month_closed");
    // From the open month on, the planned work day reclassifies the typed holiday.
    store
        .assign_schedule(
            &w.hr(),
            &key(),
            assign(
                Level::Workplace,
                w.workplaces[1],
                pattern.id,
                date!(2026 - 10 - 01),
            ),
        )
        .await
        .unwrap();
    let sept = read(&w, 2, SEPT).await;
    assert_eq!(sept.plan.kind, DayKind::NoSchedule);
    assert_eq!(buckets(&sept), BTreeMap::from([("holiday", 480)]));
    let oct = read(&w, 2, TUE).await;
    assert_eq!(oct.plan.kind, DayKind::Work);
    assert_eq!(buckets(&oct), BTreeMap::from([("plain", 480)]));
}
