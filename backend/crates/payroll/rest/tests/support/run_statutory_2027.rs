// SPDX-License-Identifier: LicenseRef-Proprietary
//! Runs paid in 2027 compute from the carried-forward rows and say which lines used them.
use super::*;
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
    (base_period, attribution): (Value, Date),
    period: (Date, Date),
    pay_date: Date,
) -> Paid2027 {
    let rt = runtime_role_pool(pool).await;
    let employee = seed_employee(pool, org, "Alice").await;
    // rls-arming: ok owner seeds the group's legal entity; requests use console_rt.
    let entity: Uuid = sqlx::query_scalar("INSERT INTO legal_entities (org_id,id,needs_confirmation,created_change_mode) VALUES ($1,gen_random_uuid(),true,'MIGRATION') RETURNING id")
        .bind(org.as_uuid()).fetch_one(pool).await.unwrap();
    // rls-arming: ok owner seeds the pay group the run belongs to.
    let group: Uuid = sqlx::query_scalar("INSERT INTO pay_groups (org_id,id,legal_entity_id,name,pay_date_rule,base_period,variable_period,proration,channel,sensitive,pay_basis_allowed) VALUES ($1,gen_random_uuid(),$2,'Monthly pay','{\"day\":\"LAST_DAY\",\"month_offset\":0,\"non_business_day\":\"PREVIOUS\"}',$3,'{\"start_day\":16,\"month_offset\":-1}','CALENDAR_DAYS','ATTESTATION_ONLY',false,ARRAY['MONTHLY']) RETURNING id")
        .bind(org.as_uuid()).bind(entity).bind(base_period).fetch_one(pool).await.unwrap();
    // rls-arming: ok owner seeds a run past attendance close, paid after the year boundary;
    // a pay group's roster comes from employment records this fixture does not build. The label
    // names the group: two runs over one period in one org may not share a source label.
    let run: Uuid = sqlx::query_scalar("INSERT INTO payroll_draft_runs (org_id,pay_group_id,kind,attribution_month,pay_date,period_start,period_end,variable_period_start,variable_period_end,source_label,status) VALUES ($1,$2,'REGULAR',$6,$4,$3,$5,$3,$5,'statutory-2027-'||$2,'ATTENDANCE_CLOSED') RETURNING id")
        .bind(org.as_uuid()).bind(group).bind(period.0).bind(pay_date).bind(period.1).bind(attribution).fetch_one(pool).await.unwrap();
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
    let group = (first_of_month(0), january.0);
    let paid = calculate(
        &pool,
        &keys,
        &token,
        org,
        group,
        january,
        date!(2027 - 01 - 25),
    )
    .await;
    assert_eq!(paid.status, StatusCode::OK, "{}", paid.detail);
    let (codes, amounts) = stored_codes(&pool, paid.run).await;
    assert_eq!(
        codes,
        ["HEALTH_INSURANCE", "LONG_TERM_CARE", "EMPLOYMENT_INSURANCE"]
    );
    // Annex 2 in force on 2027-01-25, the 3,000-3,020 thousand won row, one family member:
    // 74,350 won; local income tax is a tenth, kept to the won.
    let expected = [
        ("NATIONAL_PENSION", 150_000),
        ("HEALTH_INSURANCE", 107_850),
        ("LONG_TERM_CARE", 14_170),
        ("EMPLOYMENT_INSURANCE", 27_000),
        ("INCOME_TAX", 74_350),
        ("LOCAL_INCOME_TAX", 7_435),
    ];
    assert_eq!(
        amounts,
        BTreeMap::from(expected.map(|(c, w)| (c.to_owned(), w)))
    );
    let line = &paid.detail["lines"][0];
    assert_eq!(line["net_won"], 2_619_195, "{line}");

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
    let group = (first_of_month(0), december.0);
    let paid = calculate(
        &pool,
        &keys,
        &token,
        org,
        group,
        december,
        date!(2027 - 01 - 05),
    )
    .await;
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
async fn a_december_draft_paid_in_january_is_judged_by_decembers_floor_and_contract(pool: PgPool) {
    let keys = Keys::generate();
    let org = OrgId::one();
    seed_org(&pool, org).await;
    let actor = seed_user(&pool, org, "EXECUTIVE", None).await;
    pay_view::grant_manage(&pool, org, actor, None).await;
    let token = keys.token(&pool, actor, org, "EXECUTIVE").await;
    let rt = runtime_role_pool(&pool).await;
    let employee = seed_employee(&pool, org, "Alice").await;
    // 2,200,000 won for 209 hours is 10,526 an hour: above 2026's 10,320, below 2027's 10,700.
    let wages = format!("/api/v1/payroll/employees/{employee}/contract-wages");
    for (from, won) in [("2026-12-01", 2_200_000), ("2027-01-01", 2_000_000)] {
        let wage = json!({"effective_from": from, "wage_kind": "MONTHLY", "amount_won": won,
            "monthly_standard_hours": 209});
        let (status, body) = send(&rt, &keys, "POST", &wages, &token, Some(wage)).await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
    }
    let path = format!(
        "/api/v1/payroll/employees/{employee}/payslip-draft?period=2026-12&pay_date=2027-01-05"
    );
    let (status, december) = send(&rt, &keys, "GET", &path, &token, None).await;
    assert_eq!(status, StatusCode::OK, "{december}");
    let check = &december["minimum_wage_check"];
    assert_eq!(
        [
            &check["hourly_floor_won"],
            &check["effective_hourly_won"],
            &check["passes"]
        ],
        [&json!(10_320), &json!(10_526), &json!(true)],
        "{december}"
    );
    let blockers = december["blockers"].as_array().unwrap();
    assert!(
        !blockers.contains(&json!("MINIMUM_WAGE_BELOW_FLOOR")),
        "{december}"
    );
    let floor = december["statutory_citations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["code"] == "MINIMUM_WAGE")
        .unwrap();
    assert_eq!(floor["effective_from"], "2026-01-01", "{december}");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_run_whose_period_ends_in_another_year_than_its_attribution_month_is_refused(
    pool: PgPool,
) {
    let keys = Keys::generate();
    let org = OrgId::one();
    seed_org(&pool, org).await;
    let actor = seed_user(&pool, org, "EXECUTIVE", None).await;
    pay_view::grant_manage(&pool, org, actor, None).await;
    let token = keys.token(&pool, actor, org, "EXECUTIVE").await;

    // Employee premiums are assessed on the period end, employer premiums on the attribution
    // month; across the year boundary they would read two years' rates for one run. Both
    // directions: a December run that ends in January, and a January run that covers December,
    // whether the previous month starts on FIRST or on a numbered day 1.
    let cases = [
        (
            (
                json!({"start_day": 16, "month_offset": 0}),
                date!(2026 - 12 - 01),
            ),
            (date!(2026 - 12 - 16), date!(2027 - 01 - 15)),
            ("2027-01-15", "2026-12"),
        ),
        (
            (first_of_month(-1), date!(2027 - 01 - 01)),
            (date!(2026 - 12 - 01), date!(2026 - 12 - 31)),
            ("2026-12-31", "2027-01"),
        ),
        (
            (
                json!({"start_day": 1, "month_offset": -1}),
                date!(2027 - 01 - 01),
            ),
            (date!(2026 - 12 - 01), date!(2026 - 12 - 31)),
            ("2026-12-31", "2027-01"),
        ),
    ];
    for (group, period, (period_end, month)) in cases {
        let paid = calculate(
            &pool,
            &keys,
            &token,
            org,
            group,
            period,
            date!(2027 - 01 - 25),
        )
        .await;
        assert_eq!(
            paid.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{}",
            paid.detail
        );
        // The screen words the refusal from its code; API clients keep the English sentence.
        assert_eq!(paid.detail["error"]["code"], "assessment_year_split");
        assert_eq!(
            paid.detail["error"]["details"],
            json!({"period_end": period_end, "attribution_month": month})
        );
        assert_eq!(
            paid.detail["error"]["message"],
            format!(
                "ASSESSMENT_YEAR_SPLIT: the base period ends {period_end} but the attribution \
                 month is {month}. Employee premiums are assessed on the period \
                 end and employer premiums on the attribution month, so this run would mix two \
                 years' rates. Set the pay group's base_period to end in the attribution month: \
                 start_day FIRST with month_offset 0, or a start_day from 2 to 28 with month_offset -1. \
                 The setting applies to runs created after the change; this run keeps its period."
            )
        );
        let stored: i64 =
            sqlx::query_scalar("SELECT (SELECT count(*) FROM payroll_line_calculations WHERE run_id=$1) + (SELECT count(*) FROM payroll_wage_sources WHERE run_id=$1)")
                .bind(paid.run)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(stored, 0);
    }
}

fn first_of_month(month_offset: i8) -> Value {
    json!({"start_day": "FIRST", "month_offset": month_offset})
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_2027_run_takes_employer_premiums_and_an_uncovered_year_is_refused_by_code(pool: PgPool) {
    let keys = Keys::generate();
    let org = OrgId::one();
    seed_org(&pool, org).await;
    let actor = seed_user(&pool, org, "EXECUTIVE", None).await;
    pay_view::grant_manage(&pool, org, actor, None).await;
    let token = keys.token(&pool, actor, org, "EXECUTIVE").await;
    let january = (date!(2027 - 01 - 01), date!(2027 - 01 - 31));
    let group = (first_of_month(0), january.0);
    let paid = calculate(
        &pool,
        &keys,
        &token,
        org,
        group,
        january,
        date!(2027 - 01 - 25),
    )
    .await;
    assert_eq!(paid.status, StatusCode::OK, "{}", paid.detail);
    // rls-arming: ok owner seeds the workplace the employer assessment binds and places the line there.
    let (entity, workplace): (Uuid, Uuid) = sqlx::query_as("INSERT INTO workplaces (org_id,id,legal_entity_id,needs_confirmation,created_change_mode) SELECT r.org_id,gen_random_uuid(),g.legal_entity_id,true,'MIGRATION' FROM payroll_draft_runs r JOIN pay_groups g ON g.id=r.pay_group_id WHERE r.id=$1 RETURNING legal_entity_id,id")
        .bind(paid.run).fetch_one(&pool).await.unwrap();
    sqlx::query(
        "UPDATE payroll_draft_lines SET legal_entity_id=$2, workplace_id=$3 WHERE run_id=$1",
    )
    .bind(paid.run)
    .bind(entity)
    .bind(workplace)
    .execute(&pool)
    .await
    .unwrap();
    let rt = runtime_role_pool(&pool).await;
    let path = format!("/api/v1/payroll/runs/{}/wage-sources", paid.run);
    let row = |revision: i32, month: &str| {
        json!({"employee_id": paid.employee, "expected_revision": revision, "source_ref": "PAY-2027",
        "payroll": {"monthly_gross_pay_won": 3_000_000, "base_pay_won": 3_000_000,
            "resident_monthly_annex": {"withholding_wage_won": 3_000_000, "family_count": 1,
                "children_8_to_20": 0, "election_percent": 100, "secondary_workplace": false,
                "local_discard_sub_ten_won": false},
            "employer_insurance": {"legal_entity_id": entity, "workplace_id": workplace,
                "assessment_month": month, "evidence_ref": "AGENCY-2027",
                "employment_stabilization": {"method": "PUBLISHED",
                    "assessment_base_won": 2_000_000, "employer_class": "BELOW150"}}}})
    };
    let post = |row: Value| {
        send(
            &rt,
            &keys,
            "POST",
            &path,
            &token,
            Some(json!({"wage_sources": [row]})),
        )
    };

    let (status, detail) = post(row(1, "2027-01")).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    let premium = &detail["lines"][0]["employer_contributions"]["employment_stabilization"];
    // 2027 carries the 2026 rate forward until its notice is issued, and says so.
    assert_eq!(premium["amount_won"], 5000, "{detail}");
    assert_eq!(premium["provisional"], true, "{detail}");

    // rls-arming: ok owner moves the run into a year the employer schedule does not cover yet.
    sqlx::query("UPDATE payroll_draft_runs SET attribution_month='2028-01-01' WHERE id=$1")
        .bind(paid.run)
        .execute(&pool)
        .await
        .unwrap();
    let (status, detail) = post(row(2, "2028-01")).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{detail}");
    assert_eq!(
        detail["error"]["code"], "employer_insurance_year_unsupported",
        "{detail}"
    );
    let revisions: i64 =
        sqlx::query_scalar("SELECT count(*) FROM payroll_wage_sources WHERE run_id=$1")
            .bind(paid.run)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(revisions, 2, "the refused revision writes nothing");
}
