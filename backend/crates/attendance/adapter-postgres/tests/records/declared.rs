// SPDX-License-Identifier: LicenseRef-Proprietary
//! Hours without clock times: written only once released, stored as typed, classified by
//! the day's plan on every read, never with invented clock times.

use console_attendance_adapter_postgres::{
    BoardReadAccess, BoardReadTarget, PayrollHolds, ScheduleStoreError, payroll_holds_for_employees,
};
use console_attendance_application::overtime::DeclaredOvertimeDecisionInput;
use console_attendance_application::punch_import::ParsedPunchRow;
use console_attendance_application::records::{CorrectInput, PreviewInput};
use console_attendance_domain::records::{Declared, EntryKind, Hours, Mark};
use serde_json::json;
use sqlx::{PgPool, Postgres, Transaction};
use time::macros::date;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use super::save::{cell, paper, save, scheduled};
use super::support::{TestAccessFuture, TestReads, World, key};

const TUE: time::Date = date!(2026 - 10 - 06);
const WED: time::Date = date!(2026 - 10 - 07);
const THU: time::Date = date!(2026 - 10 - 08);
const SAT: time::Date = date!(2026 - 10 - 10);

fn allow<'a>(_: &'a mut Transaction<'_, Postgres>) -> TestAccessFuture<'a> {
    Box::pin(async { Ok(Box::new(|_| Ok(true)) as BoardReadAccess) })
}
fn deny<'a>(_: &'a mut Transaction<'_, Postgres>) -> TestAccessFuture<'a> {
    Box::pin(async { Ok(Box::new(|_| Ok(false)) as BoardReadAccess) })
}
fn no_grant<'a>(_: &'a mut Transaction<'_, Postgres>) -> TestAccessFuture<'a> {
    Box::pin(async { Err(ScheduleStoreError::Forbidden) })
}
/// May decide overtime for the people of one workplace only.
fn only(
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
async fn day(w: &World, person: usize, date: time::Date) -> (u32, u32, Vec<Mark>, Uuid) {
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
fn word(reading: &str, i: usize) -> String {
    let words: serde_json::Value =
        serde_json::from_str(include_str!("../../../domain/data/entry-words.json")).unwrap();
    words["words"][reading][i].as_str().unwrap().to_owned()
}

/// Typed hours as the quick entry stores them: work, overtime, holiday, night.
fn hours(work: u16, overtime: u16, holiday: u16, night: u16) -> Declared {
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
                Some(json!({"work": 480, "overtime": 120, "holiday": 0, "night": 60}))
            ),
            (
                "DECLARED".into(),
                json!([]),
                Some(json!({"work": 0, "overtime": 0, "holiday": 300, "night": 0}))
            ),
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
    assert_eq!(sat.planned_vs_actual.as_ref().unwrap().holiday_minutes, 300);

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

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn punches_never_replace_hours_someone_typed(owner: PgPool) {
    let mut w = scheduled(owner).await;
    w.store = w.store.clone().with_declared_hours(true);
    w.store
        .save_entries(&w.hr(), &key(), save(vec![cell(&w, 0, TUE, "8h+2")]))
        .await
        .unwrap();
    let typed = day(&w, 0, TUE).await.3;
    let punch = |row_number, work_date| ParsedPunchRow {
        row_number,
        employee_id: Some(w.people[0]),
        employee_number: None,
        work_date,
        clock_in_minutes: 540,
        clock_out_minutes: Some(1080),
    };
    for dry_run in [true, false] {
        let (receipt, _) = w
            .store
            .import_punch_batch(
                &w.hr(),
                &key(),
                "device.csv".into(),
                None,
                dry_run,
                vec![punch(2, TUE), punch(3, WED)],
                Vec::new(),
                Vec::new(),
            )
            .await
            .unwrap();
        assert_eq!(receipt.imported_cells, 1, "dry run {dry_run}");
        assert_eq!(
            receipt
                .declared_kept
                .iter()
                .map(|k| (
                    k.employee_id,
                    k.work_date,
                    k.value.as_str(),
                    k.source_rows.clone()
                ))
                .collect::<Vec<_>>(),
            vec![(w.people[0], TUE, "09:00-18:00", vec![2])]
        );
    }
    assert_eq!(
        day(&w, 0, TUE).await.3,
        typed,
        "the typed hours stay the day's entry"
    );
}

/// What payroll holds for the first two people in October, as the runtime role reads it.
async fn payroll_holds(w: &World, cutoff: Option<OffsetDateTime>) -> PayrollHolds {
    let mut tx = w.owner.begin().await.unwrap();
    sqlx::query("SET LOCAL ROLE console_rt")
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query("SELECT set_config('app.current_org',$1,true)")
        .bind(w.org.to_string())
        .execute(tx.as_mut())
        .await
        .unwrap();
    payroll_holds_for_employees(
        &mut tx,
        w.org,
        &[w.people[0], w.people[1]],
        date!(2026 - 10 - 01),
        date!(2026 - 10 - 31),
        cutoff,
    )
    .await
    .unwrap()
}

/// Typed overtime still open at a payroll cutoff is held in minutes, under the rule that holds
/// recorded time; a typed day itself, or typed overtime approved before the cutoff, never is.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn payroll_holds_typed_overtime_open_at_the_cutoff_and_nothing_else(owner: PgPool) {
    let mut w = scheduled(owner).await;
    w.store = w.store.clone().with_declared_hours(true);
    let typed = vec![
        cell(&w, 0, TUE, "8h+2"),
        cell(&w, 0, WED, "8"),
        cell(&w, 0, THU, "8h+2"),
        cell(&w, 1, TUE, "8h+2"),
    ];
    w.store
        .save_entries(&w.hr(), &key(), save(typed))
        .await
        .unwrap();
    let now = OffsetDateTime::now_utc();
    let cutoff = now - Duration::hours(2);
    // rls-arming: ok owner seeds an approval of Thursday's typed minutes recorded before the cutoff.
    sqlx::query(
        "INSERT INTO attendance_declared_overtime_approvals
          (org_id,employee_id,work_date,entry_id,minutes,approver_employee_id,reason,recorded_by,
           recorded_at,idempotency_key,request_fingerprint)
         VALUES ($1,$2,$3,$4,120,$5,'Supervisor confirmed the sheet',$6,$7,
           'approved-before-the-cutoff',repeat('a',64))",
    )
    .bind(w.org)
    .bind(w.people[0])
    .bind(THU)
    .bind(day(&w, 0, THU).await.3)
    .bind(w.people[1])
    .bind(w.admin)
    .bind(cutoff - Duration::hours(1))
    .execute(&w.owner)
    .await
    .unwrap();
    // Without a dated employer rule nothing open is held, typed or recorded.
    assert!(payroll_holds(&w, Some(cutoff)).await.1.is_empty());
    // rls-arming: ok owner adds a dated employer rule known before the cutoff.
    sqlx::query(
        "INSERT INTO overtime_rule_attestations
          (org_id,confirmed_on,rule_reference,worker_notice_method,recorded_by,created_at)
        VALUES ($1,'2026-10-05','Rules A','Written',$2,$3)",
    )
    .bind(w.org)
    .bind(w.admin)
    .bind(cutoff - Duration::days(1))
    .execute(&w.owner)
    .await
    .unwrap();
    let (windows, typed) = payroll_holds(&w, Some(cutoff)).await;
    assert!(windows.is_empty());
    let mut rows: Vec<_> = typed
        .iter()
        .map(|r| (r.employee_id, r.work_date, r.minutes, r.settlement_state))
        .collect();
    rows.sort_unstable();
    let mut held = vec![
        (w.people[0], TUE, 120, "HELD"),
        (w.people[1], TUE, 120, "HELD"),
    ];
    held.sort_unstable();
    assert_eq!(rows, held);
    let tue = typed.iter().find(|r| r.employee_id == w.people[0]).unwrap();
    assert_eq!(tue.entry_id, day(&w, 0, TUE).await.3);
    // A cutoff not yet passed holds nothing open.
    assert!(payroll_holds(&w, None).await.1.is_empty());
    assert!(
        payroll_holds(&w, Some(now + Duration::days(1)))
            .await
            .1
            .is_empty()
    );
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
    w.store
        .save_entries_approving(&w.hr(), &key(), save(batch), only(w.workplaces[0]))
        .await
        .unwrap();
    assert_eq!(approved(&w, 0).await, vec![(TUE, 120), (WED, 60)]);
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
}
