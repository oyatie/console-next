// SPDX-License-Identifier: LicenseRef-Proprietary
//! Runs paid in 2027 compute from the carried-forward rows and say which lines used them.
use super::*;
use console_payroll_domain::earned_withholding::{MonthlyWithholdingFacts, earned_withholding};
use time::Date;

struct Paid2027 {
    run: Uuid,
    employee: Uuid,
    status: StatusCode,
    detail: Value,
}

async fn calculate(
    pool: &PgPool,
    keys: &Keys,
    token: &str,
    org: OrgId,
    period: (Date, Date),
    pay_date: Date,
) -> Paid2027 {
    let rt = runtime_role_pool(pool).await;
    let employee = seed_employee(pool, org, "Alice").await;
    // rls-arming: ok owner seeds the group's legal entity; requests use console_rt.
    let entity: Uuid = sqlx::query_scalar("INSERT INTO legal_entities (org_id,id,needs_confirmation,created_change_mode) VALUES ($1,gen_random_uuid(),true,'MIGRATION') RETURNING id")
        .bind(org.as_uuid()).fetch_one(pool).await.unwrap();
    // rls-arming: ok owner seeds the pay group the run belongs to.
    let group: Uuid = sqlx::query_scalar("INSERT INTO pay_groups (org_id,id,legal_entity_id,name,pay_date_rule,base_period,variable_period,proration,channel,sensitive,pay_basis_allowed) VALUES ($1,gen_random_uuid(),$2,'Monthly pay','{\"day\":\"LAST_DAY\",\"month_offset\":0,\"non_business_day\":\"PREVIOUS\"}','{\"start_day\":\"FIRST\",\"month_offset\":0}','{\"start_day\":16,\"month_offset\":-1}','CALENDAR_DAYS','ATTESTATION_ONLY',false,ARRAY['MONTHLY']) RETURNING id")
        .bind(org.as_uuid()).bind(entity).fetch_one(pool).await.unwrap();
    // rls-arming: ok owner seeds a run past attendance close, paid after the year boundary;
    // a pay group's roster comes from employment records this fixture does not build.
    let run: Uuid = sqlx::query_scalar("INSERT INTO payroll_draft_runs (org_id,pay_group_id,kind,attribution_month,pay_date,period_start,period_end,variable_period_start,variable_period_end,source_label,status) VALUES ($1,$2,'REGULAR',date_trunc('month',$3::date)::date,$4,$3,$5,$3,$5,'statutory-2027','ATTENDANCE_CLOSED') RETURNING id")
        .bind(org.as_uuid()).bind(group).bind(period.0).bind(pay_date).bind(period.1).fetch_one(pool).await.unwrap();
    sqlx::query(
        "INSERT INTO payroll_draft_lines (org_id,run_id,employee_id,employee_source_key,
        employee_display_name,employee_company,attendance_event_count)
        VALUES ($1,$2,$3,$4,'Alice','SAE',1)",
    )
    .bind(org.as_uuid())
    .bind(run)
    .bind(employee)
    .bind(format!("emp-{employee}"))
    .execute(pool)
    .await
    .unwrap();
    let row = json!({"employee_id": employee, "expected_revision": 0, "source_ref": "PAY-2027",
        "payroll": {"monthly_gross_pay_won": 3_000_000, "base_pay_won": 3_000_000,
            "resident_monthly_annex": {"withholding_wage_won": 3_000_000, "family_count": 1,
                "children_8_to_20": 0, "election_percent": 100, "secondary_workplace": false,
                "local_discard_sub_ten_won": false}}});
    let path = format!("/api/v1/payroll/runs/{run}/wage-sources");
    let (status, detail) = send(
        &rt,
        keys,
        "POST",
        &path,
        token,
        Some(json!({"wage_sources": [row]})),
    )
    .await;
    Paid2027 {
        run,
        employee,
        status,
        detail,
    }
}

