// SPDX-License-Identifier: LicenseRef-Proprietary
//! A review needs a second person, not a second account.
use super::person_fixtures::{bind_user_to_distinct_person, bind_user_to_person};
use super::*;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use console_kernel_core::UserId;
use console_platform_authz_rest::DraftRecord;
use serde_json::{Value, json};
use tower::ServiceExt;

#[path = "../support/http.rs"]
mod http;
#[path = "submit_version.rs"]
mod submit_version;

const SAME_PERSON: &str = "governance.refuse.same_person";
const UNBOUND: &str = "governance.refuse.identity_unbound";

/// Two sign-in accounts of one person.
async fn two_accounts(pool: &PgPool, name: &str) -> [UserId; 2] {
    let first = seed_user(pool, ORG_A, name).await;
    let (_, person) = bind_user_to_distinct_person(pool, first).await;
    let second = seed_user(pool, ORG_A, &format!("{name} (second account)")).await;
    bind_user_to_person(pool, second, person).await;
    [first, second]
}

async fn linked(pool: &PgPool, name: &str) -> UserId {
    let user = seed_user(pool, ORG_A, name).await;
    bind_user_to_distinct_person(pool, user).await;
    user
}

async fn in_org<F: Future>(work: F) -> F::Output {
    scope_org(OrgId::from_uuid(ORG_A), work).await
}

async fn create(store: &PgCedarPolicyStore, actor: UserId) -> Uuid {
    in_org(store.create_draft(CreateDraftCommand {
        actor,
        draft_key: "ont.people".to_owned(),
        title: "People".to_owned(),
        author_note: None,
        blocks: owner_view_permit(),
    }))
    .await
    .unwrap()
    .id
}

async fn edit(store: &PgCedarPolicyStore, id: Uuid, actor: UserId) {
    in_org(store.update_draft(UpdateDraftCommand {
        actor,
        draft_id: id,
        expected_updated_at: None,
        title: None,
        author_note: None,
        blocks: owner_view_permit(),
    }))
    .await
    .unwrap();
}

async fn decide(
    store: &PgCedarPolicyStore,
    id: Uuid,
    reviewer: UserId,
    decision: ReviewDecision,
) -> Result<DraftRecord, PgCedarError> {
    in_org(store.review_draft(ReviewDraftCommand {
        reviewer,
        draft_id: id,
        expected_updated_at: None,
        decision,
        note: None,
    }))
    .await
}

async fn blocked(store: &PgCedarPolicyStore, id: Uuid, reader: UserId) -> bool {
    in_org(store.draft_detail(id, reader))
        .await
        .unwrap()
        .current_user_contributed
}

