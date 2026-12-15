// SPDX-License-Identifier: LicenseRef-Proprietary
//! The minimum-wage check takes the contract's recorded working day over the contract wage's stored
//! monthly standard hours, and names which it used.
use crate::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_minimum_wage_check_takes_the_contracts_working_day_over_the_stored_hours(
    owner_pool: PgPool,
) {
    let pool = runtime_role_pool(&owner_pool).await;
    let keys = keys();
    let org = OrgId::one();
    let actor = UserId::new();
    seed_org(&owner_pool, *org.as_uuid()).await;
    seed_user(&owner_pool, actor, *org.as_uuid(), "EXECUTIVE").await;
    pay_view::grant_manage(&owner_pool, org, actor, None).await;
    let employee = seed_employee(&owner_pool, *org.as_uuid(), "Synthetic worker").await;
    let token = bearer(&owner_pool, &keys, actor, org, "EXECUTIVE").await;
    let created = post(
        app(pool.clone(), &keys),
        &format!("/api/v1/payroll/employees/{employee}/contract-wages"),
        &token,
        json!({"effective_from":"2025-03-02","wage_kind":"MONTHLY","amount_won":3_000_000,
            "monthly_standard_hours":209,"source_note":"Synthetic contract"}),
    )
    .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.json);
    let uri = format!(
        "/api/v1/payroll/employees/{employee}/payslip-draft?period=2026-07&pay_date=2026-08-10"
    );
    let draft = || get(app(pool.clone(), &keys), &uri, &token);

    // No working day recorded: the stored hours stand, as before.
    let body = draft().await.json;
    let check = &body["minimum_wage_check"];
    assert_eq!(check["monthly_standard_hours"], 209, "{body}");
    assert_eq!(check["monthly_standard_hours_source"], "CONTRACT_WAGE");

    // A contract that ended before the period end records its working day: it is not in force.
    let (org_id, by) = (*org.as_uuid(), *actor.as_uuid());
    contract(
        &owner_pool,
        (org_id, employee, by),
        ("FIXED_TERM", "2025-03-02", Some("2026-06-30")),
        FOUR_EIGHT_HOUR_DAYS,
    )
    .await;
    let body = draft().await.json;
    assert_eq!(
        body["minimum_wage_check"]["monthly_standard_hours"], 209,
        "{body}"
    );
    assert_eq!(
        body["minimum_wage_check"]["monthly_standard_hours_source"],
        "CONTRACT_WAGE"
    );

    // Its renewal from 2026-07-01 is the one contract in force. Four 8-hour days and an 8-hour paid
    // weekly holiday: 2400 × 365 / 5040 = 173.8, so 174 hours.
    contract(
        &owner_pool,
        (org_id, employee, by),
        ("OPEN_ENDED", "2026-07-01", None),
        FOUR_EIGHT_HOUR_DAYS,
    )
    .await;
    let body = draft().await.json;
    let check = &body["minimum_wage_check"];
    assert_eq!(check["monthly_standard_hours"], 174, "{body}");
    assert_eq!(
        check["monthly_standard_hours_source"],
        "CONTRACT_WORKING_DAY"
    );
    // 3,000,000 ÷ 173.8 exact hours (3,000,000 × 5040 / 876,000), not ÷ 174.
    assert_eq!(check["effective_hourly_won"], 17_260);
    // The stored contract wage is the record as kept; the client compares the two.
    assert_eq!(body["contract"]["monthly_standard_hours"], 209);
}

/// Weekly, daily and paid weekly minutes, and working days a week.
type Schedule = (i32, i32, i32, i32);
const FOUR_EIGHT_HOUR_DAYS: Schedule = (1920, 480, 480, 4);

/// The minimum wage is a floor: its check divides by the contract's exact hours, never by the rounded
/// figure it shows, which would pass a wage below the floor whenever the hours round down.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_minimum_wage_check_divides_by_the_exact_contract_hours_not_the_rounded_label(
    owner_pool: PgPool,
) {
    let pool = runtime_role_pool(&owner_pool).await;
    let keys = keys();
    let org = OrgId::one();
    let actor = UserId::new();
    seed_org(&owner_pool, *org.as_uuid()).await;
    seed_user(&owner_pool, actor, *org.as_uuid(), "EXECUTIVE").await;
    pay_view::grant_manage(&owner_pool, org, actor, None).await;
    let employee = seed_employee(&owner_pool, *org.as_uuid(), "Synthetic worker").await;
    let token = bearer(&owner_pool, &keys, actor, org, "EXECUTIVE").await;
    // 10,320 won (the 2026 floor) × 104 hours.
    let created = post(
        app(pool.clone(), &keys),
        &format!("/api/v1/payroll/employees/{employee}/contract-wages"),
        &token,
        json!({"effective_from":"2025-03-02","wage_kind":"MONTHLY","amount_won":1_073_280,
            "monthly_standard_hours":104,"source_note":"Synthetic contract"}),
    )
    .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.json);
    // Five 4-hour days and 4 paid hours a week: 1440 × 365 / 5040 = 104.29 hours, shown as 104.
    let (org_id, by) = (*org.as_uuid(), *actor.as_uuid());
    let schedule = (1200, 240, 240, 5);
    contract(
        &owner_pool,
        (org_id, employee, by),
        ("OPEN_ENDED", "2025-03-02", None),
        schedule,
    )
    .await;
    let uri = format!(
        "/api/v1/payroll/employees/{employee}/payslip-draft?period=2026-07&pay_date=2026-08-10"
    );
    let body = get(app(pool.clone(), &keys), &uri, &token).await.json;
    let check = &body["minimum_wage_check"];
    assert_eq!(check["monthly_standard_hours"], 104, "{body}");
    assert_eq!(
        check["monthly_standard_hours_source"],
        "CONTRACT_WORKING_DAY"
    );
    // 1,073,280 ÷ 104.29 = 10,291.7: under the floor, though 1,073,280 ÷ 104 is exactly on it.
    assert_eq!(check["effective_hourly_won"], 10_291, "{body}");
    assert_eq!(check["passes"], false, "{body}");
    assert!(
        body["blockers"]
            .as_array()
            .unwrap()
            .contains(&json!("MINIMUM_WAGE_BELOW_FLOOR")),
        "{body}"
    );
}

async fn contract(
    pool: &PgPool,
    (org, employee, by): (Uuid, Uuid, Uuid),
    (kind, start, end): (&str, &str, Option<&str>),
    (weekly, daily, paid, days): Schedule,
) {
    sqlx::query(
        "INSERT INTO employee_contracts(org_id,employee_id,created_by,command_id,kind,start_date,end_date,wage_won,pay_unit,weekly_minutes,daily_minutes,scheduled_days_per_week,weekly_paid_minutes) \
         VALUES($1,$2,$3,gen_random_uuid(),$4,$5::date,$6::date,3000000,'MONTHLY',$7,$8,$9,$10)",
    )
    .bind(org)
    .bind(employee)
    .bind(by)
    .bind(kind)
    .bind(start)
    .bind(end)
    .bind(weekly)
    .bind(daily)
    .bind(days)
    .bind(paid)
    .execute(pool)
    .await
    .unwrap();
}
