// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! The data check as served: payroll's own calendar dates a missing salary account.
use console_kernel_core::OrgId;
use http::StatusCode;
use serde_json::json;
use sqlx::PgPool;

#[path = "../../crates/payroll/rest/tests/fixtures/pay_view.rs"]
mod pay_access;
#[path = "support/http.rs"]
mod support;
use support::{ctx, employee_body, structure, tenant};

const ADMIN: &[&str] = &["SUPER_ADMIN"];

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_missing_account_is_due_on_the_pay_groups_next_payday(pool: PgPool) {
    let (org, owner) = tenant(&pool, ADMIN).await;
    pay_access::grant_manage(&pool, OrgId::from_uuid(org), owner, None).await;
    let admin = ctx(&pool, org, owner, ADMIN, None).await;
    let (entity, _, branch, unit) = structure(&admin).await;
    let (status, hired) = admin
        .call(
            "POST",
            "/api/v1/employees",
            Some(employee_body("E-1", &branch, &unit)),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{hired}");
    let (status, group) = admin
        .call(
            "POST",
            "/api/v1/payroll/pay-groups",
            Some(json!({
                "legal_entity_id": entity, "name": "Office",
                "pay_date_rule": {"day": "LAST_DAY", "month_offset": 0, "non_business_day": "PREVIOUS"},
                "base_period": {"start_day": "FIRST", "month_offset": 0},
                "variable_period": {"start_day": "FIRST", "month_offset": 0},
                "proration": "CALENDAR_DAYS", "channel": "ATTESTATION_ONLY", "sensitive": false,
                "pay_basis_allowed": ["MONTHLY"]
            })),
        )
        .await;
    assert!(status.is_success(), "{group}");

    let (status, health) = admin
        .call("GET", "/api/v1/hr/people/data-health", None)
        .await;
    assert_eq!(status, StatusCode::OK, "{health}");
    let account = health["work"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["field"] == "bank_account_missing")
        .unwrap();
    assert_eq!(
        (&account["step"], &account["pay_group"]),
        (&json!("PAYDAY"), &json!("Office")),
        "{account}"
    );
    assert!(account["due_in_days"].as_i64().unwrap() >= 0, "{account}");
}
