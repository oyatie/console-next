// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! A retroactive pay adjustment is money: resending it under the same
//! Idempotency-Key (a lost response, a retried click) must not record it twice.
#[path = "support/approvals.rs"]
mod fixtures;
#[allow(dead_code)]
#[path = "../../test-support/org_change_fixtures.rs"]
mod grants;
#[path = "support/http.rs"]
mod http;
#[path = "../../crates/payroll/rest/tests/fixtures/pay_view.rs"]
mod pay_view;
#[path = "../../test-support/person_fixtures.rs"]
mod people;

use ::http::StatusCode;
use console_kernel_core::OrgId;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

async fn retro_rows(pool: &PgPool, run: Uuid) -> (i64, i64) {
    sqlx::query_as(
        "SELECT count(*), COALESCE(SUM(delta_base_won + delta_overtime_won + delta_other_taxable_won \
         + delta_nontaxable_won), 0)::bigint FROM payroll_retro_adjustments WHERE run_id = $1",
    )
    .bind(run)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// A tenant whose operator may manage pay, and a calculated run with one employee line.
async fn seed(pool: &PgPool) -> (Uuid, console_kernel_core::UserId, Uuid, Uuid) {
    let (org, operator) = http::tenant(pool, &["SUPER_ADMIN"]).await;
    pay_view::grant_manage(pool, OrgId::from_uuid(org), operator, None).await;
    let run =
        fixtures::payroll_run(pool, org, *operator.as_uuid(), "CALCULATED", "Retro test").await;
    let employee: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (birth_date, org_id, company, name, employee_number, employment_status, \
         source_filename, source_sheet, source_row, source_key) \
         VALUES ('1990-01-01', $1, 'Synthetic Co.', 'Kim Synthetic', 'E-2001', 'ACTIVE', 'seed.xlsx', 'S1', 1, gen_random_uuid()::text) \
         RETURNING id",
    )
    .bind(org)
    .fetch_one(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO payroll_draft_lines (org_id, run_id, employee_id, employee_source_key, \
         employee_display_name, employee_company, gross_pay_source_present, net_pay_source_present, \
         bank_account_registered, nts_tax_row_status, calculation_status) \
         VALUES ($1, $2, $3, 'e-2001', 'Kim Synthetic', 'Synthetic Co.', true, true, true, 'VERIFIED_SOURCE_ROW', 'READY_FOR_REVIEW')",
    )
    .bind(org)
    .bind(run)
    .bind(employee)
    .execute(pool)
    .await
    .unwrap();
    (org, operator, run, employee)
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_replayed_retro_adjustment_is_recorded_once(pool: PgPool) {
    let (org, operator, run, employee) = seed(&pool).await;
    let ctx = fixtures::released(
        &pool,
        org,
        operator,
        &["SUPER_ADMIN"],
        None,
        "payroll-retro",
    )
    .await;
    let uri = format!("/api/v1/payroll/runs/{run}/retro-adjustments");
    let body = json!({
        "employee_id": employee,
        "source_period": "2026-10",
        "source_period_end": "2026-10",
        "reason": "Backdated raise",
        "delta_base_won": 3_000_000,
    });
    let (status, created) = ctx.call("POST", &uri, Some(body.clone())).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(retro_rows(&pool, run).await, (1, 3_000_000));

    let (status, replay) = ctx.retry("POST", &uri, Some(body.clone())).await;
    assert!(
        status == StatusCode::CONFLICT || replay["id"] == created["id"],
        "a replay answers the first outcome, never a new row: {status} {replay}"
    );
    assert_eq!(retro_rows(&pool, run).await, (1, 3_000_000), "paid once");

    let mut changed = body.clone();
    changed["delta_base_won"] = json!(4_000_000);
    let (status, reuse) = ctx.retry("POST", &uri, Some(changed)).await;
    assert!(
        status.is_client_error(),
        "a reused key with another body is refused: {reuse}"
    );
    assert_eq!(retro_rows(&pool, run).await, (1, 3_000_000));

    let (status, second) = ctx.call("POST", &uri, Some(body)).await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "a fresh intent records again: {second}"
    );
    assert_eq!(retro_rows(&pool, run).await, (2, 6_000_000));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_old_client_total_taxable_field_is_refused_not_dropped(pool: PgPool) {
    let (org, operator, run, employee) = seed(&pool).await;
    let ctx = fixtures::released(
        &pool,
        org,
        operator,
        &["SUPER_ADMIN"],
        None,
        "payroll-retro",
    )
    .await;
    let (status, body) = ctx
        .call(
            "POST",
            &format!("/api/v1/payroll/runs/{run}/retro-adjustments"),
            Some(json!({
                "employee_id": employee,
                "source_period": "2026-10",
                "reason": "Old client request",
                "delta_base_won": 500_000,
                "delta_taxable_won": 30_000,
            })),
        )
        .await;
    assert!(
        status.is_client_error() && status != StatusCode::NOT_FOUND,
        "{status} {body}"
    );
    assert_eq!(retro_rows(&pool, run).await, (0, 0));
}
