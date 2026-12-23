// SPDX-License-Identifier: LicenseRef-Proprietary
//! A record made before anyone said when the person was hired: no enrolment is due from the day the
//! record was made, and recording the hire date brings them in under it.

use console_hr_adapter_postgres::clock::today_kst;
use console_platform_test_support::soft_passkey::passkey_service;
use serde_json::json;
use sqlx::PgPool;
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};

use super::fixture::fixture;
use super::hire_follow::{SECOND, acquisitions, operate};

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn enrolments_wait_for_the_hire_date_and_take_it(pool: PgPool) {
    let f = fixture(pool.clone()).await;
    operate(&f, &pool).await;
    let mut body = f.body("hire-unrecorded", "REGULAR");
    body.hire_date = None;
    let created = f.create(body).await.unwrap();
    let employee = created.employee_id();
    assert!(
        acquisitions(&f, &pool, employee).await.is_empty(),
        "no enrolment is due from a day nobody gave"
    );

    let hired = (today_kst() - Duration::days(5)).to_string();
    let updated_at: OffsetDateTime =
        sqlx::query_scalar("SELECT updated_at FROM employees WHERE id = $1")
            .bind(employee)
            .fetch_one(&pool)
            .await
            .unwrap();
    let body = serde_json::from_value(json!({
        "expected_updated_at": updated_at.format(&Rfc3339).unwrap(),
        "changes": {"hire_date": hired},
        "reason_code": "",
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
        .await
        .unwrap();
    assert!(
        filed.pending_request.is_none(),
        "a first value applies at once"
    );
    let due = acquisitions(&f, &pool, employee).await;
    assert_eq!(due.len(), 4, "one per insurer: {due:?}");
    assert!(
        due.iter().all(|line| line.effective_date == hired),
        "{due:?}"
    );
}
