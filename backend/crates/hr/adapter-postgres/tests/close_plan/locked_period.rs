// SPDX-License-Identifier: LicenseRef-Proprietary
//! A locked payroll or accounting period on the closing day holds for everybody the plan moves. It is
//! told once, as the period and its lock, when the close is planned and when the day finds it locked.

use serde_json::{Value, json};
use sqlx::PgPool;
use time::{Date, Duration};
use uuid::Uuid;

use crate::close_support::ORG;
use crate::fixture::*;
use crate::group::{facts, other_entity};

/// Locks the days around `day` and returns the one refusal it is told as.
async fn lock(owner: &PgPool, domain: &str, day: Date) -> Value {
    lock_from(
        owner,
        domain,
        (day - Duration::days(2), day + Duration::days(2)),
    )
    .await
}

async fn lock_from(owner: &PgPool, domain: &str, (from, to): (Date, Date)) -> Value {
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
    json!({ "code": "period_locked", "domain": domain, "lock_id": id,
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
    for (domain, around, body) in [
        ("payroll", 2, plan(transfer(s.kim), &transfer)),
        ("accounting", 2, plan(transfer(s.kim), &transfer)),
        ("payroll", 2, plan(elsewhere.clone(), &exit)),
        ("payroll", 0, plan(elsewhere, &exit)),
    ] {
        let around = Duration::days(around);
        let told = lock_from(&owner, domain, (today() - around, today() + around)).await;
        let e = s.plan(body).await.unwrap_err();
        assert_eq!((e.status.as_u16(), e.code), (422, "close_plan_refused"));
        assert_eq!(*e.refusals.unwrap(), json!([told]));
        assert_eq!(nothing_written(&owner).await, (0, 0, 0, 0));
        unlock(&owner).await;
    }
}

/// An exit ends the employment on its case's own date, and HR's confirmation is refused while that
/// day is locked. The plan asks about the same days, so that nobody learns it only then.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_plan_asks_about_the_days_its_exits_are_confirmed_for(owner: PgPool) {
    let s = Site::new(&owner).await;
    let everybody =
        [s.kim, s.lee, s.park, s.choi].map(|id| json!({ "employee_id": id, "action": "EXIT" }));
    let plan = json!({
        "closed_on": today().to_string(),
        "units": [{ "org_unit_id": s.dev, "action": "DISSOLVE" }, { "org_unit_id": s.logistics, "action": "DISSOLVE" }],
        "people": everybody,
    });
    let refused = async |told: &Value| {
        let e = s.plan(plan.clone()).await.unwrap_err();
        assert_eq!((e.status.as_u16(), e.code), (422, "close_plan_refused"));
        assert_eq!(*e.refusals.unwrap(), json!([told]));
    };
    let last_day = today() - Duration::days(1);
    let told = lock_from(&owner, "payroll", (last_day, last_day)).await;
    refused(&told).await;
    assert_eq!(nothing_written(&owner).await, (0, 0, 0, 0));
    unlock(&owner).await;

    // Nobody's employment changes on the closing day itself.
    lock_from(&owner, "payroll", (today(), today())).await;
    let job = s.plan(plan.clone()).await.unwrap();
    assert_eq!(job.state, "WAITING");

    // The confirmation asks the same question.
    let told = lock_from(&owner, "accounting", (last_day, last_day)).await;
    let case: Uuid =
        sqlx::query_scalar("SELECT id FROM employee_exit_cases WHERE employee_id = $1")
            .bind(s.kim)
            .fetch_one(&owner)
            .await
            .unwrap();
    let who = s.planner(Uuid::new_v4());
    let confirm = serde_json::from_value(json!({
        "signoffs": { "privacy_notice_ack": true, "korean_labor_law_ack": true, "payroll_cutoff_ack": true, "retirement_settlement_ack": true },
        "notice_disposition": { "kind": "PAY_IN_LIEU" },
        "dismissal_notice": { "reason_text": "Synthetic", "served_on": last_day.to_string(), "method": "CERTIFIED_MAIL", "evidence_ref": "synthetic" },
    }))
    .unwrap();
    let confirmed =
        s.hr.confirm_exit_case(who.principal, None, case, confirm)
            .await;
    assert_eq!(confirmed.unwrap_err().code, "period_locked");
    let cancel = async || {
        let who = s.planner(Uuid::new_v4());
        s.hr.cancel_workplace_close(who, s.w.branch).await.unwrap()
    };
    cancel().await;
    refused(&told).await;
    unlock(&owner).await;

    // A case from before the plan keeps its own date.
    let earlier = today() - Duration::days(10);
    sqlx::query("UPDATE employee_exit_cases SET effective_exit_date = $2 WHERE id = $1")
        .bind(case)
        .bind(earlier)
        .execute(&owner)
        .await
        .unwrap();
    let told = lock_from(&owner, "payroll", (earlier, earlier)).await;
    refused(&told).await;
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
