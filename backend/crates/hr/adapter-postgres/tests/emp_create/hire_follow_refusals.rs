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

/// After go-live a hire date moved back into a payroll month already closed is refused, pointing at a
/// correction payroll for the earlier days; nothing is written. Moved back within open months it lands.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_hire_date_backdated_into_a_closed_payroll_month_is_refused(pool: PgPool) {
    let f = fixture(pool.clone()).await;
    operate(&f, &pool).await;
    let site = site(&f, &pool).await;
    let today = today_kst();
    let entered = (today - Duration::days(20)).to_string();
    let employee = hire(&f, &pool, "hire-follow-closed", site, &entered).await;
    sqlx::query(
        "INSERT INTO period_locks (org_id, domain, period_start, period_end, reason) \
         VALUES ($1, 'payroll', $2, $3, 'closed payroll month')",
    )
    .bind(f.principal.org_id.as_uuid())
    .bind(today - Duration::days(90))
    .bind(today - Duration::days(60))
    .execute(&pool)
    .await
    .unwrap();
    // Into the closed month, and past it altogether.
    for to in [70, 200] {
        let error = correct_hire(
            &f,
            &pool,
            employee,
            &(today - Duration::days(to)).to_string(),
        )
        .await
        .unwrap_err();
        assert_eq!(
            (error.status.as_u16(), error.code),
            (422, "hire_date_payroll_closed"),
            "{error:?}"
        );
    }
    let hire: Option<String> = sqlx::query_scalar("SELECT hire_date FROM employees WHERE id = $1")
        .bind(employee)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(hire, Some(entered));
    let requests: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM change_requests WHERE subject_type = 'EMPLOYEE' AND subject_id = $1",
    )
    .bind(employee)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(requests, 0);
    // Moved back within open months, the correction lands.
    let open = (today - Duration::days(40)).to_string();
    correct_hire(&f, &pool, employee, &open).await.unwrap();
    let hire: Option<String> = sqlx::query_scalar("SELECT hire_date FROM employees WHERE id = $1")
        .bind(employee)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(hire, Some(open));
}

/// One legal entity with two pay groups: a lock on the group the person is not in leaves their
/// earlier hire date to land; a lock on their own group refuses it.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn only_a_lock_on_the_persons_own_pay_group_refuses_an_earlier_hire_date(pool: PgPool) {
    let f = fixture(pool.clone()).await;
    operate(&f, &pool).await;
    let site = site(&f, &pool).await;
    let today = today_kst();
    let employee = hire(
        &f,
        &pool,
        "hire-follow-groups",
        site,
        &(today - Duration::days(20)).to_string(),
    )
    .await;
    let org = *f.principal.org_id.as_uuid();
    let group = |name: &'static str| {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, Uuid>(
                "INSERT INTO pay_groups (org_id,id,legal_entity_id,name,pay_date_rule,base_period,variable_period,proration,channel,sensitive,pay_basis_allowed) \
                 VALUES ($1,gen_random_uuid(),$2,$3,'{\"day\":\"LAST_DAY\",\"month_offset\":0,\"non_business_day\":\"PREVIOUS\"}', \
                         '{\"start_day\":\"FIRST\",\"month_offset\":0}','{\"start_day\":16,\"month_offset\":-1}','CALENDAR_DAYS','ATTESTATION_ONLY',false,ARRAY['MONTHLY']) RETURNING id",
            )
            .bind(org)
            .bind(site)
            .bind(name)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    let (theirs, other) = (group("Monthly").await, group("Hourly").await);
    sqlx::query(
        "INSERT INTO employee_pay_group_assignments (org_id, employee_id, pay_group_id, effective_from) VALUES ($1, $2, $3, $4)",
    )
    .bind(org)
    .bind(employee)
    .bind(theirs)
    .bind(today - Duration::days(20))
    .execute(&pool)
    .await
    .unwrap();
    let lock = |group: Uuid| {
        let pool = pool.clone();
        async move {
            sqlx::query(
                "INSERT INTO period_locks (org_id, domain, period_start, period_end, reason, pay_group_id) \
                 VALUES ($1, 'payroll', $2, $3, 'closed payroll month', $4)",
            )
            .bind(org)
            .bind(today - Duration::days(90))
            .bind(today - Duration::days(60))
            .bind(group)
            .execute(&pool)
            .await
            .unwrap();
        }
    };
    lock(other).await;
    correct_hire(
        &f,
        &pool,
        employee,
        &(today - Duration::days(70)).to_string(),
    )
    .await
    .unwrap();
    lock(theirs).await;
    let error = correct_hire(
        &f,
        &pool,
        employee,
        &(today - Duration::days(80)).to_string(),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, "hire_date_payroll_closed", "{error:?}");
}

/// With no hire date on record the employment starts with its first placement, not today: a lock
/// after that start but before today does not stand in the way of an earlier date.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_missing_hire_date_is_filled_in_from_the_first_placement(pool: PgPool) {
    let f = fixture(pool.clone()).await;
    operate(&f, &pool).await;
    let site = site(&f, &pool).await;
    let today = today_kst();
    let employee = hire(
        &f,
        &pool,
        "hire-follow-missing",
        site,
        &(today - Duration::days(20)).to_string(),
    )
    .await;
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query("UPDATE employees SET hire_date = NULL, hire_on = NULL WHERE id = $1")
        .bind(employee)
        .execute(tx.as_mut())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    sqlx::query(
        "INSERT INTO period_locks (org_id, domain, period_start, period_end, reason) \
         VALUES ($1, 'payroll', $2, $3, 'closed payroll month')",
    )
    .bind(f.principal.org_id.as_uuid())
    .bind(today - Duration::days(10))
    .bind(today - Duration::days(5))
    .execute(&pool)
    .await
    .unwrap();
    // Filling a missing hire date lands at once (no second person); a refusal would answer the filing.
    let updated_at: time::OffsetDateTime =
        sqlx::query_scalar("SELECT updated_at FROM employees WHERE id = $1")
            .bind(employee)
            .fetch_one(&pool)
            .await
            .unwrap();
    let body = serde_json::from_value(json!({
        "expected_updated_at": updated_at
            .format(&time::format_description::well_known::Rfc3339)
            .unwrap(),
        "changes": {"hire_date": (today - Duration::days(40)).to_string()},
        "reason_code": "DATA_ENTRY_ERROR",
    }))
    .unwrap();
    f.hr.correct_employee(
        f.principal.clone(),
        &console_platform_test_support::soft_passkey::passkey_service(),
        employee,
        body,
        super::hire_follow::SECOND,
    )
    .await
    .unwrap();
}
