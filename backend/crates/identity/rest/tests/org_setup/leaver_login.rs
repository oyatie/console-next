// SPDX-License-Identifier: LicenseRef-Proprietary
//! Nobody gets a login for a job that is over: the daily run would close it again without a word.
use super::*;

const LEFT: &str = "account_link.refuse.employee_left";

async fn leaves(pool: &PgPool, employee: Uuid, exit: &str) {
    sqlx::query(
        "UPDATE employees SET employment_status = 'EXITED', exit_date = $2, exit_on = $2::date WHERE id = $1",
    )
    .bind(employee)
    .bind(exit)
    .execute(pool)
    .await
    .unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_new_login_and_a_link_are_refused_once_the_last_day_is_over(pool: PgPool) {
    let (h, actor, target, employee) = super::super::fixture(&pool).await;
    let token = h.token(actor, &["SUPER_ADMIN"], vec![]).await;
    sqlx::query("UPDATE users SET employee_id = NULL WHERE id = $1")
        .bind(target.as_uuid())
        .execute(&pool)
        .await
        .unwrap();
    leaves(&pool, employee, "2026-01-31").await;

    let made = json!({ "display_name": "Leaver", "employee_id": employee });
    let (status, body) = post(&h, "/api/v1/users", &token, made.clone()).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], LEFT);

    let step_up = fresh_step_up_assertion(&h.pool, actor, "Link manager").await;
    let (status, body) = send_patch(
        &h,
        &format!("/api/v1/users/{target}"),
        &token,
        json!({ "employee_id": employee, "step_up": step_up }),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], LEFT);

    // The days still worked need a login like any other.
    leaves(&pool, employee, "2099-12-31").await;
    let (status, body) = post(&h, "/api/v1/users", &token, made).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_owner_cannot_take_the_record_of_a_job_that_is_over(pool: PgPool) {
    let (h, actor, employee, token) = fixture(&pool).await;
    let step_up = proof(&h, actor, employee, &token).await;
    leaves(&pool, employee, "2026-01-31").await;
    for (path, body) in [
        (PREPARE, json!({ "employee_id": employee })),
        (
            COMMAND,
            json!({ "employee_id": employee, "step_up": step_up }),
        ),
    ] {
        let (status, body) = post(&h, path, &token, body).await;
        assert_eq!(status, StatusCode::CONFLICT, "{path} {body}");
        assert_eq!(body["error"]["code"], LEFT, "{path}");
    }
    unchanged(&pool, actor).await;
}

/// A leaver keeps the passkeys for their own papers alone: unblocked, the login would open the whole account to them.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn unblocking_the_login_of_a_leaver_ends_the_passkeys_kept_for_the_papers(pool: PgPool) {
    let (h, actor, target, _) = super::super::fixture(&pool).await;
    let token = h.token(actor, &["SUPER_ADMIN"], vec![]).await;
    fresh_step_up_assertion(&h.pool, target, "Linked account").await;
    sqlx::query("UPDATE users SET is_active = false, former_until = now() + interval '30 days' WHERE id = $1")
        .bind(target.as_uuid())
        .execute(&pool)
        .await
        .unwrap();
    let count = async |of: &'static str| -> i64 {
        sqlx::query_scalar(of)
            .bind(target.to_string())
            .fetch_one(&pool)
            .await
            .unwrap()
    };
    const PASSKEYS: &str =
        "SELECT count(*) FROM auth_webauthn_credentials WHERE user_id = $1::uuid";
    assert_eq!(count(PASSKEYS).await, 1);
    let uri = format!("/api/v1/users/{target}/activate");
    let (status, body) = post(&h, &uri, &token, json!({})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        (&body["is_active"], &body["has_passkey"]),
        (&json!(true), &json!(false))
    );
    assert_eq!(count(PASSKEYS).await, 0);
    const ENDED: &str = "SELECT count(*) FROM audit_events WHERE action = 'auth.passkey.revoke_all' AND target_id = $1";
    assert_eq!(count(ENDED).await, 1);
}
