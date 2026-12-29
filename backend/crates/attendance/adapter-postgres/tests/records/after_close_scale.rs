// SPDX-License-Identifier: LicenseRef-Proprietary
//! What HR's month grid reads and builds with every person clocked for ten days after an early close.
use std::fmt::Debug;
use std::sync::{Arc, Mutex, OnceLock};

use console_attendance_adapter_postgres::GridQuery;
use console_attendance_domain::INTERVAL_LISTS;
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Metadata, Subscriber};

use super::support::{TestReads, World, seed};

/// One statement and how many rows it returned.
#[derive(Default)]
struct Statement(String, u64);

impl Visit for Statement {
    fn record_debug(&mut self, _: &Field, _: &dyn Debug) {}
    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "db.statement" {
            value.clone_into(&mut self.0);
        }
    }
    fn record_u64(&mut self, field: &Field, value: u64) {
        if field.name() == "rows_returned" {
            self.1 = value;
        }
    }
}

#[derive(Clone, Default)]
struct Statements(Arc<Mutex<Vec<Statement>>>);

impl Statements {
    fn counting() -> Self {
        // One stays registered: beside a scoped collector alone, another test thread that reaches
        // an SQLx callsite first turns it off for every thread, and its statements go uncounted.
        static KEPT: OnceLock<tracing::Dispatch> = OnceLock::new();
        KEPT.get_or_init(|| tracing::Dispatch::new(Self::default()));
        Self::default()
    }
}

impl Subscriber for Statements {
    fn enabled(&self, _: &Metadata<'_>) -> bool {
        true
    }
    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }
    fn record(&self, _: &Id, _: &Record<'_>) {}
    fn record_follows_from(&self, _: &Id, _: &Id) {}
    fn event(&self, event: &Event<'_>) {
        if event.metadata().target() == "sqlx::query" {
            let mut statement = Statement::default();
            event.record(&mut statement);
            self.0.lock().unwrap().push(statement);
        }
    }
    fn enter(&self, _: &Id) {}
    fn exit(&self, _: &Id) {}
}

/// What October's grid takes, and how many people and days in it wait for HR.
struct October {
    statements: usize,
    interval_lists: usize,
    /// The days that a payroll lock was looked up for and found.
    locked_days: u64,
    waiting: (i64, i64),
}

async fn october(w: &World) -> October {
    let query = GridQuery {
        month: "2026-10".into(),
        limit: 100,
        ..Default::default()
    };
    let (statements, lists) = (Statements::counting(), INTERVAL_LISTS.get());
    let counting = tracing::subscriber::set_default(statements.clone());
    let grid = w.store.month_grid(&w.hr(), query).await.unwrap();
    drop(counting);
    let (statements, summary) = (statements.0.lock().unwrap(), grid.summary.unwrap());
    let locks = statements
        .iter()
        .filter(|s| s.0.contains("JOIN period_locks"));
    October {
        statements: statements.len(),
        interval_lists: INTERVAL_LISTS.get() - lists,
        locked_days: locks.map(|s| s.1).sum(),
        waiting: (
            summary.clock_difference_people,
            summary.clock_difference_days,
        ),
    }
}

/// October of 2,000 people, closed on the 20th: by a payroll lock, which is looked up for each day,
/// then by their workplace's close as well.
pub(super) async fn october_closed_on_the_20th(w: &World) {
    let clocked = format!(
        "INSERT INTO employee_attendance_records (org_id, employee_id, actor_user_id, kind, occurred_at, work_date, state_after, idempotency_key, created_at) \
         SELECT e.org_id, e.id, '{}', k.kind, d + k.at, (d AT TIME ZONE 'Asia/Seoul')::date, k.state, gen_random_uuid()::text, d + k.at \
         FROM employees e, generate_series(timestamptz '2026-10-21 00:00+09', '2026-10-30 00:00+09', '1 day') d, \
              (VALUES ('CLOCK_IN', interval '9 hours', 'CLOCKED_IN'), ('CLOCK_OUT', interval '18 hours', 'OFF_DUTY')) k(kind, at, state) \
         WHERE e.org_id = '{}'; \
         INSERT INTO employee_contract_wages (org_id, employee_id, effective_from, wage_kind, amount_won, monthly_standard_hours, created_by) \
         SELECT org_id, id, '2026-01-01', 'MONTHLY', 3000000, 209, '{}' FROM employees WHERE org_id = '{}'; \
         ANALYZE employee_attendance_records",
        w.admin, w.org, w.admin, w.org
    );
    seed(&w.owner, clocked).await;
    let open = october(w).await;
    assert_eq!(open.waiting, (0, 0));
    let lock = format!(
        "INSERT INTO period_locks (org_id, domain, period_start, period_end, reason, locked_by, locked_at) \
         VALUES ('{}', 'payroll', '2026-10-01', '2026-10-31', 'attendance close 2026-10', '{}', '2026-10-20 15:00+09')",
        w.org, w.admin
    );
    let close = format!(
        "INSERT INTO attendance_month_closes (org_id, month, branch_id, checks, attested_by, closed_at) \
         VALUES ('{}', '2026-10-01', '{}', '{{}}', '{}', '2026-10-20 15:00+09')",
        w.org, w.branches[0], w.admin
    );
    // One person works at another workplace, without a schedule and not closed by the second step.
    // Of everybody else's days only the weekend is outside the schedule.
    for (sql, looked_up) in [(lock, 2000 * 10), (close, 10)] {
        seed(&w.owner, sql).await;
        let late = october(w).await;
        assert_eq!(late.waiting, (2000, 1999 * 2 + 10));
        assert_eq!(late.locked_days, looked_up);
        assert_eq!(
            late.interval_lists, open.interval_lists,
            "the days are judged without a list of their intervals"
        );
        // A closed month is also asked once whether payroll could still lock it.
        assert!(
            late.statements <= open.statements + 10,
            "{} statements while open, {} for the late days",
            open.statements,
            late.statements
        );
    }
}
