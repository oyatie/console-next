// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! A line calculated on an unpublished rate keeps its provisional mark on every
//! surface that shows its money: the run register, the approval document and the
//! wage ledger. The mark comes from the calculation's own snapshot, so a rate
//! confirmed afterwards does not clear it from a line that used the old value.
#[path = "support/approvals.rs"]
mod fixtures;
#[path = "../../test-support/org_change_fixtures.rs"]
mod grants;
#[path = "support/http.rs"]
mod http;
#[path = "../../crates/payroll/rest/tests/fixtures/pay_view.rs"]
mod pay_view;
#[path = "../../test-support/person_fixtures.rs"]
mod people;

use ::http::StatusCode;
use console_kernel_core::OrgId;
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

async fn calculated_line(pool: &PgPool, org: Uuid, run: Uuid, name: &str, codes: &[&str]) {
    let line: Uuid = sqlx::query_scalar(
        "INSERT INTO payroll_draft_lines (org_id, run_id, employee_source_key, employee_display_name, \
         employee_company, gross_pay_source_present, net_pay_source_present, bank_account_registered, \
         nts_tax_row_status, calculation_status) \
         VALUES ($1, $2, $3, $3, 'Synthetic Co.', true, true, true, 'VERIFIED_SOURCE_ROW', 'READY_FOR_REVIEW') RETURNING id",
    )
    .bind(org)
    .bind(run)
    .bind(name)
    .fetch_one(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO payroll_line_calculations (org_id, run_id, line_id, version, gross_won, deductions, \
         total_deductions_won, net_won, tax_table_version, provisional_rate_codes) \
         VALUES ($1, $2, $3, 1, 3000000, '[]'::jsonb, 0, 3000000, 'NTS-2026', $4)",
    )
    .bind(org)
    .bind(run)
    .bind(line)
    .bind(codes)
    .execute(pool)
    .await
    .unwrap();
}

/// Records every provisional statutory row as confirmed, the way a later
/// provenance revision would once the rate is promulgated.
async fn confirm_every_provisional_rate(pool: &PgPool) {
    sqlx::query(
        "INSERT INTO payroll_statutory_rate_provenance (country_code, code, effective_from, revision, \
         provisional_override, instrument_ko, article_ko, promulgation_ko, enforced_on, source_url, \
         retrieved_on, retrieved_text_ko, provenance_ko) \
         SELECT DISTINCT ON (p.country_code, p.code, p.effective_from) p.country_code, p.code, \
                p.effective_from, p.revision + 1, false, p.instrument_ko, p.article_ko, \
                p.promulgation_ko, p.enforced_on, p.source_url, p.retrieved_on, p.retrieved_text_ko, \
                p.provenance_ko \
         FROM payroll_statutory_rate_provenance p \
         ORDER BY p.country_code, p.code, p.effective_from, p.revision DESC",
    )
    .execute(pool)
    .await
    .unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_provisional_line_is_marked_on_the_register_the_document_and_the_ledger(pool: PgPool) {
    let (org, maker, manager) = fixtures::setup(&pool).await;
    pay_view::grant_pay_levels(
        &pool,
        OrgId::from_uuid(org),
        manager,
        &["view", "edit", "export"],
    )
    .await;
    let run = fixtures::payroll_run(
        &pool,
        org,
        *maker.as_uuid(),
        "SUBMITTED",
        "January 2027 payroll",
    )
    .await;
    calculated_line(&pool, org, run, "provisional-line", &["LONG_TERM_CARE"]).await;
    calculated_line(&pool, org, run, "confirmed-line", &[]).await;
    sqlx::query(
        "INSERT INTO payroll_run_approval_steps (org_id, run_id, round, step_order, step_kind, role_key) \
         VALUES ($1, $2, 1, 1, 'APPROVE', 'payroll_run_manage')",
    )
    .bind(org)
    .bind(run)
    .execute(&pool)
    .await
    .unwrap();
    confirm_every_provisional_rate(&pool).await;

    let ctx = fixtures::released(
        &pool,
        org,
        manager,
        &["EXECUTIVE"],
        None,
        "approvals,payroll-exports",
    )
    .await;
    let (status, detail) = ctx
        .call("GET", &format!("/api/v1/payroll/runs/{run}"), None)
        .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    let marked = |rows: &Value, key: &str| -> Vec<(String, bool)> {
        let mut out: Vec<(String, bool)> = rows
            .as_array()
            .unwrap()
            .iter()
            .map(|row| {
                (
                    row[key].as_str().unwrap().to_owned(),
                    row["provisional"].as_bool().unwrap(),
                )
            })
            .collect();
        out.sort();
        out
    };
    let expected = vec![
        ("confirmed-line".to_owned(), false),
        ("provisional-line".to_owned(), true),
    ];
    assert_eq!(marked(&detail["lines"], "employee_display_name"), expected);

    let (status, doc) = ctx
        .call("GET", &format!("/api/v1/approvals/payroll_run:{run}"), None)
        .await;
    assert_eq!(status, StatusCode::OK, "{doc}");
    let fact = doc["facts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|fact| fact["key"] == "provisional_lines")
        .unwrap_or_else(|| panic!("the document names the provisional lines: {doc}"));
    assert_eq!(fact["value"], "1");

    sqlx::query("UPDATE payroll_draft_runs SET status = 'APPROVED' WHERE id = $1")
        .bind(run)
        .execute(&pool)
        .await
        .unwrap();
    let uri = format!("/api/v1/payroll/runs/{run}/wage-ledger?export_purpose=labor%20audit");
    let (status, ledger) = ctx.call("GET", &uri, None).await;
    assert_eq!(status, StatusCode::OK, "{ledger}");
    assert_eq!(marked(&ledger["rows"], "employee_name"), expected);
}
