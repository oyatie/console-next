// SPDX-License-Identifier: LicenseRef-Proprietary
//! A run with two years of paid months behind it, against one without.

use super::company::{DAYS_CLOSED, MONTHS_BEHIND, company, sql, two_years_behind};
use super::{Before, FEW, assert_in_step, pay};
use sqlx::PgPool;

/// Without any statistics, as after a first import.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_run_costs_no_more_for_the_years_behind_it(pool: PgPool) {
    costs_no_more_for_the_years_behind(pool, "SELECT 1", 60).await;
}

/// The statistics were taken before those years came, as in the minutes after an import of them. A person is then looked
/// up for each month, and in a table as short as this one by reading all of it.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_run_costs_no_more_for_years_the_statistics_do_not_know(pool: PgPool) {
    costs_no_more_for_the_years_behind(pool, "ANALYZE", 400).await;
}

/// Two employers of as many people, the second with two years behind it that come after `known`. A step of the first
/// run may read everyone's closed days about a dozen times over, one of the second `each` rows for a person's earlier
/// month: neither may read them anew for each other person or month.
async fn costs_no_more_for_the_years_behind(pool: PgPool, known: &str, each: usize) {
    let (h, tokens, [new, old]) = company(pool, [FEW, FEW]).await;
    let first = pay(&h, &tokens, new, Before::Nothing).await;
    let days = (2 * FEW * DAYS_CLOSED) as f64;
    let much: Vec<_> = first.iter().filter(|step| step.2 > 16.0 * days).collect();
    assert!(much.is_empty(), "{days} days closed, {much:?}");
    sql(&h, known.into()).await;
    two_years_behind(&h, old).await;
    let later = pay(&h, &tokens, old, Before::Nothing).await;
    assert_in_step(&first, &later, |rows| {
        rows * 1.5 + (each * MONTHS_BEHIND * FEW) as f64
    });
}
