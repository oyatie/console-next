// SPDX-License-Identifier: LicenseRef-Proprietary
//! A payroll or attendance month somebody is working on for longer than a request may wait for it:
//! whoever else needs it is told so and may try again, and nothing of theirs is saved.
use super::hr_change::{World, world};
use super::*;
use ::http::{Request, header};
use axum::body::{Body, to_bytes};
use console_platform_db::period_lock::{
    PeriodLockDomain, lock_attendance_month, lock_period_lock_key,
};
use futures::future::join_all;
use time::macros::date;
use tower::ServiceExt;

/// A limit for a lock well below a statement's, so that the wait for a month ends as one.
pub(super) const LIMITS: Option<&str> = Some(
    "SET statement_timeout = '30s'; SET lock_timeout = '5s'; \
     SET idle_in_transaction_session_timeout = '30s'; SET transaction_timeout = '45s'",
);

/// One intent: sent a second time, it is the same request with the same Idempotency-Key.
struct Ask {
    what: &'static str,
    method: &'static str,
    uri: String,
    body: Value,
    key: Uuid,
}

fn post(what: &'static str, uri: &str, body: Value) -> Ask {
    let (uri, key) = (uri.to_owned(), Uuid::new_v4());
    Ask {
        what,
        method: "POST",
        uri,
        body,
        key,
    }
}

fn save(person: Uuid, day: &str) -> Ask {
    let body = json!({"cells":[{"employee_id":person,"work_date":day,"value":"9-13"}],
        "source":"MANUAL","evidence":{"kind":"PAPER_SHEET"}});
    post("save attendance", "/api/v1/attendance/entries", body)
}

impl Ask {
    /// The status, and of a refusal its code and when to try again.
    async fn send(&self, clerk: &http::Ctx) -> (StatusCode, String) {
        let request = Request::builder()
            .method(self.method)
            .uri(&self.uri)
            .header(header::AUTHORIZATION, format!("Bearer {}", clerk.token))
            .header(header::CONTENT_TYPE, "application/json")
            .header("Idempotency-Key", self.key.to_string())
            .body(Body::from(self.body.to_string()))
            .unwrap();
        let response = clerk.service.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let again = response.headers().get(header::RETRY_AFTER);
        let again = again.map_or("no time".to_owned(), |after| {
            format!("{} seconds", after.to_str().unwrap())
        });
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let answer: Value = serde_json::from_slice(&bytes).unwrap_or_default();
        let code = answer["error"]["code"].as_str().unwrap_or("no code");
        (status, format!("{status}, {code}, again after {again}"))
    }
}

const MONTH_BUSY: &str = "503 Service Unavailable, payroll_busy, again after 5 seconds";
const PERIOD_BUSY: &str = "503 Service Unavailable, period_busy, again after 5 seconds";
const FAULT: &str = "500 Internal Server Error, internal, again after no time";

/// What the requests could have changed, as one mark for each table. That each was asked for stays on record.
async fn everything(pool: &PgPool) -> Vec<Option<String>> {
    sqlx::query_scalar(
        "SELECT md5(rows) FROM (VALUES \
           (1, (SELECT string_agg(t::text, '|' ORDER BY id) FROM payroll_draft_runs t)), \
           (2, (SELECT string_agg(t::text, '|' ORDER BY id) FROM payroll_draft_lines t)), \
           (3, (SELECT string_agg(t::text, '|' ORDER BY id) FROM payroll_line_calculations t)), \
           (4, (SELECT string_agg(t::text, '|' ORDER BY t::text) FROM payroll_wage_sources t)), \
           (5, (SELECT string_agg(t::text, '|' ORDER BY id) FROM attendance_entries t)), \
           (6, (SELECT string_agg(t::text, '|' ORDER BY id) FROM attendance_month_closes t)), \
           (7, (SELECT string_agg(t::text, '|' ORDER BY id) FROM period_locks t)), \
           (8, (SELECT string_agg(t::text, '|' ORDER BY id) FROM employees t)), \
           (9, (SELECT string_agg(t::text, '|' ORDER BY id) FROM attendance_schedule_layers t)), \
           (10, (SELECT string_agg(t::text, '|' ORDER BY id) FROM attendance_contractual_holidays t)), \
           (11, (SELECT string_agg(t::text, '|' ORDER BY id) FROM audit_events t \
              WHERE t.target_type <> 'command_outcome'))) held (n, rows) ORDER BY n",
    )
    .fetch_all(pool)
    .await
    .unwrap()
}

