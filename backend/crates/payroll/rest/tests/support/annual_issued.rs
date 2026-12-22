// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

const ANNUAL: &str = "/api/v1/payroll/payslips/me/annual?year=2026";

/// Calculates one month of `employee` from a verified source and issues its payslip.
async fn issue_month(
    pool: &PgPool,
    keys: &Keys,
    token: &str,
    employee: Uuid,
    entity: Uuid,
    month: time::Month,
    company: &str,
) {
    let (org, rt) = (OrgId::one(), runtime_role_pool(pool).await);
    let start = time::Date::from_calendar_date(2026, month, 1).unwrap();
    let end = start.replace_day(month.length(2026)).unwrap();
    // rls-arming: ok owner seeds a run past attendance close. Pay is calculated and issued over HTTP.
    let run: Uuid = sqlx::query_scalar(
        r#"WITH e AS (
          INSERT INTO legal_entities (org_id,id,needs_confirmation,created_change_mode)
          VALUES ($1,$2,true,'MIGRATION') ON CONFLICT DO NOTHING
        ), g AS (
          INSERT INTO pay_groups (org_id,id,legal_entity_id,name,pay_date_rule,base_period,
                                  variable_period,proration,channel,sensitive,pay_basis_allowed)
          SELECT $1,id,$2,id::text,'{"day":"LAST_DAY","month_offset":0,"non_business_day":"PREVIOUS"}',
              '{"start_day":"FIRST","month_offset":0}','{"start_day":16,"month_offset":-1}',
              'CALENDAR_DAYS','ATTESTATION_ONLY',false,ARRAY['MONTHLY'] FROM (SELECT gen_random_uuid() AS id) n
          RETURNING id
        ), r AS (
          INSERT INTO payroll_draft_runs (org_id,pay_group_id,kind,attribution_month,pay_date,period_start,
              period_end,variable_period_start,variable_period_end,source_label,status)
          SELECT $1,g.id,'REGULAR',$3,$4,$3,$4,$3,$4,g.id::text,'ATTENDANCE_CLOSED' FROM g RETURNING id
        )
        INSERT INTO payroll_draft_lines (org_id,run_id,employee_id,employee_source_key,employee_display_name,
            employee_company,legal_entity_id,attendance_event_count)
        SELECT $1,r.id,$5,'row','Alice',$6,$2,1 FROM r RETURNING run_id"#,
    )
    .bind(org.as_uuid())
    .bind(entity)
    .bind(start)
    .bind(end)
    .bind(employee)
    .bind(company)
    .fetch_one(pool)
    .await
    .unwrap();
    let source = json!({"wage_sources":[{"employee_id":employee,"expected_revision":0,
        "source_ref":"VERIFIED","payroll":{
            "nts_tax_row":{"table_version":"verified","monthly_income_tax_won":74350,
                "local_income_tax_won":7430},
            "earnings":{"subtotal_rounding":"EXACT","items":[
                {"bucket":"BASE","code":"salary","rate_won":3000000,"supplement_won":0,"divisor":1,
                 "units_micros":1000000,"factor_bps":10000,"rounding":"EXACT"}]}}}]});
    let path = format!("/api/v1/payroll/runs/{run}/wage-sources");
    let (status, detail) = send(&rt, keys, "POST", &path, token, Some(source)).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    // rls-arming: ok owner skips the approval and the bank, which this test is not about.
    sqlx::query("UPDATE payroll_draft_runs SET status='PAID' WHERE id=$1")
        .bind(run)
        .execute(pool)
        .await
        .unwrap();
    let path = format!("/api/v1/payroll/runs/{run}/issue-payslips");
    let (status, issued) = send(&rt, keys, "POST", &path, token, None).await;
    assert_eq!(status, StatusCode::OK, "{issued}");
}

/// A legal entity whose registration is not confirmed has no name on the payslip. The pay is
/// still the employee's: the year stays readable, under the last name a payslip did state.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_payslip_without_an_employer_name_never_hides_the_year(pool: PgPool) {
    use time::Month::{April, August, June, May};
    let keys = Keys::generate();
    let org = OrgId::one();
    seed_org(&pool, org).await;
    let actor = seed_user(&pool, org, "EXECUTIVE", None).await;
    pay_view::grant_manage(&pool, org, actor, None).await;
    let token = keys.token(&pool, actor, org, "EXECUTIVE").await;
    let employee = seed_employee(&pool, org, "Alice").await;
    let member = seed_user(&pool, org, "MEMBER", Some(employee)).await;
    let member_token = keys.token(&pool, member, org, "MEMBER").await;
    let (named, unnamed) = (Uuid::from_u128(1), Uuid::from_u128(2));
    for (entity, month, company) in [
        (named, April, "Former Name"),
        (named, May, "Current Name"),
        (named, June, "UNKNOWN_COMPANY"),
        (unnamed, August, "UNKNOWN_COMPANY"),
    ] {
        issue_month(&pool, &keys, &token, employee, entity, month, company).await;
    }
    let rt = runtime_role_pool(&pool).await;
    let (status, year) = send(&rt, &keys, "GET", ANNUAL, &member_token, None).await;
    assert_eq!(status, StatusCode::OK, "{year}");
    assert_eq!(year["unresolved_count"], 0, "{year}");
    let summary: Vec<_> = year["employers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            let months: Vec<_> = e["receipts"].as_array().unwrap().iter().collect();
            (
                e["legal_entity_id"].clone(),
                e["company"].clone(),
                e["amounts"].clone(),
                months.len(),
            )
        })
        .collect();
    let amounts = |months: i64| {
        json!({"gross_won":3_000_000 * months,"income_tax_won":74_350 * months,
            "local_income_tax_won":7_430 * months})
    };
    assert_eq!(
        summary,
        [
            (json!(named), json!("Current Name"), amounts(3), 3),
            (json!(unnamed), Value::Null, amounts(1), 1),
        ]
    );
}
