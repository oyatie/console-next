// SPDX-License-Identifier: LicenseRef-Proprietary
//! A locked payroll or accounting period on the closing day holds for everybody the plan moves. It is
//! told once, as the period and its lock, when the close is planned and when the day finds it locked. An
//! exit from before the plan has a day of its own, so there the person is named.

use console_hr_adapter_postgres::HrError;
use serde_json::{Value, json};
use sqlx::PgPool;
use time::{Date, Duration};
use uuid::Uuid;

use crate::close_support::ORG;
use crate::fixture::*;
use crate::group::{facts, other_entity};

/// Locks the days around `day` and returns the one refusal it is told as.
async fn lock(owner: &PgPool, domain: &str, day: Date) -> Value {
    let around = Duration::days(2);
    lock_from(owner, domain, (day - around, day + around), day).await
}

/// Locks the days `from` to `to` and returns the refusal for `day`, the first one needed of them.
async fn lock_from(owner: &PgPool, domain: &str, (from, to): (Date, Date), day: Date) -> Value {
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO period_locks (org_id, domain, period_start, period_end, reason) \
         VALUES ($1, $2, $3, $4, 'Synthetic closed period') RETURNING id",
    )
    .bind(ORG)
    .bind(domain)
    .bind(from)
    .bind(to)
    .fetch_one(owner)
    .await
    .unwrap();
    json!({ "code": "period_locked", "day": day.to_string(), "domain": domain, "lock_id": id,
        "period_start": from.to_string(), "period_end": to.to_string() })
}

async fn unlock(owner: &PgPool) {
    sqlx::query(
        "UPDATE period_locks SET unlocked_at = now(), unlock_reason = 'Synthetic reopen' WHERE unlocked_at IS NULL",
    )
    .execute(owner)
    .await
    .unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_locked_period_refuses_a_plan_once(owner: PgPool) {
    let s = Site::new(&owner).await;
    let (b, b_unit) = other_entity(&s.w).await;
    let plan = |kim: Value, others: &dyn Fn(Uuid) -> Value| {
        json!({
            "closed_on": today().to_string(),
            "units": [{ "org_unit_id": s.dev, "action": "DISSOLVE" }, { "org_unit_id": s.logistics, "action": "DISSOLVE" }],
            "people": [kim, others(s.lee), others(s.park), others(s.choi)],
        })
    };
    let transfer =
        |id: Uuid| json!({ "employee_id": id, "action": "TRANSFER", "to_org_unit_id": s.hr_team });
    let exit = |id: Uuid| json!({ "employee_id": id, "action": "EXIT" });
    let elsewhere = json!({ "employee_id": s.kim, "action": "GROUP_TRANSFER", "to_org_unit_id": b_unit,
        "to_workplace_id": b, "group_transfer": facts() });
    // The last one locks the closing day alone, on which only the group transfer takes effect.
    let last_day = today() - Duration::days(1);
    for (domain, around, first, body) in [
        ("payroll", 2, today(), plan(transfer(s.kim), &transfer)),
        ("accounting", 2, today(), plan(transfer(s.kim), &transfer)),
        ("payroll", 2, last_day, plan(elsewhere.clone(), &exit)),
        ("payroll", 0, today(), plan(elsewhere, &exit)),
    ] {
        let around = Duration::days(around);
        let told = lock_from(&owner, domain, (today() - around, today() + around), first).await;
        let e = s.plan(body).await.unwrap_err();
        assert_eq!((e.status.as_u16(), e.code), (422, "close_plan_refused"));
        assert_eq!(*e.refusals.unwrap(), json!([told]));
        assert_eq!(nothing_written(&owner).await, (0, 0, 0, 0));
        unlock(&owner).await;
    }
}

/// A plan in which all four leave.
fn everybody_leaves(s: &Site, closed_on: Date) -> Value {
    let people =
        [s.kim, s.lee, s.park, s.choi].map(|id| json!({ "employee_id": id, "action": "EXIT" }));
    json!({
        "closed_on": closed_on.to_string(),
        "units": [{ "org_unit_id": s.dev, "action": "DISSOLVE" }, { "org_unit_id": s.logistics, "action": "DISSOLVE" }],
        "people": people,
    })
}

async fn refusals(s: &Site, plan: Value) -> Value {
    let e = s.plan(plan).await.unwrap_err();
    assert_eq!((e.status.as_u16(), e.code), (422, "close_plan_refused"));
    *e.refusals.unwrap()
}

/// `period`, told for the exits that `people` had before the plan.
async fn named(owner: &PgPool, period: &Value, people: &[Uuid]) -> Value {
    let cases: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT employee_id, id FROM employee_exit_cases WHERE employee_id = ANY($1) ORDER BY employee_id",
    )
    .bind(people)
    .fetch_all(owner)
    .await
    .unwrap();
    assert_eq!(cases.len(), people.len());
    cases
        .into_iter()
        .map(|(employee, case)| {
            let mut told = period.clone();
            told["code"] = json!("exit_day_locked");
            told["employee_id"] = json!(employee);
            told["exit_case_id"] = json!(case);
            told
        })
        .collect()
}

