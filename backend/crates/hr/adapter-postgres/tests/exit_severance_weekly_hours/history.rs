// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn late_exit_without_a_reviewed_hours_rule_is_held(pool: PgPool) {
    let w = setup_live_tenant(&pool).await;
    seed_weekly_minutes_contract(&pool, &w, w.in_a, 840).await;
    let refusal = open_and_confirm_exit_on(&w, w.in_a, "2026-05-31")
        .await
        .unwrap_err();
    assert_eq!(refusal.code, "severance_weekly_hours_basis_unavailable");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_late_exit_uses_the_rule_effective_at_exit_when_available(pool: PgPool) {
    let w = setup_live_tenant(&pool).await;
    seed_weekly_minutes_contract(&pool, &w, w.in_a, 840).await;
    // Synthetic coverage in this isolated test only. Never extrapolate a
    // statutory rate from a later period in a production migration.
    sqlx::query(
        "INSERT INTO statutory_rules (code,effective_from,effective_to_exclusive,unit,value_num,
             value_den,instrument_ko,article_ko,promulgation_ko,enforced_on,source_url,retrieved_on,provenance_ko)
         SELECT code,DATE '2026-05-01',DATE '2026-06-01',unit,value_num,value_den,instrument_ko,
             article_ko,promulgation_ko,DATE '2026-05-01',source_url,retrieved_on,'Synthetic test rule'
         FROM statutory_rules WHERE code='SEVERANCE_MIN_WEEKLY_HOURS' AND effective_from='2026-07-01'",
    ).execute(&pool).await.unwrap();
    let confirmed = open_and_confirm_exit_on(&w, w.in_a, "2026-05-31")
        .await
        .unwrap();
    let pkg = &confirmed["settlement_package"];
    assert_eq!(pkg["status"], "READY_FOR_APPROVAL", "{pkg}");
    assert_eq!(pkg["severance_pay_won"], 0);
    assert_eq!(
        pkg["statutory_basis"]["severance_eligibility"]["reason"],
        "UNDER_WEEKLY_HOURS"
    );
}
