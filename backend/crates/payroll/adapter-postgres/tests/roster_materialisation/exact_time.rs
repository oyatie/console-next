// SPDX-License-Identifier: LicenseRef-Proprietary
//! Hours and days on a roster line keep what the cell says: minutes and
//! six-decimal days, never a two-decimal rounding. A cell that is not an exact
//! time is reported on the line, never dropped from the sum.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::seed::{
    PERIOD_END, PERIOD_START, materialise, seed_employee, seed_import, seed_org_and_run,
};
use console_payroll_adapter_postgres::lifecycle::calculate_run_in_tx;
use sqlx::PgPool;
use uuid::Uuid;

// The raw-header path reads the workbook's own Korean headers: work days, regular, overtime,
// night and holiday hours, and leave remaining.
#[rustfmt::skip]
const HEADERS: [&str; 6] = ["\u{ADFC}\u{BB34}\u{C77C}\u{C218}", "\u{ADFC}\u{BB34}\u{C2DC}\u{AC04}", "\u{C5F0}\u{C7A5}\u{C2DC}\u{AC04}", "\u{C2EC}\u{C57C}\u{C2DC}\u{AC04}", "\u{D2B9}\u{ADFC}\u{C2DC}\u{AC04}", "\u{C794}\u{C5EC}\u{C5F0}\u{CC28}"];
const WORK_DAYS: &str = HEADERS[0];
const REGULAR: &str = HEADERS[1];
const OVERTIME: &str = HEADERS[2];
const NIGHT: &str = HEADERS[3];
const HOLIDAY: &str = HEADERS[4];
const LEAVE_REMAINING: &str = HEADERS[5];

type Exact = (
    Option<String>,
    Option<i64>,
    Option<i64>,
    Option<i64>,
    Option<i64>,
    Option<String>,
    serde_json::Value,
);

async fn line(pool: &PgPool, run: uuid::Uuid) -> Exact {
    sqlx::query_as(
        "SELECT work_days_exact::text, regular_minutes, overtime_minutes, night_minutes, \
         holiday_minutes, leave_remaining_exact::text, blockers \
         FROM payroll_draft_lines WHERE run_id = $1",
    )
    .bind(run)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn cells_keep_exact_minutes_and_days(pool: PgPool) {
    let f = seed_org_and_run(&pool).await;
    seed_employee(&pool, f.org, "emp-1", "Kim Synthetic").await;
    let row = serde_json::json!({
        WORK_DAYS: "8.", REGULAR: "8:30", OVERTIME: ".5", NIGHT: "1,234.5",
        HOLIDAY: "0.25", LEAVE_REMAINING: "0.125",
    });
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
    let (days, regular, overtime, night, holiday, remaining, blockers) = line(&pool, f.run).await;
    assert_eq!(days.as_deref(), Some("8.000000"));
    assert_eq!(
        (regular, overtime, night, holiday),
        (Some(510), Some(30), Some(74_070), Some(15))
    );
    assert_eq!(remaining.as_deref(), Some("0.125000"));
    assert!(
        !blockers.to_string().contains("SOURCE_TIME_UNREADABLE"),
        "{blockers}"
    );
}

/// A negative hour count and one that is not a whole minute (8.333 h is
/// 499.98 minutes) are unreadable: the line says so and the sum is unknown.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_unreadable_time_cell_is_reported_on_the_line(pool: PgPool) {
    let f = seed_org_and_run(&pool).await;
    seed_employee(&pool, f.org, "emp-1", "Kim Synthetic").await;
    for row in [
        serde_json::json!({ REGULAR: "8", OVERTIME: "-2" }),
        serde_json::json!({ REGULAR: "8.333", OVERTIME: "1" }),
    ] {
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
    }
    assert_eq!(materialise(&pool, &f).await, 1);
    let (_, regular, overtime, _, _, _, blockers) = line(&pool, f.run).await;
    assert_eq!((regular, overtime), (None, None));
    assert!(
        blockers.to_string().contains("SOURCE_TIME_UNREADABLE"),
        "{blockers}"
    );
    // Calculation keeps the line out until the source is fixed.
    sqlx::query("UPDATE payroll_draft_runs SET status = 'ATTENDANCE_CLOSED' WHERE id = $1")
        .bind(f.run)
        .execute(&pool)
        .await
        .unwrap();
    let mut tx = pool.begin().await.unwrap();
    let outcome = calculate_run_in_tx(&mut tx, f.run).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!((outcome.calculated_lines, outcome.blocked_lines), (0, 1));
    let (.., blockers) = line(&pool, f.run).await;
    assert!(
        blockers.to_string().contains("SOURCE_TIME_UNREADABLE"),
        "{blockers}"
    );
    // Past close the roster is not read again: the person's verified pay, recorded for the
    // run, is the correction, and it takes the unreadable import's place.
    let verifier = Uuid::new_v4();
    sqlx::query("INSERT INTO users (id, display_name, roles, org_id) VALUES ($1, 'Payroll', ARRAY['ADMIN'], $2)")
        .bind(verifier)
        .bind(f.org)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO payroll_wage_sources (org_id, run_id, employee_id, revision, source_ref, figures, verified_by) \
         SELECT org_id, run_id, employee_id, 1, 'Verified pay statement', '{\"monthly_gross_pay_won\": 3000000}', $2 \
         FROM payroll_draft_lines WHERE run_id = $1",
    )
    .bind(f.run)
    .bind(verifier)
    .execute(&pool)
    .await
    .unwrap();
    let mut tx = pool.begin().await.unwrap();
    calculate_run_in_tx(&mut tx, f.run).await.unwrap();
    tx.commit().await.unwrap();
    let (.., blockers) = line(&pool, f.run).await;
    assert!(
        !blockers.to_string().contains("SOURCE_TIME_UNREADABLE"),
        "{blockers}"
    );
}

/// A row whose cells are blank says nothing, so it is not source material.
///
/// The columns are PRESENT — this is the near-miss for a key-presence test.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_row_of_blank_cells_is_not_source_material(pool: PgPool) {
    let f = seed_org_and_run(&pool).await;
    seed_employee(&pool, f.org, "emp-1", "Hong Synthetic").await;
    seed_import(
        &pool,
        f.org,
        "APPLIED",
        "CANDIDATE",
        (PERIOD_START, PERIOD_END),
        "emp-1",
        serde_json::json!({ "출근": "", "근무시간": "  ", "기본급": "" }),
    )
    .await;
    assert_eq!(
        materialise(&pool, &f).await,
        0,
        "present-but-blank columns are not evidence"
    );
}
