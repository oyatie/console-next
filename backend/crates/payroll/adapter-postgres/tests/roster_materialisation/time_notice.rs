// SPDX-License-Identifier: LicenseRef-Proprietary
//! No pay is worked out from a roster line's hour and day cells, so an odd one never holds the
//! person's pay: a negative leave balance is a value, and an unreadable hour cell is a notice.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::exact_time::{LEAVE_REMAINING, OVERTIME, REGULAR};
use super::seed::{
    PERIOD_END, PERIOD_START, materialise, seed_employee, seed_import, seed_org_and_run,
};
use console_payroll_adapter_postgres::get_run_in_tx;
use console_payroll_adapter_postgres::lifecycle::calculate_run_in_tx;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

/// Leave taken in advance leaves -1.5 days; Excel wrote 8.5 hours as 8.499999999999998, which
/// makes no whole minute. The balance is kept, the hour cell is left empty and noted, never
/// rounded, and the person's verified pay calculates with the notice still on the line.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_negative_leave_balance_and_an_unreadable_hour_cell_leave_pay_calculating(pool: PgPool) {
    let f = seed_org_and_run(&pool).await;
    seed_employee(&pool, f.org, "emp-1", "Kim Synthetic").await;
    let row = json!({ LEAVE_REMAINING: "-1.5", REGULAR: "8.499999999999998" });
    seed_import(
        &pool,
        f.org,
        "APPLIED",
        "CANDIDATE",
        (PERIOD_START, PERIOD_END),
        "emp-1",
        row,
    )
    .await;
    assert_eq!(materialise(&pool, &f).await, 1);
    let (remaining, regular): (Option<String>, Option<i64>) = sqlx::query_as(
        "SELECT leave_remaining_exact::text, regular_minutes FROM payroll_draft_lines WHERE run_id = $1",
    )
    .bind(f.run)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((remaining.as_deref(), regular), (Some("-1.500000"), None));

    let verifier = Uuid::new_v4();
    sqlx::query("INSERT INTO users (id, display_name, roles, org_id) VALUES ($1, 'Payroll', ARRAY['ADMIN'], $2)")
        .bind(verifier)
        .bind(f.org)
        .execute(&pool)
        .await
        .unwrap();
    let figures = json!({
        "monthly_gross_pay_won": 3_000_000,
        "nts_tax_row": { "table_version": "2026-06", "monthly_income_tax_won": 74_350, "local_income_tax_won": 7_430 }
    });
    sqlx::query(
        "INSERT INTO payroll_wage_sources (org_id, run_id, employee_id, revision, source_ref, figures, verified_by) \
         SELECT org_id, run_id, employee_id, 1, 'Verified pay statement', $2, $3 FROM payroll_draft_lines WHERE run_id = $1",
    )
    .bind(f.run)
    .bind(&figures)
    .bind(verifier)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("UPDATE payroll_draft_lines SET nts_tax_row_status = 'VERIFIED_SOURCE_ROW' WHERE run_id = $1")
        .bind(f.run)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE payroll_draft_runs SET status = 'ATTENDANCE_CLOSED' WHERE id = $1")
        .bind(f.run)
        .execute(&pool)
        .await
        .unwrap();
    let mut tx = pool.begin().await.unwrap();
    let outcome = calculate_run_in_tx(&mut tx, f.run).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!((outcome.calculated_lines, outcome.blocked_lines), (1, 0));
    let (status, blockers, notices): (String, serde_json::Value, serde_json::Value) =
        sqlx::query_as(
            "SELECT calculation_status, blockers, notices FROM payroll_draft_lines WHERE run_id = $1",
        )
        .bind(f.run)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        (status.as_str(), blockers, notices),
        (
            "READY_FOR_REVIEW",
            json!([]),
            json!(["SOURCE_TIME_UNREADABLE:regular_hours"])
        )
    );
}

/// The previous release re-materialises by writing the two-decimal columns only: the exact
/// column it did not write is cleared, so readers take the fresh value, not the stale minutes.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_write_of_the_old_column_alone_clears_the_stale_exact_one(pool: PgPool) {
    let f = seed_org_and_run(&pool).await;
    seed_employee(&pool, f.org, "emp-1", "Kim Synthetic").await;
    let row = json!({ REGULAR: "8:30", LEAVE_REMAINING: "0.125" });
    seed_import(
        &pool,
        f.org,
        "APPLIED",
        "CANDIDATE",
        (PERIOD_START, PERIOD_END),
        "emp-1",
        row,
    )
    .await;
    assert_eq!(materialise(&pool, &f).await, 1);
    let read = || async {
        sqlx::query_as::<_, (Option<i64>, Option<String>, String)>(
            "SELECT regular_minutes, leave_remaining_exact::text, \
             COALESCE(regular_minutes::numeric / 60, regular_hours)::text FROM payroll_draft_lines WHERE run_id = $1",
        )
        .bind(f.run)
        .fetch_one(&pool)
        .await
        .unwrap()
    };
    let (minutes, leave, _) = read().await;
    assert_eq!((minutes, leave.as_deref()), (Some(510), Some("0.125000")));
    sqlx::query("UPDATE payroll_draft_lines SET regular_hours = 9.00 WHERE run_id = $1")
        .bind(f.run)
        .execute(&pool)
        .await
        .unwrap();
    let (minutes, leave, shown) = read().await;
    assert_eq!(
        (minutes, leave.as_deref(), shown.as_str()),
        (None, Some("0.125000"), "9.00")
    );
    // A write of both keeps the exact value it wrote.
    sqlx::query("UPDATE payroll_draft_lines SET regular_hours = 7.50, regular_minutes = 450 WHERE run_id = $1")
        .bind(f.run)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(read().await.0, Some(450));
}

/// The run detail states hours as whole minutes: 1:20 of overtime is 80 minutes, not 1.33 hours.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_run_detail_states_hours_in_minutes(pool: PgPool) {
    let f = seed_org_and_run(&pool).await;
    seed_employee(&pool, f.org, "emp-1", "Kim Synthetic").await;
    let row = json!({ REGULAR: "8:30", OVERTIME: "1:20" });
    seed_import(
        &pool,
        f.org,
        "APPLIED",
        "CANDIDATE",
        (PERIOD_START, PERIOD_END),
        "emp-1",
        row,
    )
    .await;
    assert_eq!(materialise(&pool, &f).await, 1);
    let mut tx = pool.begin().await.unwrap();
    let detail = get_run_in_tx(&mut tx, f.run, None, None)
        .await
        .unwrap()
        .unwrap();
    let line = &detail.lines[0];
    assert_eq!(
        (line.regular_minutes, line.overtime_minutes),
        (Some(510), Some(80))
    );
}
