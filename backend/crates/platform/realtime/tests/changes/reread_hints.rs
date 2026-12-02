// SPDX-License-Identifier: LicenseRef-Proprietary
//! Changes that carry no row to name: each tells an open session to re-read what it already reads.
use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn go_live_tells_a_session_with_nothing_in_force_to_reread_its_access(pool: PgPool) {
    let org = OrgId::one();
    let hub = Arc::new(PgRealtimeHub::new(
        runtime_role_pool(&pool).await,
        RealtimeHubConfig::default(),
    ));
    let _bridge = Arc::clone(&hub).start_postgres_listener().await.unwrap();
    // A grant that waits for go-live is not in force when its holder's stream connects.
    let mut grantee = hub
        .connect_stream(reader(org, &[], BranchScope::All), StreamFrom::default())
        .await;
    hello(&mut grantee).await;
    let tenant = org.as_uuid().to_string();
    commit(
        &pool,
        org,
        vec![event(org, ("tenant", &tenant), "tenant.go_live", None)],
    )
    .await;
    let (_, kind, id) = change(&next(&mut grantee).await);
    assert_eq!((kind.as_str(), id), ("tenant_settings", None));
    quiet(&mut grantee).await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_rights_request_tells_an_open_inbox_to_reread_without_naming_it(pool: PgPool) {
    let org = OrgId::one();
    let hub = Arc::new(PgRealtimeHub::new(
        runtime_role_pool(&pool).await,
        RealtimeHubConfig::default(),
    ));
    let _bridge = Arc::clone(&hub).start_postgres_listener().await.unwrap();
    // Who may decide is settled by each session's own inbox read; the hint only tells it to re-read.
    let mut handler = hub
        .connect_stream(reader(org, &[], BranchScope::All), StreamFrom::default())
        .await;
    hello(&mut handler).await;
    let request = uuid::Uuid::new_v4().to_string();
    for action in [
        "privacy_request.received",
        "privacy_request.objection_received",
        "privacy_request.decided",
        "privacy_request.postponed",
    ] {
        commit(
            &pool,
            org,
            vec![event(
                org,
                ("privacy_rights_request", &request),
                action,
                None,
            )],
        )
        .await;
        let (_, kind, id) = change(&next(&mut handler).await);
        assert_eq!((kind.as_str(), id), ("inbox", None), "{action}");
    }
    quiet(&mut handler).await;
}
