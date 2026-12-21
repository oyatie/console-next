// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]
//! The bank transfer file reads the salary account store: the preview shows each transfer's bank
//! and last four digits, a person with no account on file is left out with their net, and an
//! account the employee has not confirmed is left out unless the tenant turned confirmation off.

#[path = "support/toggled_harness.rs"]
mod harness;
#[path = "fixtures/pay_view.rs"]
mod pay_view;

use console_kernel_core::UserId;
use harness::{Harness, call};
use http::StatusCode;
use sqlx::PgPool;

fn bank(run: uuid::Uuid) -> String {
    format!("/api/v1/payroll/runs/{run}/bank-transfer-export?export_purpose=payout")
}

/// Gives the run's only line a calculated net.
// rls-arming: ok owner seeds the calculation before requests use console_rt.
async fn calculate(h: &Harness, run: uuid::Uuid, net: i64) {
    sqlx::query(
        "INSERT INTO payroll_line_calculations (org_id, run_id, line_id, version, gross_won, \
         deductions, total_deductions_won, net_won, tax_table_version) \
         SELECT org_id, run_id, id, 1, $2 + 300000, '[]', 300000, $2, 'NTS-2026' \
           FROM payroll_draft_lines WHERE run_id = $1",
    )
    .bind(run)
    .bind(net)
    .execute(&h.pool)
    .await
    .unwrap();
}