async fn stored_codes(pool: &PgPool, run: Uuid) -> (Vec<String>, BTreeMap<String, i64>) {
    let (codes, deductions): (Vec<String>, Value) = sqlx::query_as(
        "SELECT provisional_rate_codes, deductions FROM payroll_line_calculations \
         WHERE run_id=$1 ORDER BY version DESC LIMIT 1",
    )
    .bind(run)
    .fetch_one(pool)
    .await
    .unwrap();
    let amounts = deductions
        .as_array()
        .unwrap()
        .iter()
        .map(|d| {
            (
                d["code"].as_str().unwrap().to_owned(),
                d["amount_won"].as_i64().unwrap(),
            )
        })
        .collect();
    (codes, amounts)
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_2027_run_calculates_marks_provisional_lines_and_issues_them(pool: PgPool) {
    let keys = Keys::generate();
    let org = OrgId::one();
    seed_org(&pool, org).await;
    let actor = seed_user(&pool, org, "EXECUTIVE", None).await;
    pay_view::grant_manage(&pool, org, actor, None).await;
    let token = keys.token(&pool, actor, org, "EXECUTIVE").await;

    let january = (date!(2027 - 01 - 01), date!(2027 - 01 - 31));
    let paid = calculate(&pool, &keys, &token, org, january, date!(2027 - 01 - 25)).await;
    assert_eq!(paid.status, StatusCode::OK, "{}", paid.detail);
    let (codes, amounts) = stored_codes(&pool, paid.run).await;
    assert_eq!(
        codes,
        ["HEALTH_INSURANCE", "LONG_TERM_CARE", "EMPLOYMENT_INSURANCE"]
    );
    let tax = earned_withholding(
        date!(2027 - 01 - 25),
        MonthlyWithholdingFacts {
            withholding_wage_won: 3_000_000,
            family_count: 1,
            children_8_to_20: 0,
            election_percent: 100,
            secondary_workplace: false,
            local_discard_sub_ten_won: false,
        },
    )
    .unwrap();
    let expected = [
        ("NATIONAL_PENSION", 150_000),
        ("HEALTH_INSURANCE", 107_850),
        ("LONG_TERM_CARE", 14_170),
        ("EMPLOYMENT_INSURANCE", 27_000),
        ("INCOME_TAX", tax.monthly_income_tax_won),
        ("LOCAL_INCOME_TAX", tax.local_income_tax_won),
    ];
    assert_eq!(
        amounts,
        BTreeMap::from(expected.map(|(c, w)| (c.to_owned(), w)))
    );
    let total: i64 = expected.iter().map(|(_, w)| w).sum();
    let line = &paid.detail["lines"][0];
    assert_eq!(line["net_won"], 3_000_000 - total, "{line}");

    // The issued payslip carries the codes, so the statement can label those lines.
    seed_user(&pool, org, "MEMBER", Some(paid.employee)).await;
    sqlx::query("UPDATE payroll_draft_runs SET status='PAID' WHERE id=$1")
        .bind(paid.run)
        .execute(&pool)
        .await
        .unwrap();
    register_release_gate(&pool, paid.run).await;
    let rt = runtime_role_pool(&pool).await;
    let issue = format!("/api/v1/payroll/runs/{}/issue-payslips", paid.run);
    let (status, issued) = send(&rt, &keys, "POST", &issue, &token, None).await;
    assert_eq!(status, StatusCode::OK, "{issued}");
    let payload: Value = sqlx::query_scalar(
        "SELECT payload FROM inbox_docs WHERE source_id=$1::text AND kind='payslip'",
    )
    .bind(paid.run)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        payload["provisional_rate_codes"],
        json!(["HEALTH_INSURANCE", "LONG_TERM_CARE", "EMPLOYMENT_INSURANCE"])
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_december_2026_run_paid_in_january_marks_only_employment_insurance(pool: PgPool) {
    let keys = Keys::generate();
    let org = OrgId::one();
    seed_org(&pool, org).await;
    let actor = seed_user(&pool, org, "EXECUTIVE", None).await;
    pay_view::grant_manage(&pool, org, actor, None).await;
    let token = keys.token(&pool, actor, org, "EXECUTIVE").await;

    let december = (date!(2026 - 12 - 01), date!(2026 - 12 - 31));
    let paid = calculate(&pool, &keys, &token, org, december, date!(2027 - 01 - 05)).await;
    assert_eq!(paid.status, StatusCode::OK, "{}", paid.detail);
    let (codes, amounts) = stored_codes(&pool, paid.run).await;
    assert_eq!(codes, ["EMPLOYMENT_INSURANCE"]);
    // Pension, health and long-term care follow the December assessment; employment the pay date.
    assert_eq!(amounts["NATIONAL_PENSION"], 142_500);
    assert_eq!(amounts["HEALTH_INSURANCE"], 107_850);
    assert_eq!(amounts["LONG_TERM_CARE"], 14_170);
    assert_eq!(amounts["EMPLOYMENT_INSURANCE"], 27_000);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_december_run_whose_period_ends_in_january_is_refused(pool: PgPool) {
    let keys = Keys::generate();
    let org = OrgId::one();
    seed_org(&pool, org).await;
    let actor = seed_user(&pool, org, "EXECUTIVE", None).await;
    pay_view::grant_manage(&pool, org, actor, None).await;
    let token = keys.token(&pool, actor, org, "EXECUTIVE").await;

    // Employee premiums are assessed on the period end, employer premiums on the attribution
    // month; across the year boundary they would read two years' rates for one run.
    let straddling = (date!(2026 - 12 - 16), date!(2027 - 01 - 15));
    let paid = calculate(&pool, &keys, &token, org, straddling, date!(2027 - 01 - 25)).await;
    assert_eq!(
        paid.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        paid.detail
    );
    let message = paid.detail["error"]["message"].as_str().unwrap();
    assert!(message.contains("ASSESSMENT_YEAR_SPLIT"), "{message}");
    let stored: i64 =
        sqlx::query_scalar("SELECT (SELECT count(*) FROM payroll_line_calculations WHERE run_id=$1) + (SELECT count(*) FROM payroll_wage_sources WHERE run_id=$1)")
            .bind(paid.run)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(stored, 0);
}
