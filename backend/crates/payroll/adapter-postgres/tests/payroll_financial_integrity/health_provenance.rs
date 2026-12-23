// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use console_payroll_adapter_postgres::PgPayrollError;
use console_payroll_adapter_postgres::lifecycle::calculate_run_in_tx;
use console_payroll_adapter_postgres::lifecycle::wage_sources::{
    WageSourceRow, record_wage_sources_in_tx,
};
use console_payroll_adapter_postgres::payslip_draft::statutory_citations_for_assessment_in_tx;
use console_payroll_domain::{
    ContributionCode, StatutoryInsuranceInput, build_statutory_insurance_draft,
    contribution_rate_on, national_treasury_fraction_instrument,
};
use console_platform_db::with_org_conn;
use console_platform_test_support::runtime_role_pool;
use serde_json::{Value, json};
use sqlx::PgPool;
use time::Date;
use time::macros::date;

use super::fixture::{seed_employee, seed_line, seed_org_and_actor, seed_run};

/// effective_from, revision, provisional_override, retrieved_text_ko, provenance_ko, instrument_ko, article_ko
type ProvenanceRow = (Date, i16, Option<bool>, String, String, String, String);

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn health_insurance_stored_provenance_cites_korean_statutes_and_trunc10(pool: PgPool) {
    // Companion provenance rows carry verbatim Korean legal citations and source IDs
    // without mutating existing rows in payroll_statutory_rates.
    let prov_rows: Vec<ProvenanceRow> = sqlx::query_as(
        "SELECT effective_from, revision, provisional_override, retrieved_text_ko, provenance_ko, \
                instrument_ko, article_ko \
         FROM payroll_statutory_rate_provenance \
         WHERE country_code = 'KR' AND code = 'HEALTH_INSURANCE_TOTAL' \
         ORDER BY effective_from ASC, revision ASC",
    )
    .fetch_all(&pool)
    .await
    .unwrap();

    assert_eq!(
        prov_rows.iter().map(|r| (r.0, r.1)).collect::<Vec<_>>(),
        vec![(date!(2026 - 01 - 01), 1), (date!(2027 - 01 - 01), 1)],
        "expected revision-1 provenance rows for 2026 and 2027 HEALTH_INSURANCE_TOTAL"
    );
    // The 2027 rate is promulgated, so neither row overrides the rate as provisional.
    assert_eq!(prov_rows[0].2, Some(false));
    assert_eq!(prov_rows[1].2, Some(false));

    let fraction = national_treasury_fraction_instrument();
    let health_act_name = fraction.name_ko;
    let art_107 = fraction.article_ko.split_whitespace().next().unwrap();
    let after_arrow = fraction.article_ko.split("→ ").nth(1).unwrap();
    let mut treasury_parts = after_arrow.split_whitespace();
    let treasury_name = treasury_parts.next().unwrap();
    let art_47: String = treasury_parts.next().unwrap().chars().take(4).collect();
    let treasury_art_47 = format!("{treasury_name} {art_47}");
    let quoted_treasury_art_47 = format!("「{treasury_name}」 {art_47}");
    let act_20505 = fraction.promulgation_ko;
    let decree_35931 =
        contribution_rate_on(ContributionCode::HealthInsurance, date!(2026 - 01 - 01))
            .unwrap()
            .instrument
            .promulgation_ko;

    for (effective_from, _, _, retrieved_text_ko, provenance_ko, instrument_ko, article_ko) in
        &prov_rows
    {
        assert_eq!(instrument_ko, health_act_name, "{effective_from}");
        assert!(
            article_ko.contains(art_107) && article_ko.contains(&treasury_art_47),
            "{effective_from}: article_ko must cite {art_107} and {treasury_art_47}: {article_ko}"
        );
        assert!(
            !retrieved_text_ko.is_ascii()
                && retrieved_text_ko.contains(art_107)
                && retrieved_text_ko.contains(&quoted_treasury_art_47),
            "{effective_from}: retrieved_text_ko must quote {art_107} and {quoted_treasury_art_47}"
        );
        assert!(
            !provenance_ko.contains("Q-HALF-SHARE-ROUNDING-UNIT")
                && !provenance_ko.contains("UNVERIFIED"),
            "{effective_from}: provenance_ko carries stale unresolved marker: {provenance_ko}"
        );
        assert!(
            provenance_ko.contains("제107조") && provenance_ko.contains("10원"),
            "{effective_from}: provenance_ko must document the 10-won truncation: {provenance_ko}"
        );

        let kernel_rate =
            contribution_rate_on(ContributionCode::HealthInsurance, *effective_from).unwrap();
        assert_eq!(
            provenance_ko.as_str(),
            kernel_rate.provenance,
            "{effective_from}: DB provenance_ko must match domain kernel"
        );
    }

    for marker in [
        "002813",
        "MST 280453",
        decree_35931,
        "MST 265877",
        "efYd 20250423",
        act_20505,
    ] {
        assert!(
            prov_rows[0].4.contains(marker),
            "2026 HEALTH_INSURANCE_TOTAL provenance missing source anchor {marker}"
        );
    }
    assert!(prov_rows[0].3.contains(act_20505) && prov_rows[0].3.contains("efYd=20250423"));

    // Existing 2027 EMPLOYMENT_INSURANCE_EMPLOYEE row stays untouched (still marks UNVERIFIED).
    let base_ei_prov: String = sqlx::query_scalar(
        "SELECT provenance_ko FROM payroll_statutory_rates \
         WHERE code = 'EMPLOYMENT_INSURANCE_EMPLOYEE' AND effective_from = DATE '2027-01-01'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(
        !base_ei_prov.is_ascii()
            && base_ei_prov.contains("UNVERIFIED")
            && base_ei_prov.contains("2026-12-24"),
        "existing 2027 EI base row must remain unmodified: {base_ei_prov}"
    );

    // 3,001,000 * 719 / 10,000 = 215,771.9 -> Trunc10 total = 215,770 (odd multiple of 10).
    // Half = 107,885 -> Trunc10 employee = 107,880, employer residual = 107,890.
    // The 2027 premium band carries 2026's forward, so every 2027 amount it checks is provisional.
    for (assessment_day, expected_provisional) in [
        (date!(2026 - 06 - 25), false),
        (date!(2027 - 01 - 25), true),
    ] {
        let draft = build_statutory_insurance_draft(&StatutoryInsuranceInput {
            pay_date: assessment_day,
            monthly_remuneration_won: 3_001_000,
            pension_standard_monthly_income_won: None,
            monthly_standard_hours: Some(209.into()),
        })
        .unwrap();
        let health = draft
            .components
            .iter()
            .find(|c| c.code == ContributionCode::HealthInsurance)
            .unwrap();
        let total_won = health.total_won.unwrap();
        let employee_won = health.employee_won.unwrap();
        let employer_won = health.employer_won.unwrap();
        assert_eq!(total_won % 20, 10);
        assert_eq!(employee_won % 10, 0);
        assert_eq!(employee_won * 2, total_won - 10);
        assert_eq!(employer_won, total_won - employee_won);
        assert_eq!(
            (total_won, employee_won, employer_won),
            (215_770, 107_880, 107_890)
        );
        assert_eq!(health.employee_rounding_unit, "TRUNC_10_WON");
        assert_eq!(health.provisional, expected_provisional);
        assert_eq!(health.blocked_by, None);
    }

    // Verify end-to-end Postgres run calculation and live citation query agree.
    let ctx = seed_org_and_actor(&pool, "health-provenance").await;
    let emp = seed_employee(&pool, ctx.org, "E-40", "Hana").await;
    let run_id = seed_run(&pool, ctx.org, "health-prov-run", "ATTENDANCE_CLOSED").await;
    let line_id = seed_line(&pool, &ctx, run_id, emp, "Hana", true, &[]).await;
    let rt = runtime_role_pool(&pool).await;
    let org = ctx.org;
    let actor = ctx.actor;

    with_org_conn::<_, (), PgPayrollError>(&rt, org, move |tx| {
        Box::pin(async move {
            // The citation is the rate's, which is promulgated in both years; the band is not cited.
            for assessment_day in [date!(2026 - 06 - 25), date!(2027 - 01 - 25)] {
                let citations =
                    statutory_citations_for_assessment_in_tx(tx, assessment_day, assessment_day)
                        .await?;
                let health_cit = citations
                    .iter()
                    .find(|c| c.code == "HEALTH_INSURANCE_TOTAL")
                    .unwrap();
                assert!(!health_cit.provisional);
                // The citation names the rate decree; the stored provenance note carries the truncation rule.
                let kernel_rate =
                    contribution_rate_on(ContributionCode::HealthInsurance, assessment_day)
                        .unwrap();
                assert_eq!(health_cit.provenance_ko, kernel_rate.provenance);
                assert!(health_cit.provenance_ko.contains("10원"));
            }

            let wage_row: WageSourceRow = serde_json::from_value(json!({
                "employee_id": emp,
                "employee_number": "E-40",
                "expected_revision": 0,
                "source_ref": "HEALTH-TRUNC10",
                "payroll": {
                    "monthly_gross_pay_won": 3_001_000,
                    "base_pay_won": 3_001_000,
                    "overtime_pay_won": 0,
                    "meal_allowance_won": 0,
                    "nts_tax_row": {
                        "table_version": "2026-06",
                        "monthly_income_tax_won": 74_350,
                        "local_income_tax_won": 7_430
                    }
                }
            }))
            .unwrap();
            record_wage_sources_in_tx(tx, run_id, actor, &[wage_row]).await?;
            let outcome = calculate_run_in_tx(tx, run_id).await?;
            assert_eq!(outcome.calculated_lines, 1);

            let deductions: Value = sqlx::query_scalar(
                "SELECT deductions FROM payroll_current_line_calculations WHERE line_id = $1",
            )
            .bind(line_id)
            .fetch_one(tx.as_mut())
            .await?;
            let health_won = deductions
                .as_array()
                .unwrap()
                .iter()
                .find(|d| d["code"] == "HEALTH_INSURANCE")
                .and_then(|d| d["amount_won"].as_i64())
                .unwrap();
            assert_eq!(health_won, 107_880);
            Ok(())
        })
    })
    .await
    .unwrap();
}
