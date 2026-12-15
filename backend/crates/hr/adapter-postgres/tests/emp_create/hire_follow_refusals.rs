// SPDX-License-Identifier: LicenseRef-Proprietary
//! An acquisition already reported keeps its date and says a correction report is separate; a hire date
//! the contract or a pending hire cannot take is refused with its way forward.

use console_hr_adapter_postgres::clock::today_kst;
use serde_json::json;
use sqlx::PgPool;
use time::{Date, Duration};
use uuid::Uuid;

use super::fixture::fixture;
use super::hire_follow::{Dates, acquisitions, correct_hire, dates, hire, onboard, operate, site};

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_reported_acquisition_keeps_its_date_and_asks_for_a_separate_report(pool: PgPool) {
    let f = fixture(pool.clone()).await;
    operate(&f, &pool).await;
    let site = site(&f, &pool).await;
    let Dates { entered, corrected } = dates();
    let employee = hire(&f, &pool, "hire-follow-filed", site, &entered).await;
    let event = onboard(&f, employee).await["id"]
        .as_str()
        .unwrap()
        .parse::<Uuid>()
        .unwrap();
    sqlx::query(
        "INSERT INTO insurance_filing_records \
         (org_id,event_id,filing_kind,insurer,version,action,completed_on,receipt_number,actor,idempotency_key,request_hash) \
         VALUES ($1,$2,'ACQUIRE','NHIS',1,'COMPLETE',$3,'reported',$4,'reported',repeat('a',64))",
    )
    .bind(f.principal.org_id.as_uuid())
    .bind(event)
    .bind(today_kst())
    .bind(f.principal.user_id.as_uuid())
    .execute(&pool)
    .await
    .unwrap();

    correct_hire(&f, &pool, employee, &corrected).await.unwrap();

    let row = onboard(&f, employee).await;
    assert_eq!(row["effective_date"], json!(corrected), "{row}");
    assert_eq!(row["acquisition_refile"], json!(true), "{row}");
    let lines = acquisitions(&f, &pool, employee).await;
    let nhis = lines
        .iter()
        .find(|l| l.insurer == "NHIS")
        .expect("the NHIS acquisition line");
    assert_eq!(nhis.effective_date, entered, "{nhis:?}");
    assert_eq!(
        nhis.acquired_on.as_deref(),
        Some(entered.as_str()),
        "{nhis:?}"
    );
    assert_eq!(
        serde_json::to_value(nhis).unwrap()["corrected_hire_date"],
        json!(corrected)
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_hire_date_after_the_contract_end_is_refused(pool: PgPool) {
    let f = fixture(pool.clone()).await;
    let site = site(&f, &pool).await;
    let today = today_kst();
    let entered = (today - Duration::days(20)).to_string();
    let employee = hire(&f, &pool, "hire-follow-end", site, &entered).await;
    sqlx::query(
        "UPDATE employee_employment_profiles SET contract_end_date = $2 WHERE employee_id = $1",
    )
    .bind(employee)
    .bind(today - Duration::days(10))
    .execute(&pool)
    .await
    .unwrap();
    let error = correct_hire(
        &f,
        &pool,
        employee,
        &(today - Duration::days(5)).to_string(),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, "hire_date_after_contract_end", "{error:?}");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_pending_hire_whose_date_has_come_is_started_not_corrected(pool: PgPool) {
    let f = fixture(pool.clone()).await;
    let start: Date = today_kst() + Duration::days(14);
    let mut body = f.body("hire-follow-pending", "REGULAR");
    body.hire_date = Some(start.to_string());
    let employee = f.create(body).await.unwrap().employee_id();
    let error = correct_hire(&f, &pool, employee, &today_kst().to_string())
        .await
        .unwrap_err();
    assert_eq!(error.code, "pre_hire_hire_date_needs_start", "{error:?}");
    let hire: Option<String> = sqlx::query_scalar("SELECT hire_date FROM employees WHERE id = $1")
        .bind(employee)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(hire, Some(start.to_string()));
}
