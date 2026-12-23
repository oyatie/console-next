// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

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
                    wage_row(emp_annex, "E-10", 0, "ANNEX-SRC", None, Some(annex_facts)),
                    wage_row(
                        emp_static,
                        "E-11",
                        0,
                        "STATIC-SRC",
                        Some(Withholding {
                            table_version: "STATIC-2026".into(),
                            monthly_income_tax_won: 74_350,
                            local_income_tax_won: 7_430,
                            certified_taxable_won: None,
                        }),
                        None,
                    ),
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
                        adjustment_kind: RetroAdjustmentKind::Retro,
                        source_period: "2026-05".into(),
                        source_period_end: Some("2026-05".into()),
                        reason: "Base salary increase".into(),
                        delta_base_won: 500_000,
                        delta_overtime_won: 0,
                        delta_other_taxable_won: 0,
                        delta_nontaxable_won: 0,
                        source_run_id: None,
                        withdraws_adjustment_id: None,
                    },
                )
                .await?;
            }

            let opts = CalculateRunOptions {
                use_taxable_basis: true,
                use_contract_fallback: false,
            };
            let calc = calculate_run_with_options_in_tx(tx, run_id, opts).await?;
            assert_eq!(calc.calculated_lines, 1);
            assert_eq!(calc.blocked_lines, 1);

            let static_blockers: serde_json::Value =
                sqlx::query_scalar("SELECT blockers FROM payroll_draft_lines WHERE id = $1")
                    .bind(line_static)
                    .fetch_one(tx.as_mut())
                    .await?;
            assert_eq!(static_blockers, json!(["NTS_TAX_ROW_STALE_AFTER_RETRO"]));

            // Wage ledger refuses non-approved runs.
            let unapproved_err = load_wage_ledger_in_tx(tx, run_id).await.unwrap_err();
            assert!(matches!(unapproved_err, LifecycleError::InvalidState(_)));

            let expected_tax = earned_withholding(
                PAY_DATE,
                MonthlyWithholdingFacts {
                    withholding_wage_won: 3_500_000,
                    ..annex_facts
                },
            )
            .unwrap();

            // Post-retro certification unblocks the static tax row.
            record_wage_sources_in_tx(
                tx,
                run_id,
                actor,
                &[wage_row(
                    emp_static,
                    "E-11",
                    1,
                    "STATIC-SRC-POST-RETRO",
                    Some(Withholding {
                        table_version: "STATIC-2026".into(),
                        monthly_income_tax_won: expected_tax.monthly_income_tax_won,
                        local_income_tax_won: expected_tax.local_income_tax_won,
                        certified_taxable_won: Some(3_500_000),
                    }),
                    None,
                )],
            )
            .await?;

            let recalc = calculate_run_with_options_in_tx(tx, run_id, opts).await?;
            assert_eq!(recalc.calculated_lines, 2);
            assert_eq!(recalc.blocked_lines, 0);
            Ok(())
        })
    })
    .await
    .unwrap();

    // Move to APPROVED and verify wage ledger separates periods cleanly.
    sqlx::query("UPDATE payroll_draft_runs SET status = 'APPROVED' WHERE id = $1")
        .bind(run_id)
        .execute(&pool)
        .await
        .unwrap();

    with_org_conn::<_, (), PgPayrollError>(&rt, org, move |tx| {
        Box::pin(async move {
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
                annex_row.deductions.income_tax_won,
                expected_tax.monthly_income_tax_won
            );
            assert_eq!(annex_row.base_pay_won, Some(3_000_000));
            assert_eq!(annex_row.retro_adjustment_won, Some(500_000));
            assert_eq!(annex_row.other_allowance_won, Some(0));
            assert_eq!(annex_row.gross_won, Some(3_700_000));
            Ok(())
        })
    })
    .await
    .unwrap();
}
