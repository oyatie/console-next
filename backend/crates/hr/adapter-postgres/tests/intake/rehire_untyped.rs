// SPDX-License-Identifier: LicenseRef-Proprietary
//! Rehiring a former employee whose profile has no employment type.

use super::*;

/// A profile without a type is no profile to the page: it asks for phone and pay, and they are kept.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_former_employee_without_a_type_keeps_the_phone_and_pay_asked_for(pool: PgPool) {
    let f = fixture(pool.clone()).await;
    let id = exited(&f, &pool, "untyped").await;
    sqlx::query(
        "UPDATE employee_employment_profiles SET employment_type = NULL, base_pay = NULL, \
           contract_end_date = '2025-12-31', probation_end_date = '2025-03-31' WHERE employee_id = $1",
    )
    .bind(id)
    .execute(&pool)
    .await
    .unwrap();
    let ask = |phone: Option<&str>, key: &str| RehireEmployeeRequest {
        phone: phone.map(Into::into),
        base_pay_won: Some(12_000),
        pay_unit: Some("HOURLY".into()),
        ..rehire(&f, key, kst_day(0))
    };
    let user = || f.principal.clone();
    let refused =
        f.hr.rehire_employee(user(), id, ask(None, "untyped-1"))
            .await;
    assert_eq!(refused.unwrap_err().status, 422);
    (f.hr
        .rehire_employee(user(), id, ask(Some("010-9999-8888"), "untyped-2")))
    .await
    .unwrap();
    let kept: serde_json::Value = sqlx::query_scalar(
        "SELECT jsonb_build_array(employment_type, phone_e164, base_pay_won, pay_unit, \
           contract_end_date, probation_end_date) \
         FROM employee_employment_profiles WHERE employee_id = $1",
    )
    .bind(id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        kept,
        serde_json::json!([
            "CONTRACT",
            "+821099998888",
            12_000,
            "HOURLY",
            kst_day(400),
            null
        ])
    );
}
