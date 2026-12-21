// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

const ANNUAL: &str = "/api/v1/payroll/payslips/me/annual?year=2026";

async fn issue(
    pool: &PgPool,
    org: OrgId,
    employee: Uuid,
    actor: UserId,
    entity: Uuid,
    month: Option<time::Date>,
    inconsistent: bool,
) -> Uuid {
    let run = Uuid::new_v4();
    let line = Uuid::new_v4();
    let document = Uuid::new_v4();
    let items = json!([
        {"code":"INCOME_TAX","amount_won":12300},
        {"code":"LOCAL_INCOME_TAX","amount_won":1230},
        {"code":"NATIONAL_PENSION","amount_won":5200},
    ]);
    let payload = json!({
        "run_id":run,"line_id":line,"employee_company":"Employer",
        "calculation_version":1, "tax_table_version":"fixture", "attribution_month":month.map(|date| date.to_string()[..7].to_owned()),
        "gross_won":if inconsistent { 99000 } else { 100000 },
        "net_won":81270, "total_deductions_won":18730, "deductions":items,
    });
    // Synthetic issuance with two calculation revisions. Only the revision
    // pinned to the delivery may contribute. Both employers share a label.
    // rls-arming: ok owner seeds synthetic history. Reads use the runtime role over HTTP.
    sqlx::query(
        r#"WITH ent AS (
          INSERT INTO legal_entities (org_id,id,needs_confirmation,created_change_mode)
          VALUES ($1,$6,true,'MIGRATION') ON CONFLICT DO NOTHING
        ), g AS (
          INSERT INTO pay_groups (org_id,id,legal_entity_id,name,pay_date_rule,base_period,
                                  variable_period,proration,channel,sensitive,pay_basis_allowed)
          VALUES ($1,$2,$6,$2::uuid::text,'{"day":"LAST_DAY","month_offset":0,"non_business_day":"PREVIOUS"}',
              '{"start_day":"FIRST","month_offset":0}','{"start_day":16,"month_offset":-1}',
              'CALENDAR_DAYS','ATTESTATION_ONLY',false,ARRAY['MONTHLY']) RETURNING id
        ), r AS (
          INSERT INTO payroll_draft_runs (org_id,id,source_label,status,period_start,period_end,
                           attribution_month,pay_group_id,kind,pay_date,variable_period_start,variable_period_end)
          SELECT $1,g.id,g.id::text,'ISSUED','2026-12-01','2026-12-31',$3,
                 CASE WHEN $3::date IS NOT NULL THEN g.id END,
                 CASE WHEN $3 IS NOT NULL THEN 'REGULAR' END,
                 $3,$3,$3 FROM g RETURNING id
        ), l AS (
          INSERT INTO payroll_draft_lines
          (org_id,run_id,id,employee_id,employee_source_key,employee_display_name,employee_company,legal_entity_id)
          SELECT $1,r.id,$4,$5,'row','Example','Employer',$6 FROM r RETURNING id
        ), c AS (
          INSERT INTO payroll_line_calculations
          (org_id,run_id,line_id,version,gross_won,net_won,total_deductions_won,deductions,tax_table_version)
          SELECT $1,$2,l.id,v,100000+v-1,81270+v-1,18730,$7,'fixture' FROM l CROSS JOIN generate_series(1,2) AS v
        ), i AS (
          INSERT INTO inbox_docs(org_id,id,recipient_user_id,kind,title,source_kind,source_id,payload)
          SELECT $1,$8,$9,'payslip','Synthetic receipt','payroll_run',r.id::text,$10 FROM r RETURNING id
        )
        INSERT INTO payroll_payslip_deliveries (org_id,run_id,line_id,employee_id,inbox_doc_id)
        SELECT $1,$2,l.id,$5,i.id FROM l CROSS JOIN i"#,
    )
    .bind(org.as_uuid()).bind(run).bind(month).bind(line).bind(employee)
    .bind(entity).bind(items).bind(document).bind(actor.as_uuid()).bind(payload)
    .execute(pool).await.unwrap();
    document
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn annual_withholding_uses_only_the_callers_delivered_revision_and_employer(pool: PgPool) {
    let keys = keys();
    let org = OrgId::one();
    let alice = seed_employee(&pool, *org.as_uuid(), "Alice").await;
    let bob = seed_employee(&pool, *org.as_uuid(), "Bob").await;
    let actor = UserId::new();
    let other = UserId::new();
    seed_user_linked_to_employee(&pool, actor, *org.as_uuid(), alice).await;
    seed_user_linked_to_employee(&pool, other, *org.as_uuid(), bob).await;
    let token = bearer(&pool, &keys, actor, org, "MEMBER").await;
    let service = app(runtime_role_pool(&pool).await, &keys);
    let month = Some(date!(2026 - 06 - 01));
    let entity = Uuid::new_v4();
    let first = issue(&pool, org, alice, actor, entity, month, false).await;
    issue(&pool, org, alice, actor, entity, month, false).await;
    issue(&pool, org, alice, actor, Uuid::new_v4(), month, false).await;
    // Neither a current link alone nor an old recipient alone is sufficient.
    issue(&pool, org, alice, other, entity, month, false).await;
    issue(&pool, org, bob, actor, entity, month, false).await;
    issue(
        &pool,
        org,
        alice,
        actor,
        entity,
        Some(date!(2025 - 12 - 01)),
        false,
    )
    .await;
    let unissued = seed_run(&pool, *org.as_uuid(), actor).await;
    seed_line(&pool, *org.as_uuid(), unissued, alice, "Alice").await;
    let anon = get_unauthenticated(service.clone(), ANNUAL).await;
    assert_eq!(anon, StatusCode::UNAUTHORIZED);
    assert_eq!(
        get(
            service.clone(),
            &format!("{ANNUAL}&employee_id={bob}"),
            &token
        )
        .await
        .status,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        get(service.clone(), &ANNUAL.replace("2026", "0"), &token)
            .await
            .status,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let read = get(service.clone(), ANNUAL, &token).await;
    assert_eq!(read.status, StatusCode::OK, "{}", read.json);
    assert_eq!(read.json["unresolved_count"], 0);
    let employers = read.json["employers"].as_array().unwrap();
    assert_eq!(employers.len(), 2);
    let summary = employers
        .iter()
        .find(|e| e["legal_entity_id"] == entity.to_string())
        .unwrap();
    assert_eq!(
        summary["amounts"],
        json!({"gross_won":200000,"income_tax_won":24600,"local_income_tax_won":2460})
    );
    let lines = summary["receipts"].as_array().unwrap();
    assert_eq!(lines.len(), 2);
    assert!(
        lines
            .iter()
            .any(|line| line["document_id"] == first.to_string())
    );
    assert!(
        lines
            .iter()
            .all(|line| line["calculation_version"] == 1 && line["month"] == "2026-06")
    );
    assert!(!read.json.to_string().contains("employee_display_name"));
    assert_eq!(
        get(
            service.clone(),
            ANNUAL,
            &bearer(&pool, &keys, other, org, "MEMBER").await
        )
        .await
        .json["employers"],
        json!([])
    );

    issue(&pool, org, alice, actor, entity, None, false).await;
    issue(&pool, org, alice, actor, entity, month, true).await;
    let incomplete = get(service.clone(), ANNUAL, &token).await;
    assert_eq!(incomplete.status, StatusCode::OK);
    assert_eq!(
        incomplete.json,
        json!({"year":2026,"employers":[],"unresolved_count":2})
    );

    let foreign = Uuid::new_v4();
    seed_org(&pool, foreign, "OTHER").await;
    let user = UserId::new();
    let linked = seed_employee(&pool, foreign, "Alice").await;
    seed_user_linked_to_employee(&pool, user, foreign, linked).await;
    let foreign_token = bearer(&pool, &keys, user, OrgId::from_uuid(foreign), "MEMBER").await;
    let empty = get(service.clone(), ANNUAL, &foreign_token).await;
    assert_eq!(empty.status, StatusCode::OK);
    assert_eq!(
        empty.json,
        json!({"year":2026,"employers":[],"unresolved_count":0})
    );
    // rls-arming: ok owner unlinks the user before another authenticated read.
    sqlx::query("UPDATE users SET employee_id=NULL WHERE id=$1")
        .bind(actor.as_uuid())
        .execute(&pool)
        .await
        .unwrap();
    let revoked = get(service, ANNUAL, &token).await;
    assert!(!revoked.status.is_success());
    assert!(revoked.json.get("employers").is_none());
}
