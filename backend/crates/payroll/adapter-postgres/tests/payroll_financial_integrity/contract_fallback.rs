// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use console_payroll_adapter_postgres::PgPayrollError;
use console_payroll_adapter_postgres::lifecycle::{
    CalculateRunOptions, calculate_run_with_options_in_tx,
};
use console_platform_db::with_org_conn;
use console_platform_test_support::runtime_role_pool;
use serde_json::json;
use sqlx::PgPool;
use time::macros::date;

use super::fixture::{
    seed_contract, seed_employee, seed_import_row, seed_line, seed_org_and_actor, seed_run,
};

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn contract_fallback_enforces_import_base_precedence_and_proration_guards(pool: PgPool) {
    let ctx = seed_org_and_actor(&pool, "contract-precedence").await;
    let emp_import_base = seed_employee(&pool, ctx.org, "E-30", "Import Base").await;
    let emp_partial = seed_employee(&pool, ctx.org, "E-31", "Partial Contract").await;
    let emp_overlap = seed_employee(&pool, ctx.org, "E-32", "Overlap Contracts").await;
    let run_id = seed_run(&pool, ctx.org, "contract-run", "ATTENDANCE_CLOSED").await;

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
            // Default-off contract fallback blocks lines missing monthly_gross_pay_won.
            let off_outcome =
                calculate_run_with_options_in_tx(tx, run_id, CalculateRunOptions::default())
                    .await?;
            assert_eq!(off_outcome.calculated_lines, 0);
            assert_eq!(off_outcome.blocked_lines, 3);

            // With payroll-contract-fallback enabled, import-base precedes contract and
            // partial/overlapping contracts fail closed with CONTRACT_TERMS_REQUIRES_PRORATION.
            let on_outcome = calculate_run_with_options_in_tx(
                tx,
                run_id,
                CalculateRunOptions {
                    use_taxable_basis: false,
                    use_contract_fallback: true,
                },
            )
            .await?;
            assert_eq!(on_outcome.calculated_lines, 1);
            assert_eq!(on_outcome.blocked_lines, 2);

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

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn tenant_erase_removes_payroll_retro_and_approval_step_rows(pool: PgPool) {
    let ctx = seed_org_and_actor(&pool, "payroll-erase").await;
    let emp = seed_employee(&pool, ctx.org, "E-99", "Erase Worker").await;
    let run_id = seed_run(&pool, ctx.org, "erase-run", "SUBMITTED").await;

    sqlx::query(
        "INSERT INTO payroll_retro_adjustments \
         (org_id, run_id, employee_id, adjustment_kind, source_period, reason, \
          delta_base_won, delta_overtime_won, delta_other_taxable_won, delta_nontaxable_won, created_by) \
         VALUES ($1, $2, $3, 'RETRO', '2026-05', 'Erase proof', 10000, 0, 0, 0, $4)",
    )
    .bind(ctx.org.as_uuid())
    .bind(run_id)
    .bind(emp)
    .bind(ctx.actor)
    .execute(&pool)
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO payroll_run_approval_steps \
         (org_id, run_id, round, step_order, step_kind, role_key) \
         VALUES ($1, $2, 1, 1, 'APPROVE', 'payroll_run_manage')",
    )
    .bind(ctx.org.as_uuid())
    .bind(run_id)
    .execute(&pool)
    .await
    .unwrap();

    sqlx::query("UPDATE organizations SET status = 'ARCHIVED' WHERE id = $1")
        .bind(ctx.org.as_uuid())
        .execute(&pool)
        .await
        .unwrap();

    let outcome: String = sqlx::query_scalar("SELECT platform_force_remove_organization($1)")
        .bind(ctx.org.as_uuid())
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(outcome, "removed");
}

/// Covers the whole of June 2026: an assignment from before the period with no end.
async fn employed_all_june(pool: &PgPool, ctx: &super::fixture::SeedContext, employee: uuid::Uuid) {
    // rls-arming: ok owner seeds the employment the fallback reads.
    sqlx::query(
        "INSERT INTO employment_assignments (org_id, employee_id, valid_from, valid_to, cause, command_id) \
         VALUES ($1, $2, '2025-01-01', NULL, 'MIGRATION_UNMAPPED', gen_random_uuid())",
    )
    .bind(ctx.org.as_uuid())
    .bind(employee)
    .execute(pool)
    .await
    .unwrap();
}

