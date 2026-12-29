// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]
//! An adjustment for someone the close drops from the run is withdrawn by its
//! exact reversal, once, with a reason and an audit record, so the run stays
//! submittable. A provisional settlement is the source run's recorded
//! difference less what is already settled: never a typed figure, never twice.

#[path = "support/toggled_harness.rs"]
mod harness;
#[path = "fixtures/pay_view.rs"]
mod pay_view;
#[path = "support/retro_source_access.rs"]
mod source_access;

use console_payroll_domain::{
    LineCalculationInput, VerifiedNtsTaxRow, build_line_calculation_for_assessment,
};
use harness::{Harness, call};
use http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;
use time::macros::date;
use uuid::Uuid;

/// Adds a ready line for a new employee to `run`.
// rls-arming: ok owner seeds the roster before requests use console_rt.
async fn second_line(h: &Harness, run: Uuid) -> Uuid {
    let employee: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (birth_date, org_id, company, name, employee_number, employment_status, \
         source_filename, source_sheet, source_row, source_key) \
         VALUES ('1990-01-01', $1, 'Synthetic Co.', 'Lee Synthetic', 'E-' || substr(gen_random_uuid()::text, 1, 8), \
                 'ACTIVE', 'seed.xlsx', 'S1', 2, gen_random_uuid()::text) RETURNING id",
    )
    .bind(h.org.as_uuid())
    .fetch_one(&h.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO payroll_draft_lines (org_id, run_id, employee_id, employee_source_key, \
         employee_display_name, employee_company, gross_pay_source_present, net_pay_source_present, \
         bank_account_registered, nts_tax_row_status, calculation_status) \
         VALUES ($1, $2, $3, 'e-1002', 'Lee Synthetic', 'Synthetic Co.', true, true, true, 'VERIFIED_SOURCE_ROW', 'READY_FOR_REVIEW')",
    )
    .bind(h.org.as_uuid())
    .bind(run)
    .bind(employee)
    .execute(&h.pool)
    .await
    .unwrap();
    employee
}

