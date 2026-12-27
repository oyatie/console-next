// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! What each missing detail blocks and by when: every date is read from the filing register, the
//! payroll or the contract, and without one of those there is no date.
#[path = "data_health_work/figures.rs"]
mod figures;
mod support;
#[path = "statutory/world.rs"]
mod world;

use std::collections::BTreeSet;
use std::sync::Arc;

use console_hr_adapter_postgres::HrService;
use console_hr_adapter_postgres::clock::today_kst;
use console_hr_adapter_postgres::directory::data_health::{
    DataHealthQuery, DataHealthTally, DataHealthWork, NextPayday, NextPaydayFuture, NextPaydayPort,
    Step, Window,
};
use console_kernel_core::{OrgId, UserId};
use console_platform_test_support::bank_account::seed_bank_account;
use serde_json::Value;
use sqlx::{PgPool, Postgres, Transaction};
use support::{access_rows, employee, principal};
use time::{Date, Duration};
use uuid::Uuid;
use world::{World, complete, list, register_rules, world};

/// Payroll's answer, fixed: this crate never reads a pay group.
struct Paydays(Vec<NextPayday>);
impl NextPaydayPort for Paydays {
    fn next_paydays<'tx>(
        &self,
        _: &'tx mut Transaction<'_, Postgres>,
        _: OrgId,
        _: UserId,
        _: Date,
    ) -> NextPaydayFuture<'tx> {
        let paydays = self.0.clone();
        Box::pin(async move { Ok(paydays) })
    }
}

async fn read(w: &World, hr: &HrService, query: Value) -> DataHealthWork {
    let query: DataHealthQuery = serde_json::from_value(query).unwrap();
    let work = hr
        .people_data_health(principal(w.tenant.org, w.user), query)
        .await
        .unwrap()
        .work;
    agrees(&work);
    work
}

/// Every figure is that of the rows it opens: none of these companies has rows beyond the served ones.
fn agrees(work: &DataHealthWork) {
    let of = |windows: &[Window]| {
        let rows = work.rows.iter().filter(|r| windows.contains(&r.window));
        let people: BTreeSet<_> = rows.clone().flat_map(|r| &r.employee_ids).collect();
        tally(people.len(), rows.count())
    };
    assert_eq!(work.overdue, of(&[Window::Overdue]));
    assert_eq!(work.week, of(&[Window::Week]));
    assert_eq!(work.undated, of(&[Window::Undated]));
    let dated = [Window::Overdue, Window::Week, Window::Later];
    assert_eq!(work.dated, of(&dated));
}

fn tally(people: usize, rows: usize) -> DataHealthTally {
    DataHealthTally {
        people: i64::try_from(people).unwrap(),
        rows: i64::try_from(rows).unwrap(),
    }
}

/// `(step, field, due date, people)` of every row, in the order served.
fn rows(work: &DataHealthWork) -> Vec<(Step, &str, Option<String>, i64)> {
    work.rows
        .iter()
        .map(|r| (r.step, r.field.as_str(), r.due_on.clone(), r.people_count))
        .collect()
}

fn due(work: &DataHealthWork, field: &str) -> Vec<(Step, Option<String>)> {
    work.rows
        .iter()
        .filter(|r| r.field == field)
        .map(|r| (r.step, r.due_on.clone()))
        .collect()
}

