// SPDX-License-Identifier: LicenseRef-Proprietary
//! The settle of an applied import opens the employments and first placements
//! of a chunk in a fixed number of statements, not a round trip per person: an
//! apply at the row limit runs in one transaction under the job role's
//! transaction budget, and round trips are what a slow or shared host makes
//! slow. A refusal by the employment owner still leaves only the refused
//! person unappointed.

use std::sync::{
    Arc, OnceLock,
    atomic::{AtomicUsize, Ordering},
};

use console_hr_adapter_postgres::import::apply_drive::Started;
use sqlx::PgPool;
use tracing::instrument::WithSubscriber;
use tracing::{
    Event, Metadata, Subscriber,
    span::{Attributes, Id, Record},
};
use uuid::Uuid;

use crate::harness::{Importer, importer};
use crate::mig_job::body;

use crate::shared;

/// Every SQLx statement the future runs.
#[derive(Clone)]
struct Statements(Arc<AtomicUsize>);

impl Default for Statements {
    fn default() -> Self {
        // Kept registered for the process: while a scoped collector is the only registered
        // dispatcher, another test thread that first reaches an SQLx callsite caches it as off
        // for every thread, and this future's statements go uncounted.
        static DISPATCH: OnceLock<tracing::Dispatch> = OnceLock::new();
        DISPATCH.get_or_init(|| tracing::Dispatch::new(Self(Arc::default())));
        Self(Arc::default())
    }
}

