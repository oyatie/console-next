// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Whose next regular payroll is which, read in one pass for everyone the reader may pay.
use console_kernel_core::{OrgId, UserId};
use console_payroll_adapter_postgres::{
    PgPayrollStore,
    pay_groups::{CreatePayGroup, NextPayday, next_paydays_in_tx},
};
use console_payroll_domain::pay_groups::PayDay;
use console_platform_db::with_org_conn;
use console_platform_test_support::{
    runtime_role_pool, seed_active_user, seed_org_and_super_admin,
};
use serde_json::json;
use sqlx::PgPool;
use time::{Date, macros::date};
use uuid::Uuid;

#[path = "../../rest/tests/fixtures/pay_view.rs"]
mod pay_access;

const TODAY: Date = date!(2026 - 11 - 10);

struct World {
    org: OrgId,
    admin: UserId,
    entity: Uuid,
    group: Uuid,
    runtime: PgPool,
    store: PgPayrollStore,
}

/// Paid on the 25th of the next month, or the business day before it; attendance is due on the 8th.
fn group(entity: Uuid, name: &str) -> CreatePayGroup {
    serde_json::from_value(json!({
        "legal_entity_id": entity, "name": name,
        "pay_date_rule": {"day": 25, "month_offset": 1, "non_business_day": "PREVIOUS"},
        "base_period": {"start_day": "FIRST", "month_offset": 0},
        "variable_period": {"start_day": "FIRST", "month_offset": 0},
        "attendance_cutoff_rule": {"day": 8, "month_offset": 1},
        "proration": "CALENDAR_DAYS", "channel": "ATTESTATION_ONLY", "sensitive": false,
        "pay_basis_allowed": ["MONTHLY"]
    }))
    .unwrap()
}

async fn company(pool: &PgPool, org: OrgId) -> Uuid {
    // rls-arming: ok owner creates prerequisites; the reads under test use console_rt.
    sqlx::query_scalar("INSERT INTO legal_entities(org_id,id,needs_confirmation,created_change_mode) VALUES ($1,gen_random_uuid(),true,'MIGRATION') RETURNING id")
        .bind(org.as_uuid()).fetch_one(pool).await.unwrap()
}

async fn world(pool: &PgPool) -> World {
    let org = OrgId::from_uuid(Uuid::new_v4());
    let admin = seed_org_and_super_admin(pool, *org.as_uuid(), "next-payday").await;
    pay_access::grant_manage(pool, org, admin, None).await;
    let entity = company(pool, org).await;
    let runtime = runtime_role_pool(pool).await;
    let store = PgPayrollStore::new(runtime.clone());
    let group = store
        .create_pay_group(org, admin, group(entity, "Office"))
        .await
        .unwrap()
        .id;
    World {
        org,
        admin,
        entity,
        group,
        runtime,
        store,
    }
}

