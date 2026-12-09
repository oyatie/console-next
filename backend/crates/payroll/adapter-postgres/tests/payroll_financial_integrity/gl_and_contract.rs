// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use console_payroll_adapter_postgres::PgPayrollError;
use console_payroll_adapter_postgres::exports::load_gl_journal_in_tx;
use console_payroll_adapter_postgres::lifecycle::wage_sources::{
    WageSourceRow, record_wage_sources_in_tx,
};
use console_payroll_adapter_postgres::lifecycle::{LifecycleError, calculate_run_in_tx};
use console_platform_db::with_org_conn;
use console_platform_test_support::runtime_role_pool;
use serde_json::json;
use sqlx::PgPool;
use time::macros::date;

use super::fixture::{
    seed_contract, seed_employee, seed_import_row, seed_line, seed_org_and_actor, seed_run,
};

#[path = "health_provenance.rs"]
mod health_provenance;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn gl_journal_fails_closed_on_missing_assessment_and_includes_exact_employer_shares(
    pool: PgPool,
) {
    let ctx = seed_org_and_actor(&pool, "gl-employer-shares").await;
    let emp = seed_employee(&pool, ctx.org, "E-20", "Grace").await;
    let run_id = seed_run(&pool, ctx.org, "gl-run", "ATTENDANCE_CLOSED").await;
    let _line_id = seed_line(&pool, &ctx, run_id, emp, "Grace", true, &[]).await;
    let rt = runtime_role_pool(&pool).await;
    let org = ctx.org;
    let actor = ctx.actor;
    let legal_entity_id = ctx.legal_entity_id;
    let workplace_id = ctx.workplace_id;

    with_org_conn::<_, (), PgPayrollError>(&rt, org, move |tx| {
        Box::pin(async move {
            // Uncalculated active line fails closed.
            let uncalc_err = load_gl_journal_in_tx(tx, run_id).await.unwrap_err();
            assert!(matches!(uncalc_err, LifecycleError::InvalidState(_)));

            // Record wage source without employer_insurance receipt: GL export must refuse.
            let without_emp_ins: WageSourceRow = serde_json::from_value(json!({
                "employee_id": emp,
                "employee_number": "E-20",
                "expected_revision": 0,
                "source_ref": "NO-EMP-INS",
                "payroll": {
                    "monthly_gross_pay_won": 3_201_000,
                    "base_pay_won": 3_001_000,
                    "overtime_pay_won": 0,
                    "meal_allowance_won": 200_000,
                    "taxable_won": 3_001_000,
                    "nts_tax_row": {
                        "table_version": "2026-06",
                        "monthly_income_tax_won": 74_350,
                        "local_income_tax_won": 7_430
                    }
                }
            }))
            .unwrap();
            record_wage_sources_in_tx(tx, run_id, actor, &[without_emp_ins]).await?;
            let outcome = calculate_run_in_tx(tx, run_id).await?;
            assert_eq!(outcome.calculated_lines, 1);

            let missing_err = load_gl_journal_in_tx(tx, run_id).await.unwrap_err();
            assert!(
                missing_err.to_string().contains("MISSING_RECEIPT"),
                "unexpected error: {missing_err}"
            );

            // Provide complete employer insurance receipt -> balanced GL with exact +10 KRW residuals.
            let with_emp_ins: WageSourceRow = serde_json::from_value(json!({
                "employee_id": emp,
                "employee_number": "E-20",
                "expected_revision": 1,
                "source_ref": "WITH-EMP-INS",
                "payroll": {
                    "monthly_gross_pay_won": 3_201_000,
                    "base_pay_won": 3_001_000,
                    "overtime_pay_won": 0,
                    "meal_allowance_won": 200_000,
                    "taxable_won": 3_001_000,
                    "nts_tax_row": {
                        "table_version": "2026-06",
                        "monthly_income_tax_won": 74_350,
                        "local_income_tax_won": 7_430
                    },
                    "employer_insurance": {
                        "legal_entity_id": legal_entity_id,
                        "workplace_id": workplace_id,
                        "assessment_month": "2026-06",
                        "evidence_ref": "NOTICE-2026-06",
                        "employment_stabilization": {
                            "method": "AGENCY_AMOUNT",
                            "assessed_amount_won": 7_500
                        },
                        "workers_compensation": {
                            "method": "AGENCY_AMOUNT",
                            "assessed_amount_won": 21_000
                        }
                    }
                }
            }))
            .unwrap();
            record_wage_sources_in_tx(tx, run_id, actor, &[with_emp_ins]).await?;
            calculate_run_in_tx(tx, run_id).await?;

            let journal = load_gl_journal_in_tx(tx, run_id).await?;
            assert!(journal.balanced);
            assert_eq!(journal.total_debit_won, journal.total_credit_won);
            let er_expense = journal
                .entries
                .iter()
                .find(|entry| entry.account_code == "510200")
                .unwrap();
            assert!(er_expense.debit_won > 0);
            let health_ltc_payable = journal
                .entries
                .iter()
                .find(|entry| entry.account_code == "210210")
                .unwrap();
            // Health total = 215,770 (107,880 employee + 107,890 employer); LTC total = 28,350 (14,170 + 14,180).
            assert_eq!(health_ltc_payable.credit_won, 215_770 + 28_350);
            Ok(())
        })
    })
    .await
    .unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn contract_fallback_enforces_import_base_precedence_and_proration_guards(pool: PgPool) {
    let ctx = seed_org_and_actor(&pool, "contract-precedence").await;
    let emp_import_base = seed_employee(&pool, ctx.org, "E-30", "Import Base").await;
    let emp_partial = seed_employee(&pool, ctx.org, "E-31", "Partial Contract").await;
    let emp_overlap = seed_employee(&pool, ctx.org, "E-32", "Overlap Contracts").await;
    let run_id = seed_run(&pool, ctx.org, "contract-run", "ATTENDANCE_CLOSED").await;

    // Full-period contract 4,500,000, while import supplies explicit base_pay_won 3,000,000.
    seed_contract(
        &pool,
        &ctx,
        emp_import_base,
        "OPEN_ENDED",
        date!(2026 - 01 - 01),
        None,
        4_500_000,
        "MONTHLY",
    )
    .await;
    // Partial-period contract starting mid-month.
    seed_contract(
        &pool,
        &ctx,
        emp_partial,
        "OPEN_ENDED",
        date!(2026 - 06 - 10),
        None,
        3_200_000,
        "MONTHLY",
    )
    .await;
    // Two non-superseded contracts overlapping the same period.
    seed_contract(
        &pool,
        &ctx,
        emp_overlap,
        "FIXED_TERM",
        date!(2026 - 01 - 01),
        Some(date!(2026 - 06 - 15)),
        3_000_000,
        "MONTHLY",
    )
    .await;
    seed_contract(
        &pool,
        &ctx,
        emp_overlap,
        "OPEN_ENDED",
        date!(2026 - 06 - 16),
        None,
        3_600_000,
        "MONTHLY",
    )
    .await;

    let tax = json!({
        "table_version": "2026-06",
        "monthly_income_tax_won": 74_350,
        "local_income_tax_won": 7_430
    });
    let row_import_base = seed_import_row(
        &pool,
        &ctx,
        json!({
            "payroll": {
                "base_pay_won": 3_000_000,
                "overtime_pay_won": 150_000,
                "meal_allowance_won": 200_000,
                "nts_tax_row": tax
            }
        }),
    )
    .await;
    let row_partial = seed_import_row(
        &pool,
        &ctx,
        json!({ "payroll": { "meal_allowance_won": 200_000, "nts_tax_row": tax } }),
    )
    .await;
    let row_overlap = seed_import_row(
        &pool,
        &ctx,
        json!({ "payroll": { "meal_allowance_won": 200_000, "nts_tax_row": tax } }),
    )
    .await;

    let line_import = seed_line(
        &pool,
        &ctx,
        run_id,
        emp_import_base,
        "Import Base",
        true,
        &[row_import_base],
    )
    .await;
    let line_partial = seed_line(
        &pool,
        &ctx,
        run_id,
        emp_partial,
        "Partial Contract",
        false,
        &[row_partial],
    )
    .await;
    let line_overlap = seed_line(
        &pool,
        &ctx,
        run_id,
        emp_overlap,
        "Overlap Contracts",
        false,
        &[row_overlap],
    )
    .await;

    let rt = runtime_role_pool(&pool).await;
    let org = ctx.org;

    with_org_conn::<_, (), PgPayrollError>(&rt, org, move |tx| {
        Box::pin(async move {
            let outcome = calculate_run_in_tx(tx, run_id).await?;
            assert_eq!(outcome.calculated_lines, 1);
            assert_eq!(outcome.blocked_lines, 2);

            let (gross_won, base_won, source_kind): (i64, Option<i64>, Option<String>) =
                sqlx::query_as(
                    "SELECT plc.gross_won, plc.base_pay_won, plc.wage_source_kind \
                     FROM payroll_current_line_calculations c \
                     JOIN payroll_line_calculations plc ON plc.id = c.id \
                     WHERE c.line_id = $1",
                )
                .bind(line_import)
                .fetch_one(tx.as_mut())
                .await?;
            assert_eq!(gross_won, 3_350_000);
            assert_eq!(base_won, Some(3_000_000));
            assert_eq!(source_kind.as_deref(), Some("IMPORT_LEDGER"));

            for blocked_line in [line_partial, line_overlap] {
                let blockers: serde_json::Value =
                    sqlx::query_scalar("SELECT blockers FROM payroll_draft_lines WHERE id = $1")
                        .bind(blocked_line)
                        .fetch_one(tx.as_mut())
                        .await?;
                assert_eq!(blockers, json!(["CONTRACT_TERMS_REQUIRES_PRORATION"]));
            }
            Ok(())
        })
    })
    .await
    .unwrap();
}
