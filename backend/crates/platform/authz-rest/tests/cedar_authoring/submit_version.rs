// SPDX-License-Identifier: LicenseRef-Proprietary
//! A submission sends the draft its sender read, never an edit saved since.
use super::*;

/// `body` of `None` is the previous web release: no body and no content type.
async fn send(
    router: &axum::Router,
    token: &str,
    (method, path): (&str, String),
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut request = Request::builder()
        .method(method)
        .uri(path)
        .header("authorization", format!("Bearer {token}"));
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let body = body.map_or_else(Body::empty, |body| Body::from(body.to_string()));
    let response = router
        .clone()
        .oneshot(request.body(body).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn submissions(pool: &PgPool, id: Uuid) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE action = 'cedar.draft.submit' AND target_id = $1",
    )
    .bind(id.to_string())
    .fetch_one(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_stale_tab_cannot_submit_an_edit_it_never_showed(pool: PgPool) {
    seed_org(&pool, ORG_A, "tabs").await;
    let [author, editor] = [linked(&pool, "Author").await, linked(&pool, "Editor").await];
    let store = PgCedarPolicyStore::new(runtime_role_pool(&pool).await);
    let id = create(&store, author).await;
    let (router, issuer) = http::policy_router(&pool).await;
    let mine = http::administrator_token(&pool, &issuer, ORG_A, author).await;
    let theirs = http::administrator_token(&pool, &issuer, ORG_A, editor).await;
    let draft = format!("/api/v1/policy/drafts/{id}");
    let submit = || ("POST", format!("{draft}/submit"));

    // Both tabs read the draft, then the other one saves a change.
    let (_, shown) = send(&router, &mine, ("GET", draft.clone()), None).await;
    let edit = json!({ "expected_updated_at": shown["updated_at"], "title": "Edited elsewhere",
                       "blocks": shown["normalized_row"] });
    let (status, edited) = send(&router, &theirs, ("PUT", draft.clone()), Some(edit)).await;
    assert_eq!(status, StatusCode::OK, "{edited}");

    let stale = json!({ "expected_updated_at": shown["updated_at"] });
    let (status, body) = send(&router, &mine, submit(), Some(stale)).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    let (_, kept) = send(&router, &mine, ("GET", draft.clone()), None).await;
    assert_eq!(kept["review_status"], "draft");
    assert_eq!(kept["updated_at"], edited["updated_at"]);
    assert_eq!(submissions(&pool, id).await, 0);

    // A misspelled version is refused, not read as no version.
    let misspelled = json!({ "expected_update_at": edited["updated_at"] });
    let (status, _) = send(&router, &mine, submit(), Some(misspelled)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(submissions(&pool, id).await, 0);

    // Once the tab shows the edit, it may submit it, and only once.
    let read = json!({ "expected_updated_at": edited["updated_at"] });
    let (status, body) = send(&router, &mine, submit(), Some(read.clone())).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["review_status"], "review_pending");
    let (status, _) = send(&router, &theirs, submit(), Some(read)).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(submissions(&pool, id).await, 1);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_client_that_sends_no_version_still_submits(pool: PgPool) {
    seed_org(&pool, ORG_A, "older-client").await;
    let author = linked(&pool, "Author").await;
    let store = PgCedarPolicyStore::new(runtime_role_pool(&pool).await);
    let (router, issuer) = http::policy_router(&pool).await;
    let token = http::administrator_token(&pool, &issuer, ORG_A, author).await;
    let id = create(&store, author).await;
    let path = format!("/api/v1/policy/drafts/{id}/submit");
    let (status, body) = send(&router, &token, ("POST", path.clone()), None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["review_status"], "review_pending");
    edit(&store, id, author).await;
    let (status, body) = send(&router, &token, ("POST", path), Some(json!({}))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_submission_waits_for_an_edit_being_saved_and_is_refused(pool: PgPool) {
    seed_org(&pool, ORG_A, "submit-race").await;
    let author = linked(&pool, "Author").await;
    let store = PgCedarPolicyStore::new(runtime_role_pool(&pool).await);
    let (router, issuer) = http::policy_router(&pool).await;
    let token = http::administrator_token(&pool, &issuer, ORG_A, author).await;
    let id = create(&store, author).await;
    let draft = format!("/api/v1/policy/drafts/{id}");
    let (_, shown) = send(&router, &token, ("GET", draft.clone()), None).await;

    let mut saving = pool.begin().await.unwrap();
    sqlx::query("UPDATE cedar_policy_drafts SET updated_at = clock_timestamp() WHERE id = $1")
        .bind(id)
        .execute(saving.as_mut())
        .await
        .unwrap();
    let read = json!({ "expected_updated_at": shown["updated_at"] });
    let submit = ("POST", format!("{draft}/submit"));
    let ((status, body), ()) = tokio::join!(
        send(&router, &token, submit, Some(read)),
        commit_once_awaited(&pool, saving)
    );
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(submissions(&pool, id).await, 0);
}
