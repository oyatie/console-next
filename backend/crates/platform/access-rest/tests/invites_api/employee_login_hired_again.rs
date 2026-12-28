// SPDX-License-Identifier: LicenseRef-Proprietary
//! Who worked here before: hired again they get the login of the time before back with the new code, never a second one.
use super::*;
use console_platform_test_support::soft_passkey::SoftKey;

/// A login the exit closed, whose passkey still opens the own papers.
async fn former(w: &World, name: &str) -> (Uuid, UserId) {
    let person = employee(w, name, Some("1980-01-01")).await;
    let login = account(w, person, true).await;
    SoftKey::enroll(&w.owner, OrgId::from_uuid(w.org), login).await;
    sqlx::query("UPDATE users SET is_active = false, former_until = now() + interval '30 days' WHERE id = $1")
        .bind(login.as_uuid())
        .execute(&w.owner)
        .await
        .unwrap();
    written(w, login, "user.access.end_on_exit").await;
    (person, login)
}

async fn written(w: &World, login: UserId, action: &str) {
    sqlx::query(
        "INSERT INTO audit_events (org_id, action, target_type, target_id, trace_id, span_id, occurred_at, after_snap) \
         VALUES ($1, $2, 'user', $3, repeat('a', 32), repeat('b', 16), clock_timestamp(), '{\"suspended\": true}')",
    )
    .bind(w.org)
    .bind(action)
    .bind(login.to_string())
    .execute(&w.owner)
    .await
    .unwrap();
}

/// Whether the login is open, whether it still serves the papers, its passkeys, and the person's logins.
async fn state(w: &World, login: UserId) -> (bool, bool, i64, i64) {
    sqlx::query_as(
        "SELECT u.is_active, u.former_until IS NOT NULL, \
                (SELECT count(*) FROM auth_webauthn_credentials c WHERE c.user_id = u.id), \
                (SELECT count(*) FROM users one WHERE one.employee_id = u.employee_id) \
           FROM users u WHERE u.id = $1",
    )
    .bind(login.as_uuid())
    .fetch_one(&w.owner)
    .await
    .unwrap()
}

/// regression: the passkey of the time before made the sheet call such a person signed in.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_new_code_opens_the_login_of_the_time_before(pool: PgPool) {
    let mut w = world(pool).await;
    let (again, login) = former(&w, "Hired Again").await;
    let (blocked, blocked_login) = former(&w, "Blocked Since").await;
    written(&w, blocked_login, "user.deactivate").await;

    let people = json!([{ "employee_id": again }, { "employee_id": blocked }]);
    let (status, out) = send(&mut w, people, "logins-hired-again-0001-key").await;
    assert_eq!(status, StatusCode::OK, "{out}");
    let issued = of(&out["issued"], again);
    assert_eq!(issued["account_id"], json!(login));
    assert_eq!(state(&w, login).await, (true, false, 0, 1));
    let code = issued["otp"].as_str().unwrap().to_owned();
    assert_eq!(
        redeem(&w, &code, Some("800101")).await.unwrap(),
        *login.as_uuid()
    );

    // Closed by somebody, it stays closed until somebody opens it.
    assert_eq!(of(&out["left_out"], blocked)["reason"], "STOPPED", "{out}");
    assert_eq!(state(&w, blocked_login).await, (false, true, 1, 1));
}

/// regression: one such person ended the whole sheet without a code for anybody.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn somebody_past_the_last_day_is_left_out_before_the_exit_is_carried_out(pool: PgPool) {
    let mut w = world(pool).await;
    let leaving = employee(&w, "Leaving", Some("1980-01-01")).await;
    let stays = employee(&w, "Stays", Some("1980-01-01")).await;
    sqlx::query(
        "INSERT INTO employee_lifecycle_events (org_id, employee_id, event_type, from_status, to_status, \
             effective_date, comment, created_by, state) \
         VALUES ($1, $2, 'TERMINATE', 'ACTIVE', 'EXITED', entity_today() - 1, 'leaves', $3, 'SCHEDULED')",
    )
    .bind(w.org)
    .bind(leaving)
    .bind(w.ops.as_uuid())
    .execute(&w.owner)
    .await
    .unwrap();
    let people = json!([{ "employee_id": leaving }, { "employee_id": stays }]);
    let (status, out) = send(&mut w, people, "logins-past-last-day-0001-key").await;
    assert_eq!(status, StatusCode::OK, "{out}");
    assert_eq!(of(&out["left_out"], leaving)["reason"], "LEFT", "{out}");
    of(&out["issued"], stays);
}
