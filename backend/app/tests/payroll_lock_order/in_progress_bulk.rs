// SPDX-License-Identifier: LicenseRef-Proprietary
//! A bulk approval while somebody is working on the months of its runs: each run says so itself, and
//! never the request, whose other documents may be saved.
use super::in_progress::LIMITS;
use super::*;
use console_platform_db::period_lock::lock_attendance_month;
use time::macros::date;

/// Two runs that wait for their approval, and what approves both of them in one request.
async fn two_runs(t: &Tenant) -> Value {
    let maker = *t.maker.as_uuid();
    let mut tx = t.pool.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO tenant_setting_overrides (org_id, key, value, effective_from, set_by, reason_code, direction) \
         VALUES ($1, 'approval.bulk.payroll_run', 'true', now() - interval '1 day', $2, 'policy_update', 'loosen')",
    )
    .bind(t.org)
    .bind(maker)
    .execute(tx.as_mut())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let mut items = Vec::new();
    for label in ["First", "Second"] {
        let run = fixtures::payroll_run(&t.pool, t.org, maker, "SUBMITTED", label).await;
        fixtures::payroll_step(&t.pool, t.org, run, None).await;
        let id = format!("payroll_run:{run}");
        let (status, read) = t
            .checker
            .call("GET", &format!("/api/v1/approvals/{id}"), None)
            .await;
        assert_eq!(status, StatusCode::OK, "{read}");
        items.push(json!({"id":id,"revision":read["revision"],"decision":"APPROVE"}));
    }
    json!({ "items": items })
}

/// The checker, whose requests give up a lock after five seconds and end altogether after `most`.
async fn checker(t: &Tenant, most: &str) -> http::Ctx {
    let user = t.checker.user;
    let more = Some(("CONSOLE_REQUEST_TIMEOUT_SECS", most));
    let released = "approvals,approvals-return-bulk-print";
    fixtures::configured(&t.pool, t.org, user, &["EXECUTIVE"], LIMITS, released, more).await
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_bulk_approval_names_the_busy_month_at_its_own_run_only(pool: PgPool) {
    let t = tenant(pool).await;
    let both = two_runs(&t).await;
    let decide = async |most| {
        let checker = checker(&t, most).await;
        let uri = "/api/v1/approvals/bulk-decision";
        checker.call("POST", uri, Some(both.clone())).await
    };
    let mut held = t.pool.begin().await.unwrap();
    for month in [date!(2026 - 11 - 01), date!(2026 - 12 - 01)] {
        lock_attendance_month(&mut held, t.org, month)
            .await
            .unwrap();
    }
    let (status, answer) = decide("30").await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    for run in 0..2 {
        assert_eq!(answer["results"][run]["status"], "REFUSED", "{answer}");
        assert_eq!(answer["results"][run]["error_code"], "payroll_busy");
    }
    // The first run was refused and the request ends while the second waits. What became of the documents
    // before it is not known, so the answer must not say that nothing was saved.
    let (status, answer) = decide("7").await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{answer}");
    assert_eq!(answer["error"]["code"], "unavailable", "{answer}");
    held.rollback().await.unwrap();
    let (_, answer) = decide("30").await;
    for run in 0..2 {
        assert_eq!(answer["results"][run]["status"], "DECIDED", "{answer}");
    }
}
