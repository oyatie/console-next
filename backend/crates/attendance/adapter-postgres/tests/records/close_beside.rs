// SPDX-License-Identifier: LicenseRef-Proprietary
//! What goes on beside a close while it judges the days of its month: leave is decided, people clock in, schedules and
//! staff change, another month is closed.

use console_attendance_adapter_postgres::{AttendanceStoreError, GridQuery};
use console_attendance_application::{CloseMonth, MonthCloseRead};
use console_platform_db::{
    PeriodLockDomain, assert_employee_payroll_period_open, lock_period_lock_key,
};
use console_platform_test_support::overlap::overlap;
use sqlx::PgPool;
use std::sync::Mutex;
use time::macros::date;
use tracing::field::{Field, Visit};
use tracing::instrument::WithSubscriber as _;
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Metadata, Subscriber};

use super::close_snapshot::{record_month, record_october, snapshots};
use super::closed_month_order::until_waiting;
use super::save::scheduled;
use super::support::{TestReads, World, seed};

const LEAVE: time::Date = date!(2026 - 10 - 13);

fn close(month: &str) -> CloseMonth {
    CloseMonth {
        month: month.into(),
        branch_scope: None,
        attest: true,
    }
}

/// October and November as scheduled, for everyone employed in them.
async fn recorded(owner: PgPool) -> World {
    let w = scheduled(owner).await;
    record_october(&w).await;
    record_month(&w, "2026-11", vec![]).await;
    // The one person without a schedule would hold the closes.
    let later = format!(
        "UPDATE employees SET hire_on = '2026-12-01' WHERE id = '{}'",
        w.people[2]
    );
    seed(&w.owner, later).await;
    w
}

/// Leave of person 0 on a day without a record.
async fn leave(w: &World, status: &str) {
    let person = w.people[0];
    seed(&w.owner, format!(
        "DELETE FROM attendance_entries WHERE employee_id = '{person}' AND work_date = '{LEAVE}'; \
         INSERT INTO leave_requests (org_id,branch_id,requester_user_id,subject_employee_id,leave_type,days,start_date,end_date, \
             status,decided_by,decided_at,charge_state,charge_review_reasons,charge_units) \
           VALUES ('{}','{}',gen_random_uuid(),'{person}','annual',1,'{LEAVE}','{LEAVE}','pending',NULL,NULL,'review_required',ARRAY['missing_calendar'],NULL); \
         {}",
        w.org, w.branches[0], decided(status)
    )).await;
}

fn decided(status: &str) -> String {
    format!(
        "UPDATE leave_requests SET status = '{status}', decided_at = CASE WHEN '{status}' <> 'pending' THEN now() END, \
           decided_by = CASE WHEN '{status}' <> 'pending' THEN (SELECT id FROM users LIMIT 1) END, \
           charge_state = CASE '{status}' WHEN 'pending' THEN 'review_required' WHEN 'approved' THEN 'legacy_unverified' ELSE 'not_required' END, \
           charge_review_reasons = CASE WHEN '{status}' = 'pending' THEN ARRAY['missing_calendar'] ELSE '{{}}' END, \
           charge_units = CASE WHEN '{status}' = 'approved' THEN 1 END"
    )
}

/// The two readings of leave: the days off by it, and how much of it is open.
const LEAVE_READ: [&str; 2] = [
    "start_date, end_date FROM leave_requests",
    "count(*) FROM leave_requests",
];

/// Runs the statement once, after the first of these readings and before whatever the close does next.
struct Between(&'static [&'static str], Mutex<Option<(PgPool, String)>>);

impl Subscriber for Between {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        metadata.target() == "sqlx::query"
    }
    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }
    fn record(&self, _: &Id, _: &Record<'_>) {}
    fn record_follows_from(&self, _: &Id, _: &Id) {}
    fn event(&self, event: &Event<'_>) {
        event.record(&mut &*self);
    }
    fn enter(&self, _: &Id) {}
    fn exit(&self, _: &Id) {}
}

impl Visit for &Between {
    fn record_debug(&mut self, _: &Field, _: &dyn std::fmt::Debug) {}
    fn record_str(&mut self, field: &Field, text: &str) {
        if field.name() != "db.statement" || !self.0.iter().any(|read| text.contains(read)) {
            return;
        }
        if let Some((pool, sql)) = self.1.lock().unwrap().take() {
            // The close waits here, so this needs a thread and a connection of its own.
            let decide = move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .unwrap();
                runtime.block_on(async {
                    let options = pool.connect_options().as_ref().clone();
                    seed(&PgPool::connect_with(options).await.unwrap(), sql).await;
                });
            };
            std::thread::spawn(decide).join().unwrap();
        }
    }
}

