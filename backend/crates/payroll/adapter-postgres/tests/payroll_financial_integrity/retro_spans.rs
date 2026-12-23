// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

fn retro(employee_id: uuid::Uuid, source_period: &str, won: i64) -> CreateRetroAdjustmentInput {
    CreateRetroAdjustmentInput {
        employee_id,
        adjustment_kind: RetroAdjustmentKind::Retro,
        source_period: source_period.into(),
        source_period_end: Some(source_period.into()),
        reason: "Base salary increase".into(),
        delta_base_won: won,
        delta_overtime_won: 0,
        delta_other_taxable_won: 0,
        delta_nontaxable_won: 0,
        source_run_id: None,
        withdraws_adjustment_id: None,
    }
}

/// On the June 2026 run (taxable 3,000,000 a month):
/// - retro pay for one month is withheld on that month's wage plus the retro, and its
///   premiums stay rated on this month's 3,000,000, not on the 3,500,000 paid;
/// - retro pay for two months is not one month's wage, so the simplified table is not
///   looked up on their sum: the line is left out until a tax row certified for it is given;
/// - retro pay for a month of another year is refused: it belongs to that year's wages.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn retro_pay_stays_out_of_premiums_and_spans_no_months_or_years_unchecked(pool: PgPool) {
    let ctx = seed_org_and_actor(&pool, "retro-spans").await;
    let one = seed_employee(&pool, ctx.org, "E-20", "One Month").await;
    let two = seed_employee(&pool, ctx.org, "E-21", "Two Months").await;
    let run_id = seed_run(&pool, ctx.org, "retro-spans", "ATTENDANCE_CLOSED").await;
    let line_one = seed_line(&pool, &ctx, run_id, one, "One Month", true, &[]).await;
    let line_two = seed_line(&pool, &ctx, run_id, two, "Two Months", true, &[]).await;
    let rt = runtime_role_pool(&pool).await;
    let (org, actor) = (ctx.org, ctx.actor);
    let facts = MonthlyWithholdingFacts {
        withholding_wage_won: 3_000_000,
        family_count: 1,
        children_8_to_20: 0,
        election_percent: 100,
        secondary_workplace: false,
        local_discard_sub_ten_won: true,
    };
    with_org_conn::<_, (), PgPayrollError>(&rt, org, move |tx| {
        Box::pin(async move {
            let rows = [
                wage_row(one, "E-20", 0, "ONE", None, Some(facts)),
                wage_row(two, "E-21", 0, "TWO", None, Some(facts)),
            ];
            record_wage_sources_in_tx(tx, run_id, actor, &rows).await?;
            let refused =
                create_retro_adjustment_in_tx(tx, *org.as_uuid(), run_id, actor, retro(one, "2025-12", 500_000))
                    .await;
            let code = match refused {
                Err(LifecycleError::Refused(err)) => err.code,
                other => panic!("{other:?}"),
            };
            assert_eq!(code, Some("retro_source_period_other_year"));
            create_retro_adjustment_in_tx(tx, *org.as_uuid(), run_id, actor, retro(one, "2026-05", 500_000)).await?;
            for month in ["2026-04", "2026-05"] {
                create_retro_adjustment_in_tx(tx, *org.as_uuid(), run_id, actor, retro(two, month, 300_000)).await?;
            }
            let opts = CalculateRunOptions { use_taxable_basis: true, use_contract_fallback: false };
            calculate_run_with_options_in_tx(tx, run_id, opts).await?;

            let (basis, gross): (Option<i64>, i64) = sqlx::query_as(
                "SELECT plc.insurance_basis_won, plc.gross_won FROM payroll_current_line_calculations c \
                 JOIN payroll_line_calculations plc ON plc.id = c.id WHERE c.line_id = $1",
            )
            .bind(line_one)
            .fetch_one(tx.as_mut())
            .await?;
            assert_eq!((basis, gross), (Some(3_000_000), 3_700_000));
            let blockers: serde_json::Value =
                sqlx::query_scalar("SELECT blockers FROM payroll_draft_lines WHERE id = $1")
                    .bind(line_two)
                    .fetch_one(tx.as_mut())
                    .await?;
            assert_eq!(blockers, json!(["NTS_WITHHOLDING_RETRO_SPANS_MONTHS"]));

            // A tax row certified for the folded taxable pay settles it.
            let certified = Withholding {
                table_version: "CERTIFIED-2026".into(),
                monthly_income_tax_won: 150_000,
                local_income_tax_won: 15_000,
                certified_taxable_won: Some(3_600_000),
            };
            record_wage_sources_in_tx(tx, run_id, actor, &[wage_row(two, "E-21", 1, "TWO-CERT", Some(certified), None)])
                .await?;
            let recalc = calculate_run_with_options_in_tx(tx, run_id, opts).await?;
            assert_eq!((recalc.calculated_lines, recalc.blocked_lines), (2, 0));
            Ok(())
        })
    })
    .await
    .unwrap();
}
