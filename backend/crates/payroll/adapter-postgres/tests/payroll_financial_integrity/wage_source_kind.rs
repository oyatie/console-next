// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use console_payroll_adapter_postgres::PgPayrollError;
use console_payroll_adapter_postgres::exports::load_wage_ledger_in_tx;
use console_platform_db::with_org_conn;
use console_platform_test_support::runtime_role_pool;
use sqlx::PgPool;

use super::fixture::{seed_employee, seed_line, seed_org_and_actor, seed_run};

/// A calculation written by a release that did not record its wage source (the column's
/// backfill, or an older binary that leaves it to the default) names no source: the ledger
/// never prints such a row as an import.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_calculation_without_a_recorded_wage_source_names_none(pool: PgPool) {
    let ctx = seed_org_and_actor(&pool, "wage-source-unrecorded").await;
    let run_id = seed_run(&pool, ctx.org, "unrecorded-run", "APPROVED").await;
    for number in ["E-71", "E-72"] {
        let emp = seed_employee(&pool, ctx.org, number, number).await;
        let line = seed_line(&pool, &ctx, run_id, emp, number, true, &[]).await;
        sqlx::query(
            "UPDATE payroll_draft_lines SET calculation_status = 'READY_FOR_REVIEW' WHERE id = $1",
        )
        .bind(line)
        .execute(&pool)
        .await
        .unwrap();
        // rls-arming: ok owner writes calculations as an older release would.
        sqlx::query(
            "INSERT INTO payroll_line_calculations \
             (org_id, run_id, line_id, version, gross_won, deductions, total_deductions_won, net_won, tax_table_version) \
             VALUES ($1, $2, $3, 1, 3000000, '[]', 0, 3000000, 'NTS-2026')",
        )
        .bind(ctx.org.as_uuid())
        .bind(run_id)
        .bind(line)
        .execute(&pool)
        .await
        .unwrap();
    }
    let rt = runtime_role_pool(&pool).await;
    let report = with_org_conn::<_, _, PgPayrollError>(&rt, ctx.org, move |tx| {
        Box::pin(async move { Ok(load_wage_ledger_in_tx(tx, run_id).await?) })
    })
    .await
    .unwrap();
    assert_eq!(report.rows.len(), 2);
    for row in &report.rows {
        assert_eq!(row.gross_won, Some(3_000_000));
        assert_eq!(row.wage_source_kind, None, "{:?}", row.calculation_basis);
        assert!(!row.calculation_basis.contains("source="));
    }
}
