// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]
//! The provisional difference statement compares each line's stored insurance
//! deductions with the same inputs re-rated, so a declared pension income, a
//! run rated on gross, or a settlement line already on the run shows no false
//! delta, and a line whose inputs were never recorded is named, not zeroed.

#[path = "support/toggled_harness.rs"]
mod harness;
#[path = "fixtures/pay_view.rs"]
mod pay_view;

use console_payroll_domain::{
    LineCalculationInput, VerifiedNtsTaxRow, build_line_calculation_for_assessment,
};
use harness::{Harness, call};
use http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;
use time::macros::date;
use uuid::Uuid;

struct Line {
    name: &'static str,
    gross: i64,
    taxable: i64,
    basis: Option<i64>,
    pension: Option<i64>,
    settlement: i64,
}

async fn calculated_line(h: &Harness, run: Uuid, line: &Line) {
    let pay_date = date!(2027 - 01 - 10);
    let period_end = date!(2026 - 12 - 31);
    let calc = build_line_calculation_for_assessment(
        LineCalculationInput {
            pay_date,
            // A recovered retro leaves gross under the pre-retro basis the premiums used.
            gross_won: line.gross.max(line.basis.unwrap_or(line.gross)),
            taxable_won: Some(line.basis.unwrap_or(line.gross)),
            pension_standard_monthly_income_won: line.pension,
            tax_row: VerifiedNtsTaxRow {
                table_version: "NTS-2026".into(),
                monthly_income_tax_won: 74_350,
                local_income_tax_won: 7_430,
            },
        },
        period_end,
    )
    .unwrap();
    let mut deductions: Vec<Value> = calc
        .lines
        .iter()
        .map(|d| json!({ "code": d.code.as_str(), "label_ko": d.label_ko, "amount_won": d.amount_won, "source_url": "" }))
        .collect();
    if line.settlement != 0 {
        deductions.push(json!({ "code": "PROVISIONAL_SETTLEMENT", "label_ko": "PROVISIONAL_SETTLEMENT", "amount_won": -line.settlement, "source_url": "" }));
    }
    let total: i64 = deductions
        .iter()
        .map(|d| d["amount_won"].as_i64().unwrap())
        .sum();
    // rls-arming: ok owner seeds a calculated line before requests use console_rt.
    let line_id: Uuid = sqlx::query_scalar(
        "INSERT INTO payroll_draft_lines (org_id, run_id, employee_source_key, employee_display_name, \
         employee_company, gross_pay_source_present, net_pay_source_present, bank_account_registered, \
         nts_tax_row_status, calculation_status) \
         VALUES ($1, $2, $3, $3, 'Synthetic Co.', true, true, true, 'VERIFIED_SOURCE_ROW', 'READY_FOR_REVIEW') RETURNING id",
    )
    .bind(h.org.as_uuid())
    .bind(run)
    .bind(line.name)
    .fetch_one(&h.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO payroll_line_calculations (org_id, run_id, line_id, version, gross_won, deductions, \
         total_deductions_won, net_won, tax_table_version, taxable_won, insurance_basis_won, \
         pension_standard_monthly_income_won) \
         VALUES ($1, $2, $3, 1, $4, $5, $6, $7, 'NTS-2026', $8, $9, $10)",
    )
    .bind(h.org.as_uuid())
    .bind(run)
    .bind(line_id)
    .bind(line.gross)
    .bind(Value::Array(deductions))
    .bind(total)
    .bind(line.gross - total)
    .bind(line.taxable)
    .bind(line.basis)
    .bind(line.pension)
    .execute(&h.pool)
    .await
    .unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_statement_recomputes_from_the_calculations_own_inputs(pool: PgPool) {
    let h = Harness::new(pool, "settlement-inputs").await;
    let viewer = h.user("viewer").await;
    pay_view::grant_pay_levels(&h.pool, h.org, viewer, &["view"]).await;
    let (run, _) = h.run_with_line("CALCULATED", viewer).await;
    // A December run paid in January: premiums on December, EI on the pay date.
    sqlx::query(
        "UPDATE payroll_draft_runs SET attribution_month = DATE '2026-12-01', period_start = DATE '2026-12-01', \
         period_end = DATE '2026-12-31', pay_date = DATE '2027-01-10' WHERE id = $1",
    )
    .bind(run)
    .execute(&h.pool)
    .await
    .unwrap();
    sqlx::query("UPDATE payroll_draft_lines SET calculation_status = 'VOID' WHERE run_id = $1")
        .bind(run)
        .execute(&h.pool)
        .await
        .unwrap();
    for line in [
        // Declared pension income below gross, premiums on taxable pay.
        Line {
            name: "declared-pension",
            gross: 3_200_000,
            taxable: 3_000_000,
            basis: Some(3_000_000),
            pension: Some(2_500_000),
            settlement: 0,
        },
        // A run rated on gross: the meal allowance is in the basis.
        Line {
            name: "gross-basis",
            gross: 3_200_000,
            taxable: 3_000_000,
            basis: Some(3_200_000),
            pension: None,
            settlement: 0,
        },
        // A refund settlement from an earlier period already on this run.
        Line {
            name: "refund-settled",
            gross: 3_000_000,
            taxable: 3_000_000,
            basis: Some(3_000_000),
            pension: None,
            settlement: 5_000,
        },
        // A 300,000 retro recovery lowered gross; the premiums stayed on this month's pay.
        Line {
            name: "retro-recovered",
            gross: 2_700_000,
            taxable: 2_700_000,
            basis: Some(3_000_000),
            pension: None,
            settlement: 0,
        },
        // Written before the inputs were recorded.
        Line {
            name: "unrecorded",
            gross: 3_000_000,
            taxable: 3_000_000,
            basis: None,
            pension: None,
            settlement: 0,
        },
    ] {
        calculated_line(&h, run, &line).await;
    }
    let app = h.app(&["payroll-retro"]).await;
    let uri = format!("/api/v1/payroll/runs/{run}/provisional-settlement");
    let (status, report) = call(&app, &h.token(viewer).await, "GET", &uri, None).await;
    assert_eq!(status, StatusCode::OK, "{report}");

    let items = report["items"].as_array().unwrap();
    assert_eq!(items.len(), 4, "{report}");
    for item in items {
        assert_eq!(item["delta_won"], 0, "no false delta: {item}");
        let codes: Vec<&str> = item["lines"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| l["code"].as_str().unwrap())
            .collect();
        assert!(
            !codes.contains(&"PROVISIONAL_SETTLEMENT") && !codes.contains(&"INCOME_TAX"),
            "{item}"
        );
    }
    assert_eq!(report["total_delta_won"], 0);
    assert_eq!(
        report["unavailable"][0]["employee_display_name"],
        "unrecorded"
    );
    assert_eq!(
        report["unavailable"][0]["reason"],
        "CALCULATION_INPUTS_NOT_RECORDED"
    );
    assert_eq!(
        report["rates_confirmed"], false,
        "2027 rates on the pay date are pending: {report}"
    );
    // The marks a December line paid in January carries: employment insurance, read on the pay date.
    assert_eq!(
        report["pending_provisional_rate_codes"],
        json!(["EMPLOYMENT_INSURANCE"]),
        "{report}"
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_run_on_settled_rates_has_nothing_pending(pool: PgPool) {
    let h = Harness::new(pool, "settlement-settled").await;
    let viewer = h.user("viewer").await;
    pay_view::grant_pay_levels(&h.pool, h.org, viewer, &["view"]).await;
    let (run, _) = h.run_with_line("CALCULATED", viewer).await;
    sqlx::query(
        "UPDATE payroll_draft_runs SET attribution_month = DATE '2026-11-01', period_start = DATE '2026-11-01', \
         period_end = DATE '2026-11-30', pay_date = DATE '2026-11-25' WHERE id = $1",
    )
    .bind(run)
    .execute(&h.pool)
    .await
    .unwrap();
    let app = h.app(&["payroll-retro"]).await;
    let uri = format!("/api/v1/payroll/runs/{run}/provisional-settlement");
    let (status, report) = call(&app, &h.token(viewer).await, "GET", &uri, None).await;
    assert_eq!(status, StatusCode::OK, "{report}");
    assert_eq!(report["rates_confirmed"], true, "{report}");
    assert_eq!(
        report["pending_provisional_rate_codes"],
        json!([]),
        "{report}"
    );
}
