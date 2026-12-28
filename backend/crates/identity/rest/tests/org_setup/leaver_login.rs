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