/// Closes October with the leave in state `before` when it begins and in state `after` between its two readings of it.
async fn closed_between(
    w: &World,
    before: &str,
    after: &str,
) -> Result<MonthCloseRead, AttendanceStoreError> {
    leave(w, before).await;
    closed_beside(w, &LEAVE_READ, decided(after)).await
}

async fn closed_beside(
    w: &World,
    reads: &'static [&'static str],
    sql: String,
) -> Result<MonthCloseRead, AttendanceStoreError> {
    // A kind of event first met while nobody listens may be told to nobody after either.
    let _ = tracing::subscriber::set_global_default(Between(&[], Mutex::new(None)));
    let between = Between(reads, Mutex::new(Some((w.owner.clone(), sql))));
    w.store
        .close_month(&w.hr(), close("2026-10"))
        .with_subscriber(between)
        .await
}

async fn leave_stored(w: &World) -> Option<String> {
    sqlx::query_scalar(
        "SELECT off_work FROM attendance_close_snapshot_days WHERE employee_id = $1 AND work_date = $2",
    )
    .bind(w.people[0])
    .bind(LEAVE)
    .fetch_one(&w.owner)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn leave_approved_while_a_month_is_closed_is_in_its_days_and_shown_as_open(owner: PgPool) {
    let w = recorded(owner).await;
    let closed = closed_between(&w, "pending", "approved").await.unwrap();
    assert_eq!(leave_stored(&w).await.as_deref(), Some("ANNUAL_LEAVE"));
    let open = closed.checks.iter().find(|c| c.key == "pending_leave");
    assert_eq!(open.unwrap().note.as_deref(), Some("1"), "{open:?}");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn leave_taken_back_while_a_month_is_closed_leaves_a_day_without_a_record(owner: PgPool) {
    let w = recorded(owner).await;
    for (before, after) in [("approved", "returned"), ("pending", "rejected")] {
        let refused = closed_between(&w, before, after).await;
        assert!(
            matches!(refused, Err(AttendanceStoreError::CloseBlocked(_))),
            "{before} to {after}: {refused:?}"
        );
        seed(&w.owner, "DELETE FROM leave_requests".into()).await;
    }
    assert!(snapshots(&w, date!(2026 - 10 - 01)).await.is_empty());
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_exception_raised_while_a_month_is_judged_holds_the_close(owner: PgPool) {
    let w = recorded(owner).await;
    let (org, admin, person) = (w.org, w.admin, w.people[0]);
    let raised = format!(
        "INSERT INTO attendance_exceptions (org_id,code,kind,employee_id,work_date,detail,idempotency_key,request_fingerprint,created_by) \
         VALUES ('{org}','beside','LATE','{person}','{LEAVE}','beside','raised-beside-a-close',repeat('0',64),'{admin}')"
    );
    let refused = closed_beside(&w, &LEAVE_READ[..1], raised).await;
    assert!(
        matches!(&refused, Err(AttendanceStoreError::CloseBlocked(checks)) if checks.len() == 1 && checks[0].key == "open_exceptions"),
        "{refused:?}"
    );
}

/// A day before the company's start is owed only by whoever clocked on it: who does so once the close has asked is found
/// among the clock events that came after it. The first record of anybody would be a start as well.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_day_before_the_start_clocked_while_a_month_is_judged_waits_for_hr(owner: PgPool) {
    let w = recorded(owner).await;
    let (org, admin, person) = (w.org, w.admin, w.people[0]);
    let day = date!(2026 - 10 - 06);
    seed(&w.owner, format!(
        "UPDATE tenant_phase SET phase = 'OPERATING', go_live_at = '2026-10-13 00:00+09', go_live_by = '{admin}', \
           go_live_preview_digest = repeat('a', 64) WHERE org_id = '{org}'; \
         DELETE FROM attendance_entries WHERE org_id = '{org}' AND work_date < '2026-10-13'"
    )).await;
    let clocked = format!(
        "INSERT INTO employee_attendance_records (org_id, employee_id, actor_user_id, kind, occurred_at, work_date, state_after, idempotency_key) \
         VALUES ('{org}','{person}','{admin}','CLOCK_IN','{day} 09:00+09','{day}','CLOCKED_IN','in-beside'), \
                ('{org}','{person}','{admin}','CLOCK_OUT','{day} 18:00+09','{day}','OFF_DUTY','out-beside')"
    );
    let days_clocked = &["DISTINCT employee_id, work_date FROM employee_attendance_records"];
    closed_beside(&w, days_clocked, clocked).await.unwrap();
    let query = GridQuery {
        month: "2026-10".into(),
        limit: 100,
        ..Default::default()
    };
    let grid = w.store.month_grid(&w.hr(), query).await.unwrap();
    let row = grid.rows.iter().find(|r| r.employee_id == person).unwrap();
    let cell = row.cells.iter().find(|c| c.date == day).unwrap();
    assert!(cell.clock_difference.unwrap().owed);
}

/// Somebody clocks in, up to where the clock-in commits.
async fn clocking_in(w: &World) -> sqlx::Transaction<'static, sqlx::Postgres> {
    let mut clock = w.owner.begin().await.unwrap();
    sqlx::query("SET LOCAL lock_timeout = '5s'")
        .execute(clock.as_mut())
        .await
        .unwrap();
    assert_employee_payroll_period_open(&mut clock, w.org, w.people[0], LEAVE)
        .await
        .unwrap();
    clock
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn clock_ins_go_on_while_a_month_is_judged_and_changes_wait(owner: PgPool) {
    let w = recorded(owner).await;
    let judging = "LOCK TABLE attendance_entries IN ACCESS EXCLUSIVE MODE";
    clocks_in_beside(&w, judging).await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn clock_ins_go_on_while_the_days_of_a_closed_month_are_stored(owner: PgPool) {
    let w = recorded(owner).await;
    // It lets the close read them, and store none.
    let storing = "LOCK TABLE attendance_close_snapshot_days IN SHARE MODE";
    clocks_in_beside(&w, storing).await;
}

/// Closes a month up to where the lock `at` holds it, has a change wait for it, and somebody clock in.
async fn clocks_in_beside(w: &World, at: &'static str) {
    let mut held = w.owner.begin().await.unwrap();
    sqlx::query(at).execute(held.as_mut()).await.unwrap();
    let hr = w.hr();
    let closed = w.store.close_month(&hr, close("2026-10"));
    // A change of a schedule or of staff waits for the close: a clock-in must not stand in line behind it.
    let change = async {
        until_waiting(w, "relation").await;
        let mut change = w.owner.begin().await.unwrap();
        lock_period_lock_key(&mut change, PeriodLockDomain::Payroll, w.org)
            .await
            .unwrap();
        change.commit().await.unwrap();
    };
    let clock = async {
        until_waiting(w, "advisory").await;
        clocking_in(w).await.commit().await.unwrap();
        held.commit().await.unwrap();
    };
    let (closed, (), ()) = tokio::join!(closed, change, clock);
    closed.expect("nothing stands in the way");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn only_a_close_that_writes_waits_for_a_clock_in(owner: PgPool) {
    let w = recorded(owner).await;
    let hr = w.hr();
    // Nobody recorded anything in September.
    let refused = w.store.close_month(&hr, close("2026-09"));
    let beside = overlap(&w.owner, clocking_in(&w).await, refused, async {}).await;
    assert!(!beside.overlapped, "a refused close waited for a clock-in");
    let refused = beside.first;
    assert!(
        matches!(refused, Err(AttendanceStoreError::CloseBlocked(_))),
        "{refused:?}"
    );
    let written = w.store.close_month(&hr, close("2026-10"));
    let beside = overlap(&w.owner, clocking_in(&w).await, written, async {}).await;
    assert!(beside.overlapped, "the clock-in was yet to commit");
    beside.first.expect("nothing stands in the way");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn two_months_closed_at_once_are_both_closed(owner: PgPool) {
    let w = recorded(owner).await;
    let mut held = w.owner.begin().await.unwrap();
    sqlx::query("LOCK TABLE attendance_entries IN ACCESS EXCLUSIVE MODE")
        .execute(held.as_mut())
        .await
        .unwrap();
    let hr = w.hr();
    let (later, earlier) = (
        w.store.close_month(&hr, close("2026-11")),
        w.store.close_month(&hr, close("2026-10")),
    );
    let beside = overlap(&w.owner, held, later, earlier).await;
    assert!(beside.overlapped && !beside.meanwhile);
    beside.first.unwrap();
    beside.second.unwrap();
    for month in [date!(2026 - 10 - 01), date!(2026 - 11 - 01)] {
        assert_eq!(snapshots(&w, month).await.len(), 1);
    }
}
