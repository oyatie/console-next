// SPDX-License-Identifier: LicenseRef-Proprietary
//! Approved leave of the morning and of the afternoon of one day is a full day of leave: the day
//! owes no record, shows and closes as one. Anything less still owes the record, and a month
//! closed before keeps what it stored.
use console_attendance_application::CloseMonth;
use console_attendance_domain::records::{HalfLeave, Mark, OffWork};
use console_attendance_domain::schedule::DayKind;
use serde_json::{Value, json};
use sqlx::PgPool;
use time::{Date, macros::date};

use super::close_marks::marks;
use super::close_snapshot::{ensure, pending, snapshots};
use super::half_leave::{half_day, october};
use super::own_month::{linked, on, read, record, unlink_hr};
use super::save::{cell, scheduled};
use super::support::{TestReads, World, seed};

const OFF: Date = date!(2026 - 10 - 13);
const FIRST: Date = date!(2026 - 10 - 01);
const LAST: Date = date!(2026 - 10 - 31);

/// Both halves of the day off for the first person.
async fn both_halves(w: &World) {
    half_day(w, OFF, "am", "approved").await;
    half_day(w, OFF, "pm", "approved").await;
}

/// The whole day off for the second person.
async fn full_day(w: &World) {
    let sql = format!(
        "INSERT INTO leave_requests (org_id,branch_id,requester_user_id,subject_employee_id,leave_type,days,start_date,end_date,status,decided_by,decided_at,charge_state,charge_review_reasons,charge_units) \
         VALUES ('{}','{}',gen_random_uuid(),'{}','annual',1,'{OFF}','{OFF}','approved','{}',statement_timestamp(),'legacy_unverified',ARRAY[]::TEXT[],1)",
        w.org, w.branches[0], w.people[1], w.admin
    );
    seed(&w.owner, sql).await;
}

/// Every work day of October for both people as scheduled, but for the days `other` records.
async fn record_october(w: &World, other: impl Fn(Date) -> Option<&'static str>) {
    let days = october(w, 0).await.into_iter();
    let days = days.filter(|day| day.plan_kind == DayKind::Work);
    let days: Vec<_> = days
        .map(|day| (day.date, other(day.date).unwrap_or("=")))
        .filter(|(_, value)| !value.is_empty())
        .collect();
    let of = |who| days.iter().map(move |(d, value)| cell(w, who, *d, value));
    record(w, of(0).chain(of(1)).collect()).await;
}

fn close(w: &World) -> CloseMonth {
    CloseMonth {
        month: "2026-10".into(),
        branch_scope: Some(w.branches[0]),
        attest: true,
    }
}

