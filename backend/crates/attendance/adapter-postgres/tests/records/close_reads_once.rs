// SPDX-License-Identifier: LicenseRef-Proprietary
//! A close checks and freezes the month from one reading of it: with thousands of people the records are most of its
//! work.

use console_attendance_application::CloseMonth;
use std::sync::{Arc, Mutex};
use time::macros::date;
use tracing::field::{Field, Visit};
use tracing::instrument::WithSubscriber as _;
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Metadata, Subscriber};

use super::close_snapshot::{day, record_october};
use super::save::scheduled;

/// The records of a month's days, and the clock times of whom they are about.
const READ: [&str; 2] = [
    "AS created_by_name FROM attendance_entries e",
    "employee_attendance_records",
];

/// How often each of [`READ`] was read.
#[derive(Clone, Default)]
struct Readings(Arc<Mutex<[usize; 2]>>);

impl Subscriber for Readings {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        metadata.target() == "sqlx::query"
    }
    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }
    fn record(&self, _: &Id, _: &Record<'_>) {}
    fn record_follows_from(&self, _: &Id, _: &Id) {}
    fn event(&self, event: &Event<'_>) {
        event.record(&mut self.clone());
    }
    fn enter(&self, _: &Id) {}
    fn exit(&self, _: &Id) {}
}

impl Visit for Readings {
    fn record_debug(&mut self, _: &Field, _: &dyn std::fmt::Debug) {}
    fn record_str(&mut self, field: &Field, text: &str) {
        if field.name() == "db.statement" {
            for (times, read) in self.0.lock().unwrap().iter_mut().zip(READ) {
                *times += usize::from(text.contains(read));
            }
        }
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_close_checks_and_freezes_the_month_from_one_reading(owner: sqlx::PgPool) {
    // A kind of event first met while nobody listens may be told to nobody after either.
    let _ = tracing::subscriber::set_global_default(Readings::default());
    let w = scheduled(owner).await;
    record_october(&w).await;
    let close = CloseMonth {
        month: "2026-10".into(),
        branch_scope: Some(w.branches[0]),
        attest: true,
    };
    let readings = Readings::default();
    let closed = w
        .store
        .close_month(&w.hr(), close)
        .with_subscriber(readings.clone())
        .await
        .unwrap();
    assert!(
        closed.checks.iter().all(|check| check.ok),
        "{:?}",
        closed.checks
    );
    assert_eq!(day(&w, 0, date!(2026 - 10 - 16)).await, (480, 0));
    let [days, clock_times] = *readings.0.lock().unwrap();
    assert_eq!(days, 1, "a close judges the days once");
    assert_eq!(
        clock_times, 1,
        "a close asks once on which days somebody clocked, and shows HR a clock-in it did not see as a late one. People go \
         on clocking in while it judges the days: one that reads their times must find under the payroll key, before it \
         writes, whose times of the month changed since it began, and judge them again"
    );
}
