// SPDX-License-Identifier: LicenseRef-Proprietary
//! A payroll or attendance month somebody is working on for longer than a request may wait for it:
//! whoever else needs it is told so and may try again, and nothing of theirs is saved.
use super::hr_change::{World, world};
use super::*;
use console_platform_db::period_lock::{
    PeriodLockDomain, lock_attendance_month, lock_period_lock_key,
};
use futures::future::join_all;
use time::macros::date;

/// A limit for a lock well below a statement's, so that the wait for a month ends as one.
const LIMITS: Option<&str> = Some(
    "SET statement_timeout = '30s'; SET lock_timeout = '5s'; \
     SET idle_in_transaction_session_timeout = '30s'; SET transaction_timeout = '45s'",
);

const IN_PROGRESS: &str = "409 Conflict \"payroll_in_progress\" \
     \"Payroll or attendance is being processed. Nothing was saved. Try again shortly.\"";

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
           (9, (SELECT string_agg(t::text, '|' ORDER BY id) FROM audit_events t \
              WHERE t.target_type <> 'command_outcome'))) held (n, rows) ORDER BY n",
    )
    .fetch_all(pool)
    .await
    .unwrap()
}

/// The October run with its closed attendance, a clerk whose requests give up soon, and what
/// waits for October or November when it is sent.
async fn waiting(pool: &PgPool) -> (World, http::Ctx, [(&'static str, String, Value); 4]) {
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
        (
            "upload",
            format!("{run}/wage-sources"),
            json!({"wage_sources":[{"employee_id":w.person,"source_ref":"VERIFIED","expected_revision":0,
                "payroll":{"monthly_gross_pay_won":3000000,"base_pay_won":3000000,
                  "nts_tax_row":{"table_version":"verified","monthly_income_tax_won":74350,"local_income_tax_won":7430}}}]}),
        ),
        ("calculate", format!("{run}/calculate"), json!({})),
        (
            "save attendance",
            "/api/v1/attendance/entries".to_owned(),
            json!({"cells":[{"employee_id":w.person,"work_date":"2026-11-03","value":"9-13"}],
                "source":"MANUAL","evidence":{"kind":"PAPER_SHEET"}}),
        ),
        (
            "close the month",
            "/api/v1/attendance/closes".to_owned(),
            json!({"month":"2026-11","attest":true}),
        ),
    ];
    (w, clerk, sent)
}

/// The answers to `sent` while `held` keeps what they wait for, all sent at once.
async fn meanwhile(
    pool: &PgPool,
    clerk: &http::Ctx,
    sent: &[(&'static str, String, Value)],
    held: Transaction<'static, Postgres>,
) -> Vec<String> {
    let before = everything(pool).await;
    let answers = join_all(sent.iter().map(|(what, uri, body)| async move {
        let (status, answer) = clerk.call("POST", uri, Some(body.clone())).await;
        let error = &answer["error"];
        format!("{what}: {status} {} {}", error["code"], error["message"])
    }))
    .await;
    assert!(
        everything(pool).await == before,
        "something was saved: {answers:?}"
    );
    held.rollback().await.unwrap();
    answers
}

fn all(sent: &[(&'static str, String, Value)], answer: &str) -> Vec<String> {
    let wanted = sent.iter().map(|(what, ..)| format!("{what}: {answer}"));
    wanted.collect()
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
    assert_eq!(answers, all(&sent, IN_PROGRESS));
    // The same requests again, once the month is free.
    for (what, uri, body) in &sent[..3] {
        let (status, answer) = clerk.call("POST", uri, Some(body.clone())).await;
        assert!(status.is_success(), "{what}: {status} {answer}");
    }
}

/// A month being closed has the payroll period as well, for as long as its records are read.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_payroll_period_in_progress_is_named_and_nothing_is_saved(pool: PgPool) {
    let (w, clerk, _) = waiting(&pool).await;
    let mut held = pool.begin().await.unwrap();
    lock_period_lock_key(&mut held, PeriodLockDomain::Payroll, w.t.org)
        .await
        .unwrap();
    let sent = [
        (
            "promote",
            format!("/api/v1/employees/{}/lifecycle-events", w.person),
            json!({"event_type":"PROMOTE","effective_date":http::today_kst(),
                "comment":"promotion","to_position":"Lead"}),
        ),
        (
            "lock a period",
            "/api/v1/period-locks".to_owned(),
            json!({"domain":"payroll","periodStart":"2026-06-01","periodEnd":"2026-06-30",
                "reasonCode":"MONTHLY_PAYROLL_CLOSE"}),
        ),
    ];
    let answers = meanwhile(&pool, &clerk, &sent, held).await;
    assert_eq!(answers, all(&sent, IN_PROGRESS));
}

/// Only these two waits are ones to repeat: any other that ends is a fault, as before.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn any_other_wait_that_ends_stays_a_server_error(pool: PgPool) {
    let (w, clerk, sent) = waiting(&pool).await;
    let held =
        w.t.holding("LOCK TABLE payroll_draft_lines, attendance_entries IN ACCESS EXCLUSIVE MODE")
            .await;
    // One after the other: an upload keeps the month while it waits for the table.
    for (_, uri, body) in &sent[..3] {
        let (status, answer) = clerk.call("POST", uri, Some(body.clone())).await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{answer}");
        assert_eq!(answer["error"]["code"], "internal", "{answer}");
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
    let (_, uri, body) = &sent[3];
    let (status, answer) = hurried.call("POST", uri, Some(body.clone())).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{answer}");
    assert_eq!(answer["error"]["code"], "internal", "{answer}");
    held.rollback().await.unwrap();
}
