//! A corrected hire date reaches every reader of the employment's start: status since, the
//! history row, the hire case, the contract, the worker register, notice pay and the acquisition line,
//! in setup and in operation.

use std::collections::BTreeSet;

use console_hr_adapter_postgres::HrError;
use console_hr_adapter_postgres::clock::today_kst;
use console_hr_adapter_postgres::corrections::SecondPersonContext;
use console_hr_adapter_postgres::statutory::{FilingQuery, FilingTask, RegisterQuery};
use console_kernel_core::{BranchScope, UserId};
use console_platform_authz::{Principal, Role};
use console_platform_test_support::soft_passkey::passkey_service;
use serde_json::{Value, json};
use sqlx::PgPool;
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use super::fixture::{Fixture, fixture};

const SECOND: SecondPersonContext = SecondPersonContext {
    other_eligible_holders: 1,
    routed: true,
    sole_holder_refuse: false,
};

pub(super) struct Dates {
    pub(super) entered: String,
    pub(super) corrected: String,
}

pub(super) fn dates() -> Dates {
    let today = today_kst();
    Dates {
        entered: (today - Duration::days(20)).to_string(),
        corrected: (today - Duration::days(200)).to_string(),
    }
}

/// Files the correction and has a second HR holder apply it.
pub(super) async fn correct_hire(
    f: &Fixture,
    pool: &PgPool,
    employee: Uuid,
    to: &str,
) -> Result<(), HrError> {
    let updated_at: OffsetDateTime =
        sqlx::query_scalar("SELECT updated_at FROM employees WHERE id = $1")
            .bind(employee)
            .fetch_one(pool)
            .await
            .unwrap();
    let body = serde_json::from_value(json!({
        "expected_updated_at": updated_at.format(&Rfc3339).unwrap(),
        "changes": {"hire_date": to},
        "reason_code": "DATA_ENTRY_ERROR",
    }))
    .unwrap();
    let filed =
        f.hr.correct_employee(
            f.principal.clone(),
            &passkey_service(),
            employee,
            body,
            SECOND,
        )
        .await?;
    let request = filed
        .pending_request
        .expect("a hire date waits for a second person");
    let user = UserId::new();
    sqlx::query("INSERT INTO users (id, display_name, roles, org_id) VALUES ($1, 'HR2', $2, $3)")
        .bind(*user.as_uuid())
        .bind(["SUPER_ADMIN"])
        .bind(f.principal.org_id.as_uuid())
        .execute(pool)
        .await
        .unwrap();
    let second = Principal::new(
        user,
        f.principal.org_id,
        BTreeSet::from([Role::SuperAdmin]),
        BranchScope::All,
    );
    let decide =
        serde_json::from_value(json!({"decision": "APPLY", "reason_code": "CONFIRMED"})).unwrap();
    f.hr.decide_change_request(second, request.id, decide, SECOND)
        .await?;
    Ok(())
}

/// A fixed-term hire on `entered`, placed at a named workplace from that date.
pub(super) async fn hire(f: &Fixture, pool: &PgPool, key: &str, site: Uuid, entered: &str) -> Uuid {
    let mut body = f.body(key, "CONTRACT");
    body.hire_date = Some(entered.to_owned());
    body.contract_start_date = Some(entered.to_owned());
    body.contract_end_date = Some((today_kst() + Duration::days(300)).to_string());
    let employee = f.create(body).await.unwrap().employee_id();
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO employment_assignments (org_id,employee_id,legal_entity_id,workplace_id,valid_from,cause,command_id) \
         SELECT org_id,$2,legal_entity_id,id,$3::date,'MIGRATION',gen_random_uuid() FROM workplaces WHERE id=$1",
    )
    .bind(site)
    .bind(employee)
    .bind(entered)
    .execute(tx.as_mut())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    // A tenant from before employment periods carries a confirmed period from the entered date.
    sqlx::query("SELECT employment_backfill($1)")
        .bind(f.principal.org_id.as_uuid())
        .execute(pool)
        .await
        .unwrap();
    let period: Option<String> = sqlx::query_scalar(
        "SELECT hire_date::text FROM employment_heads WHERE employee_id = $1 AND NOT needs_confirmation",
    )
    .bind(employee)
    .fetch_optional(pool)
    .await
    .unwrap();
    assert_eq!(period.as_deref(), Some(entered), "a confirmed period");
    employee
}

pub(super) async fn site(f: &Fixture, pool: &PgPool) -> Uuid {
    // One id names the legal entity and its one workplace.
    let site = Uuid::new_v4();
    let mut tx = pool.begin().await.unwrap();
    for sql in [
        "SET LOCAL session_replication_role = replica",
        "INSERT INTO legal_entities (org_id,id,needs_confirmation,created_change_mode) VALUES ($1,$2,true,'MIGRATION')",
        "INSERT INTO workplaces (org_id,id,legal_entity_id,needs_confirmation,created_change_mode) VALUES ($1,$2,$2,true,'MIGRATION')",
        "INSERT INTO workplace_revisions (org_id,workplace_id,version,command_id,effective_from,name,status,change_mode,reason_code,payload_digest,settings_snapshot) \
         VALUES ($1,$2,1,gen_random_uuid(),'2020-01-01','Site','CONTINUING','MIGRATION','test',sha256('x'::bytea),'{}')",
    ] {
        let q = sqlx::query(sql);
        let q = if sql.starts_with("SET") {
            q
        } else {
            q.bind(f.principal.org_id.as_uuid()).bind(site)
        };
        q.execute(tx.as_mut()).await.unwrap();
    }
    tx.commit().await.unwrap();
    site
}

