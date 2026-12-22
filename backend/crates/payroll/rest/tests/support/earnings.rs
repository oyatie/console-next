// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn computes_earnings_and_refuses_mismatched_or_downgraded_sources(pool: PgPool) {
    let keys = Keys::generate();
    let rt = runtime_role_pool(&pool).await;
    let org = OrgId::one();
    seed_org(&pool, org).await;
    let actor = seed_user(&pool, org, "EXECUTIVE", None).await;
    pay_view::grant_manage(&pool, org, actor, None).await;
    let token = keys.token(&pool, actor, org, "EXECUTIVE").await;
    let employee = seed_employee(&pool, org, "Hourly").await;
    let run = seed_run(&pool, org, actor).await;
    sqlx::query(
        "INSERT INTO payroll_draft_lines (org_id,run_id,employee_id,employee_source_key,
        employee_display_name,employee_company,attendance_event_count)
        VALUES ($1,$2,$3,'emp-hourly','Hourly','SAE',1)",
    )
    .bind(org.as_uuid())
    .bind(run)
    .bind(employee)
    .execute(&pool)
    .await
    .unwrap();
    seed_period_lock(&pool, org).await;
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
    let path = format!("/api/v1/payroll/runs/{run}/wage-sources");
    let post = |row: Value| {
        send(
            &rt,
            &keys,
            "POST",
            &path,
            &token,
            Some(json!({"wage_sources":[row]})),
        )
    };
    let row = json!({"employee_id": employee, "expected_revision":0,"source_ref":"TIME-01",
        "payroll":{"earnings":{"subtotal_rounding":"EXACT","items":[
            {"bucket":"BASE","code":"hourly","rate_won":15000,"supplement_won":0,
                "divisor":1,"units_micros":190500000,"factor_bps":10000,"rounding":"EXACT"},
            {"bucket":"ALLOWANCE","code":"position","rate_won":142500,"supplement_won":0,
                "divisor":1,"units_micros":1000000,"factor_bps":10000,"rounding":"EXACT"}]},
            "nts_tax_row":{"table_version":"verified-june","monthly_income_tax_won":74350,"local_income_tax_won":7430}}});
    for key in [
        "monthly_gross_pay_won",
        "base_pay_won",
        "overtime_pay_won",
        "meal_allowance_won",
    ] {
        let mut wrong = row.clone();
        wrong["payroll"][key] = json!(1);
        let (status, detail) = post(wrong).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{detail}");
    }
    let mut duplicate = row.clone();
    duplicate["payroll"]["earnings"]["items"][1]["code"] = json!("hourly");
    assert_eq!(post(duplicate).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    let mut control = row.clone();
    control["payroll"]["monthly_gross_pay_won"] = json!(3000000);
    for source in [row.clone(), control.clone()] {
        let (status, detail) = post(source).await;
        assert_eq!(status, StatusCode::OK, "{detail}");
        assert_eq!(detail["lines"][0]["wage_source_revision"], 1);
    }
    let (figures, gross, base, net, deductions): (Value, i64, i64, i64, i64) = sqlx::query_as(
        "SELECT w.figures,c.gross_won,c.base_pay_won,c.net_won,c.total_deductions_won
         FROM payroll_current_line_calculations c JOIN payroll_wage_sources w
           ON (w.run_id,w.org_id)=(c.run_id,c.org_id) WHERE c.run_id=$1",
    )
    .bind(run)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((gross, base), (3_000_000, 2_857_500));
    assert_eq!(net, gross - deductions);
    assert_eq!(figures["earnings"], row["payroll"]["earnings"]);
    assert_eq!(figures["allowance_won"], 142500);
    assert_eq!(figures["earnings_version"], 1);
    control["expected_revision"] = json!(1);
    control["payroll"]
        .as_object_mut()
        .unwrap()
        .remove("earnings");
    assert_eq!(post(control).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM payroll_wage_sources WHERE run_id=$1")
            .bind(run)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(count, 1);
    let mut check = row;
    check["expected_revision"] = json!(1);
    let before: i64 =
        sqlx::query_scalar("SELECT count(*) FROM payroll_line_calculations WHERE run_id=$1")
            .bind(run)
            .fetch_one(&pool)
            .await
            .unwrap();
    for (g, d, n) in [
        (gross, deductions + 1, net - 1),
        (gross + 1, deductions, net + 1),
        (gross, deductions, net - 1),
    ] {
        check["payroll"]["expected_register"] =
            json!({"gross_won":g,"deductions_won":d,"net_won":n});
        let (status, detail) = post(check.clone()).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{detail}");
        assert_eq!(detail["error"]["code"], "payroll_register_mismatch");
        assert_eq!(detail["error"]["details"]["employee_id"], json!(employee));
    }
    let after: i64 =
        sqlx::query_scalar("SELECT count(*) FROM payroll_line_calculations WHERE run_id=$1")
            .bind(run)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        before, after,
        "a difference must roll back the entire calculation"
    );
    check["payroll"]["expected_register"] =
        json!({"gross_won":gross,"deductions_won":deductions,"net_won":net});
    let (status, detail) = post(check.clone()).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["lines"][0]["wage_source_revision"], 2);
    check["expected_revision"] = json!(2);
    // A pair of offsetting errors leaves every headline unchanged.
    let mut detailed = check.clone();
    detailed["payroll"]["expected_register"]["deductions"] = json!({
        "national_pension_won":142500,"health_insurance_won":107850,"long_term_care_won":14170,
        "employment_insurance_won":27000,"income_tax_won":74350,"local_income_tax_won":7430,
        "provisional_settlement_won":0,"other_deductions_won":0,
    });
    let mut different = detailed.clone();
    different["payroll"]["expected_register"]["deductions"]["income_tax_won"] = json!(74349);
    different["payroll"]["expected_register"]["deductions"]["local_income_tax_won"] = json!(7431);
    let (status, detail) = post(different).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{detail}");
    assert_eq!(
        detail["error"]["code"],
        "payroll_register_deductions_mismatch"
    );
    assert_eq!(detail["error"]["details"]["employee_id"], json!(employee));
    let (status, detail) = post(detailed.clone()).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["lines"][0]["wage_source_revision"], 3);
    check["expected_revision"] = json!(3);
    assert_eq!(
        post(check.clone()).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    check["payroll"]
        .as_object_mut()
        .unwrap()
        .remove("expected_register");
    assert_eq!(post(check).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    // The same quantity in minutes. Recompute it and freeze the new version.
    let mut minutes = detailed;
    minutes["expected_revision"] = json!(3);
    minutes["payroll"]["earnings"]["items"][0]["units_micros"] = json!(11430000000_u64);
    minutes["payroll"]["earnings"]["items"][0]["units_divisor"] = json!(0);
    assert_eq!(
        post(minutes.clone()).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    minutes["payroll"]["earnings"]["items"][0]["units_divisor"] = json!(60);
    for _ in 0..2 {
        let (status, detail) = post(minutes.clone()).await;
        assert_eq!(status, StatusCode::OK, "{detail}");
        assert_eq!(detail["lines"][0]["gross_won"], 3_000_000);
        assert_eq!(detail["lines"][0]["wage_source_revision"], 4);
    }
    let version:i32=sqlx::query_scalar("SELECT (figures->>'earnings_version')::int FROM payroll_wage_sources WHERE run_id=$1 AND revision=4")
        .bind(run).fetch_one(&pool).await.unwrap();
    assert_eq!(version, 2);
    // Add one hour and exclude the same time. Gross and deductions stay
    // identical, but the reference and signed adjustment must survive replay.
    let mut adjusted = minutes;
    adjusted["expected_revision"] = json!(4);
    let items = adjusted["payroll"]["earnings"]["items"]
        .as_array_mut()
        .unwrap();
    items[0]["units_micros"] = json!(191_500_000_u64 * 60);
    items.push(
        json!({"bucket":"BASE","code":"unworked","time_offset_for":"hourly",
        "rate_won":15000,"supplement_won":0,"divisor":1,"units_micros":1000000,
        "factor_bps":10000,"rounding":"EXACT"}),
    );
    adjusted["payroll"]
        .as_object_mut()
        .unwrap()
        .remove("base_pay_won");
    assert_eq!(
        post(adjusted.clone()).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    adjusted["payroll"]["base_pay_won"] = json!(2_857_501);
    assert_eq!(
        post(adjusted.clone()).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    adjusted["payroll"]["base_pay_won"] = json!(2_857_500);
    let mut wrong = adjusted.clone();
    wrong["payroll"]["earnings"]["items"][2]["time_offset_for"] = json!("position");
    assert_eq!(post(wrong).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    // An hour paid at 15,000 won is never taken back at another rate.
    let mut dearer = adjusted.clone();
    dearer["payroll"]["earnings"]["items"][2]["rate_won"] = json!(20000);
    dearer["payroll"]["base_pay_won"] = json!(2_852_500);
    let (status, detail) = post(dearer).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{detail}");
    assert_eq!(detail["error"]["code"], "payroll_time_rate_mismatch");
    assert_eq!(
        detail["error"]["details"],
        json!({"employee_id":employee,"employee_display_name":"Hourly","earning_code":"unworked"})
    );
    for _ in 0..2 {
        let (status, detail) = post(adjusted.clone()).await;
        assert_eq!(status, StatusCode::OK, "{detail}");
        assert_eq!(detail["lines"][0]["wage_source_revision"], 5);
        assert_eq!(detail["lines"][0]["gross_won"], gross);
    }
    let (version, issued): (i32, Value) = sqlx::query_as(
        "SELECT (w.figures->>'earnings_version')::int,plc.earning_items
         FROM payroll_current_line_calculations c JOIN payroll_line_calculations plc
            ON (plc.org_id,plc.run_id,plc.line_id,plc.version)=(c.org_id,c.run_id,c.line_id,c.version)
         JOIN payroll_wage_sources w
            ON (w.run_id,w.org_id)=(c.run_id,c.org_id) WHERE c.run_id=$1 AND w.revision=5"
    ).bind(run).fetch_one(&pool).await.unwrap();
    assert_eq!(version, 3);
    assert_eq!(
        issued[1],
        json!({"bucket":"BASE","codes":["unworked"],"amount_won":-15000,
        "time_offset_for":"hourly"})
    );

    // Before deciding, the approver reads every item with the rate and time it was paid at.
    let submit = format!("/api/v1/payroll/runs/{run}/submit");
    let (status, detail) = send(&rt, &keys, "POST", &submit, &token, None).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    let approver = seed_user(&pool, org, "EXECUTIVE", None).await;
    pay_view::grant_manage(&pool, org, approver, None).await;
    let approver_token = keys.token(&pool, approver, org, "EXECUTIVE").await;
    let path = format!("/api/v1/payroll/runs/{run}");
    let (status, detail) = send(&rt, &keys, "GET", &path, &approver_token, None).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["run"]["status"], "SUBMITTED");
    let source = &adjusted["payroll"]["earnings"]["items"];
    assert_eq!(
        detail["lines"][0]["earning_items"],
        json!([
            {"bucket":"BASE","codes":["hourly"],"amount_won":2_872_500,"items":[source[0]]},
            {"bucket":"BASE","codes":["unworked"],"amount_won":-15_000,"time_offset_for":"hourly",
             "items":[source[2]]},
            {"bucket":"ALLOWANCE","codes":["position"],"amount_won":142_500,"items":[source[1]]}
        ])
    );
}
