// SPDX-License-Identifier: LicenseRef-Proprietary
//! Typed days against punches, payroll holds and writers outside the app.

use console_attendance_adapter_postgres::{PayrollHolds, payroll_holds_for_employees};
use console_attendance_application::punch_import::ParsedPunchRow;
use serde_json::json;
use sqlx::PgPool;
use time::macros::date;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use super::declared::{THU, TUE, WED, day};
use super::save::{cell, save, scheduled};
use super::support::{World, key};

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
        employee_name: None,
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
    // A punch the import would hold for confirmation leaves the typed day alone too.
    let long = ParsedPunchRow {
        clock_in_minutes: 300,
        clock_out_minutes: Some(1380),
        ..punch(4, TUE)
    };
    let (receipt, _) = w
        .store
        .import_punch_batch(
            &w.hr(),
            &key(),
            "device.csv".into(),
            None,
            true,
            vec![long],
            Vec::new(),
            Vec::new(),
        )
        .await
        .unwrap();
    assert_eq!((receipt.error_count, receipt.long_spans.len()), (0, 0));
    assert_eq!(
        receipt
            .declared_kept
            .iter()
            .map(|k| k.source_rows.clone())
            .collect::<Vec<_>>(),
        vec![vec![4]]
    );
    // Another branch's typed day is refused as any of its rows is, and never listed.
    for dry_run in [true, false] {
        let refused = w
            .store
            .import_punch_batch(
                &w.seoul_hr(),
                &key(),
                "device.csv".into(),
                None,
                dry_run,
                vec![punch(2, TUE)],
                Vec::new(),
                Vec::new(),
            )
            .await;
        let (receipt, _) = refused.unwrap();
        assert!(!receipt.committed && receipt.declared_kept.is_empty());
        let errors = receipt.errors.iter().map(|e| e.code.as_str());
        assert_eq!(
            errors.collect::<Vec<_>>(),
            ["not_on_roster"],
            "dry run {dry_run}"
        );
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_database_refuses_typed_hours_whose_fields_are_not_numbers(owner: PgPool) {
    let mut w = scheduled(owner).await;
    w.store = w.store.clone().with_declared_hours(true);
    w.store
        .save_entries(&w.hr(), &key(), save(vec![cell(&w, 0, TUE, "8h")]))
        .await
        .unwrap();
    let typed = day(&w, 0, TUE).await.3;
    for bad in [
        json!({"plain": 480, "break": [60]}),
        json!({"plain": 60, "away": []}),
    ] {
        let refused = sqlx::query(
            "INSERT INTO attendance_entries (org_id, batch_id, employee_id, work_date, kind, segments, created_by, declared) \
             SELECT org_id, batch_id, employee_id, work_date, kind, segments, created_by, $2 FROM attendance_entries WHERE id = $1",
        )
        .bind(typed)
        .bind(&bad)
        .execute(&w.owner)
        .await
        .unwrap_err();
        let check = refused
            .as_database_error()
            .and_then(|e| e.constraint().map(str::to_owned));
        assert_eq!(
            check.as_deref(),
            Some("attendance_entries_declared_check"),
            "{bad}"
        );
    }
}

/// What payroll holds for the first two people in October, as the runtime role reads it.
async fn payroll_holds(w: &World, cutoff: Option<OffsetDateTime>) -> PayrollHolds {
    payroll_holds_of(w, &[w.people[0], w.people[1]], cutoff).await
}

/// What payroll holds for `people` in October, as the runtime role reads it.
pub(super) async fn payroll_holds_of(
    w: &World,
    people: &[Uuid],
    cutoff: Option<OffsetDateTime>,
) -> PayrollHolds {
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
        people,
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
