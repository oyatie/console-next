// SPDX-License-Identifier: LicenseRef-Proprietary
//! A change set's commit reads what its lines' people own, not the tenant: the rows a commit reads
//! stay flat as the roster grows. Each line records its event through the single-event path, and a
//! case lookup or a profile join that walked the whole tenant made a commit quadratic in the roster.

use std::time::{Duration, Instant};

use console_hr_adapter_postgres::HrService;
use console_hr_adapter_postgres::change_sets::MAX_CHANGE_SET_LINES;
use console_hr_adapter_postgres::clock::today_kst;
use console_hr_adapter_postgres::lifecycle::requests::MAX_BULK_EMPLOYEES;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use crate::fixture::{Fixture, fixture};
use crate::registration_hires::hires;
use crate::rows_read::{flush, one_connection, read_between, rows_read};

/// The tables a commit reads per line; the rest of the database stays as the migrations left it.
const ANALYZE: &str = "ANALYZE employees, employee_employment_profiles, employee_lifecycle_events, \
     lifecycle_cases, lifecycle_case_items";

/// The rows (total and by table) and the time a commit of `lines` PROMOTE lines takes in a tenant of `people`.
async fn committing(
    pool: &PgPool,
    people: usize,
    lines: usize,
) -> (i64, Vec<(String, i64)>, Duration) {
    let base = fixture(pool.clone()).await;
    // One connection for the registrations and the requests, so one flush publishes their reads.
    let one = one_connection(pool).await;
    let f = Fixture {
        hr: HrService::new(one.clone()),
        rt: one.clone(),
        ..base
    };
    let ids = hires(&f, people).await;
    let set =
        f.hr.open_change_set(
            f.principal.clone(),
            serde_json::from_value(json!({ "intent": "PROMOTE" })).unwrap(),
        )
        .await
        .unwrap()
        .summary
        .id;
    for id in &ids[..lines] {
        f.hr.put_change_set_line(
            f.principal.clone(),
            set,
            serde_json::from_value(json!({
                "employee_id": id, "to_position": "Synthetic lead",
                "effective_date": today_kst().to_string(), "comment": "promotion",
            }))
            .unwrap(),
        )
        .await
        .unwrap();
    }
    // Statistics as a live database keeps them: on unanalysed tables the planner reads a whole
    // tenant for a key lookup, which says nothing about the code under test.
    sqlx::query(ANALYZE).execute(pool).await.unwrap();
    flush(&one).await;
    let before = rows_read(pool).await;
    let started = Instant::now();
    let done =
        f.hr.commit_change_set(
            f.principal.clone(),
            set,
            Some(Uuid::new_v4().to_string()),
            serde_json::from_value(json!({ "signoffs": {} })).unwrap(),
        )
        .await
        .unwrap();
    let took = started.elapsed();
    assert_eq!(
        done["items"].as_array().map(Vec::len),
        Some(lines),
        "{done}"
    );
    flush(&one).await;
    let (total, tables) = read_between(&before, &rows_read(pool).await);
    (total, tables, took)
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_change_set_commit_reads_no_more_per_line_beside_hundreds_of_colleagues(pool: PgPool) {
    let lines = 20;
    let (small, _, _) = committing(&pool, 30, lines).await;
    let (large, tables, _) = committing(&pool, 400, lines).await;
    // A per-line read of the tenant adds hundreds of rows for every line; a few hundred in all is
    // the fixed cost of reading a larger table's pages once.
    assert!(
        large < small + 200,
        "committing {lines} lines read {large} rows beside 380 colleagues, {small} beside 10; \
         by table: {tables:?}"
    );
}

/// The measurement behind the per-request line cap: a full set takes at most a third of the 30 s
/// request deadline.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
#[ignore = "owner=hr; reason=isolated commit timing measurement; kind=measurement"]
async fn zz_change_set_commit_time_per_line(pool: PgPool) {
    let lines = 500;
    let (rows, _, took) = committing(&pool, 600, lines).await;
    eprintln!(
        "COMMIT_TIMING lines={lines} took_ms={} per_line_ms={:.2} rows_read={rows}",
        took.as_millis(),
        took.as_secs_f64() * 1000.0 / lines as f64
    );
    let largest_request = took.mul_f64(MAX_CHANGE_SET_LINES as f64 / lines as f64);
    assert!(
        largest_request <= Duration::from_secs(10),
        "a full set would take {largest_request:?}"
    );
}

/// The same measurement for the bulk lifecycle request that records a renewal or an appointment
/// for many people at once: 500 people in one request beside 100 colleagues.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
#[ignore = "owner=hr; reason=isolated lifecycle timing measurement; kind=measurement"]
async fn zz_bulk_lifecycle_time_per_person(pool: PgPool) {
    let f = fixture(pool.clone()).await;
    crate::lifecycle_grant::grant(
        &pool,
        *f.principal.org_id.as_uuid(),
        *f.principal.user_id.as_uuid(),
    )
    .await;
    let ids = hires(&f, 600).await;
    let people = &ids[..500];
    let body = serde_json::from_value(json!({
        "event_type": "PROMOTE", "employee_ids": people, "to_position": "Synthetic lead",
        "effective_date": today_kst().to_string(), "comment": "promotion",
    }))
    .unwrap();
    let started = Instant::now();
    f.hr.bulk_lifecycle_events(f.principal.clone(), Uuid::new_v4().to_string(), body)
        .await
        .unwrap();
    let took = started.elapsed();
    eprintln!(
        "LIFECYCLE_BULK_TIMING people={} took_ms={} per_person_ms={:.2}",
        people.len(),
        took.as_millis(),
        took.as_secs_f64() * 1000.0 / people.len() as f64
    );
    let largest_request = took.mul_f64(MAX_BULK_EMPLOYEES as f64 / people.len() as f64);
    assert!(
        largest_request <= Duration::from_secs(10),
        "a full request would take {largest_request:?}"
    );
}

/// The same measurement for reporting 1,000 people's exits as the web sends them, 200 at a time. Everybody was reported as
/// insured, so each case asks the filing list which losses are due. The first request meets tables that the database has
/// no statistics for, as on the day of a large import.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
#[ignore = "owner=hr; reason=isolated exit timing measurement; kind=measurement"]
async fn zz_bulk_exit_report_time_per_person(pool: PgPool) {
    let f = fixture(pool.clone()).await;
    let ids = hires(&f, 1_100).await;
    sqlx::query(
        "INSERT INTO insurance_filing_records (org_id,event_id,filing_kind,insurer,version,action,completed_on,actor,idempotency_key,request_hash) \
         SELECT l.org_id,l.id,'ACQUIRE',agency.insurer,1,'COMPLETE',$2,$3,l.id||agency.insurer,repeat('0',64) \
         FROM employee_lifecycle_events l CROSS JOIN unnest(ARRAY['NPS','NHIS','EI']) agency(insurer) WHERE l.org_id=$1",
    )
    .bind(f.principal.org_id.as_uuid())
    .bind(today_kst())
    .bind(f.principal.user_id.as_uuid())
    .execute(&pool)
    .await
    .unwrap();
    let analysed: bool = sqlx::query_scalar(
        "SELECT reltuples>=0 FROM pg_class WHERE oid='insurance_filing_records'::regclass",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(
        !analysed,
        "the first request needs a table without statistics"
    );
    let mut took = Vec::new();
    for people in ids[..1_000].chunks(200) {
        let body = crate::bulk_job_exit::exits(people);
        let key = Uuid::new_v4().to_string();
        let started = Instant::now();
        let reported = f.hr.bulk_report_exit_cases(f.principal.clone(), key, body);
        let results = reported.await.unwrap().1["results"].clone();
        took.push(started.elapsed());
        assert!(
            results.as_array().unwrap().iter().all(|r| r["ok"] == true),
            "every exit is recorded: {}",
            results[0]
        );
        sqlx::query("ANALYZE").execute(&pool).await.unwrap();
    }
    eprintln!("EXIT_BULK_TIMING people=200 took={took:.2?}");
    let steps: Vec<(String, String, i64)> = sqlx::query_as(
        "SELECT i.item_key,i.status,count(*) FROM lifecycle_case_items i JOIN lifecycle_cases c ON c.org_id=i.org_id AND c.id=i.case_id \
         WHERE c.org_id=$1 AND c.kind='EXIT' AND i.item_key IN ('X11','X20') GROUP BY 1,2 ORDER BY 1,2",
    )
    .bind(f.principal.org_id.as_uuid())
    .fetch_all(&pool)
    .await
    .unwrap();
    let due = ["X11", "X20"].map(|step| (step.to_owned(), "OPEN".to_owned(), 1_000));
    assert_eq!(steps, due, "the list says that both losses are due");
    let largest_request = took.into_iter().max().unwrap();
    assert!(
        largest_request <= Duration::from_secs(10),
        "a full request takes {largest_request:?}"
    );
}