/// The records are managed by this reader, and the tests write past the guards they do not test.
async fn sql(pool: &PgPool, statement: &str, org: Uuid, employee: Uuid) {
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query(sqlx::AssertSqlSafe(statement.to_owned()))
        .bind(org)
        .bind(employee)
        .execute(tx.as_mut())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

async fn managed(pool: &PgPool) -> World {
    let w = world(pool).await;
    sqlx::query("UPDATE users SET is_tenant_ops = true WHERE id = $1")
        .bind(w.user.as_uuid())
        .execute(pool)
        .await
        .unwrap();
    w
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_enrolment_is_due_when_the_filing_register_says_and_only_while_it_is_open(pool: PgPool) {
    let w = managed(&pool).await;
    let hr = &w.tenant.hr;
    let reader = principal(w.tenant.org, w.user);
    let filings = hr
        .insurance_filings(reader.clone(), list(), register_rules(&pool).await)
        .await
        .unwrap();
    let earliest = filings
        .items
        .iter()
        .filter(|t| t.kind == "ACQUIRE" && t.employee_id == w.employee)
        .min_by_key(|t| t.due_on.clone())
        .unwrap();
    let work = read(&w, hr, serde_json::json!({})).await;
    let number = work.rows.iter().find(|r| r.field == "rrn_missing").unwrap();
    assert_eq!(
        (number.step, &number.due_on, number.insurer.as_deref()),
        (
            Step::Enrolment,
            &earliest.due_on,
            Some(earliest.insurer.as_str())
        )
    );
    assert!(number.statutory && number.due_in_days.unwrap() < 0);
    assert_eq!(number.employee_ids, [w.employee]);
    assert_eq!(
        (
            number.first.name.as_str(),
            number.first.employee_number.as_deref()
        ),
        ("<Kim>&", Some("=1+1"))
    );
    assert_eq!(number.window, Window::Overdue);
    // The bank account blocks no enrolment, and no payroll is known here: no date.
    assert_eq!(due(&work, "bank_account_missing"), [(Step::Record, None)]);
    assert_eq!(due(&work, "address"), [(Step::Register, None)]);
    assert_eq!(due(&work, "contract_wage_missing"), []);
    let subjects = &access_rows(&pool, w.tenant.org).await.pop().unwrap().2["subject_ids"];
    assert_eq!(
        subjects,
        &serde_json::json!([w.employee]),
        "everyone named is logged"
    );

    for insurer in ["NPS", "NHIS", "EI", "IACI"] {
        hr.record_insurance_filing(
            reader.clone(),
            (w.event, "ACQUIRE".into(), insurer.into()),
            format!("filed-{insurer}"),
            complete(0),
            register_rules(&pool).await,
        )
        .await
        .unwrap();
    }
    let filed = read(&w, hr, serde_json::json!({})).await;
    assert_eq!(due(&filed, "rrn_missing"), [(Step::Record, None)]);
    assert_eq!((filed.dated.people, filed.undated.people), (0, 1));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_hire_date_nobody_recorded_and_a_freelancer_have_no_enrolment(pool: PgPool) {
    let w = managed(&pool).await;
    let hr = &w.tenant.hr;
    let (org, person) = (w.tenant.org, w.employee);
    sql(
        &pool,
        "UPDATE employees SET hire_on = NULL, hire_date = NULL WHERE org_id = $1 AND id = $2",
        org,
        person,
    )
    .await;
    let unhired = read(&w, hr, serde_json::json!({})).await;
    assert_eq!(unhired.dated.people, 0, "{:?}", rows(&unhired));
    assert_eq!(due(&unhired, "hire"), [(Step::Register, None)]);
    assert_eq!(due(&unhired, "rrn_missing"), [(Step::Record, None)]);

    sql(
        &pool,
        "UPDATE employees SET hire_on = '2026-09-01', hire_date = '2026-09-01' WHERE org_id = $1 AND id = $2",
        org,
        person,
    )
    .await;
    assert_eq!(read(&w, hr, serde_json::json!({})).await.dated.people, 1);
    sql(
        &pool,
        "INSERT INTO employee_employment_profiles (org_id, employee_id, employment_type, phone_e164, base_pay, idempotency_key, request_hash, created_by) \
         SELECT $1, $2, 'FREELANCE', '+821012345678', 0, 'profile', repeat('a', 64), id FROM users WHERE org_id = $1 LIMIT 1",
        org,
        person,
    )
    .await;
    let freelancer = read(&w, hr, serde_json::json!({})).await;
    assert_eq!(freelancer.dated.people, 0, "{:?}", rows(&freelancer));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_wage_is_due_at_the_attendance_cutoff_and_an_account_at_the_payday(pool: PgPool) {
    let w = managed(&pool).await;
    let (today, day) = (today_kst(), Duration::days(1));
    let payday = |cutoff_on, has_wage| {
        w.tenant.hr.clone().with_next_paydays(Arc::new(Paydays(vec![
            NextPayday {
                employee_id: w.employee,
                pay_group: "Office".into(),
                month: today.replace_day(1).unwrap(),
                cutoff_on,
                pay_on: today + day * 9,
                has_wage,
            },
            // Someone this reader's directory does not list stays unlisted.
            NextPayday {
                employee_id: Uuid::new_v4(),
                pay_group: "Office".into(),
                month: today.replace_day(1).unwrap(),
                cutoff_on,
                pay_on: today + day * 9,
                has_wage: false,
            },
        ])))
    };
    let on = |days: i32| Some((today + day * days).to_string());
    let work = read(
        &w,
        &payday(Some(today + day * 3), false),
        serde_json::json!({}),
    )
    .await;
    assert_eq!(
        due(&work, "contract_wage_missing"),
        [(Step::AttendanceCutoff, on(3))]
    );
    assert_eq!(due(&work, "bank_account_missing"), [(Step::Payday, on(9))]);
    let account = work.rows.iter().find(|r| r.step == Step::Payday).unwrap();
    assert_eq!(account.pay_group.as_deref(), Some("Office"));
    assert_eq!(account.pay_month.as_deref(), Some(&today.to_string()[..7]));
    assert!(!account.statutory);
    assert_eq!(
        (work.overdue.people, work.week, work.dated.people),
        (1, tally(1, 1), 1),
        "whoever is overdue and also due this week is in both figures, and once among the dated"
    );

    // Past the cutoff the wage still stops the payment.
    let late = read(&w, &payday(Some(today - day), false), serde_json::json!({})).await;
    assert_eq!(due(&late, "contract_wage_missing"), [(Step::Payday, on(9))]);
    let paid = read(&w, &payday(None, true), serde_json::json!({})).await;
    assert_eq!(due(&paid, "contract_wage_missing"), []);

    // An approved payroll still pays into the account; the wage is wanted for the one after it.
    let payroll = |pay_on, has_wage| NextPayday {
        employee_id: w.employee,
        pay_group: "Office".into(),
        month: today.replace_day(1).unwrap(),
        cutoff_on: None,
        pay_on,
        has_wage,
    };
    let approved = vec![
        payroll(today + day * 2, true),
        payroll(today + day * 32, false),
    ];
    let hr = w
        .tenant
        .hr
        .clone()
        .with_next_paydays(Arc::new(Paydays(approved)));
    let work = read(&w, &hr, serde_json::json!({})).await;
    assert_eq!(due(&work, "bank_account_missing"), [(Step::Payday, on(2))]);
    assert_eq!(
        due(&work, "contract_wage_missing"),
        [(Step::Payday, on(32))]
    );
}

/// Money goes where the code says, not the name: a pair that does not fit waits for whoever may edit it.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_account_whose_bank_and_code_disagree_is_due_at_the_payday_and_stays_as_it_is(
    pool: PgPool,
) {
    let w = managed(&pool).await;
    let (org, person, on) = (w.tenant.org, w.employee, today_kst() + Duration::days(9));
    let payday = NextPayday {
        employee_id: person,
        pay_group: "Office".into(),
        month: today_kst().replace_day(1).unwrap(),
        cutoff_on: None,
        pay_on: on,
        has_wage: true,
    };
    let hr = w
        .tenant
        .hr
        .clone()
        .with_next_paydays(Arc::new(Paydays(vec![payday])));
    seed_bank_account(&pool, org, person, *w.user.as_uuid(), true).await;
    for (bank, waits) in [
        ("'088', 'Synthetic Bank'", true),
        ("'088', 'IBK'", true),
        ("'301', 'IBK'", true),
        ("'003', 'ibk'", false),
        // Two banks carry this name; the code says which.
        ("'011', 'NH'", false),
    ] {
        let set = format!(
            "UPDATE employee_bank_accounts SET (bank_code, bank_name) = ({bank}) WHERE org_id = $1 AND employee_id = $2"
        );
        sql(&pool, &set, org, person).await;
        let work = read(&w, &hr, serde_json::json!({})).await;
        let expected = waits.then(|| (Step::Payday, Some(on.to_string())));
        assert_eq!(
            due(&work, "bank_account_check"),
            Vec::from_iter(expected),
            "{bank}"
        );
        assert_eq!(due(&work, "bank_account_missing"), []);
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_ending_contract_is_due_the_day_it_ends_within_the_companys_notice(pool: PgPool) {
    let w = managed(&pool).await;
    let ends = |days: i64| {
        format!(
            "INSERT INTO employee_employment_profiles (org_id, employee_id, employment_type, phone_e164, base_pay, contract_end_date, idempotency_key, request_hash, created_by) \
             SELECT $1, $2, 'CONTRACT', '+821012345678', 0, '{}'::date, 'profile', repeat('a', 64), id FROM users WHERE org_id = $1 LIMIT 1 \
             ON CONFLICT (employee_id) DO UPDATE SET contract_end_date = EXCLUDED.contract_end_date",
            today_kst() + Duration::days(days)
        )
    };
    sql(&pool, &ends(20), w.tenant.org, w.employee).await;
    let work = read(&w, &w.tenant.hr, serde_json::json!({})).await;
    assert_eq!(
        due(&work, "contract_ending"),
        [(
            Step::ContractEnd,
            Some((today_kst() + Duration::days(20)).to_string())
        )]
    );
    sql(&pool, &ends(300), w.tenant.org, w.employee).await;
    let work = read(&w, &w.tenant.hr, serde_json::json!({})).await;
    assert_eq!(due(&work, "contract_ending"), []);
}
