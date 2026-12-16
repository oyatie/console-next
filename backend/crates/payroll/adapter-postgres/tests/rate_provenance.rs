// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used)]
//! The provenance a payslip and the employee pay console show beside each statutory rate never
//! names a pending professional review: that review is the vendor's matter, not the client's.
use sqlx::PgPool;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn rendered_rate_provenance_names_no_pending_professional_review(pool: PgPool) {
    let shown: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM payroll_statutory_rates) + (SELECT count(*) FROM payroll_statutory_rate_provenance)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(shown > 0, "the register ships rate provenance to check");
    let named: Vec<String> = sqlx::query_scalar(
        "SELECT provenance_ko FROM payroll_statutory_rates WHERE provenance_ko ~ $1 \
         UNION ALL SELECT provenance_ko FROM payroll_statutory_rate_provenance WHERE provenance_ko ~ $1",
    )
    .bind("노무사|세무사|변호사|법무 검토|검토 전")
    .fetch_all(&pool)
    .await
    .unwrap();
    assert!(named.is_empty(), "{named:?}");
}
