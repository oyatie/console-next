// SPDX-License-Identifier: LicenseRef-Proprietary
//! The facts of a profile without an employment type.

use serde_json::json;
use sqlx::PgPool;

use crate::fixture::{fixture, ops};

/// The page shows the pay and probation of a profile without a type, so both can be recorded there.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_profile_without_a_type_takes_pay_and_the_end_of_probation(pool: PgPool) {
    let f = fixture(pool, true).await;
    sqlx::query(
        "UPDATE employee_employment_profiles SET employment_type = NULL, \
           probation_end_date = '2026-11-30' WHERE employee_id = $1",
    )
    .bind(f.employee)
    .execute(&f.owner)
    .await
    .unwrap();
    let pay = ops(json!([
        { "op": "test", "path": "/employment/pay_unit", "value": null },
        { "op": "replace", "path": "/employment/pay_unit", "value": "MONTHLY" },
        { "op": "test", "path": "/employment/base_pay_won", "value": null },
        { "op": "replace", "path": "/employment/base_pay_won", "value": 3_100_000 }
    ]));
    f.hr.patch_employment_facts(f.principal.clone(), f.employee, pay)
        .await
        .unwrap();
    let request = serde_json::from_value(json!({
        "expected": [{ "path": "/employment/probation_end_date", "value": "2026-11-30" }]
    }))
    .unwrap();
    let after =
        f.hr.confirm_probation(f.principal.clone(), f.employee, request)
            .await
            .unwrap();
    let profile = after.pending_employment.unwrap();
    assert_eq!(profile.base_pay_won, Some(3_100_000));
    assert!(profile.employment_type.is_none() && profile.probation_confirmed_at.is_some());
}
