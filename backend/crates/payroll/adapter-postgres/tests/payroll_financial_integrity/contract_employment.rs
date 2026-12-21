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
        ("E-44", "MONTHLY", 3_000_000),
        ("E-45", "MONTHLY", 3_000_000),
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
        (rehired, rehired_line),
        (reported, reported_line),
    ] = lines[..]
    else {
        unreachable!()
    };
    for emp in [full, on_leave, annual, rehired, reported] {
        employed_all_june(&pool, &ctx, emp).await;
    }
    // A rehire's exit from an earlier employment says nothing about June, nor does a leave of
    // that employment that the exit ended with no return recorded. A leave ends at a confirmed
    // exit only: one merely reported in May leaves the May leave in effect, so June is not paid.
    for (emp, leave, exit, status) in [
        (rehired, "2024-01-15", "2024-03-31", "HQ_CONFIRMED"),
        (reported, "2026-05-01", "2026-05-20", "REPORTED"),
    ] {
        sqlx::query(
            "INSERT INTO employee_lifecycle_events (org_id, employee_id, event_type, from_status, to_status, \
             effective_date, leave_type, comment, created_by, state) \
             VALUES ($1, $2, 'LEAVE_OF_ABSENCE', 'ACTIVE', 'ON_LEAVE', $4, 'PERSONAL', 'leave', $3, 'APPLIED')",
        )
        .bind(ctx.org.as_uuid())
        .bind(emp)
        .bind(ctx.actor)
        .bind(leave)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO employee_exit_cases (org_id, employee_id, effective_exit_date, site_manager_note, reported_by, status) \
             VALUES ($1, $2, $4::date, 'earlier exit', $3, $5)",
        )
        .bind(ctx.org.as_uuid())
        .bind(emp)
        .bind(ctx.actor)
        .bind(exit)
        .bind(status)
        .execute(&pool)
        .await
        .unwrap();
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
                (rehired_line, Some(3_000_000)),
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
            for line in [leaver_line, leave_line, reported_line] {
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
