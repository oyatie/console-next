// SPDX-License-Identifier: LicenseRef-Proprietary
//! The ordinary daily wage behind the severance floor and notice pay comes from the contract's own schedule.
use super::*;

async fn contract(pool: &PgPool, w: &World, paid_minutes: Option<i32>) {
    sqlx::query("INSERT INTO employee_contracts(org_id,employee_id,created_by,command_id,kind,start_date,wage_won,pay_unit,weekly_minutes,daily_minutes,scheduled_days_per_week,weekly_paid_minutes) VALUES($1,$2,$3,gen_random_uuid(),'OPEN_ENDED','2024-10-13',3000000,'MONTHLY',1920,480,4,$4)")
        .bind(w.org).bind(w.in_a).bind(w.hr_one).bind(paid_minutes).execute(pool).await.unwrap();
}

async fn draft(w: &World, id: Uuid) -> Result<Value, HrError> {
    w.hr.draft_exit_approval(
        w.hr(w.hr_one),
        id,
        serde_json::from_value(json!({"submit":false,"settlement_input":wage_input()})).unwrap(),
    )
    .await
    .map(|case| serde_json::to_value(case).unwrap()["settlement_package"].clone())
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_recorded_four_day_schedule_sets_the_daily_wage_and_says_where_it_came_from(
    pool: PgPool,
) {
    let (w, c) = prepared(&pool, "2024-10-13", "2026-10-13").await;
    let id = c["id"].as_str().unwrap().parse().unwrap();
    // No contract schedule: the standard 40-hour week, named as an assumption.
    let p = draft(&w, id).await.unwrap();
    assert_eq!(p["ordinary_daily_wage_won"], 114_832);
    assert_eq!(p["daily_wage_basis"], "STANDARD_WEEK_ASSUMED");
    assert_eq!(
        p["statutory_basis"]["ordinary_daily_wage"],
        json!({"basis":"STANDARD_WEEK_ASSUMED","daily_minutes":480,"monthly_standard_hours":209})
    );
    // Recorded through the contract writer, as a tenant records it.
    let four_days = json!({"kind":"OPEN_ENDED","start_date":"2024-10-13","wage_won":3_000_000,
        "pay_unit":"MONTHLY","weekly_minutes":1920,"daily_minutes":480,
        "scheduled_days_per_week":4,"weekly_paid_minutes":480});
    w.hr.record_contract(
        w.hr(w.hr_one),
        w.in_a,
        Uuid::new_v4(),
        serde_json::from_value(four_days).unwrap(),
    )
    .await
    .unwrap();
    let p = draft(&w, id).await.unwrap();
    // 3,000,000 × 8 / 174: the ordinary floor (137,931 a day) now governs over the 100,000 average.
    assert_eq!(p["ordinary_daily_wage_won"], 137_931);
    assert_eq!(p["statutory_daily_wage_milliwon"], 137_931_000);
    assert_eq!(p["daily_wage_basis"], "CONTRACT");
    let day = json!({"basis":"CONTRACT","daily_minutes":480,"monthly_standard_hours":174});
    assert_eq!(p["statutory_basis"]["ordinary_daily_wage"], day);
    // The filed documents say which working day the daily wage came from, too.
    for document in ["insurance_loss_payload", "approval_payload"] {
        assert_eq!(
            p[document]["ordinary_wage_basis"]["daily_wage"], day,
            "{document}"
        );
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_partial_schedule_or_an_ambiguous_history_refuses_the_settlement_without_writes(
    pool: PgPool,
) {
    let (w, c) = prepared(&pool, "2024-10-13", "2026-10-13").await;
    let id: Uuid = c["id"].as_str().unwrap().parse().unwrap();
    contract(&pool, &w, None).await;
    let package = || {
        sqlx::query_scalar::<_, Value>(
            "SELECT to_jsonb(p) FROM employee_exit_settlement_packages p WHERE exit_case_id=$1",
        )
        .bind(id)
        .fetch_one(&pool)
    };
    let before = package().await.unwrap();
    for code in ["contract_schedule_incomplete", "contract_terms_ambiguous"] {
        let error = draft(&w, id).await.unwrap_err();
        assert_eq!(error.code, code);
        assert_eq!(error.status, http::StatusCode::CONFLICT);
        assert_eq!(package().await.unwrap(), before, "{code}");
        // A second contract over the same dates makes the history ambiguous.
        contract(&pool, &w, Some(480)).await;
    }
}