impl Subscriber for Statements {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        metadata.target() == "sqlx::query"
    }
    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }
    fn record(&self, _: &Id, _: &Record<'_>) {}
    fn record_follows_from(&self, _: &Id, _: &Id) {}
    fn enter(&self, _: &Id) {}
    fn exit(&self, _: &Id) {}
    fn event(&self, _: &Event<'_>) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
    fn max_level_hint(&self) -> Option<tracing::metadata::LevelFilter> {
        Some(tracing::metadata::LevelFilter::DEBUG)
    }
}

/// A current employee at the headquarters workplace for each hire date, on a sheet named `prefix`.
async fn staged(i: &Importer, prefix: &str, hired: &[&str]) -> (Uuid, String) {
    let [_, name, _, kind, workplace, _, _] = shared::HQ_ROW;
    let people: Vec<[String; 2]> = (0..hired.len())
        .map(|n| [format!("{prefix}-{n:04}"), format!("{name}{prefix}{n:04}")])
        .collect();
    let rows: Vec<[&str; 7]> = people
        .iter()
        .zip(hired)
        .map(|([number, name], hired)| [number.as_str(), name, hired, kind, workplace, "", ""])
        .collect();
    let rows: Vec<&[&str]> = rows.iter().map(|row| row.as_slice()).collect();
    shared::stage_roster(i, prefix, &rows).await
}

/// Starts the staged run's apply as a job.
async fn start(i: &Importer, (run, digest): (Uuid, String)) -> Uuid {
    let started =
        i.f.hr
            .start_apply(i.f.principal.clone(), run, body(&digest))
            .await
            .unwrap();
    assert!(matches!(started, Started::Job(_)), "{started:?}");
    run
}

/// Drives the started apply: the statements its driver ran.
async fn drive(i: &Importer, run: Uuid) -> usize {
    let statements = Statements::default();
    i.f.hr
        .drive_apply(Some(i.store.clone()), i.f.principal.org_id, run)
        .with_subscriber(statements.clone())
        .await
        .unwrap();
    statements.0.load(Ordering::Relaxed)
}

async fn effects(i: &Importer, effect: &str) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM import_run_effects WHERE org_id = $1 AND effect = $2")
        .bind(i.org())
        .bind(effect)
        .fetch_one(&i.owner)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_settle_chunk_opens_employments_and_placements_without_a_round_trip_per_person(
    pool: PgPool,
) {
    let i = importer(pool).await;
    shared::setup_headquarters(&i, i.f.branch).await;
    // Hired before the draft workplace's placeholder opening (2020-01-01): during setup a draft's
    // opening holds no one, so placed from the hire date.
    let few = drive(
        &i,
        start(&i, staged(&i, "FEW", &["2019-06-03"; 10]).await).await,
    )
    .await;
    let many = drive(
        &i,
        start(&i, staged(&i, "MANY", &["2024-03-04"; 60]).await).await,
    )
    .await;
    // What is left per person: the employment profile, its effect and the home branch.
    let per_person = (many - few) as f64 / 50.0;
    eprintln!("settle statements: {few} for 10 people, {many} for 60 ({per_person:.2} per person)");
    assert!(per_person <= 3.0, "{per_person:.2} statements per person");
    for (sql, rows) in [
        (
            "SELECT count(*) FROM employment_source_bindings WHERE org_id = $1",
            70,
        ),
        (
            "SELECT count(*) FROM employment_assignments WHERE org_id = $1 AND superseded_at IS NULL",
            70,
        ),
        (
            "SELECT count(*) FROM employment_assignments WHERE org_id = $1 AND valid_from = '2019-06-03'",
            10,
        ),
        (
            "SELECT count(*) FROM employment_assignments WHERE org_id = $1 AND valid_from = '2024-03-04'",
            60,
        ),
        // Each effect names that person's own employment and assignment.
        (
            "SELECT count(*) FROM import_run_effects f JOIN employment_source_bindings b ON b.org_id = f.org_id \
            AND b.employee_id = f.employee_id AND b.employment_id = f.target_id \
          WHERE f.org_id = $1 AND f.effect = 'employment_opened'",
            70,
        ),
        (
            "SELECT count(*) FROM import_run_effects f JOIN employment_assignments a ON a.org_id = f.org_id \
            AND a.employee_id = f.employee_id AND a.id = f.target_id WHERE f.org_id = $1 AND f.effect = 'placed'",
            70,
        ),
    ] {
        assert_eq!(i.count(sql).await, rows, "{sql}");
    }
    assert_eq!(effects(&i, "employment_opened").await, 70);
    assert_eq!(effects(&i, "placed").await, 70);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_person_the_employment_owner_refuses_stays_unappointed_and_the_rest_are_opened(
    pool: PgPool,
) {
    let i = importer(pool).await;
    shared::setup_headquarters(&i, i.f.branch).await;
    sqlx::query(
        "INSERT INTO period_locks (org_id, domain, period_start, period_end, reason) \
         VALUES ($1, 'payroll', DATE '2023-01-01', DATE '2023-01-31', 'January payroll closed')",
    )
    .bind(i.org())
    .execute(&i.owner)
    .await
    .unwrap();
    let hired = [
        "2023-01-16",
        "2024-03-04",
        "2024-03-04",
        "2024-03-04",
        "2024-03-04",
    ];
    let run = start(&i, staged(&i, "LOCK", &hired).await).await;
    drive(&i, run).await;
    let frozen: Uuid = sqlx::query_scalar(
        "SELECT id FROM employees WHERE org_id = $1 AND employee_number = 'LOCK-0000'",
    )
    .bind(i.org())
    .fetch_one(&i.owner)
    .await
    .unwrap();
    let settled: serde_json::Value = sqlx::query_scalar(
        "SELECT after_snap FROM audit_events WHERE org_id = $1 AND action = 'employee.import.settle' \
           AND target_id = $2",
    )
    .bind(i.org())
    .bind(run.to_string())
    .fetch_one(&i.owner)
    .await
    .unwrap();
    assert_eq!(settled["appointed"], 4, "{settled}");
    assert_eq!(
        settled["unappointed"],
        serde_json::json!([frozen]),
        "{settled}"
    );
    assert_eq!(
        i.count("SELECT count(*) FROM employment_source_bindings WHERE org_id = $1")
            .await,
        4
    );
    assert_eq!(effects(&i, "employment_opened").await, 4);
    assert_eq!(effects(&i, "placed").await, 5);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_former_employee_on_the_roster_is_neither_opened_nor_placed(pool: PgPool) {
    let i = importer(pool).await;
    shared::setup_headquarters(&i, i.f.branch).await;
    let [_, name, _, kind, workplace, _, _] = shared::HQ_ROW;
    let (current, former) = (format!("{name}1"), format!("{name}2"));
    let rows: [&[&str]; 2] = [
        &["NOW-1", &current, "2024-03-04", kind, workplace, "", ""],
        &[
            "GONE-1",
            &former,
            "2021-03-02",
            kind,
            workplace,
            "2023-06-30",
            "",
        ],
    ];
    let run = start(&i, shared::stage_roster(&i, "Former", &rows).await).await;
    drive(&i, run).await;
    let placed: Vec<String> = sqlx::query_scalar(
        "SELECT e.employee_number FROM employment_assignments a JOIN employees e \
           ON e.org_id = a.org_id AND e.id = a.employee_id WHERE a.org_id = $1",
    )
    .bind(i.org())
    .fetch_all(&i.owner)
    .await
    .unwrap();
    assert_eq!(placed, ["NOW-1"]);
    assert_eq!(effects(&i, "employment_opened").await, 1);
    assert_eq!(effects(&i, "placed").await, 1);
}

/// Whoever starts after go-live also gets the hiring event, its tasks and filings: recorded for the
/// chunk together.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_settle_chunk_records_the_starts_after_go_live_without_a_round_trip_per_person(
    pool: PgPool,
) {
    let i = importer(pool).await;
    shared::setup_headquarters(&i, i.f.branch).await;
    crate::import_hires::live(&i).await;
    for (sheet, on) in [("NOW", -1), ("SOON", 5)] {
        let day = crate::import_hires::day(on);
        let mut ran = Vec::new();
        // 110 people are two chunks: the starts of both are recorded with the last.
        for people in [10, 110] {
            let hired = vec![day.as_str(); people];
            let run = start(&i, staged(&i, &format!("{sheet}{people}"), &hired).await).await;
            ran.push(drive(&i, run).await);
        }
        let per_person = (ran[1] - ran[0]) as f64 / 100.0;
        eprintln!("settle statements, first day {on:+}: {ran:?} ({per_person:.2} per person)");
        // As above, the three that check what of the hire is already on file, and the second chunk's own.
        assert!(per_person <= 6.0, "{per_person:.2} statements per person");
    }
    let started = "SELECT count(*) FROM employee_lifecycle_events WHERE org_id = $1 \
                     AND event_type = 'ONBOARD'";
    assert_eq!(i.count(started).await, 240);
}