/// The screen and the decision agree, and a refusal leaves the draft waiting.
async fn assert_refused(store: &PgCedarPolicyStore, id: Uuid, reviewer: UserId, code: &str) {
    assert!(blocked(store, id, reviewer).await);
    for decision in [ReviewDecision::Approve, ReviewDecision::Reject] {
        match decide(store, id, reviewer, decision).await {
            Err(PgCedarError::Domain(error)) => {
                assert_eq!((error.kind, error.code), (ErrorKind::Forbidden, Some(code)));
            }
            other => panic!("a dependent review must be refused: {other:?}"),
        }
    }
    let draft = in_org(store.get_draft(id)).await.unwrap();
    assert_eq!(
        (draft.review_status.as_str(), draft.reviewer_id),
        ("review_pending", None)
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn another_account_of_any_contributor_cannot_review(pool: PgPool) {
    seed_org(&pool, ORG_A, "people").await;
    let author = two_accounts(&pool, "Author").await;
    // Replaced as the last editor, so only the audit trail remembers this person.
    let early = two_accounts(&pool, "Earlier editor").await;
    let editor = two_accounts(&pool, "Last editor").await;
    let submitter = two_accounts(&pool, "Submitter").await;
    let reviewer = linked(&pool, "Reviewer").await;
    let store = PgCedarPolicyStore::new(runtime_role_pool(&pool).await);
    let id = create(&store, author[0]).await;
    edit(&store, id, early[0]).await;
    edit(&store, id, editor[0]).await;
    in_org(store.submit_draft(submitter[0], id, None))
        .await
        .unwrap();

    for [used, other] in [author, early, editor, submitter] {
        assert_refused(&store, id, other, SAME_PERSON).await;
        assert_refused(&store, id, used, SAME_PERSON).await;
    }
    assert!(!blocked(&store, id, reviewer).await);
    let approved = decide(&store, id, reviewer, ReviewDecision::Approve)
        .await
        .unwrap();
    assert_eq!(approved.review_status, "approved_for_promotion");

    // An edit after the review reopens the draft and adds its author's other account.
    let late = two_accounts(&pool, "Late editor").await;
    edit(&store, id, late[0]).await;
    in_org(store.submit_draft(author[0], id, None))
        .await
        .unwrap();
    assert_refused(&store, id, late[1], SAME_PERSON).await;
    assert!(!blocked(&store, id, reviewer).await);
    decide(&store, id, reviewer, ReviewDecision::Approve)
        .await
        .unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_account_without_a_known_person_cannot_review_or_be_reviewed(pool: PgPool) {
    seed_org(&pool, ORG_A, "unlinked").await;
    let author = two_accounts(&pool, "Author").await;
    let reviewer = linked(&pool, "Reviewer").await;
    let unlinked = seed_user(&pool, ORG_A, "Unlinked").await;
    let store = PgCedarPolicyStore::new(runtime_role_pool(&pool).await);
    let id = create(&store, author[0]).await;
    in_org(store.submit_draft(author[0], id, None))
        .await
        .unwrap();
    assert_refused(&store, id, unlinked, UNBOUND).await;

    // A contributor who is no longer active still counts as the same person.
    let off = "UPDATE users SET is_active = false WHERE id = $1";
    let run =
        |sql: &'static str, user: UserId| sqlx::query(sql).bind(*user.as_uuid()).execute(&pool);
    run(off, author[0]).await.unwrap();
    assert_refused(&store, id, author[1], SAME_PERSON).await;
    assert!(!blocked(&store, id, reviewer).await);

    // Once that account loses its person, nobody can be shown to be independent of it.
    run(
        "UPDATE users SET employee_id = NULL WHERE id = $1",
        author[0],
    )
    .await
    .unwrap();
    for account in [author[0], author[1], reviewer] {
        assert_refused(&store, id, account, UNBOUND).await;
    }
}

/// Commits a save only after another transaction is waiting for its row.
async fn commit_once_awaited(pool: &PgPool, saving: sqlx::Transaction<'_, sqlx::Postgres>) {
    awaited(pool).await;
    saving.commit().await.unwrap();
}

/// Returns once another transaction is waiting for a row.
async fn awaited(pool: &PgPool) {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(15);
    while !sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS (SELECT 1 FROM pg_stat_activity
          WHERE datname = current_database() AND wait_event_type = 'Lock')",
    )
    .fetch_one(pool)
    .await
    .unwrap()
    {
        assert!(
            std::time::Instant::now() < until,
            "the decision never waited"
        );
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_review_locks_every_account_in_id_order(pool: PgPool) {
    seed_org(&pool, ORG_A, "order").await;
    let mut accounts = Vec::new();
    for name in ["First", "Second", "Third"] {
        accounts.push(linked(&pool, name).await);
    }
    accounts.sort_by_key(|account| *account.as_uuid());
    let [author, editor, reviewer] = accounts[..] else {
        unreachable!()
    };
    let store = PgCedarPolicyStore::new(runtime_role_pool(&pool).await);
    let id = create(&store, author).await;
    edit(&store, id, editor).await;
    in_org(store.submit_draft(author, id, None)).await.unwrap();

    // Linking an account locks its accounts in id order. Holding the middle one here, it could still
    // take the last one: a review that already holds that one would leave both waiting for ever.
    let mut linking = pool.begin().await.unwrap();
    let lock = "SELECT id FROM users WHERE id = $1 FOR UPDATE NOWAIT";
    sqlx::query(lock)
        .bind(editor.as_uuid())
        .execute(linking.as_mut())
        .await
        .unwrap();
    let (review, last) = tokio::join!(
        decide(&store, id, reviewer, ReviewDecision::Approve),
        async {
            awaited(&pool).await;
            let last = sqlx::query(lock)
                .bind(reviewer.as_uuid())
                .execute(linking.as_mut())
                .await;
            linking.rollback().await.unwrap();
            last
        }
    );
    last.expect("the waiting review already holds a later account");
    assert_eq!(review.unwrap().review_status, "approved_for_promotion");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_review_waits_for_an_edit_and_counts_its_author(pool: PgPool) {
    seed_org(&pool, ORG_A, "race").await;
    let author = linked(&pool, "Author").await;
    let editor = two_accounts(&pool, "Editor").await;
    let store = PgCedarPolicyStore::new(runtime_role_pool(&pool).await);
    let id = create(&store, author).await;
    in_org(store.submit_draft(author, id, None)).await.unwrap();
    assert!(!blocked(&store, id, editor[1]).await);

    let mut saving = pool.begin().await.unwrap();
    sqlx::query("UPDATE cedar_policy_drafts SET updated_by = $2 WHERE id = $1")
        .bind(id)
        .bind(*editor[0].as_uuid())
        .execute(saving.as_mut())
        .await
        .unwrap();
    let (review, ()) = tokio::join!(
        decide(&store, id, editor[1], ReviewDecision::Approve),
        commit_once_awaited(&pool, saving)
    );
    assert!(matches!(review, Err(PgCedarError::Domain(e)) if e.code == Some(SAME_PERSON)));
    assert_refused(&store, id, editor[1], SAME_PERSON).await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_contributor_calling_the_api_directly_is_refused(pool: PgPool) {
    seed_org(&pool, ORG_A, "direct").await;
    let author = two_accounts(&pool, "Author").await;
    let reviewer = linked(&pool, "Reviewer").await;
    let store = PgCedarPolicyStore::new(runtime_role_pool(&pool).await);
    let id = create(&store, author[0]).await;
    in_org(store.submit_draft(author[0], id, None))
        .await
        .unwrap();
    let (router, issuer) = http::policy_router(&pool).await;
    let path = format!("/api/v1/policy/drafts/{id}");
    let send = async |user: UserId, review: bool| -> (StatusCode, Value) {
        let token = http::administrator_token(&pool, &issuer, ORG_A, user).await;
        let request = Request::builder()
            .method(if review { "POST" } else { "GET" })
            .uri(if review {
                format!("{path}/review")
            } else {
                path.clone()
            })
            .header("authorization", format!("Bearer {token}"))
            .header("content-type", "application/json")
            .body(Body::from(json!({ "decision": "approve" }).to_string()))
            .unwrap();
        let response = router.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    };
    for account in [author[1], author[0]] {
        let (status, body) = send(account, true).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
        assert_eq!(body["error"]["code"], SAME_PERSON);
        assert_eq!(
            send(account, false).await.1["current_user_contributed"],
            true
        );
    }
    let (_, open) = send(reviewer, false).await;
    assert_eq!(open["review_status"], "review_pending");
    assert_eq!(open["current_user_contributed"], false);
    let (status, body) = send(reviewer, true).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["review_status"], "approved_for_promotion");
}
