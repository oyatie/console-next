// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn missing_service_rule_refuses_even_with_full_wages_without_writes(pool: PgPool) {
    let (w, c) = prepared(&pool, "2024-10-13", "2026-10-13").await;
    sqlx::query("DELETE FROM statutory_rules WHERE code='SEVERANCE_MIN_SERVICE_YEARS'")
        .execute(&pool)
        .await
        .unwrap();
    let id = c["id"].as_str().unwrap().parse().unwrap();
    let before: Value = sqlx::query_scalar(
        "SELECT to_jsonb(p) FROM employee_exit_settlement_packages p WHERE exit_case_id=$1",
    )
    .bind(id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let mut tx = pool.begin().await.unwrap();
    let context = console_hr_adapter_postgres::exits::store::load_exit_case_context(
        &mut tx, w.org, id, false,
    )
    .await
    .unwrap();
    let input = serde_json::from_value(wage_input()).unwrap();
    let payable = console_hr_adapter_postgres::exits::settlement::build_settlement_calculation(
        &context,
        Some(&input),
        Some(1),
        None,
    )
    .unwrap();
    assert_eq!(payable.0, "READY_FOR_APPROVAL");
    assert!(payable.7.unwrap() > 0);
    let calculation = console_hr_adapter_postgres::exits::settlement::build_settlement_calculation(
        &context,
        Some(&input),
        None,
        None,
    )
    .unwrap();
    assert_eq!(calculation.0, "NEEDS_SOURCE");
    assert_eq!(calculation.7, None);
    assert!(calculation.8.contains(&"statutory_rules".to_owned()));
    tx.rollback().await.unwrap();
    for input in [Value::Null, wage_input()] {
        let error =
            w.hr.draft_exit_approval(
                w.hr(w.hr_one),
                id,
                serde_json::from_value(json!({"submit":false,"settlement_input":input})).unwrap(),
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, "severance_statutory_basis_unavailable");
        assert_eq!(error.status, http::StatusCode::CONFLICT);
        assert_eq!(error.errors.unwrap()[0].field, "effective_exit_date");
    }
    let after: Value = sqlx::query_scalar(
        "SELECT to_jsonb(p) FROM employee_exit_settlement_packages p WHERE exit_case_id=$1",
    )
    .bind(id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(after, before);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn zero_service_threshold_refuses_instead_of_calculating(pool: PgPool) {
    let (w, c) = prepared(&pool, "2024-10-13", "2026-10-13").await;
    sqlx::query("UPDATE statutory_rules SET value_num=0 WHERE code='SEVERANCE_MIN_SERVICE_YEARS'")
        .execute(&pool)
        .await
        .unwrap();
    let error =
        w.hr.draft_exit_approval(
            w.hr(w.hr_one),
            c["id"].as_str().unwrap().parse().unwrap(),
            serde_json::from_value(json!({"submit":false,"settlement_input":wage_input()}))
                .unwrap(),
        )
        .await
        .unwrap_err();
    assert_eq!(error.code, "severance_statutory_basis_unavailable");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn service_threshold_uses_exit_dated_register_row(pool: PgPool) {
    sqlx::query("UPDATE statutory_rules SET value_num=2 WHERE code='SEVERANCE_MIN_SERVICE_YEARS' AND effective_from <= DATE '2026-10-13' AND (effective_to_exclusive IS NULL OR DATE '2026-10-13' < effective_to_exclusive)")
        .execute(&pool).await.unwrap();
    sqlx::query("UPDATE statutory_rules SET effective_to_exclusive=DATE '2026-10-14' WHERE code='SEVERANCE_MIN_SERVICE_YEARS' AND effective_from=DATE '2026-07-01'")
        .execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO statutory_rules SELECT (jsonb_populate_record(NULL::statutory_rules,to_jsonb(r)||jsonb_build_object('effective_from','2026-10-14','effective_to_exclusive',NULL,'value_num',3))).* FROM statutory_rules r WHERE code='SEVERANCE_MIN_SERVICE_YEARS' AND effective_from=DATE '2026-07-01'")
        .execute(&pool).await.unwrap();
    let (_, c) = prepared(&pool, "2025-10-14", "2026-10-13").await;
    let eligibility = &c["settlement_package"]["statutory_basis"]["severance_eligibility"];
    assert_eq!(eligibility["outcome"], "NOT_ELIGIBLE");
    assert_eq!(eligibility["threshold"], json!({"num":2,"den":1}));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn historical_service_rule_covers_the_day_before_the_current_slice(pool: PgPool) {
    let gaps_or_overlaps: i64 = sqlx::query_scalar("SELECT count(*) FROM (SELECT day FROM generate_series(DATE '2005-12-01',DATE '2026-07-01',INTERVAL '1 day') day LEFT JOIN statutory_rules r ON r.code='SEVERANCE_MIN_SERVICE_YEARS' AND r.effective_from<=day AND (r.effective_to_exclusive IS NULL OR day<r.effective_to_exclusive) GROUP BY day HAVING count(r.code)<>1) invalid")
        .fetch_one(&pool).await.unwrap();
    assert_eq!(gaps_or_overlaps, 0);
    let (w, c) = prepared(&pool, "2026-06-30", "2026-06-30").await;
    let p = &c["settlement_package"];
    assert_eq!(p["status"], "READY_FOR_APPROVAL");
    assert_eq!(p["severance_pay_won"], 0);
    assert_eq!(
        p["statutory_basis"]["calculation_references"]["rules"][0]["effective_from"],
        "2025-11-11"
    );
    let id = c["id"].as_str().unwrap().parse().unwrap();
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role=replica")
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query("UPDATE employee_exit_cases SET effective_exit_date='2005-11-30' WHERE id=$1")
        .bind(id)
        .execute(tx.as_mut())
        .await
        .unwrap();
    let error =
        console_hr_adapter_postgres::exits::settlement_store::upsert_exit_settlement_package(
            &mut tx,
            w.org,
            id,
            Some(serde_json::from_value(wage_input()).unwrap()),
        )
        .await
        .unwrap_err();
    assert_eq!(error.code, "severance_statutory_basis_unavailable");
}
