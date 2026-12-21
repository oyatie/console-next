// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

/// A rehire's earlier part-time contract is not evidence about the new employment. Rehired
/// full time on 2025-09-01, the new contract recorded from 2025-10-02, leaving 2026-09-15:
/// the days before the new contract have no contract of this employment, so they carry no
/// evidence of short hours and stay in the service, which stays over a year.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_rehires_earlier_part_time_contract_never_shortens_the_new_service(pool: PgPool) {
    let w = setup_live_tenant(&pool).await;
    set_hire(&pool, &w, w.in_a, Some(date!(2025 - 09 - 01))).await;
    let earlier = (date!(2023 - 01 - 01), Some(date!(2025 - 06 - 30)));
    seed_contract(&pool, &w, w.in_a, earlier, 600).await;
    seed_contract(&pool, &w, w.in_a, (date!(2025 - 10 - 02), None), 2400).await;

    let confirmed = open_and_confirm_exit_on(&w, w.in_a, "2026-09-15")
        .await
        .unwrap();
    let pkg = draft_with_wages_over(&w, &confirmed, ("2026-06-16", "2026-09-15")).await;
    assert!(
        pkg["statutory_basis"]["severance_eligibility"].is_null(),
        "{}",
        pkg["statutory_basis"]
    );
    assert!(pkg["statutory_basis"]["weekly_hours_exclusion"].is_null());
    assert_eq!(pkg["service_days"], 380);
    assert!(pkg["severance_pay_won"].as_i64().unwrap_or(0) > 0);
}