async fn cancel(s: &Site) {
    let who = s.planner(Uuid::new_v4());
    s.hr.cancel_workplace_close(who, s.w.branch).await.unwrap();
}

/// HR's confirmation of the person's exit.
async fn confirm(s: &Site, owner: &PgPool, employee: Uuid) -> Result<Value, HrError> {
    let case = sqlx::query_scalar("SELECT id FROM employee_exit_cases WHERE employee_id = $1")
        .bind(employee)
        .fetch_one(owner)
        .await
        .unwrap();
    let body = serde_json::from_value(json!({
        "signoffs": { "privacy_notice_ack": true, "korean_labor_law_ack": true, "payroll_cutoff_ack": true, "retirement_settlement_ack": true },
        "notice_disposition": { "kind": "PAY_IN_LIEU" },
        "dismissal_notice": { "reason_text": "Synthetic", "served_on": today().to_string(), "method": "CERTIFIED_MAIL", "evidence_ref": "synthetic" },
    }))
    .unwrap();
    let who = s.planner(Uuid::new_v4());
    let done =
        s.hr.confirm_exit_case(who.principal, None, case, body)
            .await?;
    Ok(serde_json::to_value(done).unwrap())
}

/// A new exit is dated the day before the closing day, and once that day has passed HR's confirmation
/// ends the employment on it. The plan asks about the same day.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_plan_asks_about_the_last_working_day(owner: PgPool) {
    let s = Site::new(&owner).await;
    let last_day = today() - Duration::days(1);
    let told = lock_from(&owner, "payroll", (last_day, last_day), last_day).await;
    assert_eq!(
        refusals(&s, everybody_leaves(&s, today())).await,
        json!([told])
    );
    assert_eq!(nothing_written(&owner).await, (0, 0, 0, 0));
    unlock(&owner).await;

    // Everybody has left by the closing day, so a lock on that day alone stands in nobody's way.
    lock_from(&owner, "payroll", (today(), today()), today()).await;
    let job = s.plan(everybody_leaves(&s, today())).await.unwrap();
    assert_eq!(job.state, "WAITING");
    confirm(&s, &owner, s.lee).await.unwrap();

    lock_from(&owner, "accounting", (last_day, last_day), last_day).await;
    let e = confirm(&s, &owner, s.kim).await.unwrap_err();
    assert_eq!(e.code, "period_locked");
}

