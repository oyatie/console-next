// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use console_kernel_core::{ErrorKind, OrgId, UserId};
use console_payroll_adapter_postgres::{PgPayrollStore, pay_groups::CreatePayGroup};
use console_platform_test_support::{
    runtime_role_pool, seed_active_user, seed_org_and_super_admin,
};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

#[path = "../../rest/tests/fixtures/pay_view.rs"]
mod pay_access;

#[path = "../../../../test-support/person_fixtures.rs"]
mod person_fixtures;

#[path = "support/sensitive_group_commands.rs"]
mod sensitive_group_commands;

#[path = "support/exit_payment.rs"]
mod exit_payment;

#[path = "support/sensitive_groups.rs"]
mod sensitive_groups;

async fn entity(pool: &PgPool, org: OrgId) -> Uuid {
    // rls-arming: ok owner creates prerequisites; all pay-group calls use console_rt.
    sqlx::query_scalar("INSERT INTO legal_entities(org_id,id,needs_confirmation,created_change_mode) VALUES ($1,$2,true,'MIGRATION') RETURNING id")
        .bind(org.as_uuid()).bind(Uuid::new_v4()).fetch_one(pool).await.unwrap()
}

fn input(entity: Uuid) -> CreatePayGroup {
    serde_json::from_value(json!({
        "legal_entity_id":entity, "name":"모의상사 월급",
        "pay_date_rule":{"day":"LAST_DAY","month_offset":0,"non_business_day":"PREVIOUS"},
        "base_period":{"start_day":"FIRST","month_offset":0},
        "variable_period":{"start_day":16,"month_offset":-1},
        "proration":"CALENDAR_DAYS", "channel":"ATTESTATION_ONLY", "sensitive":false,"pay_basis_allowed":["MONTHLY"]
    }))
    .unwrap()
}

