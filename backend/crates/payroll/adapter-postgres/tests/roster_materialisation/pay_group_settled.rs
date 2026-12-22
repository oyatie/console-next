// SPDX-License-Identifier: LicenseRef-Proprietary
//! A leaver whose remaining pay a settlement run pays is not on the regular run as well.
use super::pay_group::{JUNE, MONTHLY, single_group_run};
use super::places::*;
use super::seed::*;
use sqlx::PgPool;
use time::{Date, macros::date};
use uuid::Uuid;

pub(crate) const LAST_DAY: Date = date!(2026 - 06 - 10);

/// Someone of `place` whose last day was the tenth of June.
pub(crate) async fn leaver(pool: &PgPool, org: Uuid, key: &str, place: (Uuid, Uuid)) -> Uuid {
    let id = person(pool, org, key, None, "EXITED", (None, Some(LAST_DAY))).await;
    let end = LAST_DAY.next_day();
    assign(pool, org, id, Some(place), (LONG_AGO, end)).await;
    id
}

/// The leaver's settlement of `component` in `group`, dated their last day and submitted.
pub(crate) async fn settle(
    pool: &PgPool,
    org: Uuid,
    employee: Uuid,
    group: Uuid,
    component: &str,
) -> Uuid {
    let actor = user(pool, org).await;
    let case: Uuid = sqlx::query_scalar(
        "INSERT INTO employee_exit_cases (org_id, employee_id, effective_exit_date, site_manager_note, reported_by, status) \
         VALUES ($1, $2, $4, 'exit', $3, 'HQ_CONFIRMED') RETURNING id",
    )
    .bind(org)
    .bind(employee)
    .bind(actor)
    .bind(LAST_DAY)
    .fetch_one(pool)
    .await
    .unwrap();
    settle_case(pool, org, (employee, case, actor), group, component).await
}

/// The settlement of `component` on the leaver's exit case, by `actor`.
pub(crate) async fn settle_case(
    pool: &PgPool,
    org: Uuid,
    (employee, case, actor): (Uuid, Uuid, Uuid),
    group: Uuid,
    component: &str,
) -> Uuid {
    let run = group_run(pool, org, group, "EXIT_SETTLEMENT", (LAST_DAY, LAST_DAY))
        .await
        .run;
    sqlx::query("UPDATE payroll_draft_runs SET status = 'SUBMITTED' WHERE id = $1")
        .bind(run)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO payroll_draft_lines (org_id, run_id, employee_id, employee_source_key, employee_display_name, \
           employee_company, calculation_status) VALUES ($1, $2, $3, 'settled', 'settled', 'SAE', 'READY_FOR_REVIEW')",
    )
    .bind(org)
    .bind(run)
    .bind(employee)
    .execute(pool)
    .await
    .unwrap();
    let mut tx = pool.begin().await.unwrap();
    // The statement's evidence rows are left out: nothing here reads them.
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO payroll_exit_payment_statements (org_id, case_id, component, run_id, statement_evidence_id, \
           destination_evidence_id, package_digest, statement, verified_by) \
         VALUES ($1, $2, $3, $4, gen_random_uuid(), gen_random_uuid(), \
           CASE WHEN $3 = 'SEVERANCE_PAY' THEN 'd' END, '{}', $5)",
    )
    .bind(org)
    .bind(case)
    .bind(component)
    .bind(run)
    .bind(actor)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    run
}

pub(crate) async fn own_group(pool: &PgPool, run: Uuid) -> Uuid {
    sqlx::query_scalar("SELECT pay_group_id FROM payroll_draft_runs WHERE id = $1")
        .bind(run)
        .fetch_one(pool)
        .await
        .unwrap()
}

pub(crate) async fn set(pool: &PgPool, sql: &'static str, id: Uuid) {
    sqlx::query(sql).bind(id).execute(pool).await.unwrap();
}

