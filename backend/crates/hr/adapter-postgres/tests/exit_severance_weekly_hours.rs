// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! PG integration test for ERBSA Art. 4(1) proviso: 4-week blocks averaging
//! `<15h/wk` (`<900 min/wk`) leave the continuous service; `NOT_ELIGIBLE` /
//! `UNDER_WEEKLY_HOURS` with 0 severance only when the service left is under a
//! year, and severance is computed over the days left otherwise.

#[path = "support/lifecycle_grant.rs"]
mod lifecycle_grant;
mod support;

use console_hr_adapter_postgres::exits::types::ReportEmployeeExitCaseRequest;
use serde_json::{Value, json};
use sqlx::PgPool;
use support::{World, world};
use time::Date;
use time::macros::date;
use uuid::Uuid;

async fn setup_live_tenant(pool: &PgPool) -> World {
    let w = world(pool).await;
    lifecycle_grant::grant(pool, w.org, w.hr_one).await;
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_org', $1, true)")
        .bind(w.org.to_string())
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query("UPDATE tenant_phase SET phase = 'OPERATING'")
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query(
        "UPDATE employees SET employment_status = 'ACTIVE', hire_date = '2024-01-01', hire_on = DATE '2024-01-01' WHERE org_id = $1",
    )
    .bind(w.org)
    .execute(tx.as_mut())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    w
}

async fn seed_weekly_minutes_contract(
    pool: &PgPool,
    w: &World,
    employee_id: Uuid,
    weekly_minutes: i32,
) {
    seed_contract(
        pool,
        w,
        employee_id,
        (date!(2024 - 01 - 01), None),
        weekly_minutes,
    )
    .await;
}

async fn seed_contract(
    pool: &PgPool,
    w: &World,
    employee_id: Uuid,
    (start, end): (Date, Option<Date>),
    weekly_minutes: i32,
) {
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_org', $1, true)")
        .bind(w.org.to_string())
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO employee_contracts \
         (org_id, employee_id, command_id, kind, start_date, end_date, wage_won, pay_unit, weekly_minutes, created_by) \
         VALUES ($1, $2, $3, 'PART_TIME', $4, $5, 1500000, 'MONTHLY', $6, $7)",
    )
    .bind(w.org)
    .bind(employee_id)
    .bind(Uuid::new_v4())
    .bind(start)
    .bind(end)
    .bind(weekly_minutes)
    .bind(w.hr_one)
    .execute(tx.as_mut())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn open_and_confirm_exit(w: &World, employee: Uuid) -> Value {
    open_and_confirm_exit_on(w, employee, "2026-10-31")
        .await
        .unwrap()
}

