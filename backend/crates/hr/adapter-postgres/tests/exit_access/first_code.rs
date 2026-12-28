// SPDX-License-Identifier: LicenseRef-Proprietary
//! A slip with a first sign-in code opens nothing once the last working day is over, whichever came first.

use super::{World, kst_today, world};
use console_kernel_core::OrgId;
use console_platform_provisioning::{
    BootstrapCredentialIssue, BootstrapCredentialStore, ProvisioningError,
};
use sqlx::PgPool;
use time::{Date, Duration, OffsetDateTime, UtcOffset};
use uuid::Uuid;

async fn job(w: &World) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO employees (org_id, company, name, birth_date, employment_status, hire_date, \
                source_filename, source_sheet, source_row, source_key) \
         VALUES ($1, 'Co', 'Cook', '1990-03-07', 'ACTIVE', '2025-01-02', 'test', 'test', 1, gen_random_uuid()::text) \
         RETURNING id",
    )
    .bind(w.org)
    .fetch_one(&w.owner)
    .await
    .unwrap()
}

/// Somebody with a login and no role, who never signed in.
async fn cook(w: &World) -> (Uuid, Uuid) {
    let employee = job(w).await;
    let account = sqlx::query_scalar(
        "INSERT INTO users (display_name, roles, org_id, employee_id) VALUES ('Cook', '{}', $1, $2) RETURNING id",
    )
    .bind(w.org)
    .bind(employee)
    .fetch_one(&w.owner)
    .await
    .unwrap();
    (employee, account)
}

async fn code(w: &World, account: Uuid) -> Result<BootstrapCredentialIssue, ProvisioningError> {
    let mut tx = w.owner.begin().await.unwrap();
    let (issue, _) = BootstrapCredentialStore::default()
        .issue_first_sign_in_tx(
            &mut tx,
            None,
            account,
            OrgId::from_uuid(w.org),
            OffsetDateTime::now_utc(),
            Duration::hours(24),
        )
        .await?;
    tx.commit().await.unwrap();
    Ok(issue)
}

async fn opens(w: &World, code: &BootstrapCredentialIssue, at: OffsetDateTime) -> bool {
    let mut tx = w.owner.begin().await.unwrap();
    let opened = BootstrapCredentialStore::default()
        .redeem_otp_with_birth_date_in_tx(&mut tx, code.token.as_str(), Some("900307"), at)
        .await;
    tx.rollback().await.unwrap();
    match opened {
        Ok(_) => true,
        Err(ProvisioningError::InvalidBootstrapCredential) => false,
        Err(other) => panic!("{other:?}"),
    }
}

fn end_of(day: Date) -> OffsetDateTime {
    (day.next_day().unwrap().midnight()).assume_offset(UtcOffset::from_hms(9, 0, 0).unwrap())
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_code_ends_with_the_last_working_day(pool: PgPool) {
    let w = world(pool).await;
    let (employee, account) = cook(&w).await;
    let slip = code(&w, account).await.unwrap();
    let last_day = kst_today() + Duration::days(2);
    let end = end_of(last_day);
    assert!(
        slip.expires_at > end,
        "made for a week, before the exit was known"
    );

    w.exit(employee, last_day).await.unwrap();
    assert!(opens(&w, &slip, end - Duration::minutes(1)).await);
    assert!(!opens(&w, &slip, end + Duration::seconds(1)).await);

    // Made after the exit was confirmed: it never says it lives longer.
    let slip = code(&w, account).await.unwrap();
    assert!((slip.expires_at - end).abs() < Duration::seconds(5));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn after_the_last_working_day_no_code_is_made_unless_another_job_goes_on(pool: PgPool) {
    let w = world(pool).await;
    let (employee, account) = cook(&w).await;
    w.exit(employee, kst_today().previous_day().unwrap())
        .await
        .unwrap();
    // The exit closed the login; somebody opens it again.
    sqlx::query("UPDATE users SET is_active = true WHERE id = $1")
        .bind(account)
        .execute(&w.owner)
        .await
        .unwrap();
    let refused = code(&w, account).await;
    assert!(
        matches!(&refused, Err(ProvisioningError::Conflict(why)) if why == "employment_ended"),
        "{refused:?}"
    );

    // The login's trigger bound its own job; the second job is the same person's.
    let second = job(&w).await;
    sqlx::query(
        "INSERT INTO employee_person_bindings (org_id, employee_id, person_id, actor_id, payload_digest) \
         SELECT org_id, $1, person_id, $2, payload_digest FROM employee_person_bindings WHERE employee_id = $3",
    )
    .bind(second)
    .bind(w.ops.user_id.as_uuid())
    .bind(employee)
    .execute(&w.owner)
    .await
    .unwrap();
    assert!(code(&w, account).await.is_ok());
}
