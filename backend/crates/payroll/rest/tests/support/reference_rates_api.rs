// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

const RATES: &str = "/api/v1/payroll/reference/rates";

async fn setup(pool: &PgPool) -> (axum::Router, String, Uuid, UserId) {
    let org = OrgId::one();
    let actor = UserId::new();
    seed_user(pool, actor, *org.as_uuid(), "MEMBER").await;
    let entity = super::entity(pool, org).await;
    pay_view::grant_view(pool, org, actor, Some(entity)).await;
    let keys = keys();
    let token = bearer(pool, &keys, actor, org, "MEMBER").await;
    (
        app(runtime_role_pool(pool).await, &keys),
        token,
        entity,
        actor,
    )
}

fn uri(entity: Uuid) -> String {
    format!("{RATES}?legal_entity_id={entity}")
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn rates_returns_exact_current_and_scheduled_register(pool: PgPool) {
    let (service, token, entity, _) = setup(&pool).await;
    let response = get(service, &uri(entity), &token).await;
    assert_eq!(response.status, StatusCode::OK, "{}", response.json);
    assert_eq!(response.json.as_object().unwrap().len(), 3);
    assert_eq!(response.json["country_code"], "KR");
    assert_eq!(response.json["adopted"], true);
    // rls-arming: ok owner independently reads the public citation source for comparison.
    let expected: Vec<Value> = sqlx::query_scalar(
        "SELECT (to_jsonb(r) - 'country_code') || jsonb_build_object( \
             'provenance_ko', COALESCE(p.provenance_ko, r.provenance_ko), \
             'provisional', COALESCE(p.provisional_override, r.provisional) \
         ) \
         FROM payroll_statutory_rates r \
         LEFT JOIN LATERAL ( \
             SELECT provenance_ko, provisional_override \
             FROM payroll_statutory_rate_provenance \
             WHERE country_code = r.country_code \
               AND code = r.code AND effective_from = r.effective_from \
             ORDER BY revision DESC LIMIT 1 \
         ) p ON TRUE \
         WHERE (r.effective_to_exclusive IS NULL OR r.effective_to_exclusive > entity_today()) \
         ORDER BY r.code, r.effective_from",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let items = response.json["items"].as_array().unwrap();
    assert!(!items.is_empty());
    assert_eq!(items.len(), expected.len());
    for (item, citation) in items.iter().zip(expected) {
        let mut actual = item.clone();
        let actual = actual.as_object_mut().unwrap();
        actual.remove("name").unwrap();
        actual.remove("value").unwrap();
        actual.remove("status").unwrap();
        assert_eq!(json!(actual), citation);
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn rates_refuses_without_live_cedar_and_cross_tenant_entities(pool: PgPool) {
    let (service, token, entity, actor) = setup(&pool).await;
    let other_org = OrgId::new();
    seed_org_and_super_admin(&pool, *other_org.as_uuid(), "other company").await;
    let foreign = super::entity(&pool, other_org).await;
    let sibling = super::entity(&pool, OrgId::one()).await;
    for target in [foreign, sibling, Uuid::new_v4()] {
        let response = get(service.clone(), &uri(target), &token).await;
        assert_eq!(response.status, StatusCode::FORBIDDEN);
        assert_eq!(response.json["error"]["code"], "forbidden");
        assert!(response.json.get("items").is_none());
    }
    // rls-arming: ok owner revokes the fixture grant while retaining the bearer.
    sqlx::query("UPDATE access_grants SET status='REVOKED',revoked_at=now(),revoked_by=granted_by WHERE account_id=$1")
        .bind(actor.as_uuid()).execute(&pool).await.unwrap();
    let revoked = get(service, &uri(entity), &token).await;
    assert_eq!(revoked.status, StatusCode::FORBIDDEN);
    assert_eq!(revoked.json["error"]["code"], "forbidden");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn rates_never_substitutes_zero_for_unknown(pool: PgPool) {
    let (service, token, entity, _) = setup(&pool).await;
    // rls-arming: ok owner models an unknown value in the global reference source.
    sqlx::query("UPDATE payroll_statutory_rates SET rate_num=NULL,rate_den=NULL,floor_won=NULL,cap_won=NULL WHERE code='NATIONAL_PENSION_EMPLOYEE'")
        .execute(&pool).await.unwrap();
    let response = get(service, &uri(entity), &token).await;
    assert_eq!(response.status, StatusCode::OK);
    let unknown = response.json["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["code"] == "NATIONAL_PENSION_EMPLOYEE")
        .unwrap();
    assert_eq!(unknown["value"], Value::Null);
    assert_eq!(unknown["rate_num"], Value::Null);
    assert_eq!(unknown["status"], "HELD");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn rates_unknown_country_never_falls_back_to_korean_register(pool: PgPool) {
    let (service, token, entity, _) = setup(&pool).await;
    // rls-arming: ok owner supplies a foreign timezone absent from installed packs.
    sqlx::query("UPDATE legal_entities SET time_zone='America/New_York' WHERE id=$1")
        .bind(entity)
        .execute(&pool)
        .await
        .unwrap();
    for country in [Value::Null, json!("US")] {
        if !country.is_null() {
            // rls-arming: ok a country pack alone does not adopt another country's rates.
            sqlx::query("INSERT INTO lifecycle_country_packs(country_code,time_zone) VALUES ('US','America/New_York')")
                .execute(&pool).await.unwrap();
        }
        let response = get(service.clone(), &uri(entity), &token).await;
        assert_eq!(response.status, StatusCode::OK);
        assert_eq!(
            response.json,
            json!({"country_code":country,"adopted":false,"items":[]})
        );
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn rates_validates_required_uuid_and_rejects_anonymous_reads(pool: PgPool) {
    let (service, token, entity, _) = setup(&pool).await;
    assert_eq!(
        get_unauthenticated(service.clone(), &uri(entity)).await,
        StatusCode::UNAUTHORIZED
    );
    for query in [
        "",
        "?legal_entity_id=invalid",
        "?legal_entity_id=",
        "?legal_entity_id=00000000-0000-0000-0000-000000000000&unexpected=1",
    ] {
        let response = get(service.clone(), &format!("{RATES}{query}"), &token).await;
        assert_eq!(response.status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(response.json["error"]["code"], "validation");
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn rates_minimum_wage_has_hourly_and_monthly_units(pool: PgPool) {
    let (service, token, entity, _) = setup(&pool).await;
    // rls-arming: ok owner keeps the 2026 row in force on the day the test runs; an ended row is not listed.
    sqlx::query(
        "UPDATE payroll_statutory_rates SET effective_to_exclusive=entity_today()+1
         WHERE code='MINIMUM_WAGE' AND effective_from='2026-01-01'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let response = get(service, &uri(entity), &token).await;
    assert_eq!(response.status, StatusCode::OK);
    let wage = response.json["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["code"] == "MINIMUM_WAGE" && row["effective_from"] == "2026-01-01")
        .unwrap();
    assert_eq!(wage["floor_won"], 10320);
    assert_eq!(wage["cap_won"], 2156880);
    assert_eq!(wage["value"], "시간급 10320원 · 월 환산액 2156880원");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn rates_labels_identify_bearer_and_unknown_codes_are_held(pool: PgPool) {
    let (service, token, entity, _) = setup(&pool).await;
    let response = get(service.clone(), &uri(entity), &token).await;
    assert_eq!(response.status, StatusCode::OK);
    let items = response.json["items"].as_array().unwrap();
    for (code, name) in [
        ("EMPLOYMENT_INSURANCE_EMPLOYEE", "고용보험 근로자 부담 요율"),
        ("HEALTH_INSURANCE_TOTAL", "건강보험 전체 요율"),
        ("MINIMUM_WAGE", "최저임금"),
    ] {
        let row = items.iter().find(|row| row["code"] == code).unwrap();
        assert_eq!(row["name"], name);
        assert_ne!(row["name"], row["instrument_ko"]);
    }
    // rls-arming: ok owner permits an undeclared code only in this isolated fixture.
    sqlx::query(
        "ALTER TABLE payroll_statutory_rates DROP CONSTRAINT payroll_statutory_rates_code_check",
    )
    .execute(&pool)
    .await
    .unwrap();
    // rls-arming: ok owner retains populated quantities to prove unknown codes fail closed.
    sqlx::query("UPDATE payroll_statutory_rates SET code='UNDECLARED_REFERENCE' WHERE code='NATIONAL_PENSION_EMPLOYEE'")
        .execute(&pool).await.unwrap();
    let response = get(service, &uri(entity), &token).await;
    let unknown = response.json["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["code"] == "UNDECLARED_REFERENCE")
        .unwrap();
    assert_eq!(unknown["name"], "미분류");
    assert_eq!(unknown["value"], Value::Null);
    assert_eq!(unknown["status"], "HELD");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn rates_includes_stored_2027_pension_as_scheduled(pool: PgPool) {
    let (service, token, entity, _) = setup(&pool).await;
    for (starts_in, status) in [(1, "SCHEDULED"), (0, "ACTIVE")] {
        // rls-arming: ok owner starts the 2027 row tomorrow, then today, whatever day the test runs.
        let moved = sqlx::query(
            "UPDATE payroll_statutory_rates SET enforced_on=entity_today(),
                 effective_from=entity_today()+$1, effective_to_exclusive=entity_today()+2
             WHERE code='NATIONAL_PENSION_EMPLOYEE' AND rate_num=500",
        )
        .bind(starts_in)
        .execute(&pool)
        .await
        .unwrap();
        assert_eq!(moved.rows_affected(), 1);
        let response = get(service.clone(), &uri(entity), &token).await;
        assert_eq!(response.status, StatusCode::OK);
        let pension = response.json["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["code"] == "NATIONAL_PENSION_EMPLOYEE" && row["rate_num"] == 500)
            .expect("stored future pension row must be available for preparation");
        assert_eq!(pension["rate_den"], 10000);
        assert_eq!(pension["value"], "500/10000");
        assert_eq!(pension["status"], status);
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn rates_every_stored_code_has_a_declared_label(pool: PgPool) {
    let labels: std::collections::HashMap<String, String> = serde_json::from_str(include_str!(
        "../../../../../../packages/i18n/src/catalogs/payroll-reference-labels.json"
    ))
    .unwrap();
    // rls-arming: ok owner checks the entire stored register, including expired rows.
    let codes: Vec<String> =
        sqlx::query_scalar("SELECT DISTINCT code FROM payroll_statutory_rates")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert!(!codes.is_empty());
    for code in codes {
        let label = labels
            .get(&code)
            .unwrap_or_else(|| panic!("missing label: {code}"));
        assert!(!label.trim().is_empty(), "blank label: {code}");
        assert_ne!(label, &labels["unknown"], "unclassified label: {code}");
    }
    let (service, token, entity, _) = setup(&pool).await;
    let response = get(service, &uri(entity), &token).await;
    assert_eq!(response.status, StatusCode::OK);
    for row in response.json["items"].as_array().unwrap() {
        assert_eq!(row["name"], labels[row["code"].as_str().unwrap()]);
    }
    // rls-arming: ok owner reads every Korean withholding citation, including expired versions.
    let annex: Vec<(String, bool)> = sqlx::query_as(
        "SELECT effective_from::text, effective_to_exclusive IS NULL OR effective_to_exclusive > entity_today()
         FROM payroll_statutory_rates WHERE country_code='KR' AND code='SIMPLIFIED_WITHHOLDING_TABLE'
         ORDER BY effective_from",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    for date in ["2026-01-01", "2026-10-01"] {
        assert!(
            annex.iter().any(|(start, _)| start == date),
            "missing Korean annex for {date}"
        );
    }
    let returned: Vec<_> = response.json["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["code"] == "SIMPLIFIED_WITHHOLDING_TABLE")
        .map(|table| {
            assert_eq!(table["name"], "근로소득 간이세액표");
            assert_eq!(table["value"], Value::Null);
            assert_eq!(table["status"], "HELD");
            table["effective_from"].as_str().unwrap()
        })
        .collect();
    assert_eq!(
        returned,
        annex
            .into_iter()
            .filter_map(|(start, visible)| visible.then_some(start))
            .collect::<Vec<_>>()
    );
}