/// What the month's current snapshot holds of one person's day, without the ids.
async fn stored(w: &World, who: usize, day: Date) -> Value {
    sqlx::query_scalar(
        "SELECT to_jsonb(d) - 'employee_id' - 'snapshot_id' FROM attendance_close_snapshot_days d \
         JOIN attendance_close_snapshots s ON s.id = d.snapshot_id AND s.superseded_at IS NULL \
         WHERE d.employee_id = $1 AND d.work_date = $2",
    )
    .bind(w.people[who])
    .bind(day)
    .fetch_one(&w.owner)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn two_approved_halves_show_and_close_as_a_full_day_of_leave(owner: PgPool) {
    let (w, me) = linked(owner).await;
    unlink_hr(&w).await;
    both_halves(&w).await;
    full_day(&w).await;
    record_october(&w, |day| (day == OFF).then_some("")).await;
    let own = read(&w, me, "2026-10").await;
    assert_eq!(on(&own, OFF).off_work, Some(OffWork::AnnualLeave));
    let shown = [october(&w, 0).await, october(&w, 1).await]
        .map(|cells| json!(cells.iter().find(|c| c.date == OFF).unwrap()));
    assert_eq!(shown[0], shown[1]);
    assert_eq!(shown[0]["marks"], Value::Null, "nothing to put right");

    w.store.close_month(&w.hr(), close(&w)).await.unwrap();
    assert_eq!(stored(&w, 0, OFF).await, stored(&w, 1, OFF).await);
}

/// Work on such a day is kept and judged as on a full day of leave.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn work_on_two_halves_of_leave_is_kept_as_on_a_full_day(owner: PgPool) {
    let w = scheduled(owner).await;
    both_halves(&w).await;
    full_day(&w).await;
    record_october(&w, |day| (day == OFF).then_some("10-17")).await;
    let mut shown = Vec::new();
    for who in w.people {
        let month = w.store.person_month(&w.hr(), who, "2026-10".into()).await;
        let days = month.unwrap().days;
        let mut day = json!(days.iter().find(|d| d.date == OFF).unwrap());
        if let Some(entry) = day.get_mut("entry").and_then(Value::as_object_mut) {
            entry.remove("id");
        }
        shown.push(day);
    }
    assert_eq!(shown[0], shown[1]);
    assert_eq!(shown[0]["recognition"]["recognised"], json!(360));
    w.store.close_month(&w.hr(), close(&w)).await.unwrap();
    assert_eq!(stored(&w, 0, OFF).await, stored(&w, 1, OFF).await);
    assert_eq!(stored(&w, 0, OFF).await["plain"], json!(360));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn less_than_two_approved_halves_still_owes_the_record(owner: PgPool) {
    let (w, me) = linked(owner).await;
    unlink_hr(&w).await;
    let owed = [
        (date!(2026 - 10 - 13), "pm", "pending"),
        (date!(2026 - 10 - 14), "pm", "returned"),
        (date!(2026 - 10 - 15), "pm", "rejected"),
        // The same half twice is half a day.
        (date!(2026 - 10 - 16), "am", "approved"),
    ];
    for (day, half, status) in owed {
        half_day(&w, day, "am", "approved").await;
        half_day(&w, day, half, status).await;
    }
    let half_days = |day| owed.iter().any(|(owed, ..)| *owed == day).then_some("");
    record_october(&w, half_days).await;
    // The second person has no leave at all on those days.
    let others = owed.map(|(day, ..)| cell(&w, 1, day, "="));
    record(&w, others.into()).await;

    let own = read(&w, me, "2026-10").await;
    for (day, half, status) in owed {
        let shown = on(&own, day);
        assert_eq!(
            (shown.off_work, &shown.marks[..]),
            (None, &[Mark::NoRecord][..]),
            "{half} {status}"
        );
        assert_eq!(shown.half_leave, [HalfLeave::Am]);
    }
    let checks = w.store.close_checks(&w.hr(), &close(&w)).await.unwrap();
    assert_eq!(
        marks(&checks.checks),
        [(Some(Mark::NoRecord), false, Some("4".into()))]
    );
}

/// A month closed while the day still owed its record keeps every row, and a snapshot taken of it
/// again gives payroll the same minutes.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_month_closed_before_keeps_its_rows_and_its_payroll_minutes(owner: PgPool) {
    let w = scheduled(owner).await;
    // What had to be entered to close it: the second person's day is the control.
    record_october(&w, |day| (day == OFF).then_some("\u{acb0}")).await;
    w.store.close_month(&w.hr(), close(&w)).await.unwrap();
    let month = || async {
        sqlx::query_as::<_, (Value, Value)>(
            "SELECT to_jsonb(d) - 'snapshot_id', to_jsonb(d) - 'snapshot_id' - 'off_work' \
             FROM attendance_close_snapshot_days d \
             JOIN attendance_close_snapshots s ON s.id = d.snapshot_id AND s.superseded_at IS NULL \
             ORDER BY d.employee_id, d.work_date",
        )
        .fetch_all(&w.owner)
        .await
        .unwrap()
    };
    let before = month().await;
    both_halves(&w).await;
    assert_eq!(pending(&w, FIRST, LAST).await, Vec::<Date>::new());
    ensure(&w, FIRST, LAST).await;
    assert_eq!(snapshots(&w, FIRST).await.len(), 1, "the close stands");
    assert_eq!(month().await, before);

    let retire = "UPDATE attendance_close_snapshots SET superseded_at = now()";
    seed(&w.owner, retire.into()).await;
    ensure(&w, FIRST, LAST).await;
    assert_eq!(snapshots(&w, FIRST).await.len(), 2);
    let minutes = |rows: Vec<(Value, Value)>| rows.into_iter().map(|r| r.1).collect::<Vec<_>>();
    assert_eq!(minutes(month().await), minutes(before));
    assert_eq!(stored(&w, 0, OFF).await["off_work"], json!("ANNUAL_LEAVE"));
}