async fn open_and_confirm_exit_on(
    w: &World,
    employee: Uuid,
    exit: &str,
) -> Result<Value, console_hr_adapter_postgres::HrError> {
    let acks = json!({
        "privacy_notice_ack": true,
        "korean_labor_law_ack": true,
        "payroll_cutoff_ack": true,
        "retirement_settlement_ack": true
    });
    let req: ReportEmployeeExitCaseRequest = serde_json::from_value(json!({
        "employee_id": employee,
        "effective_exit_date": exit,
        "site_manager_note": "part-time exit test",
        "exit_reason_code": "PERSONAL"
    }))
    .unwrap();
    let (_, case) =
        w.hr.report_exit_case(w.hr(w.hr_one), Uuid::new_v4().to_string(), req)
            .await
            .unwrap();
    let id: Uuid = case["id"].as_str().unwrap().parse().unwrap();
    let _ =
        w.hr.confirm_exit_case(
            w.hr(w.hr_one),
            None,
            id,
            serde_json::from_value(json!({ "signoffs": acks })).unwrap(),
        )
        .await?;
    let confirmed =
        w.hr.confirm_exit_case(
            w.hr(w.hr_one),
            None,
            id,
            serde_json::from_value(json!({ "signoffs": acks, "hq_confirmation": true })).unwrap(),
        )
        .await?;
    Ok(serde_json::to_value(confirmed).unwrap())
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn under_15_weekly_hours_is_ineligible_with_zero_severance(pool: PgPool) {
    let w = setup_live_tenant(&pool).await;
    // 14h/week = 840 minutes/week (< 900 minutes/week threshold) over > 2 years service.
    seed_weekly_minutes_contract(&pool, &w, w.in_a, 840).await;

    let confirmed = open_and_confirm_exit(&w, w.in_a).await;
    let pkg = &confirmed["settlement_package"];
    assert_eq!(pkg["status"], "READY_FOR_APPROVAL");
    assert_eq!(pkg["severance_pay_won"], 0);
    assert_eq!(
        pkg["statutory_basis"]["severance_eligibility"]["outcome"],
        "NOT_ELIGIBLE"
    );
    assert_eq!(
        pkg["statutory_basis"]["severance_eligibility"]["reason"],
        "UNDER_WEEKLY_HOURS"
    );
    assert_eq!(
        pkg["statutory_basis"]["severance_eligibility"]["threshold"]["min_weekly_minutes"],
        900
    );
    assert_eq!(
        pkg["statutory_basis"]["severance_eligibility"]["four_week_total_minutes"],
        3360
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn at_least_15_weekly_hours_calculates_severance_normally(pool: PgPool) {
    let w = setup_live_tenant(&pool).await;
    // Exact 15h/week = 900 minutes/week (>= 900 threshold) with > 2 years service.
    seed_weekly_minutes_contract(&pool, &w, w.in_a, 900).await;

    let confirmed = open_and_confirm_exit(&w, w.in_a).await;
    let case_id: Uuid = confirmed["id"].as_str().unwrap().parse().unwrap();
    let draft =
        w.hr.draft_exit_approval(
            w.hr(w.hr_one),
            case_id,
            serde_json::from_value(json!({
                "submit": false,
                "settlement_input": {
                    "average_wage_period_start": "2026-08-01",
                    "average_wage_period_end": "2026-10-31",
                    "average_wage_calendar_days": 92,
                    "average_wage_total_won": 4_600_000,
                    "monthly_ordinary_wage_won": 1_500_000
                }
            }))
            .unwrap(),
        )
        .await
        .unwrap();
    let pkg = draft.settlement_package.unwrap();
    assert!(pkg.statutory_basis["severance_eligibility"].is_null());
    assert!(
        pkg.severance_pay_won.unwrap_or(0) > 0,
        "employee with >= 15h/week and >= 1 year service must compute positive severance"
    );
}

async fn set_hire(pool: &PgPool, w: &World, employee_id: Uuid, hire: Option<Date>) {
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query(
        "UPDATE employees SET hire_date = to_char($3::date, 'YYYY-MM-DD'), hire_on = $3::date \
         WHERE org_id = $1 AND id = $2",
    )
    .bind(w.org)
    .bind(employee_id)
    .bind(hire)
    .execute(tx.as_mut())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn draft_with_wages(w: &World, confirmed: &Value) -> Value {
    draft_with_wages_over(w, confirmed, ("2026-08-01", "2026-10-31")).await
}

async fn draft_with_wages_over(w: &World, confirmed: &Value, (start, end): (&str, &str)) -> Value {
    let case_id: Uuid = confirmed["id"].as_str().unwrap().parse().unwrap();
    let draft =
        w.hr.draft_exit_approval(
            w.hr(w.hr_one),
            case_id,
            serde_json::from_value(json!({
                "submit": false,
                "settlement_input": {
                    "average_wage_period_start": start,
                    "average_wage_period_end": end,
                    "average_wage_calendar_days": 92,
                    "average_wage_total_won": 9_200_000,
                    "monthly_ordinary_wage_won": 3_000_000
                }
            }))
            .unwrap(),
        )
        .await
        .unwrap();
    serde_json::to_value(draft.settlement_package.unwrap()).unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_short_hours_final_month_leaves_earlier_full_time_service_payable(pool: PgPool) {
    let w = setup_live_tenant(&pool).await;
    // 40h/week from 2021-01-01, cut to 10h/week from 2026-10-01, leaving on 2026-10-31.
    set_hire(&pool, &w, w.in_a, Some(date!(2021 - 01 - 01))).await;
    let full_time = (date!(2021 - 01 - 01), Some(date!(2026 - 09 - 30)));
    seed_contract(&pool, &w, w.in_a, full_time, 2400).await;
    seed_contract(&pool, &w, w.in_a, (date!(2026 - 10 - 01), None), 600).await;

    let confirmed = open_and_confirm_exit(&w, w.in_a).await;
    let pkg = draft_with_wages(&w, &confirmed).await;
    assert!(
        pkg["statutory_basis"]["severance_eligibility"].is_null(),
        "only the short-hours block leaves the service: {}",
        pkg["statutory_basis"]
    );
    assert!(pkg["severance_pay_won"].as_i64().unwrap_or(0) > 0);
    // The 4 weeks ending on the exit date (10/04-10/31) average 10h and leave the service.
    let tenure = (date!(2026 - 10 - 31) - date!(2021 - 01 - 01)).whole_days() + 1;
    assert_eq!(pkg["service_days"], tenure - 28);
    assert_eq!(
        pkg["statutory_basis"]["weekly_hours_exclusion"]["excluded_days"],
        28
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn without_a_hire_date_short_hours_make_no_eligibility_decision(pool: PgPool) {
    let w = setup_live_tenant(&pool).await;
    set_hire(&pool, &w, w.in_a, None).await;
    seed_weekly_minutes_contract(&pool, &w, w.in_a, 840).await;

    let confirmed = open_and_confirm_exit(&w, w.in_a).await;
    let pkg = &confirmed["settlement_package"];
    assert_eq!(pkg["status"], "NEEDS_SOURCE");
    assert!(pkg["severance_pay_won"].is_null());
    assert!(
        pkg["missing_source_fields"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f == "hire_date")
    );
    assert!(
        pkg["statutory_basis"]["severance_eligibility"].is_null(),
        "no service, no eligibility decision: {}",
        pkg["statutory_basis"]["severance_eligibility"]
    );
    let decisions: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE action = 'employee.exit.severance_eligibility'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(decisions, 0);
}

#[path = "exit_severance_weekly_hours/history.rs"]
mod history;
#[path = "exit_severance_weekly_hours/rehire.rs"]
mod rehire;