impl World {
    /// `n` people employed in `self.entity` over the same days.
    async fn hire(&self, pool: &PgPool, n: i32, from: Date, last: Option<Date>) -> Vec<Uuid> {
        let mut tx = pool.begin().await.unwrap();
        sqlx::query("SET LOCAL session_replication_role = replica")
            .execute(tx.as_mut())
            .await
            .unwrap();
        let ids: Vec<Uuid> = sqlx::query_scalar(
            "INSERT INTO employees (org_id, company, name, employment_status, source_filename, source_sheet, \
             source_row, source_key, raw_row, source_metadata, hire_date, hire_on, exit_date, exit_on) \
             SELECT $1, 'Test', 'Worker', CASE WHEN $3 > $5 THEN 'PRE_HIRE' ELSE 'ACTIVE' END, 'pay.xlsx', 'S', n, \
             gen_random_uuid()::text, '{}', '{}', $3::text, $3, $4::text, $4 FROM generate_series(1, $2) n RETURNING id",
        )
        .bind(self.org.as_uuid())
        .bind(n)
        .bind(from)
        .bind(last)
        .bind(TODAY)
        .fetch_all(tx.as_mut())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO employment_assignments (org_id, employee_id, legal_entity_id, valid_from, valid_to, cause, command_id) \
             SELECT $1, id, $3, $4, $5::date + 1, 'MIGRATION', gen_random_uuid() FROM unnest($2::uuid[]) id",
        )
        .bind(self.org.as_uuid())
        .bind(&ids)
        .bind(self.entity)
        .bind(from)
        .bind(last)
        .execute(tx.as_mut())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        ids
    }

    async fn next(&self, reader: UserId) -> Vec<NextPayday> {
        let org = self.org;
        with_org_conn(&self.runtime, org, move |tx| {
            Box::pin(async move { next_paydays_in_tx(tx, org, reader, TODAY).await })
        })
        .await
        .unwrap()
    }

    /// A regular run of `self.group` in review, for the whole of `month`.
    async fn run(&self, pool: &PgPool, month: Date, pay_on: Date) -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO payroll_draft_runs (org_id,pay_group_id,kind,attribution_month,pay_date,period_start,period_end,\
             variable_period_start,variable_period_end,attendance_cutoff_date,source_label,created_by) \
             SELECT $1,$2,'REGULAR',$3,$4::date,$3,last,$3,last,$4::date-8,gen_random_uuid()::text,$5 \
             FROM (SELECT ($3::date + interval '1 month' - interval '1 day')::date AS last) period RETURNING id",
        )
        .bind(self.org.as_uuid())
        .bind(self.group)
        .bind(month)
        .bind(pay_on)
        .bind(self.admin.as_uuid())
        .fetch_one(pool)
        .await
        .unwrap()
    }

    async fn set_status(&self, pool: &PgPool, run: Uuid, status: &str) {
        let mut tx = pool.begin().await.unwrap();
        sqlx::query("SET LOCAL session_replication_role = replica")
            .execute(tx.as_mut())
            .await
            .unwrap();
        sqlx::query("UPDATE payroll_draft_runs SET status = $2 WHERE id = $1")
            .bind(run)
            .bind(status)
            .execute(tx.as_mut())
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    async fn month_of(&self, employee: Uuid) -> Option<Date> {
        self.of(employee).await.map(|(month, ..)| month)
    }

    async fn of(&self, employee: Uuid) -> Option<(Date, Option<Date>, Date)> {
        self.next(self.admin)
            .await
            .into_iter()
            .find(|next| next.employee_id == employee)
            .map(|next| (next.month, next.cutoff_on, next.pay_on))
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn each_person_is_on_the_first_payroll_that_covers_them(pool: PgPool) {
    let w = world(&pool).await;
    let october = (
        date!(2026 - 10 - 01),
        Some(date!(2026 - 11 - 08)),
        date!(2026 - 11 - 25),
    );
    let working = w.hire(&pool, 1, date!(2026 - 01 - 01), None).await[0];
    assert_eq!(w.of(working).await, Some(october));
    let left = date!(2026 - 10 - 15);
    let leaver = w.hire(&pool, 1, date!(2026 - 01 - 01), Some(left)).await[0];
    assert_eq!(
        w.of(leaver).await,
        Some(october),
        "the last month is still to pay"
    );
    // Christmas is a holiday, so November is paid the day before it.
    let joining = w.hire(&pool, 1, date!(2026 - 11 - 17), None).await[0];
    let november = (
        date!(2026 - 11 - 01),
        Some(date!(2026 - 12 - 08)),
        date!(2026 - 12 - 24),
    );
    assert_eq!(w.of(joining).await, Some(november));
    let gone = date!(2026 - 09 - 30);
    let gone = w.hire(&pool, 1, date!(2026 - 01 - 01), Some(gone)).await[0];
    assert_eq!(w.of(gone).await, None, "paid already");
    let far = w.hire(&pool, 1, date!(2029 - 03 - 01), None).await[0];
    assert_eq!(w.of(far).await, None, "no holiday calendar, no date");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_run_already_made_keeps_its_own_dates_and_a_paid_one_is_behind_us(pool: PgPool) {
    let w = world(&pool).await;
    let working = w.hire(&pool, 1, date!(2026 - 01 - 01), None).await[0];
    let run = w
        .run(&pool, date!(2026 - 10 - 01), date!(2026 - 11 - 20))
        .await;
    let october = Some((
        date!(2026 - 10 - 01),
        Some(date!(2026 - 11 - 12)),
        date!(2026 - 11 - 20),
    ));
    assert_eq!(w.of(working).await, october);
    for paid in ["PAID", "ISSUED"] {
        w.set_status(&pool, run, paid).await;
        assert_eq!(w.month_of(working).await, Some(date!(2026 - 11 - 01)));
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_payday_that_passed_is_still_the_persons_own_until_its_run_is_paid(pool: PgPool) {
    let w = world(&pool).await;
    let working = w.hire(&pool, 1, date!(2026 - 01 - 01), None).await[0];
    let joined_after = w.hire(&pool, 1, date!(2026 - 11 - 02), None).await[0];
    let yesterday = date!(2026 - 11 - 09);
    let run = w.run(&pool, date!(2026 - 10 - 01), yesterday).await;
    for unpaid in ["READY_FOR_REVIEW", "APPROVED", "DISBURSEMENT_SCHEDULED"] {
        w.set_status(&pool, run, unpaid).await;
        let (month, _, pay_on) = w.of(working).await.unwrap();
        assert_eq!(
            (month, pay_on),
            (date!(2026 - 10 - 01), yesterday),
            "{unpaid}"
        );
    }
    assert_eq!(w.month_of(joined_after).await, Some(date!(2026 - 11 - 01)));

    // A voided run pays nobody: the month is the group's own payday again, until another run takes its place.
    w.set_status(&pool, run, "VOID").await;
    let (month, _, pay_on) = w.of(working).await.unwrap();
    assert_eq!(
        (month, pay_on),
        (date!(2026 - 10 - 01), date!(2026 - 11 - 25))
    );
    let replacement = w
        .run(&pool, date!(2026 - 10 - 01), date!(2026 - 11 - 06))
        .await;
    assert_eq!(w.of(working).await.unwrap().2, date!(2026 - 11 - 06));
    w.set_status(&pool, replacement, "PAID").await;
    assert_eq!(w.month_of(working).await, Some(date!(2026 - 11 - 01)));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_old_run_nobody_marked_paid_is_behind_us_once_a_later_one_is_paid(pool: PgPool) {
    let w = world(&pool).await;
    let working = w.hire(&pool, 1, date!(2026 - 01 - 01), None).await[0];
    let april = w
        .run(&pool, date!(2026 - 04 - 01), date!(2026 - 05 - 25))
        .await;
    let september = w
        .run(&pool, date!(2026 - 09 - 01), date!(2026 - 10 - 23))
        .await;
    assert_eq!(w.month_of(working).await, Some(date!(2026 - 04 - 01)));
    w.set_status(&pool, september, "PAID").await;
    assert_eq!(w.month_of(working).await, Some(date!(2026 - 10 - 01)));
    w.set_status(&pool, april, "PAID").await;
    w.set_status(&pool, september, "APPROVED").await;
    assert_eq!(w.month_of(working).await, Some(date!(2026 - 09 - 01)));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn only_a_reader_of_the_group_sees_it_and_a_shared_company_needs_a_named_group(pool: PgPool) {
    let w = world(&pool).await;
    let working = w.hire(&pool, 1, date!(2026 - 01 - 01), None).await[0];
    let member = seed_active_user(&pool, *w.org.as_uuid(), "MEMBER", "no-pay-reader").await;
    assert!(w.next(member).await.is_empty());
    let plant = w
        .store
        .create_pay_group(w.org, w.admin, group(w.entity, "Plant"))
        .await
        .unwrap()
        .id;
    assert_eq!(
        w.of(working).await,
        None,
        "nobody said which group pays them"
    );
    sqlx::query(
        "INSERT INTO employee_pay_group_assignments (org_id,employee_id,pay_group_id,effective_from) \
         VALUES ($1,$2,$3,'2026-01-01')",
    )
    .bind(w.org.as_uuid())
    .bind(working)
    .bind(plant)
    .execute(&pool)
    .await
    .unwrap();
    let next = w.next(w.admin).await;
    assert_eq!(next.len(), 1);
    assert_eq!(next[0].pay_group, "Plant");
}

/// Two companies of one tenant, each with one payroll of its own.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn two_companies_each_keep_their_own_payroll(pool: PgPool) {
    let w = world(&pool).await;
    let entity = company(&pool, w.org).await;
    let mut early = group(entity, "Early");
    early.pay_date_rule.day = PayDay::Day(15);
    let other = World {
        entity,
        group: w
            .store
            .create_pay_group(w.org, w.admin, early)
            .await
            .unwrap()
            .id,
        runtime: w.runtime.clone(),
        store: w.store.clone(),
        ..w
    };
    let here = w.hire(&pool, 1, date!(2026 - 01 - 01), None).await[0];
    let there = other.hire(&pool, 1, date!(2026 - 01 - 01), None).await[0];
    // 15 November is a Sunday, so that company pays on the Friday before it.
    assert_eq!(w.of(here).await.unwrap().2, date!(2026 - 11 - 25));
    assert_eq!(w.of(there).await.unwrap().2, date!(2026 - 11 - 13));

    // One company's unpaid run says nothing of the other's people.
    let late = other
        .run(&pool, date!(2026 - 09 - 01), date!(2026 - 10 - 15))
        .await;
    assert_eq!(w.of(here).await.unwrap().2, date!(2026 - 11 - 25));
    assert_eq!(w.of(there).await.unwrap().2, date!(2026 - 10 - 15));
    w.run(&pool, date!(2026 - 10 - 01), date!(2026 - 11 - 25))
        .await;
    other.set_status(&pool, late, "PAID").await;
    assert_eq!(w.of(there).await.unwrap().2, date!(2026 - 11 - 13));

    // Someone who may see one company's payroll is given that company's dates only.
    let reader = seed_active_user(&pool, *w.org.as_uuid(), "MEMBER", "one-company-pay").await;
    pay_access::grant_view(&pool, w.org, reader, Some(entity)).await;
    let seen = w.next(reader).await;
    assert_eq!(
        seen.iter().map(|next| next.employee_id).collect::<Vec<_>>(),
        [there]
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_wage_is_recorded_by_a_contract_or_a_contract_wage_for_that_payroll(pool: PgPool) {
    let w = world(&pool).await;
    let people = w.hire(&pool, 4, date!(2026 - 01 - 01), None).await;
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(tx.as_mut())
        .await
        .unwrap();
    for (employee, start) in [(people[0], "2026-01-01"), (people[1], "2026-12-01")] {
        sqlx::query(
            "INSERT INTO employee_contracts (org_id,employee_id,command_id,kind,start_date,wage_won,pay_unit,weekly_minutes,created_by) \
             VALUES ($1,$2,gen_random_uuid(),'OPEN_ENDED',$3::date,3000000,'MONTHLY',2400,$4)",
        )
        .bind(w.org.as_uuid()).bind(employee).bind(start).bind(w.admin.as_uuid())
        .execute(tx.as_mut()).await.unwrap();
    }
    sqlx::query(
        "INSERT INTO employee_contract_wages (org_id,employee_id,effective_from,wage_kind,amount_won,monthly_standard_hours,created_by) \
         VALUES ($1,$2,'2026-01-01','MONTHLY',3000000,209,$3)",
    )
    .bind(w.org.as_uuid()).bind(people[2]).bind(w.admin.as_uuid())
    .execute(tx.as_mut()).await.unwrap();
    tx.commit().await.unwrap();
    let next = w.next(w.admin).await;
    let has_wage = |id| next.iter().find(|n| n.employee_id == id).unwrap().has_wage;
    let recorded: Vec<bool> = people.iter().map(|id| has_wage(*id)).collect();
    assert_eq!(recorded, [true, false, true, false]);
}