pub(super) async fn operate(f: &Fixture, pool: &PgPool) {
    // rls-arming: ok test fixture records the tenant's go-live, well before every date used here.
    sqlx::query("UPDATE tenant_phase SET phase='OPERATING',go_live_at=now()-interval '400 days',go_live_by=$2,go_live_preview_digest=repeat('0',64) WHERE org_id=$1")
        .bind(f.principal.org_id.as_uuid())
        .bind(f.principal.user_id.as_uuid())
        .execute(pool)
        .await
        .unwrap();
}

pub(super) async fn onboard(f: &Fixture, employee: Uuid) -> Value {
    let page =
        f.hr.lifecycle_events(f.principal.clone(), employee, Default::default(), false)
            .await
            .unwrap();
    let row = page
        .items
        .iter()
        .find(|e| e.event_type == "ONBOARD")
        .expect("the hire's ONBOARD row");
    serde_json::to_value(row).unwrap()
}

/// Notice for a dismissal ten days out, served today: owed only past the minimum service.
async fn notice_owed(f: &Fixture, employee: Uuid) -> Option<bool> {
    let query = serde_json::from_value(json!({
        "effective_exit_date": (today_kst() + Duration::days(10)).to_string(),
        "exit_reason_code": "DISCIPLINARY_DISMISSAL",
        "dismissal_notice_served_on": today_kst().to_string(),
    }))
    .unwrap();
    let guards =
        f.hr.employee_exit_guards(f.principal.clone(), employee, query)
            .await
            .unwrap();
    guards.notice_pay.and_then(|pay| pay.owed)
}

pub(super) async fn acquisitions(f: &Fixture, pool: &PgPool, employee: Uuid) -> Vec<FilingTask> {
    let mut conn = pool.acquire().await.unwrap();
    let register =
        console_compliance_adapter_postgres::statutory::load_statutory_register(&mut conn)
            .await
            .unwrap();
    drop(conn);
    let query = FilingQuery {
        kind: Some("ACQUIRE".to_owned()),
        ..Default::default()
    };
    f.hr.insurance_filings(f.principal.clone(), query, register)
        .await
        .unwrap()
        .items
        .into_iter()
        .filter(|line| line.employee_id == employee)
        .collect()
}

async fn hire_date_follows(pool: PgPool, operating: bool) {
    let f = fixture(pool.clone()).await;
    if operating {
        operate(&f, &pool).await;
    }
    let site = site(&f, &pool).await;
    let Dates { entered, corrected } = dates();
    let employee = hire(&f, &pool, "hire-follow", site, &entered).await;
    assert_eq!(
        notice_owed(&f, employee).await,
        Some(false),
        "twenty days' service"
    );

    correct_hire(&f, &pool, employee, &corrected).await.unwrap();

    let detail =
        f.hr.employee_detail(f.principal.clone(), employee)
            .await
            .unwrap();
    let card = serde_json::to_value(&detail.employee).unwrap();
    assert_eq!(card["status_since"], json!(corrected), "{card}");
    assert_eq!(card["contract_start_date"], json!(corrected), "{card}");

    let row = onboard(&f, employee).await;
    assert_eq!(row["effective_date"], json!(corrected), "{row}");
    assert_eq!(row["corrected_from"], json!(entered), "{row}");
    assert!(row.get("acquisition_refile").is_none(), "{row}");

    let cases =
        f.hr.employee_lifecycle_cases(f.principal.clone(), employee)
            .await
            .unwrap();
    let case = cases
        .iter()
        .find(|c| c.kind == "HIRE")
        .expect("a hire case");
    let case = serde_json::to_value(case).unwrap();
    assert_eq!(case["effective_date"], json!(corrected), "{case}");
    assert_eq!(case["corrected_from"], json!(entered), "{case}");

    let register =
        f.hr.worker_register(
            f.principal.clone(),
            RegisterQuery {
                workplace_id: site,
                as_of: today_kst().to_string(),
                after: None,
                limit: None,
            },
        )
        .await
        .unwrap();
    let cells = &register
        .items
        .iter()
        .find(|r| r.employee_id == employee)
        .expect("on the register")
        .cells;
    assert!(cells.contains(&corrected), "{cells:?}");
    assert!(!cells.contains(&entered), "{cells:?}");

    assert_eq!(
        notice_owed(&f, employee).await,
        Some(true),
        "two hundred days' service"
    );

    if operating {
        let lines = acquisitions(&f, &pool, employee).await;
        assert!(!lines.is_empty());
        for line in &lines {
            assert_eq!(line.effective_date, corrected, "{line:?}");
            assert_eq!(
                line.workplace_id,
                Some(site),
                "placed where the employment first worked"
            );
            assert_eq!(
                line.acquired_on.as_deref(),
                Some(corrected.as_str()),
                "{line:?}"
            );
            assert_eq!(
                serde_json::to_value(line)
                    .unwrap()
                    .get("corrected_hire_date"),
                None
            );
        }
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_corrected_hire_date_reaches_every_reader_in_setup(pool: PgPool) {
    hire_date_follows(pool, false).await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_corrected_hire_date_reaches_every_reader_in_operation(pool: PgPool) {
    hire_date_follows(pool, true).await;
}