/// The October run with its closed attendance, a clerk whose requests give up soon, and what
/// waits for October or November when it is sent.
async fn waiting(pool: &PgPool) -> (World, http::Ctx, [Ask; 4]) {
    let w = world(pool.clone()).await;
    let (status, body) = w.close_october().await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let run = format!("/api/v1/payroll/runs/{}", w.run);
    let attest = json!({"attest":true});
    ok(w.t
        .clerk
        .call("POST", &format!("{run}/close-attendance"), Some(attest))
        .await);
    let clerk = fixtures::ctx(pool, w.t.org, w.t.maker, &["SUPER_ADMIN"], LIMITS).await;
    let sent = [
        post(
            "upload",
            &format!("{run}/wage-sources"),
            json!({"wage_sources":[{"employee_id":w.person,"source_ref":"VERIFIED","expected_revision":0,
                "payroll":{"monthly_gross_pay_won":3000000,"base_pay_won":3000000,
                  "nts_tax_row":{"table_version":"verified","monthly_income_tax_won":74350,"local_income_tax_won":7430}}}]}),
        ),
        post("calculate", &format!("{run}/calculate"), json!({})),
        save(w.person, "2026-11-03"),
        post(
            "close the month",
            "/api/v1/attendance/closes",
            json!({"month":"2026-11","attest":true}),
        ),
    ];
    (w, clerk, sent)
}

/// The answers to `sent` while `held` keeps what they wait for, all sent at once.
async fn meanwhile(
    pool: &PgPool,
    clerk: &http::Ctx,
    sent: &[Ask],
    held: Transaction<'static, Postgres>,
) -> Vec<String> {
    let before = everything(pool).await;
    let answers = join_all(sent.iter().map(|ask| async move {
        let (_, answer) = ask.send(clerk).await;
        format!("{}: {answer}", ask.what)
    }))
    .await;
    assert!(
        everything(pool).await == before,
        "something was saved: {answers:?}"
    );
    held.rollback().await.unwrap();
    answers
}

fn all(sent: &[Ask], answer: &str) -> Vec<String> {
    let wanted = sent.iter().map(|ask| format!("{}: {answer}", ask.what));
    wanted.collect()
}