/// Only a settlement of this employment's remaining pay, in the run's legal entity, that pays or
/// has paid keeps someone off. Severance is no wage; a rejected settlement, and one whose exit was
/// withdrawn before it reached the bank, pay nothing; a rehire's new days and another legal
/// entity's wages are not in it.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_settled_leaver_is_not_on_the_regular_run(pool: PgPool) {
    let (f, le, site) = single_group_run(&pool, "REGULAR").await;
    let org = f.org;
    let own = own_group(&pool, f.run).await;
    let other = entity(&pool, org).await;
    let far = pay_group(&pool, org, other, MONTHLY).await;
    let mut runs = std::collections::BTreeMap::new();
    for (key, group, component) in [
        ("final", own, "FINAL_PAY"),
        ("other-entity", far, "FINAL_PAY"),
        ("rehired", own, "FINAL_PAY"),
        ("rejected", own, "FINAL_PAY"),
        ("severance", own, "SEVERANCE_PAY"),
        ("withdrawn", own, "FINAL_PAY"),
        ("withdrawn-at-bank", own, "FINAL_PAY"),
    ] {
        let id = leaver(&pool, org, key, (le, site)).await;
        runs.insert(key, (id, settle(&pool, org, id, group, component).await));
    }
    leaver(&pool, org, "unsettled", (le, site)).await;
    set(
        &pool,
        "UPDATE payroll_draft_runs SET status = 'REJECTED' WHERE id = $1",
        runs["rejected"].1,
    )
    .await;
    let rehired = runs["rehired"].0;
    set(
        &pool,
        "UPDATE employees SET employment_status = 'ACTIVE', hire_on = DATE '2026-06-20', exit_on = NULL WHERE id = $1",
        rehired,
    )
    .await;
    assign(
        &pool,
        org,
        rehired,
        Some((le, site)),
        (date!(2026 - 06 - 20), None),
    )
    .await;
    for key in ["withdrawn", "withdrawn-at-bank"] {
        let id = runs[key].0;
        set(
            &pool,
            "UPDATE employee_exit_cases SET status = 'REJECTED' WHERE employee_id = $1",
            id,
        )
        .await;
        set(
            &pool,
            "UPDATE employees SET employment_status = 'ACTIVE', exit_on = NULL WHERE id = $1",
            id,
        )
        .await;
        assign(
            &pool,
            org,
            id,
            Some((le, site)),
            (date!(2026 - 06 - 11), None),
        )
        .await;
    }
    set(
        &pool,
        "INSERT INTO payroll_disbursements (org_id, run_id, scheduled_at, status) \
         SELECT org_id, id, now(), 'SUBMITTED_TO_BANK' FROM payroll_draft_runs WHERE id = $1",
        runs["withdrawn-at-bank"].1,
    )
    .await;
    materialise_for(&pool, &f, JUNE).await;
    let listed: Vec<String> = statuses(&pool, f.run)
        .await
        .into_iter()
        .map(|(key, _)| key)
        .collect();
    assert_eq!(
        listed,
        [
            "other-entity",
            "rehired",
            "rejected",
            "severance",
            "unsettled",
            "withdrawn"
        ]
    );
}

/// Whichever comes first: a settlement submitted while the regular run is open takes the leaver
/// off it at the close; a roster closed before the settlement is frozen and keeps them.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_settlement_takes_the_leaver_off_a_regular_run_until_it_is_closed(pool: PgPool) {
    let (f, le, site) = single_group_run(&pool, "REGULAR").await;
    let own = own_group(&pool, f.run).await;
    lock_period(&pool, f.org, JUNE).await;
    let mut people = Vec::new();
    for key in ["early", "late"] {
        people.push(leaver(&pool, f.org, key, (le, site)).await);
        seed_import(
            &pool,
            f.org,
            "APPLIED",
            "CANDIDATE",
            JUNE,
            key,
            attendance_row(),
        )
        .await;
    }
    materialise_for(&pool, &f, JUNE).await;
    assert_eq!(statuses(&pool, f.run).await.len(), 2);
    settle(&pool, f.org, people[0], own, "FINAL_PAY").await;
    assert_eq!(close(&pool, &f).await, Ok(()));
    settle(&pool, f.org, people[1], own, "FINAL_PAY").await;
    let after: Vec<bool> = statuses(&pool, f.run)
        .await
        .into_iter()
        .map(|(_, status)| status == "VOID")
        .collect();
    assert_eq!(after, [true, false]);
}