/// A contract pays its full month's base only when the person was employed, and not on a
/// leave of absence, for the whole period. A mid-month leaver or someone on leave is left
/// out and reported instead. An annual salary is converted exactly (40,000,000 / 12 =
/// 3,333,333.33…, floored once to 3,333,333) instead of being refused.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn contract_base_needs_the_whole_period_employed_and_converts_annual_pay(pool: PgPool) {
    let ctx = seed_org_and_actor(&pool, "contract-employment").await;
    let run_id = seed_run(
        &pool,
        ctx.org,
        "contract-employment-run",
        "ATTENDANCE_CLOSED",
    )
    .await;
    let tax = json!({ "table_version": "2026-06", "monthly_income_tax_won": 74_350, "local_income_tax_won": 7_430 });
    let mut lines = Vec::new();
    for (number, unit, wage) in [
        ("E-40", "MONTHLY", 3_000_000),
        ("E-41", "MONTHLY", 3_000_000),
        ("E-42", "MONTHLY", 3_000_000),
        ("E-43", "ANNUAL", 40_000_000),
    ] {
        let emp = seed_employee(&pool, ctx.org, number, number).await;
        seed_contract(
            &pool,
            &ctx,
            emp,
            "OPEN_ENDED",
            date!(2026 - 01 - 01),
            None,
            wage,
            unit,
        )
        .await;
        let row = seed_import_row(
            &pool,
            &ctx,
            json!({ "payroll": { "meal_allowance_won": 200_000, "nts_tax_row": tax } }),
        )
        .await;
        lines.push((
            emp,
            seed_line(&pool, &ctx, run_id, emp, number, false, &[row]).await,
        ));
    }
    let [
        (full, full_line),
        (leaver, leaver_line),
        (on_leave, leave_line),
        (annual, annual_line),
    ] = lines[..]
    else {
        unreachable!()
    };
    for emp in [full, on_leave, annual] {
        employed_all_june(&pool, &ctx, emp).await;
    }
    // The last day was 2026-06-10: the exit closed the assignment the day after.
    sqlx::query(
        "INSERT INTO employment_assignments (org_id, employee_id, valid_from, valid_to, cause, command_id) \
         VALUES ($1, $2, '2025-01-01', '2026-06-11', 'MIGRATION_UNMAPPED', gen_random_uuid())",
    )
    .bind(ctx.org.as_uuid())
    .bind(leaver)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO employee_exit_cases (org_id, employee_id, effective_exit_date, site_manager_note, reported_by, status) \
         VALUES ($1, $2, '2026-06-10', 'exit', $3, 'HQ_CONFIRMED')",
    )
    .bind(ctx.org.as_uuid())
    .bind(leaver)
    .bind(ctx.actor)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO employee_lifecycle_events (org_id, employee_id, event_type, from_status, to_status, \
         effective_date, leave_type, comment, created_by, state) \
         VALUES ($1, $2, 'LEAVE_OF_ABSENCE', 'ACTIVE', 'ON_LEAVE', '2026-06-15', 'PERSONAL', 'leave', $3, 'APPLIED')",
    )
    .bind(ctx.org.as_uuid())
    .bind(on_leave)
    .bind(ctx.actor)
    .execute(&pool)
    .await
    .unwrap();

    let rt = runtime_role_pool(&pool).await;
    with_org_conn::<_, (), PgPayrollError>(&rt, ctx.org, move |tx| {
        Box::pin(async move {
            let options = CalculateRunOptions {
                use_taxable_basis: false,
                use_contract_fallback: true,
            };
            calculate_run_with_options_in_tx(tx, run_id, options).await?;
            for (line, base) in [
                (full_line, Some(3_000_000_i64)),
                (annual_line, Some(3_333_333)),
            ] {
                let stored: Option<i64> = sqlx::query_scalar(
                    "SELECT plc.base_pay_won FROM payroll_current_line_calculations c \
                     JOIN payroll_line_calculations plc ON plc.id = c.id WHERE c.line_id = $1",
                )
                .bind(line)
                .fetch_optional(tx.as_mut())
                .await?
                .flatten();
                assert_eq!(stored, base, "{line}");
            }
            for line in [leaver_line, leave_line] {
                let blockers: serde_json::Value =
                    sqlx::query_scalar("SELECT blockers FROM payroll_draft_lines WHERE id = $1")
                        .bind(line)
                        .fetch_one(tx.as_mut())
                        .await?;
                assert_eq!(
                    blockers,
                    json!(["CONTRACT_TERMS_REQUIRES_PRORATION"]),
                    "{line}"
                );
            }
            Ok(())
        })
    })
    .await
    .unwrap();
}
