// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use console_payroll_adapter_postgres::PgPayrollError;
use console_payroll_adapter_postgres::exports::load_wage_ledger_in_tx;
use console_payroll_adapter_postgres::lifecycle::wage_sources::{
    WageFigures, WageSourceRow, Withholding, record_wage_sources_in_tx,
};
use console_payroll_adapter_postgres::lifecycle::{
    CalculateRunOptions, LifecycleError, calculate_run_in_tx, calculate_run_with_options_in_tx,
    submit_run_in_tx,
};
use console_payroll_adapter_postgres::retro::{
    CreateRetroAdjustmentInput, RetroAdjustmentKind, create_retro_adjustment_in_tx,
};
use console_payroll_domain::earned_withholding::{MonthlyWithholdingFacts, earned_withholding};
use console_platform_db::with_org_conn;
use console_platform_test_support::runtime_role_pool;
use serde_json::json;
use sqlx::PgPool;

use super::fixture::{
    PAY_DATE, seed_employee, seed_import_row, seed_line, seed_org_and_actor, seed_run,
};
use super::pension_not_insured::dates;

fn wage_row(
    employee_id: uuid::Uuid,
    emp_no: &str,
    expected_revision: i32,
    source_ref: &str,
    nts_tax_row: Option<Withholding>,
    resident_monthly_annex: Option<MonthlyWithholdingFacts>,
) -> WageSourceRow {
    WageSourceRow {
        employee_id,
        employee_number: Some(emp_no.into()),
        expected_revision,
        source_ref: source_ref.into(),
        payroll: WageFigures {
            monthly_gross_pay_won: Some(3_200_000),
            earnings: None,
            expected_register: None,
            base_pay_won: Some(3_000_000),
            overtime_pay_won: Some(0),
            meal_allowance_won: Some(200_000),
            taxable_won: Some(3_000_000),
            pension_standard_monthly_income_won: None,
            nts_tax_row,
            resident_monthly_annex,
            employer_insurance: None,
        },
        reconciliation: None,
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn retro_invalidates_calculated_run_and_submit_enforces_parity_guards(pool: PgPool) {
    let ctx = seed_org_and_actor(&pool, "retro-parity").await;
    let emp = seed_employee(&pool, ctx.org, "E-01", "Alice").await;
    dates(&pool, emp, Some("1990-01-01"), None).await;
    let run_id = seed_run(&pool, ctx.org, "retro-parity", "ATTENDANCE_CLOSED").await;
    let import_id = seed_import_row(
        &pool,
        &ctx,
        json!({
            "payroll": {
                "monthly_gross_pay_won": 3_200_000,
                "base_pay_won": 3_000_000,
                "overtime_pay_won": 0,
                "meal_allowance_won": 200_000,
                "nts_tax_row": {
                    "table_version": "2026-06",
                    "monthly_income_tax_won": 74_350,
                    "local_income_tax_won": 7_430
                }
            }
        }),
    )
    .await;
    let line_id = seed_line(&pool, &ctx, run_id, emp, "Alice", true, &[import_id]).await;
    let rt = runtime_role_pool(&pool).await;
    let org = ctx.org;
    let actor = ctx.actor;

    with_org_conn::<_, (), PgPayrollError>(&rt, org, move |tx| {
        Box::pin(async move {
            let outcome = calculate_run_in_tx(tx, run_id).await?;
            assert_eq!(outcome.calculated_lines, 1);

            create_retro_adjustment_in_tx(
                tx,
                *org.as_uuid(),
                run_id,
                actor,
                CreateRetroAdjustmentInput {
                    employee_id: emp,
                    adjustment_kind: RetroAdjustmentKind::Retro,
                    source_period: "2026-05".into(),
                    source_period_end: Some("2026-05".into()),
                    reason: "Prior meal allowance correction".into(),
                    delta_base_won: 0,
                    delta_overtime_won: 0,
                    delta_other_taxable_won: 0,
                    delta_nontaxable_won: 100_000,
                    source_run_id: None,
                    withdraws_adjustment_id: None,
                },
            )
            .await?;

            let run_status: String =
                sqlx::query_scalar("SELECT status FROM payroll_draft_runs WHERE id = $1")
                    .bind(run_id)
                    .fetch_one(tx.as_mut())
                    .await?;
            assert_eq!(run_status, "ATTENDANCE_CLOSED");

            let (line_status, blockers): (String, serde_json::Value) = sqlx::query_as(
                "SELECT calculation_status, blockers FROM payroll_draft_lines WHERE id = $1",
            )
            .bind(line_id)
            .fetch_one(tx.as_mut())
            .await?;
            assert_eq!(line_status, "BLOCKED_LEGAL_GATE");
            assert_eq!(blockers, json!(["RETRO_ADJUSTMENT_RECALCULATION_REQUIRED"]));

            let err = submit_run_in_tx(tx, run_id, actor).await.unwrap_err();
            assert!(matches!(err, LifecycleError::InvalidState(_)));
            Ok(())
        })
    })
    .await
    .unwrap();

    // Tamper statuses back without recalculating: parity guard must still refuse.
    sqlx::query("UPDATE payroll_draft_runs SET status = 'CALCULATED' WHERE id = $1")
        .bind(run_id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE payroll_draft_lines \
         SET calculation_status = 'READY_FOR_REVIEW', blockers = '[]'::jsonb WHERE id = $1",
    )
    .bind(line_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE payroll_retro_adjustments \
         SET created_at = now() - interval '1 hour' WHERE run_id = $1",
    )
    .bind(run_id)
    .execute(&pool)
    .await
    .unwrap();

    with_org_conn::<_, (), PgPayrollError>(&rt, org, move |tx| {
        Box::pin(async move {
            let err = submit_run_in_tx(tx, run_id, actor).await.unwrap_err();
            assert!(matches!(err, LifecycleError::InvalidState(_)));

            let recalc = calculate_run_in_tx(tx, run_id).await?;
            assert_eq!(recalc.calculated_lines, 1);
            submit_run_in_tx(tx, run_id, actor).await?;
            Ok(())
        })
    })
    .await
    .unwrap();
}

#[path = "retro_covered.rs"]
mod covered;
#[path = "retro_spans.rs"]
mod spans;
#[path = "retro_withholding.rs"]
mod withholding;
