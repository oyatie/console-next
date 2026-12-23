// SPDX-License-Identifier: LicenseRef-Proprietary
//! A list row says which step its request waits on, and on whom when the route names a person.
use super::*;
use console_orgchange_adapter_postgres::ListFilter;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_listed_request_names_the_step_it_waits_on(pool: PgPool) {
    let org = OrgId::new();
    let admin = seed_org_and_super_admin(&pool, *org.as_uuid(), "waiting-on").await;
    let drafter = seed_active_user(&pool, *org.as_uuid(), "MEMBER", "drafter").await;
    let first = seed_active_user(&pool, *org.as_uuid(), "MEMBER", "first").await;
    let second = seed_active_user(&pool, *org.as_uuid(), "MEMBER", "second").await;
    for user in [admin, drafter, first, second] {
        person_fixtures::bind_user_to_distinct_person(&pool, user).await;
    }
    org_change_fixtures::grant_org_levels(&pool, drafter, &["view", "edit"]).await;
    org_change_fixtures::grant_org_approve(&pool, first).await;
    org_change_fixtures::grant_org_approve(&pool, second).await;
    enable_org_routing(&pool, org, admin).await;
    seed_policy(
        &pool,
        org,
        admin,
        1,
        &[
            ("NAMED_USER", None, Some(*first.as_uuid()), true, "ANY"),
            ("GRANT_HOLDER", Some("org::approve"), None, true, "ANY"),
        ],
    )
    .await;
    let region: Uuid = sqlx::query_scalar(
        "INSERT INTO regions (org_id, name) VALUES ($1, 'Region W') RETURNING id",
    )
    .bind(*org.as_uuid())
    .fetch_one(&pool)
    .await
    .unwrap();
    let id = insert_draft(&pool, org, drafter, "REGION", &region.to_string()).await;
    let store = released(&pool).await;
    let waiting = || async {
        let page = scope_org(org, store.list(ListFilter::default()))
            .await
            .unwrap();
        serde_json::to_value(&page.items[0]).unwrap()["waitingOn"].clone()
    };
    assert_eq!(waiting().await, json!(null));

    let submitted = scope_org(org, store.submit(drafter, id)).await.unwrap();
    let on_first = waiting().await;
    assert_eq!(on_first["roleKey"], "named_user");
    assert_eq!(on_first["assignedUserName"], "MEMBER first");
    assert!(on_first["dueAt"].is_string(), "{on_first}");

    let step = submitted.approval_steps[0].id;
    scope_org(org, store.decide_step(first, id, step, true, None))
        .await
        .unwrap();
    // Anyone who holds the grant may decide the second step, so no name is claimed for it.
    let on_second = waiting().await;
    assert_eq!(
        on_second["roleKey"],
        submitted.approval_steps[1].role_key.as_str()
    );
    assert_eq!(on_second.get("assignedUserName"), None, "{on_second}");

    let step = submitted.approval_steps[1].id;
    scope_org(org, store.decide_step(second, id, step, true, None))
        .await
        .unwrap();
    assert_eq!(waiting().await, json!(null));
}