async fn post_retro(
    app: &axum::Router,
    token: &str,
    run: Uuid,
    body: Value,
) -> (StatusCode, Value) {
    let uri = format!("/api/v1/payroll/runs/{run}/retro-adjustments");
    call(app, token, "POST", &uri, Some(body)).await
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_withdrawn_adjustment_for_someone_the_close_dropped_lets_the_run_submit(pool: PgPool) {
    let h = Harness::new(pool, "retro-withdraw").await;
    let operator = h.user("operator").await;
    pay_view::grant_pay_levels(&h.pool, h.org, operator, &["view", "edit"]).await;
    let app = h.app(&["payroll-retro"]).await;
    let token = h.token(operator).await;
    let (run, leaver) = h.run_with_line("READY_FOR_REVIEW", operator).await;
    second_line(&h, run).await;

    let (status, original) = post_retro(
        &app,
        &token,
        run,
        json!({ "employee_id": leaver, "source_period": "2026-10", "source_period_end": "2026-10", "reason": "October back pay", "delta_base_won": 100_000 }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{original}");

    // The close drops the leaver's line and calculates everyone else.
    sqlx::query("UPDATE payroll_draft_lines SET calculation_status = 'VOID' WHERE run_id = $1 AND employee_id = $2")
        .bind(run)
        .bind(leaver)
        .execute(&h.pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO payroll_line_calculations (org_id, run_id, line_id, version, gross_won, \
         deductions, total_deductions_won, net_won, tax_table_version) \
         SELECT org_id, run_id, id, 1, 2300000, '[]', 300000, 2000000, 'NTS-2026' \
         FROM payroll_draft_lines WHERE run_id = $1 AND calculation_status <> 'VOID'",
    )
    .bind(run)
    .execute(&h.pool)
    .await
    .unwrap();
    sqlx::query("UPDATE payroll_draft_runs SET status = 'CALCULATED' WHERE id = $1")
        .bind(run)
        .execute(&h.pool)
        .await
        .unwrap();
    let submit = format!("/api/v1/payroll/runs/{run}/submit");
    let (status, body) = call(&app, &token, "POST", &submit, None).await;
    assert_eq!(
        status,
        StatusCode::CONFLICT,
        "the leaver's adjustment blocks submit: {body}"
    );

    let withdrawal = json!({
        "employee_id": leaver, "adjustment_kind": "RETRO", "source_period": "2026-10",
        "reason": "Left before the close", "withdraws_adjustment_id": original["id"],
    });
    let (status, reversal) = post_retro(&app, &token, run, withdrawal.clone()).await;
    assert_eq!(status, StatusCode::CREATED, "{reversal}");
    assert_eq!(reversal["delta_base_won"], -100_000, "{reversal}");
    assert_eq!(reversal["withdraws_adjustment_id"], original["id"]);
    assert_eq!(
        h.audit_count("payroll_run.retro_adjustment.withdraw").await,
        1
    );

    let (status, again) = post_retro(&app, &token, run, withdrawal).await;
    assert_eq!(status, StatusCode::CONFLICT, "withdrawn once: {again}");

    let list = format!("/api/v1/payroll/runs/{run}/retro-adjustments");
    let (_, listed) = call(&app, &token, "GET", &list, None).await;
    let first = listed["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == original["id"])
        .unwrap();
    assert_eq!(first["withdrawn"], true, "{listed}");

    let (status, body) = call(&app, &token, "POST", &submit, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

/// Calculates `run`'s line with stored employment insurance `over` won above
/// what this release rates it at, marked provisional.
// rls-arming: ok owner seeds the calculation before requests use console_rt.
async fn provisional_calculation(h: &Harness, run: Uuid, over: i64) {
    let calc = build_line_calculation_for_assessment(
        LineCalculationInput {
            pay_date: date!(2026 - 12 - 10),
            gross_won: 3_000_000,
            taxable_won: Some(3_000_000),
            pension_standard_monthly_income_won: None,
            tax_row: VerifiedNtsTaxRow {
                table_version: "NTS-2026".into(),
                monthly_income_tax_won: 74_350,
                local_income_tax_won: 7_430,
            },
        },
        date!(2026 - 11 - 30),
    )
    .unwrap();
    let deductions: Vec<Value> = calc
        .lines
        .iter()
        .map(|d| {
            let bump = if d.code.as_str() == "EMPLOYMENT_INSURANCE" { over } else { 0 };
            json!({ "code": d.code.as_str(), "label_ko": d.label_ko, "amount_won": d.amount_won + bump, "source_url": "" })
        })
        .collect();
    let total: i64 = deductions
        .iter()
        .map(|d| d["amount_won"].as_i64().unwrap())
        .sum();
    sqlx::query(
        "INSERT INTO payroll_line_calculations (org_id, run_id, line_id, version, gross_won, deductions, \
         total_deductions_won, net_won, tax_table_version, taxable_won, insurance_basis_won, provisional_rate_codes) \
         SELECT org_id, run_id, id, 1, 3000000, $2, $3, 3000000 - $3, 'NTS-2026', 3000000, 3000000, \
                ARRAY['EMPLOYMENT_INSURANCE'] \
         FROM payroll_draft_lines WHERE run_id = $1",
    )
    .bind(run)
    .bind(Value::Array(deductions))
    .bind(total)
    .execute(&h.pool)
    .await
    .unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_settlement_is_the_recorded_difference_and_settles_once(pool: PgPool) {
    let h = Harness::new(pool, "retro-settle").await;
    let operator = h.user("operator").await;
    pay_view::grant_pay_levels(&h.pool, h.org, operator, &["view", "edit"]).await;
    let app = h.app(&["payroll-retro"]).await;
    let token = h.token(operator).await;
    // November was paid with employment insurance 3,000 won over the confirmed rate.
    let (source, person) = h.run_with_line("PAID", operator).await;
    provisional_calculation(&h, source, 3_000).await;
    let (target, _) = h.run_with_line("READY_FOR_REVIEW", operator).await;
    let entity = run_entity(&h, source).await;
    for run in [source, target] {
        employ(&h, run, person, entity).await;
    }

    let settle = |typed: i64| {
        json!({
            "employee_id": person, "adjustment_kind": "PROVISIONAL_SETTLEMENT",
            "source_period": "2026-11", "reason": "Employment insurance confirmed",
            "delta_base_won": typed,
        })
    };
    let (status, body) = post_retro(&app, &token, target, settle(999)).await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "a typed amount is refused: {body}"
    );

    let (status, settled) = post_retro(&app, &token, target, settle(0)).await;
    assert_eq!(status, StatusCode::CREATED, "{settled}");
    assert_eq!(settled["total_gross_delta_won"], 3_000, "{settled}");
    assert_eq!(settled["source_run_id"], json!(source), "{settled}");

    let (status, body) = post_retro(&app, &token, target, settle(0)).await;
    assert_eq!(
        status,
        StatusCode::CONFLICT,
        "nothing left to settle: {body}"
    );

    let uri = format!("/api/v1/payroll/runs/{source}/provisional-settlement");
    let (status, report) = call(&app, &token, "GET", &uri, None).await;
    assert_eq!(status, StatusCode::OK, "{report}");
    assert_eq!(report["items"][0]["net_delta_won"], 3_000, "{report}");
    assert_eq!(report["items"][0]["settled_net_won"], 3_000, "{report}");
}

/// Moves `run`'s line to `person` and `entity`, the legal entity that employs them.
// rls-arming: ok owner seeds the roster before requests use console_rt.
async fn employ(h: &Harness, run: Uuid, person: Uuid, entity: Uuid) {
    sqlx::query(
        "UPDATE payroll_draft_lines SET employee_id = $2, legal_entity_id = $3 WHERE run_id = $1",
    )
    .bind(run)
    .bind(person)
    .bind(entity)
    .execute(&h.pool)
    .await
    .unwrap();
}

async fn run_entity(h: &Harness, run: Uuid) -> Uuid {
    sqlx::query_scalar(
        "SELECT g.legal_entity_id FROM payroll_draft_runs r JOIN pay_groups g ON g.id = r.pay_group_id WHERE r.id = $1",
    )
    .bind(run)
    .fetch_one(&h.pool)
    .await
    .unwrap()
}

/// A calculation that leaves the recorded settlement out (an older release's) is never
/// submitted, and once such a run is past submission its settlement no longer counts as
/// settled, so the refund can be recorded again. A settlement never draws on a run of
/// another legal entity.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_settlement_left_out_of_a_calculation_is_never_lost(pool: PgPool) {
    let h = Harness::new(pool, "retro-settle-parity").await;
    let operator = h.user("operator").await;
    pay_view::grant_pay_levels(&h.pool, h.org, operator, &["view", "edit"]).await;
    let app = h.app(&["payroll-retro"]).await;
    let token = h.token(operator).await;
    let (source, person) = h.run_with_line("PAID", operator).await;
    provisional_calculation(&h, source, 3_000).await;
    let entity = run_entity(&h, source).await;
    let (target, _) = h.run_with_line("READY_FOR_REVIEW", operator).await;
    let (later, _) = h.run_with_line("READY_FOR_REVIEW", operator).await;
    let (elsewhere, _) = h.run_with_line("READY_FOR_REVIEW", operator).await;
    for run in [source, target, later] {
        employ(&h, run, person, entity).await;
    }
    employ(&h, elsewhere, person, run_entity(&h, elsewhere).await).await;
    let settle = json!({
        "employee_id": person, "adjustment_kind": "PROVISIONAL_SETTLEMENT",
        "source_period": "2026-11", "reason": "Employment insurance confirmed",
    });
    let (status, body) = post_retro(&app, &token, elsewhere, settle.clone()).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    let (status, body) = post_retro(&app, &token, target, settle.clone()).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");

    // rls-arming: ok owner writes the calculation an older release would, without the settlement.
    sqlx::query(
        "INSERT INTO payroll_line_calculations (org_id, run_id, line_id, version, gross_won, \
         deductions, total_deductions_won, net_won, tax_table_version) \
         SELECT org_id, run_id, id, 1, 3000000, '[]', 300000, 2700000, 'NTS-2026' \
         FROM payroll_draft_lines WHERE run_id = $1",
    )
    .bind(target)
    .execute(&h.pool)
    .await
    .unwrap();
    sqlx::query("UPDATE payroll_draft_runs SET status = 'CALCULATED' WHERE id = $1")
        .bind(target)
        .execute(&h.pool)
        .await
        .unwrap();
    let submit = format!("/api/v1/payroll/runs/{target}/submit");
    let (status, body) = call(&app, &token, "POST", &submit, None).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");

    // December's run was paid without the refund.
    sqlx::query("UPDATE payroll_draft_runs SET status = 'PAID', attribution_month = '2026-12-01' WHERE id = $1")
        .bind(target)
        .execute(&h.pool)
        .await
        .unwrap();
    let (status, body) = post_retro(&app, &token, later, settle).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["total_gross_delta_won"], 3_000, "{body}");
}