/// The very same requests once more, now that nobody holds what they wait for.
async fn again(clerk: &http::Ctx, sent: &[Ask]) {
    for ask in sent {
        let (status, answer) = ask.send(clerk).await;
        assert!(status.is_success(), "{}: {answer}", ask.what);
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_month_in_progress_is_named_and_nothing_is_saved(pool: PgPool) {
    let (w, clerk, sent) = waiting(&pool).await;
    let mut held = pool.begin().await.unwrap();
    for month in [date!(2026 - 10 - 01), date!(2026 - 11 - 01)] {
        lock_attendance_month(&mut held, w.t.org, month)
            .await
            .unwrap();
    }
    let answers = meanwhile(&pool, &clerk, &sent, held).await;
    assert_eq!(answers, all(&sent, MONTH_BUSY));
    again(&clerk, &sent[..3]).await;
}

/// A month being closed has the payroll period as well, for as long as its records are read. An
/// accounting period is another one, and neither is called payroll or attendance.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_period_in_progress_is_named_and_nothing_is_saved(pool: PgPool) {
    let (w, clerk, _) = waiting(&pool).await;
    let person = format!("/api/v1/employees/{}", w.person);
    let (_, read) = clerk.call("GET", &person, None).await;
    let lock = |what, domain| {
        let body = json!({"domain":domain,"periodStart":"2026-06-01","periodEnd":"2026-06-30",
            "reasonCode":"MONTHLY_PAYROLL_CLOSE"});
        post(what, "/api/v1/period-locks", body)
    };
    let correction = json!({"changes":{"hire_date":"2026-01-02"},"reason_code":"DATA_ENTRY_ERROR",
        "expected_updated_at":read["employee"]["updated_at"]});
    let correction = Ask {
        method: "PATCH",
        ..post("correct a hire date", &person, correction)
    };
    let promotion = post(
        "promote",
        &format!("{person}/lifecycle-events"),
        json!({"event_type":"PROMOTE","effective_date":http::today_kst(),
            "comment":"promotion","to_position":"Lead"}),
    );
    let locks = [
        lock("lock a payroll period", "payroll"),
        lock("lock an accounting period", "accounting"),
    ];
    // Two changes of one person would wait for each other instead: they are sent one after the other.
    for sent in [&[correction][..], &[promotion], &locks] {
        let mut held = pool.begin().await.unwrap();
        for domain in [PeriodLockDomain::Accounting, PeriodLockDomain::Payroll] {
            lock_period_lock_key(&mut held, domain, w.t.org)
                .await
                .unwrap();
        }
        let answers = meanwhile(&pool, &clerk, sent, held).await;
        assert_eq!(answers, all(sent, PERIOD_BUSY));
        again(&clerk, sent).await;
    }
}

/// A company that never closed a month before has its schedules kept as they are by its first close too. Changes queue
/// for each other: whoever is behind one that waits for the close or the month waits for the same, and is told so.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn whoever_queues_behind_a_waiting_change_is_told_the_same(pool: PgPool) {
    let w = world(pool.clone()).await;
    let clerk = fixtures::ctx(&pool, w.t.org, w.t.maker, &["SUPER_ADMIN"], LIMITS).await;
    // Every day is worked in the fixture, without a break; a schedule that is assigned needs both.
    let work =
        json!({"kind":"WORK","shift":{"start":540,"end":780,"breaks":[{"start":660,"end":690}]}});
    let week = json!({"kind":"WEEKLY","days":[work, work, work, work, work, {"kind":"REST_DAY"}, {"kind":"WEEKLY_HOLIDAY"}]});
    let pattern: Uuid =
        sqlx::query_scalar("UPDATE attendance_work_patterns SET spec = $1 RETURNING id")
            .bind(week)
            .fetch_one(&pool)
            .await
            .unwrap();
    let schedule = |from| {
        let body = json!({"targets":[{"scope_kind":"WORKPLACE","scope_id":w.sites[0]}],
            "pattern_id":pattern,"effective_from":from,"reason":"STANDARD"});
        let layers = "/api/v1/attendance/schedule/layers";
        post("change the schedule", layers, body)
    };
    let holiday = json!({"name":"Founding day","rule_kind":"DATE","on_date":"2027-05-03","start_year":2027,
        "paid":true,"scope_kind":"WORKPLACE","scope_id":w.sites[0],"basis_kind":"WORK_RULES","basis_ref":"Article 1"});
    let schedules = [
        schedule("2026-12-07"),
        schedule("2026-12-14"),
        schedule("2026-12-21"),
        post("add a holiday", "/api/v1/attendance/holidays", holiday),
    ];
    let mut held = pool.begin().await.unwrap();
    lock_period_lock_key(&mut held, PeriodLockDomain::Payroll, w.t.org)
        .await
        .unwrap();
    let answers = meanwhile(&pool, &clerk, &schedules, held).await;
    assert_eq!(answers, all(&schedules, PERIOD_BUSY));
    again(&clerk, &schedules).await;

    let saves = ["2026-11-03", "2026-11-04", "2026-11-05"].map(|day| save(w.person, day));
    let mut held = pool.begin().await.unwrap();
    lock_attendance_month(&mut held, w.t.org, date!(2026 - 11 - 01))
        .await
        .unwrap();
    let answers = meanwhile(&pool, &clerk, &saves, held).await;
    assert_eq!(answers, all(&saves, MONTH_BUSY));
    again(&clerk, &saves).await;
}

/// Only these two waits are ones to repeat: any other that ends is a fault, as before.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn any_other_wait_that_ends_stays_a_server_error(pool: PgPool) {
    let (w, clerk, sent) = waiting(&pool).await;
    let held =
        w.t.holding("LOCK TABLE payroll_draft_lines, attendance_entries IN ACCESS EXCLUSIVE MODE")
            .await;
    // One after the other: an upload keeps the month while it waits for the table.
    for ask in &sent[..3] {
        assert_eq!(ask.send(&clerk).await.1, FAULT, "{}", ask.what);
    }
    held.rollback().await.unwrap();
    // The month this time, but it is the statement's own limit that ends the wait.
    let hurried = fixtures::ctx(
        &pool,
        w.t.org,
        w.t.maker,
        &["SUPER_ADMIN"],
        Some("SET statement_timeout = '1s'"),
    )
    .await;
    let mut held = pool.begin().await.unwrap();
    lock_attendance_month(&mut held, w.t.org, date!(2026 - 11 - 01))
        .await
        .unwrap();
    assert_eq!(sent[3].send(&hurried).await.1, FAULT);
    held.rollback().await.unwrap();
}
