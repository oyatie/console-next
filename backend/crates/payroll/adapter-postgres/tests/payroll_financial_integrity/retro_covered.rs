// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

fn covering(
    employee_id: uuid::Uuid,
    months: (&str, Option<&str>),
    won: i64,
) -> CreateRetroAdjustmentInput {
    CreateRetroAdjustmentInput {
        employee_id,
        adjustment_kind: RetroAdjustmentKind::Retro,
        source_period: months.0.into(),
        source_period_end: months.1.map(Into::into),
        reason: "Base salary increase".into(),
        delta_base_won: won,
        delta_overtime_won: 0,
        delta_other_taxable_won: 0,
        delta_nontaxable_won: 0,
        source_run_id: None,
        withdraws_adjustment_id: None,
    }
}

fn refused(outcome: Result<impl std::fmt::Debug, LifecycleError>) -> Option<&'static str> {
    match outcome {
        Err(LifecycleError::Refused(err)) => err.code,
        other => panic!("{other:?}"),
    }
}

/// On the June 2026 run (base 3,000,000 a month), a retro row states the months it covers:
/// - a row without its last month is refused, and so is a range reaching into another year;
/// - six months of a raise recorded as one row (2026-01 to 2026-06, 1,800,000) is looked up
///   as six months, not as one month's wage: the line waits for a certified tax row;
/// - a one-month row larger than a month's base cannot be one month's difference: same.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_retro_row_states_its_months_and_is_withheld_by_them(pool: PgPool) {
    let ctx = seed_org_and_actor(&pool, "retro-covered").await;
    let lump = seed_employee(&pool, ctx.org, "E-30", "Six Months").await;
    let large = seed_employee(&pool, ctx.org, "E-31", "Over A Month").await;
    let run_id = seed_run(&pool, ctx.org, "retro-covered", "ATTENDANCE_CLOSED").await;
    let lump_line = seed_line(&pool, &ctx, run_id, lump, "Six Months", true, &[]).await;
    let large_line = seed_line(&pool, &ctx, run_id, large, "Over A Month", true, &[]).await;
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
                wage_row(lump, "E-30", 0, "LUMP", None, Some(facts)),
                wage_row(large, "E-31", 0, "LARGE", None, Some(facts)),
            ];
            record_wage_sources_in_tx(tx, run_id, actor, &rows).await?;
            let org = *org.as_uuid();
            for (months, code) in [
                (("2026-05", None), "retro_covered_months_required"),
                (
                    ("2026-11", Some("2027-01")),
                    "retro_source_period_other_year",
                ),
                (("2026-05", Some("2026-04")), "retro_covered_months_order"),
            ] {
                let outcome = create_retro_adjustment_in_tx(
                    tx,
                    org,
                    run_id,
                    actor,
                    covering(lump, months, 300_000),
                )
                .await;
                assert_eq!(refused(outcome), Some(code), "{months:?}");
            }
            create_retro_adjustment_in_tx(
                tx,
                org,
                run_id,
                actor,
                covering(lump, ("2026-01", Some("2026-06")), 1_800_000),
            )
            .await?;
            create_retro_adjustment_in_tx(
                tx,
                org,
                run_id,
                actor,
                covering(large, ("2026-05", Some("2026-05")), 3_500_000),
            )
            .await?;
            let opts = CalculateRunOptions {
                use_taxable_basis: true,
                use_contract_fallback: false,
            };
            let outcome = calculate_run_with_options_in_tx(tx, run_id, opts).await?;
            assert_eq!((outcome.calculated_lines, outcome.blocked_lines), (0, 2));
            for line in [lump_line, large_line] {
                let blockers: serde_json::Value =
                    sqlx::query_scalar("SELECT blockers FROM payroll_draft_lines WHERE id = $1")
                        .bind(line)
                        .fetch_one(tx.as_mut())
                        .await?;
                assert_eq!(
                    blockers,
                    json!(["NTS_WITHHOLDING_RETRO_SPANS_MONTHS"]),
                    "{line}"
                );
            }
            Ok(())
        })
    })
    .await
    .unwrap();
}
