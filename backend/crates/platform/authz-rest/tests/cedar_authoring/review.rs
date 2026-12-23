// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn review_requires_an_independent_reviewer_and_one_decision(pool: PgPool) {
    seed_org(&pool, ORG_A, "review-org").await;
    let author = seed_user(&pool, ORG_A, "Author").await;
    let early = seed_user(&pool, ORG_A, "Previous editor").await;
    let submitter = seed_user(&pool, ORG_A, "Submitter").await;
    let editor = seed_user(&pool, ORG_A, "Editor").await;
    let first = seed_user(&pool, ORG_A, "First").await;
    let second = seed_user(&pool, ORG_A, "Second").await;
    for user in [author, early, submitter, editor, first, second] {
        person_fixtures::bind_user_to_distinct_person(&pool, user).await;
    }
    let store = PgCedarPolicyStore::new(runtime_role_pool(&pool).await);
    let org = OrgId::from_uuid(ORG_A);
    let draft = scope_org(
        org,
        store.create_draft(CreateDraftCommand {
            actor: author,
            draft_key: "ont.review".to_owned(),
            title: "Review".to_owned(),
            author_note: None,
            blocks: owner_view_permit(),
        }),
    )
    .await
    .unwrap();
    let id = draft.id;
    let earlier = scope_org(
        org,
        store.update_draft(UpdateDraftCommand {
            expected_updated_at: None,
            actor: early,
            draft_id: id,
            title: Some("Initial change".to_owned()),
            author_note: None,
            blocks: owner_view_permit(),
        }),
    )
    .await
    .unwrap();
    let edited = scope_org(
        org,
        store.update_draft(UpdateDraftCommand {
            expected_updated_at: Some(earlier.updated_at),
            actor: editor,
            draft_id: id,
            title: None,
            author_note: None,
            blocks: legal_hold_forbid(),
        }),
    )
    .await
    .unwrap();
    assert_eq!(edited.created_by, *author.as_uuid());
    assert_eq!(edited.updated_by, *editor.as_uuid());
    let stale = scope_org(
        org,
        store.update_draft(UpdateDraftCommand {
            actor: author,
            draft_id: id,
            expected_updated_at: Some(draft.updated_at),
            title: None,
            author_note: None,
            blocks: owner_view_permit(),
        }),
    )
    .await
    .unwrap_err();
    assert!(matches!(stale, PgCedarError::Domain(e) if e.kind == ErrorKind::Conflict));
    // A rejected write and validation of saved content do not make an editor.
    let failed = scope_org(
        org,
        store.update_draft(UpdateDraftCommand {
            actor: first,
            draft_id: id,
            expected_updated_at: Some(earlier.updated_at),
            title: None,
            author_note: None,
            blocks: owner_view_permit(),
        }),
    )
    .await
    .unwrap_err();
    assert!(matches!(failed, PgCedarError::Domain(e) if e.kind == ErrorKind::Conflict));
    scope_org(org, store.validate_draft(first, id))
        .await
        .unwrap();
    let submitted = scope_org(org, store.submit_draft(submitter, id, None))
        .await
        .unwrap();
    let stale = scope_org(
        org,
        store.review_draft(ReviewDraftCommand {
            reviewer: first,
            draft_id: id,
            expected_updated_at: Some(draft.updated_at),
            decision: ReviewDecision::Approve,
            note: None,
        }),
    )
    .await
    .unwrap_err();
    assert!(matches!(stale, PgCedarError::Domain(e) if e.kind == ErrorKind::Conflict));
    let decide = |reviewer, decision| {
        scope_org(
            org,
            store.review_draft(ReviewDraftCommand {
                expected_updated_at: Some(submitted.updated_at),
                reviewer,
                draft_id: id,
                decision,
                note: Some("Reviewed policy scope".to_owned()),
            }),
        )
    };
    let detail = |reader| scope_org(org, store.draft_detail(id, reader));
    let independent = detail(first).await.unwrap();
    assert!(!independent.current_user_contributed);
    let wire = serde_json::to_value(&independent).unwrap();
    assert_eq!(wire["id"], id.to_string());
    assert_eq!(wire["current_user_contributed"], false);
    assert!(!wire.to_string().contains(&early.as_uuid().to_string()));
    assert!(!wire.to_string().contains(&submitter.as_uuid().to_string()));
    for participant in [author, early, editor, submitter] {
        assert!(detail(participant).await.unwrap().current_user_contributed);
        for decision in [ReviewDecision::Approve, ReviewDecision::Reject] {
            let refusal = decide(participant, decision).await.unwrap_err();
            assert!(matches!(refusal, PgCedarError::Domain(e) if e.kind == ErrorKind::Forbidden));
        }
    }
    let (approve, reject) = tokio::join!(
        decide(first, ReviewDecision::Approve),
        decide(second, ReviewDecision::Reject),
    );
    assert_ne!(approve.is_ok(), reject.is_ok());
    let saved = scope_org(org, store.get_draft(id)).await.unwrap();
    let (status, reviewer) = if approve.is_ok() {
        ("approved_for_promotion", first)
    } else {
        ("rejected", second)
    };
    assert_eq!(saved.review_status, status);
    assert_eq!(saved.reviewer_id, Some(*reviewer.as_uuid()));

    let unrelated = scope_org(
        org,
        store.create_draft(CreateDraftCommand {
            actor: second,
            draft_key: "ont.unrelated".to_owned(),
            title: "Separate review".to_owned(),
            author_note: None,
            blocks: owner_view_permit(),
        }),
    )
    .await
    .unwrap();
    assert!(
        !scope_org(org, store.draft_detail(unrelated.id, early))
            .await
            .unwrap()
            .current_user_contributed
    );
    let foreign = scope_org(
        OrgId::from_uuid(Uuid::new_v4()),
        store.draft_detail(id, early),
    )
    .await
    .unwrap_err();
    assert!(matches!(foreign, PgCedarError::Domain(e) if e.kind == ErrorKind::NotFound));

    // Reopening the draft cannot erase earlier contributors. A legacy client
    // that omits a version still has to pass the same check under the row lock.
    scope_org(
        org,
        store.update_draft(UpdateDraftCommand {
            actor: author,
            draft_id: id,
            expected_updated_at: Some(saved.updated_at),
            title: None,
            author_note: None,
            blocks: owner_view_permit(),
        }),
    )
    .await
    .unwrap();
    scope_org(org, store.submit_draft(author, id, None))
        .await
        .unwrap();
    for participant in [early, editor, submitter] {
        let error = scope_org(
            org,
            store.review_draft(ReviewDraftCommand {
                reviewer: participant,
                draft_id: id,
                expected_updated_at: None,
                decision: ReviewDecision::Approve,
                note: None,
            }),
        )
        .await
        .unwrap_err();
        assert!(matches!(error, PgCedarError::Domain(e) if e.kind == ErrorKind::Forbidden));
    }
    assert_eq!(
        detail(first).await.unwrap().draft.review_status,
        "review_pending"
    );
}
