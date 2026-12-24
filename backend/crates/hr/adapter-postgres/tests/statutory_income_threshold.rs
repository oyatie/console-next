// SPDX-License-Identifier: LicenseRef-Proprietary
//! From 2027 employment insurance turns on monthly income, and the decree has not published the amount.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod support;
#[path = "statutory/world.rs"]
mod world;
use console_compliance_domain::statutory::{
    StatutoryRegister,
    filing::{Applicability, FilingFacts, Reason},
};
use console_hr_adapter_postgres::statutory::{RecordFiling, RequestFiling};
use console_hr_application::statutory::{FilingInput, assess};
use serde_json::{Value, json};
use sqlx::PgPool;
use support::principal;
use uuid::Uuid;
use world::{World, register_rules, world};

/// A person hired yesterday, with the income test of 2027 on every rule row whatever day the test runs.
async fn hired_under_the_income_test(pool: &PgPool) -> (World, String) {
    let w = world(pool).await;
    let changed = sqlx::query(
        "UPDATE statutory_rules rule SET filing_rule=jsonb_set(rule.filing_rule,'{exclusions}',next.filing_rule->'exclusions') \
         FROM statutory_rules next WHERE next.code=rule.code AND next.effective_from='2027-01-01' \
         AND next.filing_rule->'exclusions' @> '[{\"type\":\"INCOME\",\"threshold_won\":null}]' \
         AND rule.effective_from>='2026-01-01'",
    )
    .execute(pool)
    .await
    .unwrap();
    assert!(
        changed.rows_affected() >= 4,
        "the amount is published: test it instead"
    );
    let mut tx = pool.begin().await.unwrap();
    for sql in [
        "SET LOCAL session_replication_role=replica",
        "UPDATE employees SET hire_on=entity_today()-1,hire_date=(entity_today()-1)::text",
        "UPDATE employment_assignments SET valid_from=entity_today()-1",
        "UPDATE employee_lifecycle_events SET effective_date=(entity_today()-1)::text",
    ] {
        sqlx::query(sql).execute(tx.as_mut()).await.unwrap();
    }
    tx.commit().await.unwrap();
    let today = sqlx::query_scalar("SELECT entity_today()::text")
        .fetch_one(pool)
        .await
        .unwrap();
    (w, today)
}

/// What an operator knows about an ordinary worker, with `changed` on top.
fn filed(on: &str, changed: Value) -> RecordFiling {
    let mut facts = json!({"monthly_hours":160,"weekly_hours":40,"continuous_months":1,"daily":false,
        "foreign":false,"director_without_worker_status":false});
    facts
        .as_object_mut()
        .unwrap()
        .extend(changed.as_object().unwrap().clone());
    serde_json::from_value(
        json!({"expected_version":0,"action":"COMPLETE","completed_on":on,
        "receipt_number":"income-001","applicability_facts":facts}),
    )
    .unwrap()
}

async fn record(
    pool: &PgPool,
    w: &World,
    (event, kind, insurer): (Uuid, &str, &str),
    body: RecordFiling,
) -> Result<String, (u16, &'static str)> {
    w.tenant
        .hr
        .record_insurance_filing(
            principal(w.tenant.org, w.user),
            (event, kind.into(), insurer.into()),
            Uuid::new_v4().to_string(),
            body,
            register_rules(pool).await,
        )
        .await
        .map(|task| task.state)
        .map_err(|error| (error.status.as_u16(), error.code))
}

const REFUSED: Result<String, (u16, &str)> = Err((422, "filing_applicability_unverified"));

