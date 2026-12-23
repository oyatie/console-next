// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! What each missing detail blocks and by when: every date is read from the filing register, the
//! payroll or the contract, and without one of those there is no date.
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

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn status_and_place_narrow_the_work_and_the_places_keep_their_own_counts(pool: PgPool) {
    let w = managed(&pool).await;
    let joining = employee(&pool, w.tenant.org, "Lee", "N-2", "PRE_HIRE").await;
    sql(
        &pool,
        "UPDATE employees SET hire_on = CURRENT_DATE + 30, hire_date = (CURRENT_DATE + 30)::text WHERE org_id = $1 AND id = $2",
        w.tenant.org,
        joining,
    )
    .await;
    let hr = &w.tenant.hr;
    let everyone = read(&w, hr, serde_json::json!({})).await;
    let account = |work: &DataHealthWork| {
        work.rows
            .iter()
            .find(|r| r.field == "bank_account_missing")
            .map(|r| r.employee_ids.clone())
            .unwrap_or_default()
    };
    assert_eq!(account(&everyone), [w.employee, joining]);
    assert_eq!(due(&everyone, "unplaced"), [(Step::Record, None)]);
    let here = read(&w, hr, serde_json::json!({ "workplace_id": w.site })).await;
    assert_eq!(account(&here), [w.employee]);
    assert_eq!(due(&here, "unplaced"), []);
    assert!(here.complete.contains(&"unplaced"));
    let elsewhere = read(
        &w,
        hr,
        serde_json::json!({ "legal_entity_id": Uuid::new_v4() }),
    )
    .await;
    assert!(elsewhere.rows.is_empty());
    assert!(
        elsewhere.complete.is_empty(),
        "where nobody works nothing is filled in"
    );
    let places = |work: &DataHealthWork| -> Vec<_> {
        work.places
            .iter()
            .map(|p| (p.legal_entity_id, p.workplace_id, p.people))
            .collect()
    };
    for work in [&everyone, &here, &elsewhere] {
        assert_eq!(
            places(work),
            [(None, None, 1), (Some(w.entity), Some(w.site), 1)],
            "everyone with a gap, dated or not, whichever place is chosen"
        );
    }
    let joiners = read(&w, hr, serde_json::json!({ "status": "PRE_HIRE" })).await;
    assert_eq!(account(&joiners), [joining]);
    assert_eq!(places(&joiners), [(None, None, 1)]);

    let one = read(&w, hr, serde_json::json!({ "employee_id": joining })).await;
    assert_eq!(account(&one), [joining]);
    assert!(one.rows.iter().all(|r| r.employee_ids == [joining]));
    let whole = rows(&everyone);
    for (step, field, due_on, _) in rows(&one) {
        let same = |row: &(Step, &str, Option<String>, i64)| {
            (row.0, row.1, &row.2) == (step, field, &due_on)
        };
        assert!(whole.iter().any(same), "{field} as in the whole list");
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_chosen_steps_narrow_the_rows_and_every_figure_but_their_own(pool: PgPool) {
    let w = managed(&pool).await;
    let hr = &w.tenant.hr;
    let all = read(&w, hr, serde_json::json!({})).await;
    assert!(all.dated.people > 0);
    let some = read(&w, hr, serde_json::json!({ "steps": "REGISTER,RECORD" })).await;
    assert!(
        some.rows
            .iter()
            .all(|r| [Step::Register, Step::Record].contains(&r.step))
    );
    assert_eq!((some.dated, some.undated), (tally(0, 0), all.undated));
    assert_eq!(some.steps, all.steps);
    let none = read(&w, hr, serde_json::json!({ "steps": "PAYDAY" })).await;
    assert_eq!((none.rows.len(), none.places.len()), (0, 0));
    let refused = hr
        .people_data_health(
            principal(w.tenant.org, w.user),
            serde_json::from_value(serde_json::json!({ "steps": "TOMORROW" })).unwrap(),
        )
        .await
        .unwrap_err();
    assert_eq!(refused.status.as_u16(), 422);
}

/// A long overdue list never crowds this week's rows out of the answer.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn each_window_serves_its_own_soonest_rows(pool: PgPool) {
    let w = managed(&pool).await;
    let (today, day) = (today_kst(), Duration::days(1));
    let mut paydays = Vec::new();
    for n in 0..103 {
        let who = employee(&pool, w.tenant.org, "Lee", &format!("N-{n}"), "ACTIVE").await;
        paydays.push(NextPayday {
            employee_id: who,
            pay_group: "Office".into(),
            month: today.replace_day(1).unwrap(),
            cutoff_on: None,
            pay_on: if n < 102 {
                today - day * (n + 1)
            } else {
                today + day * 2
            },
            has_wage: true,
        });
    }
    let hr = w
        .tenant
        .hr
        .clone()
        .with_next_paydays(Arc::new(Paydays(paydays)));
    let query = serde_json::from_value(serde_json::json!({ "steps": "PAYDAY" })).unwrap();
    let work = hr
        .people_data_health(principal(w.tenant.org, w.user), query)
        .await
        .unwrap()
        .work;
    let served = |window| work.rows.iter().filter(|r| r.window == window).count();
    assert_eq!(
        (work.overdue, served(Window::Overdue)),
        (tally(102, 102), 100)
    );
    assert_eq!((work.week, served(Window::Week)), (tally(1, 1), 1));
    assert_eq!(
        work.rows[0].due_in_days,
        Some(-102),
        "the longest overdue first"
    );
}
