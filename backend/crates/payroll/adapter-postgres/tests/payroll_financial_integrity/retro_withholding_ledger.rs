// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use console_payroll_adapter_postgres::PgPayrollError;
use console_payroll_adapter_postgres::exports::load_wage_ledger_in_tx;
use console_payroll_adapter_postgres::lifecycle::wage_sources::{
    WageFigures, WageSourceRow, Withholding, record_wage_sources_in_tx,
};
use console_payroll_adapter_postgres::lifecycle::{
    LifecycleError, calculate_run_in_tx, submit_run_in_tx,
};
use console_payroll_adapter_postgres::retro::{
    CreateRetroAdjustmentInput, create_retro_adjustment_in_tx,
};
use console_payroll_domain::earned_withholding::{MonthlyWithholdingFacts, earned_withholding};
use console_platform_db::with_org_conn;
use console_platform_test_support::runtime_role_pool;
use serde_json::json;
use sqlx::PgPool;

use super::fixture::{
    PAY_DATE, seed_employee, seed_import_row, seed_line, seed_org_and_actor, seed_run,
};

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn retro_invalidates_calculated_run_and_submit_enforces_parity_guards(pool: PgPool) {
    let ctx = seed_org_and_actor(&pool, "retro-parity").await;
    let emp = seed_employee(&pool, ctx.org, "E-01", "Alice").await;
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
                    source_period: "2026-05".into(),
                    reason: "Prior meal allowance correction".into(),
                    delta_base_won: 0,
                    delta_overtime_won: 0,
                    delta_taxable_won: 0,
                    delta_nontaxable_won: 100_000,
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

    // Tamper run/line statuses back to CALCULATED/READY_FOR_REVIEW without recalculating:
    // parity guard must still refuse submission (stale timestamp + retro mismatch).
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

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn withholding_revalidates_on_taxable_retro_and_wage_ledger_separates_periods(pool: PgPool) {
    let ctx = seed_org_and_actor(&pool, "retro-withholding").await;
    let emp_annex = seed_employee(&pool, ctx.org, "E-10", "Annex Worker").await;
    let emp_static = seed_employee(&pool, ctx.org, "E-11", "Static Worker").await;
    let run_id = seed_run(&pool, ctx.org, "retro-tax", "ATTENDANCE_CLOSED").await;
    let line_annex = seed_line(&pool, &ctx, run_id, emp_annex, "Annex Worker", true, &[]).await;
    let line_static = seed_line(&pool, &ctx, run_id, emp_static, "Static Worker", true, &[]).await;

    let rt = runtime_role_pool(&pool).await;
    let org = ctx.org;
    let actor = ctx.actor;
    let annex_facts = MonthlyWithholdingFacts {
        withholding_wage_won: 3_000_000,
        family_count: 1,
        children_8_to_20: 0,
        election_percent: 100,
        secondary_workplace: false,
        local_discard_sub_ten_won: true,
    };

    with_org_conn::<_, (), PgPayrollError>(&rt, org, move |tx| {
        Box::pin(async move {
            record_wage_sources_in_tx(
                tx,
                run_id,
                actor,
                &[
                    WageSourceRow {
                        employee_id: emp_annex,
                        employee_number: Some("E-10".into()),
                        expected_revision: 0,
                        source_ref: "ANNEX-SRC".into(),
                        payroll: WageFigures {
                            monthly_gross_pay_won: 3_200_000,
                            base_pay_won: Some(3_000_000),
                            overtime_pay_won: Some(0),
                            meal_allowance_won: Some(200_000),
                            taxable_won: Some(3_000_000),
                            pension_standard_monthly_income_won: None,
                            nts_tax_row: None,
                            resident_monthly_annex: Some(annex_facts),
                            employer_insurance: None,
                        },
                        reconciliation: None,
                    },
                    WageSourceRow {
                        employee_id: emp_static,
                        employee_number: Some("E-11".into()),
                        expected_revision: 0,
                        source_ref: "STATIC-SRC".into(),
                        payroll: WageFigures {
                            monthly_gross_pay_won: 3_200_000,
                            base_pay_won: Some(3_000_000),
                            overtime_pay_won: Some(0),
                            meal_allowance_won: Some(200_000),
                            taxable_won: Some(3_000_000),
                            pension_standard_monthly_income_won: None,
                            nts_tax_row: Some(Withholding {
                                table_version: "STATIC-2026".into(),
                                monthly_income_tax_won: 74_350,
                                local_income_tax_won: 7_430,
                                certified_taxable_won: None,
                            }),
                            resident_monthly_annex: None,
                            employer_insurance: None,
                        },
                        reconciliation: None,
                    },
                ],
            )
            .await?;

            for emp in [emp_annex, emp_static] {
                create_retro_adjustment_in_tx(
                    tx,
                    *org.as_uuid(),
                    run_id,
                    actor,
                    CreateRetroAdjustmentInput {
                        employee_id: emp,
                        source_period: "2026-05".into(),
                        reason: "Base salary increase".into(),
                        delta_base_won: 500_000,
                        delta_overtime_won: 0,
                        delta_taxable_won: 500_000,
                        delta_nontaxable_won: 0,
                    },
                )
                .await?;
            }

            let calc = calculate_run_in_tx(tx, run_id).await?;
            assert_eq!(calc.calculated_lines, 1);
            assert_eq!(calc.blocked_lines, 1);

            let static_blockers: serde_json::Value =
                sqlx::query_scalar("SELECT blockers FROM payroll_draft_lines WHERE id = $1")
                    .bind(line_static)
                    .fetch_one(tx.as_mut())
                    .await?;
            assert_eq!(static_blockers, json!(["NTS_TAX_ROW_STALE_AFTER_RETRO"]));

            let ledger = load_wage_ledger_in_tx(tx, run_id).await?;
            let annex_row = ledger
                .rows
                .iter()
                .find(|r| r.line_id == line_annex)
                .unwrap();
            let expected_tax = earned_withholding(
                PAY_DATE,
                MonthlyWithholdingFacts {
                    withholding_wage_won: 3_500_000,
                    ..annex_facts
                },
            )
            .unwrap();
            assert_eq!(
                annex_row.income_tax_won,
                expected_tax.monthly_income_tax_won
            );
            assert_eq!(annex_row.base_pay_won, Some(3_000_000));
            assert_eq!(annex_row.overtime_pay_won, Some(0));
            assert_eq!(annex_row.meal_allowance_won, Some(200_000));
            assert_eq!(annex_row.retro_adjustment_won, Some(500_000));
            assert_eq!(annex_row.other_allowance_won, Some(0));
            assert_eq!(annex_row.gross_won, Some(3_700_000));

            // Post-retro certification unblocks the static tax row.
            record_wage_sources_in_tx(
                tx,
                run_id,
                actor,
                &[WageSourceRow {
                    employee_id: emp_static,
                    employee_number: Some("E-11".into()),
                    expected_revision: 1,
                    source_ref: "STATIC-SRC-POST-RETRO".into(),
                    payroll: WageFigures {
                        monthly_gross_pay_won: 3_200_000,
                        base_pay_won: Some(3_000_000),
                        overtime_pay_won: Some(0),
                        meal_allowance_won: Some(200_000),
                        taxable_won: Some(3_000_000),
                        pension_standard_monthly_income_won: None,
                        nts_tax_row: Some(Withholding {
                            table_version: "STATIC-2026".into(),
                            monthly_income_tax_won: expected_tax.monthly_income_tax_won,
                            local_income_tax_won: expected_tax.local_income_tax_won,
                            certified_taxable_won: Some(3_500_000),
                        }),
                        resident_monthly_annex: None,
                        employer_insurance: None,
                    },
                    reconciliation: None,
                }],
            )
            .await?;

            let recalc = calculate_run_in_tx(tx, run_id).await?;
            assert_eq!(recalc.calculated_lines, 2);
            assert_eq!(recalc.blocked_lines, 0);
            Ok(())
        })
    })
    .await
    .unwrap();
}