/// Until a decree names the amount, exactly these rules wait for it; publishing it takes a migration for all four.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_unpublished_income_amounts_are_reread_by_the_watch_deadline(pool: PgPool) {
    let pending: Vec<String> = sqlx::query_scalar(
        "SELECT code FROM statutory_rules WHERE jsonb_path_exists(filing_rule, \
         '$.exclusions[*] ? (@.type == \"INCOME\" && @.threshold_won == null)') ORDER BY code",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        pending,
        [
            "ins.deadline.acquire.ei",
            "ins.deadline.acquire.iaci",
            "ins.deadline.lose.iaci",
            "ins.filing.acquire_requested.ei",
        ]
    );
    assert!(
        time::OffsetDateTime::now_utc().date() < time::macros::date!(2027 - 01 - 29),
        "EXPIRED: re-read the Enforcement Decree of the Employment Insurance Act for the 2027 income amount, \
         then publish it in a migration or extend this watch"
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_acquisition_filed_before_the_income_amount_is_published_is_recorded(pool: PgPool) {
    let (w, today) = hired_under_the_income_test(&pool).await;
    let hire = (w.event, "ACQUIRE", "EI");
    // What the operator can answer is still asked: the visa of a foreign worker, and any nationality at all.
    for open in [json!({"foreign":true}), json!({"foreign":null})] {
        assert_eq!(record(&pool, &w, hire, filed(&today, open)).await, REFUSED);
    }
    // A daily worker is reported by the monthly confirmation of work, before and after 2027.
    let daily = filed(&today, json!({"daily":true}));
    assert_eq!(record(&pool, &w, hire, daily).await, REFUSED);
    let done = record(&pool, &w, hire, filed(&today, json!({}))).await;
    assert_eq!(done, Ok("DONE".into()));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_acquisition_a_worker_asks_for_is_recorded_before_the_amount_is_published(pool: PgPool) {
    let (w, today) = hired_under_the_income_test(&pool).await;
    let asked = RequestFiling {
        source_event_id: w.event,
        filing_kind: serde_json::from_value(json!("ACQUIRE_REQUESTED")).unwrap(),
        anchor_on: today.clone(),
    };
    let page = w
        .tenant
        .hr
        .request_insurance_filing(
            principal(w.tenant.org, w.user),
            "asked".into(),
            asked,
            register_rules(&pool).await,
        )
        .await
        .unwrap();
    let task = page.items.iter().find(|t| t.insurer == "EI").unwrap();
    assert!(task.dates.as_ref().unwrap().without_delay);
    let done = record(
        &pool,
        &w,
        (w.event, "ACQUIRE", "EI"),
        filed(&today, json!({"foreign":true,"visa":"OPTED_IN"})),
    )
    .await;
    assert_eq!(done, Ok("DONE".into()));
}

/// Leaves the job yesterday, the day after which every loss may be filed.
async fn left(pool: &PgPool, w: &World) -> Uuid {
    let exit = Uuid::new_v4();
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role=replica")
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO employee_lifecycle_events(org_id,id,employee_id,event_type,to_status,effective_date,comment,created_by,state) \
         VALUES ($1,$2,$3,'TERMINATE','EXITED',(entity_today()-1)::text,'exit',$4,'APPLIED')",
    )
    .bind(w.tenant.org)
    .bind(exit)
    .bind(w.employee)
    .bind(w.user.as_uuid())
    .execute(tx.as_mut())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    exit
}

/// Only the loss of employment insurance carries a reason code.
fn lost(insurer: &str, on: &str, changed: Value) -> RecordFiling {
    RecordFiling {
        total_remuneration_won: Some(3_000_000),
        loss_code: (insurer == "EI").then(|| "11".into()),
        ..filed(on, changed)
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_loss_is_recorded_before_the_income_amount_is_published(pool: PgPool) {
    let (w, today) = hired_under_the_income_test(&pool).await;
    let loss = (left(&pool, &w).await, "LOSE", "IACI");
    let open_visa = lost("IACI", &today, json!({"foreign":true}));
    assert_eq!(record(&pool, &w, loss, open_visa).await, REFUSED);
    let done = record(&pool, &w, loss, lost("IACI", &today, json!({}))).await;
    assert_eq!(done, Ok("DONE".into()));
}

/// Fifty hours a month is under the hours test that the employment insurance loss still carries in 2027.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn whoever_was_reported_as_insured_is_reported_as_left_whatever_the_hours(pool: PgPool) {
    let short = json!({"monthly_hours":50,"weekly_hours":10,"foreign":null});
    let (w, today) = hired_under_the_income_test(&pool).await;
    let hire = (w.event, "ACQUIRE", "EI");
    let exit = left(&pool, &w).await;

    // Nobody reported the hire: the rule's own tests decide.
    for insurer in ["EI", "IACI"] {
        let loss = lost(insurer, &today, short.clone());
        assert_eq!(
            record(&pool, &w, (exit, "LOSE", insurer), loss).await,
            REFUSED
        );
    }
    let mut hours = short.clone();
    hours["foreign"] = json!(false);
    assert_eq!(
        record(&pool, &w, hire, filed(&today, hours)).await,
        Ok("DONE".into())
    );
    // Withdrawn, the report no longer says that the person was insured.
    let undo = |version| {
        serde_json::from_value(json!({"expected_version":version,"action":"UNDO"})).unwrap()
    };
    assert!(record(&pool, &w, hire, undo(1)).await.is_ok());
    let loss = lost("EI", &today, short.clone());
    assert_eq!(record(&pool, &w, (exit, "LOSE", "EI"), loss).await, REFUSED);
    let again = RecordFiling {
        expected_version: 2,
        ..filed(&today, json!({"monthly_hours":50,"weekly_hours":10}))
    };
    assert_eq!(record(&pool, &w, hire, again).await, Ok("DONE".into()));

    // The report of the hire to employment insurance also covers accident insurance, so both losses are due.
    for insurer in ["IACI", "EI"] {
        let loss = lost(insurer, &today, short.clone());
        assert_eq!(
            record(&pool, &w, (exit, "LOSE", insurer), loss).await,
            Ok("DONE".into()),
            "{insurer}"
        );
    }
}

/// Whether employment insurance is due for somebody with these monthly hours, by the rows of the register.
fn employment_insurance(
    register: &StatutoryRegister,
    (kind, on, acquired_on): (&str, time::Date, time::Date),
    acquisition_filed: bool,
    monthly_hours: u16,
) -> Applicability {
    let input = FilingInput {
        kind,
        insurer: "EI",
        on,
        acquired_on: Some(acquired_on),
        ended_on: None,
        requested_acquisition_on: None,
        today: on.next_day().unwrap(),
        facts: FilingFacts {
            monthly_hours: Some(monthly_hours),
            weekly_hours: Some(monthly_hours / 5),
            continuous_months: Some(2),
            foreign: Some(false),
            multiple_jobs_covered: Some(false),
            ..Default::default()
        },
        birth_date: None,
        employment_type: Some("REGULAR".into()),
        nationality: None,
        action: None,
        employment_filed: false,
        acquisition_filed,
        request: false,
    };
    assess(input, register).unwrap().unwrap().applicability
}

/// Article 2 of the addenda to Act no. 21473: whoever was insured before 2027 stays insured under the hours test until
/// they first leave. The income test begins with the next employment.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn whoever_was_insured_before_2027_stays_under_the_hours_test_until_they_first_leave(
    pool: PgPool,
) {
    use time::macros::date;
    let register = register_rules(&pool).await;
    let left = ("LOSE", date!(2027 - 02 - 10), date!(2026 - 03 - 02));
    let short = Applicability::NotApplicable {
        reason: Reason::ShortHours,
    };
    for (event, acquisition_filed, monthly_hours, expected) in [
        // Nobody recorded the hire of 2026: the hours decide, and no income is asked for.
        (left, false, 80, Applicability::Applies),
        (left, false, 50, short),
        // Reported as insured in 2026, with fewer hours since: still insured, so the loss is due.
        (left, true, 50, Applicability::Applies),
        // Hired again in 2027: the income decides now, whatever the hours.
        (
            ("ACQUIRE", date!(2027 - 03 - 02), date!(2027 - 03 - 02)),
            false,
            80,
            Applicability::Unknown {
                missing: vec!["income_threshold_pending"],
            },
        ),
    ] {
        assert_eq!(
            employment_insurance(&register, event, acquisition_filed, monthly_hours),
            expected,
            "{event:?} filed={acquisition_filed} hours={monthly_hours}"
        );
    }
}
