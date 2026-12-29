// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

#[path = "flat_sources.rs"]
mod flat_sources;

#[path = "annual_issued.rs"]
mod annual_issued;
#[path = "earnings.rs"]
mod earnings;
#[path = "register_mismatch.rs"]
mod register_mismatch;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn verified_sources_are_run_scoped_revisioned_and_atomic(pool: PgPool) {
    let keys = Keys::generate();
    let rt = runtime_role_pool(&pool).await;
    let org = OrgId::one();
    seed_org(&pool, org).await;
    let actor = seed_user(&pool, org, "EXECUTIVE", None).await;
    pay_view::grant_manage(&pool, org, actor, None).await;
    let token = keys.token(&pool, actor, org, "EXECUTIVE").await;
    let employee = seed_employee(&pool, org, "Alice").await;
    let run = seed_run(&pool, org, actor).await;
    sqlx::query(
        "INSERT INTO payroll_draft_lines (org_id,run_id,employee_id,employee_source_key,
        employee_display_name,employee_company,attendance_event_count)
        VALUES ($1,$2,$3,'emp-a','Alice','SAE',1)",
    )
    .bind(org.as_uuid())
    .bind(run)
    .bind(employee)
    .execute(&pool)
    .await
    .unwrap();
    seed_period_lock(&pool, org).await;
    let path = format!("/api/v1/payroll/runs/{run}/wage-sources");
    let row = json!({"employee_id": employee, "expected_revision":0,"source_ref":"PAY-JUNE-A",
        "payroll":{"monthly_gross_pay_won":3000000,"base_pay_won":3000000,
        "nts_tax_row":{"table_version":"verified-june","monthly_income_tax_won":74350,"local_income_tax_won":7430}}});
    let batch = |rows: Vec<Value>| Some(json!({"wage_sources":rows}));
    let post = |body| send(&rt, &keys, "POST", &path, &token, body);
    assert_eq!(post(batch(vec![row.clone()])).await.0, StatusCode::CONFLICT);
    let (status, detail) = send(
        &rt,
        &keys,
        "POST",
        &format!("/api/v1/payroll/runs/{run}/close-attendance"),
        &token,
        Some(json!({"attest":true})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    let member = seed_user(&pool, org, "MEMBER", Some(employee)).await;
    let member_token = keys.token(&pool, member, org, "MEMBER").await;
    let (denied, _) = send(
        &rt,
        &keys,
        "POST",
        &path,
        &member_token,
        batch(vec![row.clone()]),
    )
    .await;
    assert!(matches!(
        denied,
        StatusCode::FORBIDDEN | StatusCode::NOT_FOUND
    ));
    let mut absent = row.clone();
    absent["employee_id"] = json!(Uuid::new_v4());
    for invalid in [row.clone(), absent] {
        let (status, detail) = post(batch(vec![row.clone(), invalid])).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{detail}");
    }
    let count = || {
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM payroll_wage_sources WHERE run_id=$1")
            .bind(run)
            .fetch_one(&pool)
    };
    assert_eq!(count().await.unwrap(), 0);
    for _ in 0..2 {
        let (status, detail) = post(batch(vec![row.clone()])).await;
        assert_eq!(status, StatusCode::OK, "{detail}");
        assert_eq!(detail["lines"][0]["wage_source_revision"], 1);
        assert_eq!(detail["lines"][0]["wage_source_ref"], "PAY-JUNE-A");
        assert_eq!(detail["lines"][0]["net_won"], 2626700);
        assert_eq!(detail["lines"][0]["base_pay_won"], 3000000);
    }
    let mut negative_net = row.clone();
    negative_net["expected_revision"] = json!(1);
    negative_net["payroll"]["nts_tax_row"]["monthly_income_tax_won"] = json!(3000001);
    assert_eq!(
        post(batch(vec![negative_net])).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(count().await.unwrap(), 1);
    let mut correction = row.clone();
    correction["source_ref"] = json!("PAY-JUNE-B");
    let (status, outdated) = post(batch(vec![correction.clone()])).await;
    assert_eq!(status, StatusCode::CONFLICT, "{outdated}");
    assert_eq!(outdated["error"]["code"], "payroll_source_outdated");
    correction["expected_revision"] = json!(1);
    let (status, detail) = post(batch(vec![correction])).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["lines"][0]["wage_source_revision"], 2);
    assert_eq!(count().await.unwrap(), 2);
    let verifiers: Vec<Uuid> =
        sqlx::query_scalar("SELECT DISTINCT verified_by FROM payroll_wage_sources WHERE run_id=$1")
            .bind(run)
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(verifiers, vec![*actor.as_uuid()]);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM payroll_wage_sources")
            .fetch_one(&rt)
            .await
            .unwrap(),
        0
    );
    let mut declared = row.clone();
    declared["expected_revision"] = json!(2);
    declared["source_ref"] = json!("MONTHLY-DECLARATION");
    declared["payroll"]["resident_monthly_annex"] = json!({
        "withholding_wage_won":3000000,"family_count":3,"children_8_to_20":1,
        "election_percent":100,"secondary_workplace":false,"local_discard_sub_ten_won":true
    });
    assert_eq!(
        post(batch(vec![declared.clone()])).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    declared["payroll"]
        .as_object_mut()
        .unwrap()
        .remove("nts_tax_row");
    let mut meal = declared.clone();
    meal["payroll"]["base_pay_won"] = json!(2800000);
    meal["payroll"]["meal_allowance_won"] = json!(200000);
    assert_eq!(
        post(batch(vec![meal.clone()])).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(count().await.unwrap(), 2);
    // The same source with an explicit fully taxable basis is consistent.
    meal["payroll"]["taxable_won"] = json!(3000000);
    declared = meal;
    let mut invalid_family = declared.clone();
    invalid_family["payroll"]["resident_monthly_annex"]["family_count"] = json!(0);
    assert_eq!(
        post(batch(vec![invalid_family])).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    for _ in 0..2 {
        let (status, detail) = post(batch(vec![declared.clone()])).await;
        assert_eq!(status, StatusCode::OK, "{detail}");
        assert_eq!(detail["lines"][0]["wage_source_revision"], 3);
    }
    let figures: Value = sqlx::query_scalar(
        "SELECT figures FROM payroll_wage_sources WHERE run_id=$1 AND revision=3",
    )
    .bind(run)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(figures["nts_tax_row"]["monthly_income_tax_won"], 11110);
    assert_eq!(figures["nts_tax_row"]["local_income_tax_won"], 1110);
    assert_eq!(figures["resident_monthly_annex"]["children_8_to_20"], 1);
    let (paid_tax, version, source_url): (i64, String, String) = sqlx::query_as(
        "SELECT (d->>'amount_won')::bigint, c.tax_table_version, d->>'source_url' FROM payroll_line_calculations c
         CROSS JOIN LATERAL jsonb_array_elements(c.deductions) d WHERE c.run_id=$1 AND d->>'code'='INCOME_TAX'
         ORDER BY c.version DESC LIMIT 1"
    ).bind(run).fetch_one(&pool).await.unwrap();
    assert_eq!(paid_tax, 11110);
    assert_eq!(source_url, figures["annex_source_url"].as_str().unwrap());
    assert_eq!(
        version,
        figures["nts_tax_row"]["table_version"].as_str().unwrap()
    );
    let (status, detail) = send(
        &rt,
        &keys,
        "POST",
        &format!("/api/v1/payroll/runs/{run}/submit"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(post(batch(vec![row])).await.0, StatusCode::CONFLICT);
    assert_eq!(count().await.unwrap(), 3);
}
