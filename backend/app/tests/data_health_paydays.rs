// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! The data check as served: payroll's own calendar dates a missing salary account, a company opens it, the roster
//! and Home the moment its people are in, and a saved detail is on Home and the filing list at once.
use console_kernel_core::OrgId;
use http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;
use std::time::{Duration, Instant};

#[path = "../../crates/payroll/rest/tests/fixtures/pay_view.rs"]
mod pay_access;
#[path = "support/http.rs"]
mod support;
use support::{Ctx, add_user, ctx, employee_body, structure, tenant, today_kst};

const ADMIN: &[&str] = &["SUPER_ADMIN"];

/// A payroll of the company `entity`, paid on the last day of its own month.
async fn pay_group(admin: &Ctx, entity: &str, name: &str) -> String {
    let (status, group) = admin
        .call(
            "POST",
            "/api/v1/payroll/pay-groups",
            Some(json!({
                "legal_entity_id": entity, "name": name,
                "pay_date_rule": {"day": "LAST_DAY", "month_offset": 0, "non_business_day": "PREVIOUS"},
                "base_period": {"start_day": "FIRST", "month_offset": 0},
                "variable_period": {"start_day": "FIRST", "month_offset": 0},
                "proration": "CALENDAR_DAYS", "channel": "ATTESTATION_ONLY", "sensitive": false,
                "pay_basis_allowed": ["MONTHLY"]
            })),
        )
        .await;
    assert!(status.is_success(), "{group}");
    group["id"].as_str().unwrap().to_owned()
}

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
    pay_group(&admin, &entity, "Office").await;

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

/// Until the tables are first analyzed their planner statistics are empty: a set joined to a set was then read again
/// for every person, and these reads took minutes.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn two_thousand_people_are_read_right_after_they_are_written(pool: PgPool) {
    let (org, owner) = tenant(&pool, ADMIN).await;
    let admin = ctx(&pool, org, owner, ADMIN, None).await;
    let (entity, workplace, ..) = structure(&admin).await;
    let (org_id, entity_id) = (OrgId::from_uuid(org), entity.parse().unwrap());
    pay_access::grant_manage(&pool, org_id, owner, None).await;
    let groups = [
        pay_group(&admin, &entity, "Office").await,
        pay_group(&admin, &entity, "Plant").await,
    ];
    // Someone who keeps one company's records and sees its payrolls, and no more.
    let limited = add_user(&pool, org, &[]).await;
    pay_access::grant_records_in(&pool, org_id, limited, entity_id).await;
    pay_access::grant_view(&pool, org_id, limited, Some(entity_id)).await;
    let limited = ctx(&pool, org, limited, &[], None).await;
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
    sqlx::query(
        "INSERT INTO employee_pay_group_assignments (org_id,employee_id,pay_group_id,effective_from) \
         SELECT org_id,id,($2::uuid[])[1+source_row%2],current_date FROM employees WHERE org_id=$1 AND source_sheet='Sheet'",
    )
    .bind(org)
    .bind(groups.map(|id| id.parse::<uuid::Uuid>().unwrap()))
    .execute(&pool)
    .await
    .unwrap();
    let (_, one) = admin.call("GET", "/api/v1/employees?limit=1", None).await;
    let one = format!(
        "/api/v1/hr/people/data-health?limit=1&employee_id={}",
        one["items"][0]["id"].as_str().unwrap()
    );

    let mut slow = Vec::new();
    for (who, reader, path, people, count) in [
        (
            "all",
            &admin,
            "/api/v1/hr/people/data-health?limit=1",
            "/cohort/total",
            2000,
        ),
        (
            "one company",
            &limited,
            "/api/v1/hr/people/data-health?limit=1",
            "/cohort/total",
            2000,
        ),
        ("all", &admin, &one, "/cohort/total", 1),
        ("one company", &limited, &one, "/cohort/total", 1),
        ("all", &admin, "/api/v1/employees/facets", "/total", 2000),
        (
            "all",
            &admin,
            "/api/v1/me/action-inbox?filter=turn&limit=50",
            "",
            0,
        ),
        (
            "all",
            &admin,
            "/api/v1/employees?sort=name&limit=100",
            "/total",
            2000,
        ),
    ] {
        if path.starts_with("/api/v1/employees?") {
            // The import job's last act. The roster's page is held to it; the reads above do without.
            sqlx::query("SELECT hr_refresh_import_statistics()")
                .execute(&pool)
                .await
                .unwrap();
        }
        let started = Instant::now();
        let (status, answer) = reader.call("GET", path, None).await;
        let took = started.elapsed();
        println!("{who} {path}: {took:?}");
        if path.contains("data-health?limit=1") && count > 1 {
            // Two payrolls on the same day stay two rows, a thousand people each.
            let mut paid: Vec<_> = answer["work"]["rows"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|row| row["field"] == "bank_account_missing")
                .map(|row| {
                    (
                        row["pay_group"].as_str().unwrap(),
                        row["people_count"].as_i64().unwrap(),
                    )
                })
                .collect();
            paid.sort_unstable();
            assert_eq!(paid, [("Office", 1000), ("Plant", 1000)], "{who}");
            assert_eq!(answer["id_summary"].is_null(), who != "all", "{who}");
        }
        assert_eq!(status, StatusCode::OK, "{answer}");
        if people.is_empty() {
            assert_eq!(answer["unavailable"], json!([]));
            assert_eq!(answer["items"].as_array().unwrap().len(), 50);
        } else {
            assert_eq!(answer.pointer(people), Some(&json!(count)), "{path}");
        }
        // Six times the API SLO, for one cold read on a busy machine; the warm facet read is held to the SLO itself.
        if took > Duration::from_secs(3) {
            slow.push((who, path, took));
        }
    }
    assert!(slow.is_empty(), "{slow:?}");
}

