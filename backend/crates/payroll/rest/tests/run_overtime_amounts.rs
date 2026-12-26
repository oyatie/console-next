// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]
//! What the last calculation names for overtime stands beside each question about hours, a pay that names none
//! apart from one that names 0 won. The run sums the hours that were confirmed and get nothing.
#[path = "support/toggled_harness.rs"]
mod harness;
#[path = "fixtures/pay_view.rs"]
mod pay_view;
#[path = "fixtures/run_of_five.rs"]
mod run_of_five;

use console_kernel_core::UserId;
use harness::{Harness, call};
use http::StatusCode;
use run_of_five::run_of_five;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

/// Calculates the run once more, with these amounts for overtime; the others' pays name none.
async fn calculate(h: &Harness, run: Uuid, version: i32, overtime: Value) {
    sqlx::query(
        "INSERT INTO payroll_line_calculations (org_id, run_id, line_id, version, gross_won, deductions, \
           total_deductions_won, net_won, tax_table_version, overtime_pay_won) \
         SELECT c.org_id, c.run_id, c.line_id, $2, c.gross_won, c.deductions, c.total_deductions_won, c.net_won, \
           c.tax_table_version, ($3::jsonb->>l.employee_display_name)::bigint \
         FROM payroll_line_calculations c JOIN payroll_draft_lines l ON l.id = c.line_id \
         WHERE c.run_id = $1 AND c.version = 1",
    )
    .bind(run)
    .bind(version)
    .bind(overtime)
    .execute(&h.pool)
    .await
    .unwrap();
}

/// Beta Two's pay names an hour that another run has paid, and four that say nothing of the sort: paid by nobody,
/// the night allowance of the hour, an hour of the month before, and one an older pay named.
async fn itemized(h: &Harness, run: Uuid, actor: UserId) {
    sqlx::query(
        "WITH source AS (INSERT INTO payroll_wage_sources (org_id, run_id, employee_id, revision, source_ref, figures, verified_by) \
           SELECT l.org_id, l.run_id, l.employee_id, n, 'register', '{}', $2 FROM payroll_draft_lines l, generate_series(1, 2) n \
           WHERE l.run_id = $1 AND l.employee_display_name = 'Beta Two' RETURNING org_id, run_id, employee_id, revision) \
         INSERT INTO payroll_overtime_settlements (org_id, run_id, employee_id, revision, work_date, from_minutes, to_minutes, \
           pay_component, entry_id, evidence_kind, evidence_id, imported_won, entitlement_won, prior_won) \
         SELECT s.org_id, s.run_id, s.employee_id, s.revision, COALESCE(r.variable_period_start, r.period_start) - before, \
           1080, 1140, component, gen_random_uuid(), 'DECISION', gen_random_uuid(), 0, 50000, prior \
         FROM source s JOIN payroll_draft_runs r ON r.id = s.run_id JOIN (VALUES (2, 0, 'OVERTIME', 50000), \
           (2, -1, 'OVERTIME', 0), (2, 0, 'NIGHT', 50000), (2, 1, 'OVERTIME', 50000), (1, -2, 'OVERTIME', 50000)) \
           item (revision, before, component, prior) USING (revision)",
    )
    .bind(run)
    .bind(actor.as_uuid())
    .execute(&h.pool)
    .await
    .unwrap();
}