async fn audit_count(pool: &PgPool, actor: UserId) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE actor=$1 AND action LIKE 'payroll.pay_group_%'",
    )
    .bind(actor.as_uuid())
    .fetch_one(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn pay_groups_preserve_explicit_rules_and_cedar_entity_visibility(pool: PgPool) {
    let org = OrgId::from_uuid(Uuid::new_v4());
    let admin = seed_org_and_super_admin(&pool, *org.as_uuid(), "pay-groups").await;
    let a = entity(&pool, org).await;
    let b = entity(&pool, org).await;
    pay_access::grant_manage(&pool, org, admin, None).await;
    let rt = runtime_role_pool(&pool).await;
    let store = PgPayrollStore::new(rt);
    for entity in [a, b] {
        let expected = input(entity);
        let group = store
            .create_pay_group(org, admin, expected.clone())
            .await
            .unwrap();
        let mut actual = serde_json::to_value(&group).unwrap();
        actual.as_object_mut().unwrap().remove("id");
        assert_eq!(actual, serde_json::to_value(expected).unwrap());
    }
    assert_eq!(
        store.list_pay_groups(org, admin).await.unwrap().items.len(),
        2
    );
    assert_eq!(audit_count(&pool, admin).await, 3);
    let reader = seed_active_user(&pool, *org.as_uuid(), "MEMBER", "entity-pay-reader").await;
    let grant = pay_access::grant_view(&pool, org, reader, Some(a)).await;
    let page = store.list_pay_groups(org, reader).await.unwrap();
    assert_eq!(page.legal_entities.len(), 1);
    assert_eq!(page.legal_entities[0].id, a);
    let groups = page.items;
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].legal_entity_id, a);
    let denied = store
        .create_pay_group(org, reader, input(a))
        .await
        .unwrap_err();
    assert_eq!(denied.kind(), ErrorKind::Forbidden);
    assert_eq!(
        audit_count(&pool, reader).await,
        1,
        "refused creates cannot audit success"
    );
    // rls-arming: ok owner revokes the fixture grant between transactions.
    sqlx::query("UPDATE access_grants SET status='REVOKED',revoked_at=now(),revoked_by=granted_by WHERE id=$1")
        .bind(grant).execute(&pool).await.unwrap();
    assert_eq!(
        store.list_pay_groups(org, reader).await.unwrap_err().kind(),
        ErrorKind::Forbidden
    );
    assert_eq!(
        audit_count(&pool, reader).await,
        1,
        "revoked reads cannot audit success"
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn pay_group_creation_refuses_wrong_scope_unknown_entity_and_foreign_entity(pool: PgPool) {
    let a = OrgId::from_uuid(Uuid::new_v4());
    let b = OrgId::from_uuid(Uuid::new_v4());
    let actor = seed_org_and_super_admin(&pool, *a.as_uuid(), "pay-group-refusals").await;
    seed_org_and_super_admin(&pool, *b.as_uuid(), "foreign-pay-group").await;
    let allowed = entity(&pool, a).await;
    let outside_scope = entity(&pool, a).await;
    let foreign = entity(&pool, b).await;
    pay_access::grant_manage(&pool, a, actor, Some(allowed)).await;
    let store = PgPayrollStore::new(runtime_role_pool(&pool).await);
    for target in [outside_scope, foreign, Uuid::new_v4()] {
        let error = store
            .create_pay_group(a, actor, input(target))
            .await
            .unwrap_err();
        assert_eq!(error.kind(), ErrorKind::Forbidden);
    }
    let group = store
        .create_pay_group(a, actor, input(allowed))
        .await
        .unwrap();
    assert_eq!(
        store.list_pay_groups(a, actor).await.unwrap().items[0].id,
        group.id
    );
    let tenant_reader = seed_active_user(&pool, *b.as_uuid(), "MEMBER", "foreign-pay-reader").await;
    pay_access::grant_view(&pool, b, tenant_reader, None).await;
    assert!(
        store
            .list_pay_groups(b, tenant_reader)
            .await
            .unwrap()
            .items
            .is_empty()
    );
    assert_eq!(audit_count(&pool, actor).await, 2);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn pay_groups_refuse_legacy_titles_and_report_invalid_fields_without_persisting(
    pool: PgPool,
) {
    let org = OrgId::from_uuid(Uuid::new_v4());
    let actor = seed_org_and_super_admin(&pool, *org.as_uuid(), "explicit-pay-rules").await;
    let entity = entity(&pool, org).await;
    let store = PgPayrollStore::new(runtime_role_pool(&pool).await);
    assert_eq!(
        store.list_pay_groups(org, actor).await.unwrap_err().kind(),
        ErrorKind::Forbidden
    );
    assert_eq!(
        store
            .create_pay_group(org, actor, input(entity))
            .await
            .unwrap_err()
            .kind(),
        ErrorKind::Forbidden
    );
    pay_access::grant_manage(&pool, org, actor, None).await;
    for (field, value) in [
        ("name", json!(" ")),
        ("name", json!("가".repeat(41))),
        ("name", json!(format!(" {} ", "가".repeat(40)))),
        (
            "pay_date_rule",
            json!({"day":0,"month_offset":0,"non_business_day":"PREVIOUS"}),
        ),
        (
            "pay_date_rule",
            json!({"day":32,"month_offset":1,"non_business_day":"NEXT"}),
        ),
        (
            "pay_date_rule",
            json!({"day":1,"month_offset":2,"non_business_day":"NEXT"}),
        ),
        ("base_period", json!({"start_day":0,"month_offset":0})),
        ("base_period", json!({"start_day":29,"month_offset":0})),
        (
            "variable_period",
            json!({"start_day":"FIRST","month_offset":-2}),
        ),
        ("variable_period", json!({"start_day":28,"month_offset":1})),
    ] {
        let mut invalid = serde_json::to_value(input(entity)).unwrap();
        invalid[field] = value;
        let error = store
            .create_pay_group(org, actor, serde_json::from_value(invalid).unwrap())
            .await
            .unwrap_err();
        assert_eq!(error.kind(), ErrorKind::Validation);
        let console_payroll_adapter_postgres::PgPayrollError::Domain(error) = error else {
            panic!("expected domain error");
        };
        assert_eq!(error.field.as_deref(), Some(field));
    }
    assert_eq!(audit_count(&pool, actor).await, 0);
    assert!(
        store
            .list_pay_groups(org, actor)
            .await
            .unwrap()
            .items
            .is_empty()
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn pay_group_typed_choices_round_trip_without_invented_defaults(pool: PgPool) {
    let org = OrgId::from_uuid(Uuid::new_v4());
    let actor = seed_org_and_super_admin(&pool, *org.as_uuid(), "pay-rule-roundtrip").await;
    let entity = entity(&pool, org).await;
    pay_access::grant_manage(&pool, org, actor, None).await;
    let store = PgPayrollStore::new(runtime_role_pool(&pool).await);
    for day in [json!(1), json!(31), json!("LAST_DAY")] {
        for direction in ["PREVIOUS", "NEXT"] {
            let mut value = serde_json::to_value(input(entity)).unwrap();
            value["pay_date_rule"] =
                json!({"day":day,"month_offset":1,"non_business_day":direction});
            value["base_period"] = json!({"start_day":28,"month_offset":-1});
            value["variable_period"] = json!({"start_day":1,"month_offset":0});
            value["proration"] = json!("SCHEDULED_WORKDAYS");
            value["channel"] = json!("FILE_GENERIC");
            let group = store
                .create_pay_group(org, actor, serde_json::from_value(value.clone()).unwrap())
                .await
                .unwrap();
            let mut actual = serde_json::to_value(group).unwrap();
            actual.as_object_mut().unwrap().remove("id");
            assert_eq!(actual, value);
        }
    }
    let groups = store.list_pay_groups(org, actor).await.unwrap().items;
    assert_eq!(groups.len(), 6);
    for group in groups {
        assert_eq!(
            serde_json::to_value(group).unwrap()["channel"],
            "FILE_GENERIC"
        );
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn exit_paydays_resolve_the_historical_employee_group_and_deny_other_scopes(pool: PgPool) {
    use time::macros::date;
    let org = OrgId::from_uuid(Uuid::new_v4());
    let admin = seed_org_and_super_admin(&pool, *org.as_uuid(), "exit-payday").await;
    pay_access::grant_manage(&pool, org, admin, None).await;
    let entity_id = entity(&pool, org).await;
    let store = PgPayrollStore::new(runtime_role_pool(&pool).await);
    let first = store
        .create_pay_group(org, admin, input(entity_id))
        .await
        .unwrap();
    let user = seed_active_user(&pool, *org.as_uuid(), "MEMBER", "employee-exit-payday").await;
    let (employee, _) = person_fixtures::bind_user_to_distinct_person(&pool, user).await;
    sqlx::query("INSERT INTO employment_assignments(org_id,employee_id,legal_entity_id,valid_from,cause,command_id) VALUES ($1,$2,$3,'2026-01-01','MIGRATION',gen_random_uuid())")
        .bind(org.as_uuid()).bind(employee).bind(entity_id).execute(&pool).await.unwrap();
    let exit = date!(2026 - 11 - 10);
    assert_eq!(
        store.exit_payday(org, admin, employee, exit).await.unwrap(),
        Some(date!(2026 - 11 - 30))
    );
    let mut second = input(entity_id);
    second.name = "Second pay group".into();
    second.pay_date_rule.day = console_payroll_domain::pay_groups::PayDay::Day(20);
    let second = store.create_pay_group(org, admin, second).await.unwrap();
    assert_eq!(
        store.exit_payday(org, admin, employee, exit).await.unwrap(),
        None
    );
    sqlx::query("INSERT INTO employee_pay_group_assignments(org_id,employee_id,pay_group_id,effective_from,effective_to_exclusive)
       VALUES ($1,$2,$3,'2026-01-01','2026-11-15'),($1,$2,$4,'2026-11-15',NULL)")
        .bind(org.as_uuid()).bind(employee).bind(first.id).bind(second.id).execute(&pool).await.unwrap();
    assert_eq!(
        store.exit_payday(org, admin, employee, exit).await.unwrap(),
        Some(date!(2026 - 11 - 30))
    );
    assert_eq!(
        store
            .exit_payday(org, admin, employee, date!(2026 - 11 - 15))
            .await
            .unwrap(),
        Some(date!(2026 - 11 - 20))
    );
    assert_eq!(
        store.exit_payday(org, user, employee, exit).await.unwrap(),
        None
    );
}