/// An exit from before the plan keeps its own date, whichever closing day is chosen. Until the
/// employment has ended on it, that date is still to be written, also when HR has confirmed it ahead.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_plan_names_whose_earlier_exit_falls_in_a_locked_period(owner: PgPool) {
    let s = Site::new(&owner).await;
    let last_day = today() + Duration::days(3);
    s.plan(everybody_leaves(&s, last_day + Duration::days(1)))
        .await
        .unwrap();
    cancel(&s).await;
    let confirmed = confirm(&s, &owner, s.kim).await.unwrap();
    assert_eq!(confirmed["status"], "HR_CONFIRMED");
    assert_eq!(confirmed["exit_event_state"], "SCHEDULED");

    // Nothing is written on the day before the closing day: nobody's exit is new.
    let later = everybody_leaves(&s, last_day + Duration::days(5));
    let before = last_day + Duration::days(4);
    lock_from(&owner, "payroll", (before, before), before).await;
    s.plan(later.clone()).await.unwrap();
    cancel(&s).await;
    unlock(&owner).await;

    let period = lock_from(&owner, "payroll", (last_day, last_day), last_day).await;
    let everybody = named(&owner, &period, &[s.kim, s.lee, s.park, s.choi]).await;
    assert_eq!(refusals(&s, later.clone()).await, everybody);

    // Only one person's exit falls in the period: only they are named.
    unlock(&owner).await;
    let earlier = last_day - Duration::days(1);
    sqlx::query("UPDATE employee_exit_cases SET effective_exit_date = $2 WHERE employee_id = $1")
        .bind(s.lee)
        .bind(earlier)
        .execute(&owner)
        .await
        .unwrap();
    let period = lock_from(&owner, "accounting", (earlier, earlier), earlier).await;
    let lee = named(&owner, &period, &[s.lee]).await;
    assert_eq!(refusals(&s, later.clone()).await, lee);
    unlock(&owner).await;

    // That is the day the daily run writes on, and there the lock stops it.
    lock_from(&owner, "payroll", (last_day, last_day), last_day).await;
    s.hr.apply_due(last_day + Duration::days(1)).await.unwrap();
    let state: String = sqlx::query_scalar(
        "SELECT state FROM employee_lifecycle_events WHERE employee_id = $1 AND event_type = 'TERMINATE'",
    )
    .bind(s.kim)
    .fetch_one(&owner)
    .await
    .unwrap();
    assert_eq!(state, "APPLY_FAILED");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_plan_too_large_for_a_trial_run_says_which_period_was_locked(owner: PgPool) {
    let s = Site::new(&owner).await;
    let many: Vec<Uuid> = sqlx::query_scalar(
        "WITH e AS (INSERT INTO employees (org_id, company, name, source_filename, source_sheet, source_row, source_key, org_unit_id) \
           SELECT $1, 'Co', 'person ' || g, 'x', 'x', g, 'many-' || g, $2 FROM generate_series(1, 300) g RETURNING id) \
         INSERT INTO employment_assignments (org_id, employee_id, legal_entity_id, workplace_id, valid_from, cause, actor_id, command_id) \
         SELECT $1, e.id, $3, $4, DATE '2026-01-02', 'CORRECTION', $5, gen_random_uuid() FROM e RETURNING employee_id",
    )
    .bind(ORG)
    .bind(s.dev)
    .bind(s.w.entity)
    .bind(s.w.branch)
    .bind(*s.w.actor.user.as_uuid())
    .fetch_all(&owner)
    .await
    .unwrap();
    let day = today() + Duration::days(3);
    let plan = json!({
        "closed_on": day.to_string(),
        "units": [
            { "org_unit_id": s.dev, "action": "MOVE", "to_parent_id": s.hq_unit },
            { "org_unit_id": s.logistics, "action": "DISSOLVE" },
        ],
        "people": many.iter().chain([&s.kim, &s.lee, &s.park, &s.choi])
            .map(|id| json!({ "employee_id": id, "action": "TRANSFER", "to_org_unit_id": s.hr_team }))
            .collect::<Vec<_>>(),
    });
    // Already locked: told at once, although nothing is tried.
    let told = lock(&owner, "payroll", day).await;
    let e = s.plan(plan.clone()).await.unwrap_err();
    assert_eq!(*e.refusals.unwrap(), json!([told]));
    unlock(&owner).await;

    // Locked after it was planned: the day fails it, and what else stands in the way is kept.
    let job = s.plan(plan.clone()).await.unwrap();
    assert_eq!(job.state, "SCHEDULED");
    let (payroll, accounting) = (
        lock(&owner, "payroll", day).await,
        lock(&owner, "accounting", day).await,
    );
    let status = async |status: &str| {
        sqlx::query("UPDATE employees SET employment_status = $2 WHERE id = $1")
            .bind(s.kim)
            .bind(status)
            .execute(&owner)
            .await
            .unwrap();
    };
    status("ON_LEAVE").await;
    assert_eq!(s.tick(day).await, 0);
    let (state, failure): (String, Value) =
        sqlx::query_as("SELECT state, failure FROM workplace_close_jobs WHERE id = $1")
            .bind(job.id)
            .fetch_one(&owner)
            .await
            .unwrap();
    assert_eq!(state, "FAILED");
    let refusals = failure["refusals"].as_array().unwrap();
    assert_eq!(refusals.len(), 3, "{failure}");
    assert_eq!(refusals[0]["employee_id"], s.kim.to_string());
    assert_eq!(refusals[0]["code"], "invalid_transition");
    assert_eq!(refusals[1..], [payroll, accounting]);
    assert_eq!(nothing_written(&owner).await.1, 0);

    // The period opens again: the same plan goes through.
    unlock(&owner).await;
    status("ACTIVE").await;
    s.plan(plan).await.unwrap();
    assert_eq!(s.tick(day).await, 1);
}
