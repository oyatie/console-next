// SPDX-License-Identifier: LicenseRef-Proprietary
//! A waiting link request is seen by everybody who manages the login, and any of them can take it back.
use super::*;

const LIST: &str = "/api/v1/users/account-link-requests";

async fn waiting(h: &Harness, token: &str) -> Vec<Value> {
    let (status, body) = send(h, "GET", LIST, token, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["items"].as_array().unwrap().clone()
}

async fn cancel(h: &Harness, token: &str, id: &str) -> StatusCode {
    send(h, "POST", &format!("{LIST}/{id}/cancel"), token, None)
        .await
        .0
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_waiting_request_is_seen_and_taken_back_by_another_manager(pool: PgPool) {
    let (h, actor, target, employee) = fixture(&pool).await;
    let other = seed_user(&pool, "Other manager", &["SUPER_ADMIN"], None).await;
    let token = h.token(other, &["SUPER_ADMIN"], vec![]).await;
    assert!(waiting(&h, &token).await.is_empty());
    request_unlink(&h, actor, target, None).await;

    let items = waiting(&h, &token).await;
    assert_eq!(items.len(), 1, "{items:?}");
    let item = &items[0];
    assert_eq!(item["user_id"], json!(target.to_string()));
    assert_eq!(item["previous_employee_id"], json!(employee));
    assert_eq!(item["employee_id"], Value::Null);
    assert_eq!(item["requester_name"], "Link manager");
    let id = item["request_id"].as_str().unwrap();

    assert_eq!(cancel(&h, &token, id).await, StatusCode::NO_CONTENT);
    assert!(waiting(&h, &token).await.is_empty());
    assert_eq!(employee_link(&pool, target).await, Some(employee));
    assert_eq!(cancel(&h, &token, id).await, StatusCode::NOT_FOUND);
    let (actors, told): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM audit_events WHERE action = 'account_link.cancelled' AND target_id = $1 AND actor = $2), \
         (SELECT count(*) FROM notifications WHERE dedup_key = 'account_link:' || $3 || ':CANCELLED')",
    )
    .bind(target.to_string())
    .bind(other.as_uuid())
    .bind(id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((actors, told), (1, 2), "the account and the requester");
    // Taken back, it cannot be approved any more.
    let (status, body) = request_unlink(&h, other, target, Some(id.parse().unwrap())).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
}

/// Negative: the person it is about, a manager of other logins, and somebody without the right.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_waiting_request_stays_closed_to_everybody_else(pool: PgPool) {
    let (h, actor, target, _) = fixture(&pool).await;
    let (_, body) = request_unlink(&h, actor, target, None).await;
    let id = body["account_link"]["request_id"].as_str().unwrap();

    // Also when they manage logins themselves.
    sqlx::query("UPDATE users SET roles = '{SUPER_ADMIN}' WHERE id = $1")
        .bind(target.as_uuid())
        .execute(&pool)
        .await
        .unwrap();
    let own = h.token(target, &["SUPER_ADMIN"], vec![]).await;
    assert_eq!(cancel(&h, &own, id).await, StatusCode::FORBIDDEN);

    let branch = seed_branch(&pool).await;
    let elsewhere = seed_user(&pool, "Branch manager", &["ADMIN"], Some(branch)).await;
    let elsewhere = h.token(elsewhere, &["ADMIN"], vec![branch]).await;
    assert!(waiting(&h, &elsewhere).await.is_empty());
    assert_eq!(cancel(&h, &elsewhere, id).await, StatusCode::NOT_FOUND);

    let member = seed_user(&pool, "Member", &["MEMBER"], Some(branch)).await;
    let member = h.token(member, &["MEMBER"], vec![branch]).await;
    let (status, _) = send(&h, "GET", LIST, &member, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(cancel(&h, &member, id).await, StatusCode::FORBIDDEN);

    let manager = h.token(actor, &["SUPER_ADMIN"], vec![]).await;
    assert_eq!(waiting(&h, &manager).await.len(), 1);
}

/// A closed login says since when, and an open one says nothing.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_closed_login_carries_the_moment_it_was_closed(pool: PgPool) {
    let (h, actor, target, _) = fixture(&pool).await;
    let token = h.token(actor, &["SUPER_ADMIN"], vec![]).await;
    let row = async || {
        let uri = "/api/v1/directory/people?include_inactive=true&search=K1-001";
        let (status, body) = send(&h, "GET", uri, &token, None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let items = body["items"].as_array().unwrap().clone();
        items
            .into_iter()
            .find(|item| item["id"] == json!(target.to_string()))
            .unwrap()
    };
    assert!(row().await.get("login_closed_at").is_none());
    let step_up = fresh_step_up_assertion(&h.pool, actor, "Link manager").await;
    let close = format!("/api/v1/users/{target}/deactivate");
    let (status, body) = send(
        &h,
        "POST",
        &close,
        &token,
        Some(json!({ "step_up": step_up })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(row().await["login_closed_at"].is_string());
    let open = format!("/api/v1/users/{target}/activate");
    assert_eq!(
        send(&h, "POST", &open, &token, None).await.0,
        StatusCode::OK
    );
    assert!(row().await.get("login_closed_at").is_none());
}
