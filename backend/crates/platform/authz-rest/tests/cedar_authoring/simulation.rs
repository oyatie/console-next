// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn simulation_compares_one_snapshot_during_a_catalog_change(pool: PgPool) {
    let other = Uuid::new_v4();
    seed_org(&pool, ORG_A, "comparison").await;
    seed_org(&pool, other, "neighbor").await;
    let author = seed_user(&pool, ORG_A, "Author").await;
    let org = OrgId::from_uuid(ORG_A);
    let store = PgCedarPolicyStore::new(runtime_role_pool(&pool).await);
    let draft = scope_org(
        org,
        store.create_draft(CreateDraftCommand {
            actor: author,
            draft_key: "ont.my_work".to_owned(),
            title: "Compare owner view".to_owned(),
            author_note: None,
            blocks: owner_view_permit(),
        }),
    )
    .await
    .unwrap();
    let sample = view_request("alice", row("alice", Some(true)));
    let foreign = scope_org(
        OrgId::from_uuid(other),
        store.simulate_policy(&sample, Some(draft.id)),
    )
    .await
    .unwrap_err();
    assert!(matches!(foreign, PgCedarError::Domain(e) if e.kind == ErrorKind::NotFound));

    let legacy = scope_org(org, store.simulate_policy(&sample, None))
        .await
        .unwrap();
    let legacy_json = serde_json::to_value(legacy).unwrap();
    assert_eq!(legacy_json["outcome"]["effect"], "deny");
    assert_eq!(legacy_json.as_object().unwrap().len(), 1);

    let hold = authoring::generate_cedar_text(&legal_hold_forbid());
    let rule = seed_catalog_entry(&pool, ORG_A, "ont.held", "forbid", &hold).await;
    let mut publication = pool.begin().await.unwrap();
    // Pause the reader after the draft read. Publish a forbid while it is
    // waiting for the catalog. The transaction sees either version in full.
    sqlx::query("LOCK TABLE cedar_policy_catalog_entries IN ACCESS EXCLUSIVE MODE")
        .execute(publication.as_mut())
        .await
        .unwrap();
    let publish = async {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(15);
        loop {
            let waiting: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM pg_locks WHERE locktype = 'relation'
                  AND database = (SELECT oid FROM pg_database WHERE datname = current_database())
                  AND relation = 'cedar_policy_catalog_entries'::regclass
                  AND mode = 'AccessShareLock' AND NOT granted)",
            )
            .fetch_one(publication.as_mut())
            .await
            .unwrap();
            if waiting {
                break;
            }
            assert!(
                std::time::Instant::now() < until,
                "catalog read never started"
            );
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        sqlx::query(
            "UPDATE cedar_policy_catalog_entries SET status = 'enforced',
                policy_version = 1, schema_version = 'test', normalized_row = $2,
                bundle_digest = 'sha256:' || encode(sha256(convert_to(generated_policy_text, 'UTF8')), 'hex')
             WHERE id = $1"
        )
        .bind(rule)
        .bind(authoring::normalize(&legal_hold_forbid()))
        .execute(publication.as_mut())
        .await
        .unwrap();
        publication.commit().await.unwrap();
    };
    let (result, ()) = tokio::join!(
        scope_org(org, store.simulate_policy(&sample, Some(draft.id))),
        publish
    );
    let before = result.unwrap();
    assert_eq!(before.draft_updated_at, Some(draft.updated_at));
    assert_eq!(before.outcome.effect, SimEffect::Allow);
    let current = before.current_outcome.unwrap();
    assert_eq!(current.effect, SimEffect::Deny);
    assert!(current.determining_policies.is_empty());

    let after = scope_org(org, store.simulate_policy(&sample, Some(draft.id)))
        .await
        .unwrap();
    assert_eq!(after.outcome.effect, SimEffect::Deny);
    assert_eq!(
        after.current_outcome.as_ref().unwrap().determining_policies,
        vec![rule.to_string()]
    );
    let comparison = serde_json::to_value(after).unwrap();
    assert_eq!(
        comparison["draft_updated_at"],
        serde_json::to_value(&draft).unwrap()["updated_at"]
    );
    assert_eq!(comparison["current_outcome"]["effect"], "deny");
}