/// One read of the three screens that show the same person.
async fn screens(admin: &Ctx) -> [Value; 3] {
    let mut screens = Vec::new();
    for path in [
        "/api/v1/hr/people/data-health",
        "/api/v1/statutory/insurance-filings",
        "/api/v1/me/action-inbox?limit=50",
    ] {
        let (status, answer) = admin.call("GET", path, None).await;
        assert_eq!(status, StatusCode::OK, "{answer}");
        screens.push(answer);
    }
    screens.try_into().unwrap()
}

/// The first day an acquisition report is due: on the data check, the filing list and Home.
fn first_due([check, filings, home]: &[Value; 3]) -> [Option<String>; 3] {
    let of = |list: &Value, kind: &str, only: &str, day: &str| {
        let days = list.as_array().unwrap().iter();
        days.filter(|item| item[kind] == only)
            .filter_map(|item| Some(item[day].as_str()?[..10].to_owned()))
            .min()
    };
    [
        of(&check["work"]["rows"], "step", "ENROLMENT", "due_on"),
        of(&filings["items"], "kind", "ACQUIRE", "due_on"),
        of(&home["items"], "kind", "insurance_filing", "due"),
    ]
}

/// The person's register gaps on the data check and on Home.
fn register_gaps([check, _, home]: &[Value; 3]) -> [Vec<String>; 2] {
    let mut checked: Vec<String> = check["work"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["step"] == "REGISTER")
        .map(|row| row["field"].as_str().unwrap().to_owned())
        .collect();
    let review = home["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["kind"] == "register_review")
        .unwrap();
    let mut at_home: Vec<String> =
        serde_json::from_value(review["context"]["register"]["missing_fields"].clone()).unwrap();
    checked.sort();
    at_home.sort();
    [checked, at_home]
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_saved_detail_is_on_home_and_the_filing_list_at_once(pool: PgPool) {
    let (org, owner) = tenant(&pool, ADMIN).await;
    let admin = ctx(&pool, org, owner, ADMIN, None).await;
    let (_, _, branch, unit) = structure(&admin).await;
    let (status, hired) = admin
        .call(
            "POST",
            "/api/v1/employees",
            Some(employee_body("E-1", &branch, &unit)),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{hired}");
    let mut tx = pool.begin().await.unwrap();
    // rls-arming: ok owner takes the hire date out and opens the company before requests use console_rt.
    sqlx::raw_sql(
        "SET LOCAL session_replication_role = replica; UPDATE employees SET hire_on = NULL, hire_date = NULL; \
         UPDATE tenant_phase SET phase = 'OPERATING', go_live_at = now() - interval '60 days', \
                go_live_by = (SELECT id FROM users LIMIT 1), go_live_preview_digest = repeat('0', 64)",
    )
    .execute(tx.as_mut())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let person = format!(
        "/api/v1/employees/{}",
        hired["employee"]["id"].as_str().unwrap()
    );
    let save = async |changes: Value| {
        let (_, read) = admin.call("GET", &person, None).await;
        let body = json!({ "expected_updated_at": read["employee"]["updated_at"], "reason_code": "", "changes": changes });
        let (status, saved) = admin.call("PATCH", &person, Some(body)).await;
        assert!(status.is_success(), "{saved}");
    };

    let before = screens(&admin).await;
    let [checked, at_home] = register_gaps(&before);
    assert_eq!(checked, at_home);
    for field in ["address", "hire"] {
        assert!(checked.contains(&field.to_owned()), "{checked:?}");
    }
    assert_eq!(first_due(&before), [None, None, None]);

    save(json!({ "address": { "source": "MANUAL_UNVERIFIED", "road_addr_part1": "1 Main road", "si_nm": "Seoul", "sgg_nm": "Gangnam" } })).await;
    let [checked, at_home] = register_gaps(&screens(&admin).await);
    assert_eq!(checked, at_home);
    assert!(!checked.contains(&"address".to_owned()), "{checked:?}");

    // The day someone joined starts the clock of their acquisition report.
    save(json!({ "hire_date": today_kst() })).await;
    let after = screens(&admin).await;
    let [checked, listed, home] = first_due(&after);
    assert!(checked.is_some(), "{after:?}");
    assert_eq!((&checked, &checked), (&listed, &home));
}
