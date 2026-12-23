// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! The data check as served: payroll's own calendar dates a missing salary account, and a company opens it, the
//! roster and Home the moment its people are in.
use console_kernel_core::OrgId;
use http::StatusCode;
use serde_json::json;
use sqlx::PgPool;
use std::time::{Duration, Instant};

#[path = "../../crates/payroll/rest/tests/fixtures/pay_view.rs"]
mod pay_access;
#[path = "support/http.rs"]
mod support;
use support::{ctx, employee_body, structure, tenant};

const ADMIN: &[&str] = &["SUPER_ADMIN"];

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_missing_account_is_due_on_the_pay_groups_next_payday(pool: PgPool) {
    let (org, owner) = tenant(&pool, ADMIN).await;
    pay_access::grant_manage(&pool, OrgId::from_uuid(org), owner, None).await;
    let admin = ctx(&pool, org, owner, ADMIN, None).await;
    let (entity, _, branch, unit) = structure(&admin).await;
    let (status, hired) = admin
        .call(
            "POST",
            "/api/v1/employees",
            Some(employee_body("E-1", &branch, &unit)),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{hired}");
    let (status, group) = admin
        .call(
            "POST",
            "/api/v1/payroll/pay-groups",
            Some(json!({
                "legal_entity_id": entity, "name": "Office",
                "pay_date_rule": {"day": "LAST_DAY", "month_offset": 0, "non_business_day": "PREVIOUS"},
                "base_period": {"start_day": "FIRST", "month_offset": 0},
                "variable_period": {"start_day": "FIRST", "month_offset": 0},
                "proration": "CALENDAR_DAYS", "channel": "ATTESTATION_ONLY", "sensitive": false,
                "pay_basis_allowed": ["MONTHLY"]
            })),
        )
        .await;
    assert!(status.is_success(), "{group}");

    let (status, health) = admin
        .call("GET", "/api/v1/hr/people/data-health", None)
        .await;
    assert_eq!(status, StatusCode::OK, "{health}");
    let account = health["work"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["field"] == "bank_account_missing")
        .unwrap();
    assert_eq!(
        (&account["step"], &account["pay_group"]),
        (&json!("PAYDAY"), &json!("Office")),
        "{account}"
    );
    assert!(account["due_in_days"].as_i64().unwrap() >= 0, "{account}");
}

/// 2,000 people in one transaction, as an import leaves them.
async fn import(pool: &PgPool, org: uuid::Uuid, actor: uuid::Uuid, entity: &str, workplace: &str) {
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role=replica")
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query(
        "WITH people AS (INSERT INTO employees (org_id,company,name,employee_number,employment_status,source_filename,source_sheet,source_row,source_key,raw_row,source_metadata,hire_date,hire_on) \
           SELECT $1,'Test','Worker '||n,'S-'||n,'ACTIVE','test.xlsx','Sheet',n,'scale-'||n,'{}','{}',current_date::text,current_date FROM generate_series(1,2000) n RETURNING *), \
         persons AS (INSERT INTO persons (org_id,id) SELECT org_id,id FROM people), \
         revisions AS (INSERT INTO person_revisions (org_id,person_id,version,command_id,actor_id,payload_digest,attributes,receipt) \
           SELECT org_id,id,1,gen_random_uuid(),$2,decode(repeat('00',32),'hex'),jsonb_build_object('legal_name',name),'{}' FROM people), \
         bindings AS (INSERT INTO employee_person_bindings (org_id,employee_id,person_id,actor_id,payload_digest) SELECT org_id,id,id,$2,decode(repeat('00',32),'hex') FROM people), \
         profiles AS (INSERT INTO employee_employment_profiles (org_id,employee_id,employment_type,phone_e164,base_pay,idempotency_key,request_hash,created_by) \
           SELECT org_id,id,'REGULAR','+821012345678',0,source_key,repeat('a',64),$2 FROM people), \
         places AS (INSERT INTO employment_assignments (org_id,employee_id,legal_entity_id,workplace_id,valid_from,cause,command_id) \
           SELECT org_id,id,$3::uuid,$4::uuid,current_date,'MIGRATION',gen_random_uuid() FROM people) \
         INSERT INTO employee_lifecycle_events (org_id,employee_id,event_type,to_status,effective_date,comment,created_by,state) \
           SELECT org_id,id,'ONBOARD','ACTIVE',current_date::text,'hire',$2,'APPLIED' FROM people",
    )
    .bind(org)
    .bind(actor)
    .bind(entity)
    .bind(workplace)
    .execute(tx.as_mut())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// Until the server first analyzes the tables, their planner statistics are empty: a set joined to a set was then
/// read again for every person, and these reads took minutes.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn two_thousand_people_are_read_right_after_they_are_written(pool: PgPool) {
    let (org, owner) = tenant(&pool, ADMIN).await;
    let admin = ctx(&pool, org, owner, ADMIN, None).await;
    let (entity, workplace, ..) = structure(&admin).await;
    // The server's own analyze would come within a minute; here it never does.
    sqlx::raw_sql(
        "DO $$ DECLARE r record; BEGIN FOR r IN SELECT oid::regclass AS name FROM pg_class \
           WHERE relkind='r' AND relnamespace='public'::regnamespace \
         LOOP EXECUTE format('ALTER TABLE %s SET (autovacuum_enabled=false)', r.name); END LOOP; END $$",
    )
    .execute(&pool)
    .await
    .unwrap();
    import(&pool, org, *owner.as_uuid(), &entity, &workplace).await;

    let mut slow = Vec::new();
    for (path, people) in [
        ("/api/v1/hr/people/data-health?limit=1", "/cohort/total"),
        ("/api/v1/employees?sort=name&limit=100", "/total"),
        ("/api/v1/employees/facets", "/total"),
        ("/api/v1/me/action-inbox?filter=turn&limit=50", ""),
    ] {
        let started = Instant::now();
        let (status, answer) = admin.call("GET", path, None).await;
        let took = started.elapsed();
        println!("{path}: {took:?}");
        assert_eq!(status, StatusCode::OK, "{answer}");
        if people.is_empty() {
            assert_eq!(answer["unavailable"], json!([]));
            assert_eq!(answer["items"].as_array().unwrap().len(), 50);
        } else {
            assert_eq!(answer.pointer(people), Some(&json!(2000)), "{path}");
        }
        // Six times the API SLO, for one cold read on a busy machine; the warm facet read is held to the SLO itself.
        if took > Duration::from_secs(3) {
            slow.push((path, took));
        }
    }
    assert!(slow.is_empty(), "{slow:?}");
}