/// The tenant turns off the employee's confirmation before payroll pays an HR-entered account.
/// Turning it off now waits the loosening delay, so the setting is placed as if set a day ago.
// rls-arming: ok owner sets the tenant policy before requests use console_rt.
async fn pay_unconfirmed(h: &Harness, by: UserId) {
    let insert = |from: &'static str| {
        format!(
            "INSERT INTO tenant_setting_overrides \
             (org_id, key, value, effective_from, set_by, reason_code, direction) \
             VALUES ($1, 'payroll.bank_transfer.require_confirmation', to_jsonb(false), {from}, $2, \
                     'policy_update', 'loosen')"
        )
    };
    let refused = sqlx::query(sqlx::AssertSqlSafe(insert("now()")))
        .bind(h.org.as_uuid())
        .bind(by.as_uuid())
        .execute(&h.pool)
        .await
        .unwrap_err();
    assert!(
        refused.to_string().contains("setting_loosening_delay"),
        "{refused}"
    );
    let mut tx = h.pool.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query(sqlx::AssertSqlSafe(insert("now() - interval '1 day'")))
        .bind(h.org.as_uuid())
        .bind(by.as_uuid())
        .execute(tx.as_mut())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_preview_shows_only_the_bank_and_last_four_and_lists_who_has_no_account(pool: PgPool) {
    let h = Harness::new(pool, "bank-accounts").await;
    let exporter = h.user("exporter").await;
    pay_view::grant_pay_levels(&h.pool, h.org, exporter, &["view", "edit", "export"]).await;
    pay_view::grant_bank_levels(&h.pool, h.org, exporter, &["view", "export"]).await;
    let (with_account, employee) = h.run_with_line("APPROVED", exporter).await;
    h.account_on_file(employee, exporter, true).await;
    calculate(&h, with_account, 2_000_000).await;
    let (without, _) = h.run_with_line("APPROVED", exporter).await;
    calculate(&h, without, 1_500_000).await;
    let app = h.app(&["payroll-exports"]).await;
    let token = h.token(exporter).await;

    let (status, batch) = call(&app, &token, "GET", &bank(with_account), None).await;
    assert_eq!(status, StatusCode::OK, "{batch}");
    let item = &batch["items"][0];
    assert_eq!(
        (item["bank_name"].as_str(), item["account_last4"].as_str()),
        (Some("Synthetic Bank"), Some("6789")),
        "{batch}"
    );
    assert!(item.get("account_number").is_none(), "{batch}");

    // An account flagged on file with nothing in the store is not paid: it is listed, with its net.
    let (status, batch) = call(&app, &token, "GET", &bank(without), None).await;
    assert_eq!(status, StatusCode::OK, "{batch}");
    assert_eq!(
        (
            batch["transfer_count"].as_i64(),
            batch["total_transfer_won"].as_i64(),
            batch["excluded"][0]["reason"].as_str(),
            batch["excluded"][0]["net_pay_won"].as_i64()
        ),
        (
            Some(0),
            Some(0),
            Some("MISSING_BANK_ACCOUNT"),
            Some(1_500_000)
        ),
        "{batch}"
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_unconfirmed_account_is_left_out_unless_the_tenant_turns_confirmation_off(pool: PgPool) {
    let h = Harness::new(pool, "bank-confirm").await;
    let exporter = h.user("exporter").await;
    pay_view::grant_pay_levels(&h.pool, h.org, exporter, &["view", "edit", "export"]).await;
    pay_view::grant_bank_levels(&h.pool, h.org, exporter, &["view", "export"]).await;
    let (run, employee) = h.run_with_line("APPROVED", exporter).await;
    h.account_on_file(employee, exporter, false).await;
    calculate(&h, run, 2_000_000).await;
    let app = h.app(&["payroll-exports"]).await;
    let token = h.token(exporter).await;

    // By default an account HR entered waits for the employee's confirmation.
    let (status, batch) = call(&app, &token, "GET", &bank(run), None).await;
    assert_eq!(status, StatusCode::OK, "{batch}");
    assert_eq!(
        (
            batch["transfer_count"].as_i64(),
            batch["excluded"][0]["reason"].as_str()
        ),
        (Some(0), Some("UNCONFIRMED_BANK_ACCOUNT")),
        "{batch}"
    );

    pay_unconfirmed(&h, exporter).await;
    let (status, batch) = call(&app, &token, "GET", &bank(run), None).await;
    assert_eq!(
        (status, batch["transfer_count"].as_i64()),
        (StatusCode::OK, Some(1)),
        "{batch}"
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_account_entered_after_the_roster_was_taken_is_paid(pool: PgPool) {
    let h = Harness::new(pool, "bank-late").await;
    let exporter = h.user("exporter").await;
    pay_view::grant_pay_levels(&h.pool, h.org, exporter, &["view", "edit", "export"]).await;
    pay_view::grant_bank_levels(&h.pool, h.org, exporter, &["view", "export"]).await;
    let (run, employee) = h.run_with_line("APPROVED", exporter).await;
    // rls-arming: ok owner rewinds the line's snapshot to before the account was entered.
    sqlx::query("UPDATE payroll_draft_lines SET bank_account_registered = false WHERE run_id = $1")
        .bind(run)
        .execute(&h.pool)
        .await
        .unwrap();
    h.account_on_file(employee, exporter, true).await;
    calculate(&h, run, 2_000_000).await;
    let app = h.app(&["payroll-exports"]).await;

    let (status, batch) = call(&app, &h.token(exporter).await, "GET", &bank(run), None).await;
    assert_eq!(status, StatusCode::OK, "{batch}");
    assert_eq!(
        (
            batch["transfer_count"].as_i64(),
            batch["excluded_count"].as_i64()
        ),
        (Some(1), Some(0)),
        "{batch}"
    );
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
    assert_eq!(h.audit_count("payroll_run.bank_transfer.export").await, 0);

    // The pay grants open the masked preview; the file with the numbers needs bank:export as well.
    let pay_token = h.token(pay_only).await;
    let (status, body) = call(&app, &pay_token, "GET", &bank(run), None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = call(&app, &pay_token, "GET", &csv(run), None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(
        h.audit_count("payroll_run.bank_transfer.export").await,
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
    assert_eq!(h.audit_count("payroll_run.bank_transfer.export").await, 1);

    // Past both grants, a server with no account vault opens no number and writes no file.
    let (status, body) = call(&app, &token, "GET", &csv(run), None).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert_eq!(
        body["error"]["code"], "bank_account_vault_unavailable",
        "{body}"
    );
    assert_eq!(h.audit_count("payroll_run.bank_transfer.export").await, 1);
    let (status, body) = call(&app, &token, "GET", &bank(run), None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(h.audit_count("payroll_run.bank_transfer.export").await, 2);
}

/// Once a file went to the bank, another download is refused: a second file could pay twice. A
/// copy marked as a duplicate is served for reference and leaves the recorded file alone.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_file_already_submitted_to_the_bank_is_not_downloaded_again(pool: PgPool) {
    let h = Harness::new(pool, "bank-resubmit").await;
    let exporter = h.user("exporter").await;
    pay_view::grant_pay_levels(&h.pool, h.org, exporter, &["view", "edit", "export"]).await;
    pay_view::grant_bank_levels(&h.pool, h.org, exporter, &["view", "export"]).await;
    let (run, employee) = h.run_with_line("DISBURSEMENT_SCHEDULED", exporter).await;
    h.account_on_file(employee, exporter, true).await;
    calculate(&h, run, 2_000_000).await;
    // rls-arming: ok owner records the bank submission before requests use console_rt.
    sqlx::query(
        "INSERT INTO payroll_disbursements (org_id, run_id, scheduled_at, status, attested_by, attested_at, submitted_transfer) \
         VALUES ($1, $2, now(), 'SUBMITTED_TO_BANK', $3, now(), '[]'::jsonb)",
    )
    .bind(h.org.as_uuid())
    .bind(run)
    .bind(exporter.as_uuid())
    .execute(&h.pool)
    .await
    .unwrap();
    let app = h
        .app_with_vault(
            &["payroll-exports"],
            Some(std::sync::Arc::new(harness::SyntheticAccounts)),
        )
        .await;
    let token = h.token(exporter).await;
    let (status, body) = call(
        &app,
        &token,
        "GET",
        &format!("{}&format=csv", bank(run)),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(
        body["error"]["code"], "bank_transfer_already_submitted",
        "{body}"
    );
    let duplicate = format!("{}&format=csv&duplicate=true", bank(run));
    assert_eq!(
        call(&app, &token, "GET", &duplicate, None).await.0,
        StatusCode::OK
    );
    let recorded: Option<serde_json::Value> =
        sqlx::query_scalar("SELECT bank_transfer_file FROM payroll_draft_runs WHERE id = $1")
            .bind(run)
            .fetch_one(&h.pool)
            .await
            .unwrap();
    assert_eq!(
        recorded, None,
        "a duplicate is not the file that went to the bank"
    );
}
