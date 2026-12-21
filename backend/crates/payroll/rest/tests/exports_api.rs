// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]
//! Payroll file exports: dark until `payroll-exports` is released, and then a
//! download needs the tenant's `pay:export` grant on top of run access, and the
//! bank transfer file the tenant's `bank:export` too. Every refusal writes no
//! export audit row; every download writes exactly one.

#[path = "support/toggled_harness.rs"]
mod harness;
#[path = "fixtures/pay_view.rs"]
mod pay_view;

use console_kernel_core::UserId;
use harness::{Harness, call};
use http::StatusCode;
use sqlx::PgPool;

const LEDGER: &str = "payroll_run.wage_ledger.export";
const BANK: &str = "payroll_run.bank_transfer.export";

fn ledger(run: uuid::Uuid) -> String {
    format!("/api/v1/payroll/runs/{run}/wage-ledger?format=csv&export_purpose=labor%20audit")
}

fn bank(run: uuid::Uuid) -> String {
    format!("/api/v1/payroll/runs/{run}/bank-transfer-export?export_purpose=payout")
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn toggled_payroll_endpoints_stay_dark_until_released(pool: PgPool) {
    let h = Harness::new(pool, "exports-dark").await;
    let user = h.user("exporter").await;
    pay_view::grant_pay_levels(&h.pool, h.org, user, &["view", "edit", "export"]).await;
    let (run, employee) = h.run_with_line("CALCULATED", user).await;
    let app = h.app(&[]).await;
    let token = h.token(user).await;
    let retro = format!("/api/v1/payroll/runs/{run}/retro-adjustments");
    let settlement = format!("/api/v1/payroll/runs/{run}/provisional-settlement");
    for uri in [ledger(run), bank(run), retro.clone(), settlement] {
        let (status, body) = call(&app, &token, "GET", &uri, None).await;
        assert_eq!(
            (status, body["error"]["code"].as_str()),
            (StatusCode::FORBIDDEN, Some("feature_not_released")),
            "{uri}: {body}"
        );
    }
    let body = serde_json::json!({
        "employee_id": employee, "source_period": "2026-10", "reason": "Backdated raise", "delta_base_won": 1_000,
    });
    let (status, answer) = call(&app, &token, "POST", &retro, Some(body)).await;
    assert_eq!(
        (status, answer["error"]["code"].as_str()),
        (StatusCode::FORBIDDEN, Some("feature_not_released")),
        "{answer}"
    );
    let rows: i64 =
        sqlx::query_scalar("SELECT count(*) FROM payroll_retro_adjustments WHERE run_id = $1")
            .bind(run)
            .fetch_one(&h.pool)
            .await
            .unwrap();
    assert_eq!(
        (
            rows,
            h.audit_count(LEDGER).await + h.audit_count(BANK).await
        ),
        (0, 0)
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_wage_ledger_needs_pay_export_not_just_pay_view(pool: PgPool) {
    let h = Harness::new(pool, "ledger-export").await;
    let viewer = h.user("viewer").await;
    pay_view::grant_pay_levels(&h.pool, h.org, viewer, &["view"]).await;
    let exporter = h.user("exporter").await;
    pay_view::grant_pay_levels(&h.pool, h.org, exporter, &["view", "export"]).await;
    let (run, employee) = h.run_with_line("APPROVED", exporter).await;
    let app = h.app(&["payroll-exports"]).await;

    let (status, body) = call(&app, &h.token(viewer).await, "GET", &ledger(run), None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(
        h.audit_count(LEDGER).await,
        0,
        "a refused download writes no audit row"
    );

    let token = h.token(exporter).await;
    let (status, body) = call(&app, &token, "GET", &ledger(run), None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(h.audit_count(LEDGER).await, 1);
    let snapshot: serde_json::Value =
        sqlx::query_scalar("SELECT after_snap FROM audit_events WHERE org_id = $1 AND action = $2")
            .bind(h.org.as_uuid())
            .bind(LEDGER)
            .fetch_one(&h.pool)
            .await
            .unwrap();
    assert_eq!(snapshot["subject_employee_ids"][0], employee.to_string());
    assert_eq!(snapshot["subject_line_ids"].as_array().unwrap().len(), 1);
    assert_eq!(snapshot["payload_sha256"].as_str().unwrap().len(), 64);

    let blank = format!("/api/v1/payroll/runs/{run}/wage-ledger?format=csv");
    let (status, body) = call(&app, &token, "GET", &blank, None).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"]["code"], "export_purpose_required", "{body}");
    assert_eq!(h.audit_count(LEDGER).await, 1);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_bank_preview_needs_pay_export_and_the_file_with_numbers_bank_export_too(pool: PgPool) {
    let h = Harness::new(pool, "bank-export").await;
    let editor = h.user("editor").await;
    pay_view::grant_pay_levels(&h.pool, h.org, editor, &["view", "edit"]).await;
    pay_view::grant_bank_levels(&h.pool, h.org, editor, &["view", "export"]).await;
    let viewer_exporter = h.user("viewer-exporter").await;
    pay_view::grant_pay_levels(&h.pool, h.org, viewer_exporter, &["view", "export"]).await;
    pay_view::grant_bank_levels(&h.pool, h.org, viewer_exporter, &["view", "export"]).await;
    let pay_only = h.user("pay-only").await;
    pay_view::grant_pay_levels(&h.pool, h.org, pay_only, &["view", "edit", "export"]).await;
    let exporter = h.user("exporter").await;
    pay_view::grant_pay_levels(&h.pool, h.org, exporter, &["view", "edit", "export"]).await;
    pay_view::grant_bank_levels(&h.pool, h.org, exporter, &["view", "export"]).await;
    let (run, _) = h.run_with_line("APPROVED", exporter).await;
    let (calculated, _) = h.run_with_line("CALCULATED", exporter).await;
    let app = h.app(&["payroll-exports"]).await;
    let csv = |run| format!("{}&format=csv", bank(run));

    for user in [editor, viewer_exporter] {
        let (status, body) = call(&app, &h.token(user).await, "GET", &bank(run), None).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    }
    assert_eq!(h.audit_count(BANK).await, 0);

    // The pay grants open the masked preview; the file with the numbers needs bank:export as well.
    let pay_token = h.token(pay_only).await;
    let (status, body) = call(&app, &pay_token, "GET", &bank(run), None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = call(&app, &pay_token, "GET", &csv(run), None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(
        h.audit_count(BANK).await,
        1,
        "a refused file writes no audit row"
    );

    let token = h.token(exporter).await;
    let (status, body) = call(&app, &token, "GET", &bank(calculated), None).await;
    assert_eq!(
        status,
        StatusCode::CONFLICT,
        "an unapproved run has no payout file: {body}"
    );
    assert_eq!(h.audit_count(BANK).await, 1);

    // Past both grants, a server with no account vault opens no number and writes no file.
    let (status, body) = call(&app, &token, "GET", &csv(run), None).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert_eq!(
        body["error"]["code"], "bank_account_vault_unavailable",
        "{body}"
    );
    assert_eq!(h.audit_count(BANK).await, 1);
    let (status, body) = call(&app, &token, "GET", &bank(run), None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(h.audit_count(BANK).await, 2);
}

async fn entity_of(h: &Harness, run: uuid::Uuid) -> uuid::Uuid {
    sqlx::query_scalar(
        "SELECT g.legal_entity_id FROM payroll_draft_runs r \
         JOIN pay_groups g ON g.org_id = r.org_id AND g.id = r.pay_group_id WHERE r.id = $1",
    )
    .bind(run)
    .fetch_one(&h.pool)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_export_holder_scoped_to_one_entity_downloads_no_run_file(pool: PgPool) {
    let h = Harness::new(pool, "scoped-export").await;
    let maker = h.user("maker").await;
    let (own, _) = h.run_with_line("APPROVED", maker).await;
    let (other, _) = h.run_with_line("APPROVED", maker).await;
    let exporter = h.user("exporter").await;
    let entity = entity_of(&h, own).await;
    pay_view::grant_pay_levels_in(
        &h.pool,
        h.org,
        exporter,
        entity,
        &["view", "edit", "export"],
    )
    .await;
    let app = h.app(&["payroll-exports"]).await;
    let token = h.token(exporter).await;

    // Run actions need tenant pay access: a grant held in one entity downloads
    // neither its own entity's files nor another's, and writes no audit row.
    for path in [ledger(own), bank(own), ledger(other), bank(other)] {
        let (status, body) = call(&app, &token, "GET", &path, None).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{path} {body}");
        assert_eq!(body["error"]["code"], "forbidden", "{path} {body}");
    }
    assert_eq!(h.audit_count(LEDGER).await + h.audit_count(BANK).await, 0);
}

/// Gives the run's only line a calculated net and returns the line.
// rls-arming: ok owner seeds the calculation before requests use console_rt.
async fn calculate(h: &Harness, run: uuid::Uuid, net: i64) -> uuid::Uuid {
    let line: uuid::Uuid =
        sqlx::query_scalar("SELECT id FROM payroll_draft_lines WHERE run_id = $1")
            .bind(run)
            .fetch_one(&h.pool)
            .await
            .unwrap();
    sqlx::query(
        "INSERT INTO payroll_line_calculations (org_id, run_id, line_id, version, gross_won, \
         deductions, total_deductions_won, net_won, tax_table_version) \
         VALUES ($1, $2, $3, 1, $4 + 300000, '[]', 300000, $4, 'NTS-2026')",
    )
    .bind(h.org.as_uuid())
    .bind(run)
    .bind(line)
    .bind(net)
    .execute(&h.pool)
    .await
    .unwrap();
    line
}

/// A disputed overtime interval held for the next run.
// rls-arming: ok owner seeds the resolved exception before requests use console_rt.
async fn hold_overtime(h: &Harness, run: uuid::Uuid, line: uuid::Uuid, by: UserId) {
    sqlx::query(
        "INSERT INTO payroll_run_exceptions (org_id, run_id, line_id, employee_display_name, kind, \
         severity, amount_delta_won, summary_ko, status, resolved_by, resolved_at, resolved_reason) \
         VALUES ($1, $2, $3, 'Kim Synthetic', 'OVERTIME_ALLOWANCE', 'warn', 120000, 'Check overtime premium', \
                 'HELD', $4, now(), 'pay the undisputed wage now')",
    )
    .bind(h.org.as_uuid())
    .bind(run)
    .bind(line)
    .bind(by.as_uuid())
    .execute(&h.pool)
    .await
    .unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_held_overtime_dispute_still_pays_the_undisputed_net(pool: PgPool) {
    let h = Harness::new(pool, "bank-held").await;
    let exporter = h.user("exporter").await;
    pay_view::grant_pay_levels(&h.pool, h.org, exporter, &["view", "edit", "export"]).await;
    pay_view::grant_bank_levels(&h.pool, h.org, exporter, &["view", "export"]).await;
    let (run, employee) = h.run_with_line("APPROVED", exporter).await;
    h.account_on_file(employee, exporter, true).await;
    let line = calculate(&h, run, 2_000_000).await;
    hold_overtime(&h, run, line, exporter).await;
    let app = h.app(&["payroll-exports"]).await;

    let (status, batch) = call(&app, &h.token(exporter).await, "GET", &bank(run), None).await;
    assert_eq!(status, StatusCode::OK, "{batch}");
    assert_eq!(
        (
            batch["transfer_count"].as_i64(),
            batch["total_transfer_won"].as_i64(),
            batch["excluded_count"].as_i64()
        ),
        (Some(1), Some(2_000_000), Some(0)),
        "{batch}"
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn paid_is_attested_when_transfers_and_listed_exclusions_make_the_approved_net(pool: PgPool) {
    let h = Harness::new(pool, "bank-paid").await;
    let payer = h.user("payer").await;
    pay_view::grant_pay_levels(&h.pool, h.org, payer, &["view", "edit", "export"]).await;
    pay_view::grant_bank_levels(&h.pool, h.org, payer, &["view", "export"]).await;
    let (run, employee) = h.run_with_line("DISBURSEMENT_SCHEDULED", payer).await;
    h.account_on_file(employee, payer, true).await;
    let line = calculate(&h, run, 2_000_000).await;
    hold_overtime(&h, run, line, payer).await;
    // A second person with no attested bank account: listed with their net.
    let unattested: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO payroll_draft_lines (org_id, run_id, employee_source_key, employee_display_name, \
         employee_company, gross_pay_source_present, net_pay_source_present, bank_account_registered, \
         nts_tax_row_status, calculation_status) \
         VALUES ($1, $2, 'e-1002', 'Lee Synthetic', 'Synthetic Co.', true, true, false, \
                 'VERIFIED_SOURCE_ROW', 'READY_FOR_REVIEW') RETURNING id",
    )
    .bind(h.org.as_uuid())
    .bind(run)
    .fetch_one(&h.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO payroll_line_calculations (org_id, run_id, line_id, version, gross_won, \
         deductions, total_deductions_won, net_won, tax_table_version) \
         VALUES ($1, $2, $3, 1, 800000, '[]', 300000, 500000, 'NTS-2026')",
    )
    .bind(h.org.as_uuid())
    .bind(run)
    .bind(unattested)
    .execute(&h.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO payroll_disbursements (org_id, run_id, scheduled_at, status, attested_by, attested_at) \
         VALUES ($1, $2, now(), 'SUBMITTED_TO_BANK', $3, now())",
    )
    .bind(h.org.as_uuid())
    .bind(run)
    .bind(payer.as_uuid())
    .execute(&h.pool)
    .await
    .unwrap();
    let app = h.app(&["payroll-exports"]).await;
    let token = h.token(payer).await;

    let (status, batch) = call(&app, &token, "GET", &bank(run), None).await;
    assert_eq!(status, StatusCode::OK, "{batch}");
    assert_eq!(batch["total_transfer_won"], 2_000_000, "{batch}");
    assert_eq!(batch["excluded"][0]["net_pay_won"], 500_000, "{batch}");
    let attest = format!("/api/v1/payroll/runs/{run}/disbursement/attest");
    let (status, body) = call(
        &app,
        &token,
        "POST",
        &attest,
        Some(serde_json::json!({ "status": "PAID" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
}
