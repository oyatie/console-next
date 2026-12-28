// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

/// The employees whose reported loss waits in the holder's inbox.
async fn waiting(f: &Fixture, by: &Manager) -> Vec<Uuid> {
    let request = Request::builder()
        .uri("/api/v1/me/action-inbox?limit=100")
        .header(header::AUTHORIZATION, format!("Bearer {}", by.token))
        .body(Body::empty())
        .unwrap();
    let response = f.service.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let inbox: Value = serde_json::from_slice(&bytes).unwrap();
    let mut people: Vec<Uuid> = inbox["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["kind"] == "lost_phone")
        .map(|item| item["links"][0]["id"].as_str().unwrap().parse().unwrap())
        .collect();
    people.sort_unstable();
    people
}

/// regression: whoever managed logins in one company read the name of everybody whose phone was reported lost.
#[sqlx::test(migrator = "MIGRATOR")]
async fn a_reported_loss_waits_for_who_may_reset_that_login(pool: PgPool) {
    let f = fixture(pool).await;
    let (here, there) = (f.company("Here").await, f.company("There").await);
    let (local, company_wide) = (f.manager(Some(here.entity)).await, f.manager(None).await);
    let mut people = Vec::new();
    // The last one's older role leaves the reset to who manages every login.
    for (place, older) in [(&here, false), (&there, false), (&here, true)] {
        let employee = f.employee(Some(place)).await;
        let login = f.login(Some(employee)).await;
        passkey_session_with_key(&f.service, &f.pool, UserId::from_uuid(login)).await;
        if older {
            f.older_role(login, place).await;
        }
        let name: String = sqlx::query_scalar(
            "SELECT s.login || '@' || o.slug FROM user_sign_in_ids s JOIN organizations o ON o.id = s.org_id \
              WHERE s.user_id = $1 AND s.retired_at IS NULL",
        )
        .bind(login)
        .fetch_one(&f.pool)
        .await
        .unwrap();
        let body = json!({ "identifier": name });
        let answer = post_raw(f.service.clone(), "/api/v1/auth/lost-phone", None, body).await;
        assert_eq!(answer.status(), StatusCode::NO_CONTENT);
        people.push(employee);
    }
    assert_eq!(waiting(&f, &local).await, [people[0]]);
    people.sort_unstable();
    assert_eq!(waiting(&f, &company_wide).await, people);
}