/// Each question's person and kind, with what it says of the pay: nothing at all, `null`, or an amount.
fn said(exceptions: &Value) -> Vec<(&str, &str, Option<&Value>)> {
    let mut said: Vec<_> = exceptions
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                e["employee_display_name"].as_str().unwrap(),
                e["kind"].as_str().unwrap(),
                e.get("overtime_pay_won"),
            )
        })
        .collect();
    said.sort_by_key(|(name, kind, _)| (*name, *kind));
    said
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn overtime_shows_what_its_pay_names_and_what_gets_nothing(pool: PgPool) {
    let h = Harness::new(pool, "overtime-amounts").await;
    let owner = h.user("owner").await;
    let (run, at) = run_of_five(&h, owner).await;
    pay_view::grant_pay_levels(&h.pool, h.org, owner, &["view", "edit"]).await;
    let narrow = h.user("narrow").await;
    pay_view::grant_view(&h.pool, h.org, narrow, Some(at.entity)).await;
    calculate(&h, run, 2, json!({"Beta Two": 0, "Alpha Two": 60})).await;
    let hours = json!({"overtime_hours": 4.0, "overtime_minutes": 240});
    for (names, kind, detail) in [
        // The previous release recorded no minutes.
        (
            vec!["Beta Two"],
            "OVERTIME_ALLOWANCE",
            json!({"overtime_hours": 4.0}),
        ),
        (
            vec!["Alpha One", "Beta One", "Gamma One"],
            "OVERTIME_ALLOWANCE",
            hours.clone(),
        ),
        (vec!["Alpha One"], "PRORATION", json!({})),
    ] {
        sqlx::query(
            "INSERT INTO payroll_run_exceptions \
               (org_id, run_id, line_id, employee_id, employee_display_name, kind, severity, summary_ko, detail) \
             SELECT org_id, run_id, id, employee_id, employee_display_name, $3, 'warn', 'Check', $4 \
             FROM payroll_draft_lines WHERE run_id = $1 AND employee_display_name = ANY($2)",
        )
        .bind(run)
        .bind(names)
        .bind(kind)
        .bind(detail)
        .execute(&h.pool)
        .await
        .unwrap();
    }
    sqlx::query("UPDATE payroll_run_exceptions SET detail = $2 WHERE run_id = $1 AND employee_display_name = 'Alpha Two'")
        .bind(run)
        .bind(hours)
        .execute(&h.pool)
        .await
        .unwrap();

    let app = h.app(&[]).await;
    let (token, narrow) = (h.token(owner).await, h.token(narrow).await);
    let path = format!("/api/v1/payroll/runs/{run}");
    let read = async |token: &str, path: &str| {
        let (status, body) = call(&app, token, "GET", path, None).await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
        body
    };
    let without_pay = async || {
        let detail = read(&token, &path).await;
        detail
            .get("overtime_without_pay")
            .cloned()
            .expect("always sent")
    };

    let page = read(&token, &format!("{path}/exceptions?limit=100")).await;
    let (none, zero, sixty) = (Value::Null, json!(0), json!(60));
    let expected = [
        ("Alpha One", "OVERTIME_ALLOWANCE", Some(&none)),
        ("Alpha One", "PRORATION", None),
        ("Alpha Two", "OVERTIME_ALLOWANCE", Some(&sixty)),
        // Not calculated: nobody knows yet what the pay will name.
        ("Beta One", "OVERTIME_ALLOWANCE", None),
        ("Beta Two", "OVERTIME_ALLOWANCE", Some(&zero)),
        ("Gamma One", "OVERTIME_ALLOWANCE", Some(&none)),
    ];
    assert_eq!(said(&page["items"]), expected);
    assert_eq!(without_pay().await, Value::Null, "nothing is confirmed yet");

    // Gamma's hours wait for the next run, the others' are confirmed.
    let mut answered = Vec::new();
    for question in page["items"].as_array().unwrap() {
        let gamma = question["employee_display_name"] == "Gamma One";
        let answer = json!({"action": if gamma { "HOLD" } else { "CONFIRM" }, "reason": "Checked",
            "expected_version": page["decision_version"]});
        let id = question["id"].as_str().unwrap();
        let uri = format!("{path}/exceptions/{id}/resolve");
        let (status, body) = call(&app, &token, "POST", &uri, Some(answer)).await;
        assert_eq!(status, StatusCode::OK, "{question}: {body}");
        answered.push(body);
    }
    assert_eq!(said(&json!(answered)), expected, "an answer says the same");
    let two = json!({"people": 2, "minutes": 480});
    assert_eq!(without_pay().await, two);
    let narrowed = read(&narrow, &path).await;
    assert_eq!(narrowed["scope_limited"], true, "{narrowed}");
    assert_eq!(narrowed["overtime_without_pay"], Value::Null, "{narrowed}");

    // Hours that an earlier run left to this one are the same person's. Those of a disputed day got a pay to be confirmed.
    for detail in [
        json!({"overtime_minutes": 60}),
        json!({"overtime_minutes": 60, "attendance_holds": []}),
    ] {
        sqlx::query(
            "INSERT INTO payroll_run_exceptions \
               (org_id, run_id, employee_id, employee_display_name, kind, severity, summary_ko, detail, status, \
                resolved_by, resolved_at) \
             SELECT org_id, run_id, employee_id, employee_display_name, 'OVERTIME_ALLOWANCE', 'warn', 'Check', $2, \
               'CONFIRMED', $3, now() FROM payroll_draft_lines WHERE run_id = $1 AND employee_display_name = 'Beta Two'",
        )
        .bind(run)
        .bind(detail)
        .bind(owner.as_uuid())
        .execute(&h.pool)
        .await
        .unwrap();
    }
    assert_eq!(without_pay().await, json!({"people": 2, "minutes": 540}));
    itemized(&h, run, owner).await;
    assert_eq!(
        without_pay().await,
        json!({"people": 2, "minutes": 480}),
        "another run has paid one of Beta Two's hours"
    );
    calculate(&h, run, 3, json!({"Beta Two": 90})).await;
    let page = read(&token, &format!("{path}/exceptions?limit=100")).await;
    assert_eq!(said(&page["items"]).len(), 8, "{page}");
    assert_eq!(
        without_pay().await,
        json!({"people": 2, "minutes": 480}),
        "of the last calculation: Alpha One and Alpha Two"
    );
    // Whoever left the run is not paid by it.
    sqlx::query("UPDATE payroll_draft_lines SET calculation_status = 'VOID' WHERE run_id = $1 AND employee_display_name LIKE 'Alpha%'")
        .bind(run)
        .execute(&h.pool)
        .await
        .unwrap();
    assert_eq!(without_pay().await, Value::Null);
}
