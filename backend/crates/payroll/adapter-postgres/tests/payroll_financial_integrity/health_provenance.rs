// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use console_payroll_adapter_postgres::PgPayrollError;
use console_payroll_adapter_postgres::exports::load_wage_ledger_in_tx;
use console_payroll_adapter_postgres::lifecycle::calculate_run_in_tx;
use console_payroll_adapter_postgres::lifecycle::wage_sources::{
    WageSourceRow, record_wage_sources_in_tx,
};
use console_payroll_adapter_postgres::payslip_draft::statutory_citations_for_assessment_in_tx;
use console_payroll_domain::{
    ContributionCode, StatutoryInsuranceInput, build_statutory_insurance_draft,
    contribution_rate_on,
};
use console_platform_db::with_org_conn;
use console_platform_test_support::runtime_role_pool;
use serde_json::json;
use sqlx::PgPool;
use time::Date;
use time::macros::date;

use super::super::fixture::{seed_employee, seed_line, seed_org_and_actor, seed_run};

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn health_insurance_stored_citation_matches_trunc10_calculation(pool: PgPool) {
    let stored: Vec<(Date, String, String)> = sqlx::query_as(
        "SELECT effective_from, article_ko, provenance_ko \
         FROM payroll_statutory_rates \
         WHERE country_code = 'KR' AND code = 'HEALTH_INSURANCE_TOTAL' \
         ORDER BY effective_from ASC",
    )
    .fetch_all(&pool)
    .await
    .unwrap();

    assert_eq!(
        stored.iter().map(|(d, _, _)| *d).collect::<Vec<_>>(),
        vec![date!(2026 - 01 - 01), date!(2027 - 01 - 01)],
        "expected both 2026 and 2027 HEALTH_INSURANCE_TOTAL rows"
    );

    for (effective_from, article_ko, provenance_ko) in &stored {
        assert!(
            provenance_ko.is_ascii()
                && !provenance_ko.contains("Q-HALF-SHARE-ROUNDING-UNIT")
                && !provenance_ko.contains("UNVERIFIED"),
            "{effective_from}: provenance_ko still carries unresolved half-share marker: {provenance_ko}"
        );
        assert!(
            !article_ko.contains("Q-HALF-SHARE-ROUNDING-UNIT")
                && !article_ko.contains("UNVERIFIED"),
            "{effective_from}: article_ko still carries unresolved half-share marker: {article_ko}"
        );
        let documents_trunc10 =
            provenance_ko.contains("Trunc10") || provenance_ko.contains("truncates below 10 KRW");
        assert!(
            documents_trunc10,
            "{effective_from}: provenance_ko must document 10-won truncation: {provenance_ko}"
        );

        let kernel_rate =
            contribution_rate_on(ContributionCode::HealthInsurance, *effective_from).unwrap();
        assert_eq!(
            provenance_ko.as_str(),
            kernel_rate.provenance,
            "{effective_from}: DB provenance_ko must stay in sync with domain kernel"
        );
    }

    assert!(
        stored[0]
            .2
            .contains("employee half-share truncates below 10 KRW")
            && stored[0].2.contains("employer absorbs the 10-KRW residual"),
        "2026 HEALTH_INSURANCE_TOTAL must state employee Trunc10 and employer residual"
    );
    assert!(
        stored[1].2.contains("50/50 split") && stored[1].2.contains("Trunc10"),
        "2027 HEALTH_INSURANCE_TOTAL must state 50/50 split and Trunc10"
    );

    // 3,001,000 * 719 / 10,000 = 215,771.9 -> Trunc10 total = 215,770 (odd multiple of 10).
    // Half = 107,885 -> Trunc10 employee = 107,880, employer residual = 107,890.
    for assessment_day in [date!(2026 - 06 - 25), date!(2027 - 01 - 25)] {
        let draft = build_statutory_insurance_draft(&StatutoryInsuranceInput {
            pay_date: assessment_day,
            monthly_remuneration_won: 3_001_000,
            pension_standard_monthly_income_won: None,
            monthly_standard_hours: Some(209),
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
        assert_eq!(
            total_won % 20,
            10,
            "{assessment_day}: expected odd-ten total"
        );
        assert_eq!(employee_won % 10, 0);
        assert_eq!(employee_won * 2, total_won - 10);
        assert_eq!(employer_won, total_won - employee_won);
        assert_eq!(
            (total_won, employee_won, employer_won),
            (215_770, 107_880, 107_890)
        );
        assert_eq!(health.employee_rounding_unit, "TRUNC_10_WON");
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
            for assessment_day in [date!(2026 - 06 - 25), date!(2027 - 01 - 25)] {
                let citations =
                    statutory_citations_for_assessment_in_tx(tx, assessment_day, assessment_day)
                        .await?;
                let health_cit = citations
                    .iter()
                    .find(|c| c.code == "HEALTH_INSURANCE_TOTAL")
                    .unwrap();
                assert!(
                    health_cit.provenance_ko.is_ascii()
                        && !health_cit
                            .provenance_ko
                            .contains("Q-HALF-SHARE-ROUNDING-UNIT")
                        && !health_cit.provenance_ko.contains("UNVERIFIED")
                );
                assert!(
                    health_cit.provenance_ko.contains("Trunc10")
                        || health_cit.provenance_ko.contains("truncates below 10 KRW")
                );
            }

            let wage_row: WageSourceRow = serde_json::from_value(json!({
                "employee_id": emp,
                "employee_number": "E-40",
                "expected_revision": 0,
                "source_ref": "HEALTH-TRUNC10",
                "payroll": {
                    "monthly_gross_pay_won": 3_201_000,
                    "base_pay_won": 3_001_000,
                    "overtime_pay_won": 0,
                    "meal_allowance_won": 200_000,
                    "taxable_won": 3_001_000,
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

            let ledger = load_wage_ledger_in_tx(tx, run_id).await?;
            let row = ledger.rows.iter().find(|r| r.line_id == line_id).unwrap();
            assert_eq!(row.health_insurance_won, 107_880);
            Ok(())
        })
    })
    .await
    .unwrap();
}
