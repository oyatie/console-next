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

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_request_waits_on_the_delegate_of_an_absent_approver(pool: PgPool) {
    let org = OrgId::new();
    let admin = seed_org_and_super_admin(&pool, *org.as_uuid(), "waiting-delegate").await;
    let drafter = seed_active_user(&pool, *org.as_uuid(), "MEMBER", "drafter").await;
    let absent = seed_active_user(&pool, *org.as_uuid(), "MEMBER", "absent").await;
    let stands_in = seed_active_user(&pool, *org.as_uuid(), "MEMBER", "stands in").await;
    for user in [admin, drafter, absent, stands_in] {
        person_fixtures::bind_user_to_distinct_person(&pool, user).await;
    }
    org_change_fixtures::grant_org_levels(&pool, drafter, &["view", "edit"]).await;
    org_change_fixtures::grant_org_approve(&pool, absent).await;
    enable_org_routing(&pool, org, admin).await;
    let named = [("NAMED_USER", None, Some(*absent.as_uuid()), true, "ANY")];
    seed_policy(&pool, org, admin, 1, &named).await;
    let region: Uuid = sqlx::query_scalar(
        "INSERT INTO regions (org_id, name) VALUES ($1, 'Region D') RETURNING id",
    )
    .bind(*org.as_uuid())
    .fetch_one(&pool)
    .await
    .unwrap();
    let id = insert_draft(&pool, org, drafter, "REGION", &region.to_string()).await;
    let store = released(&pool).await;
    scope_org(org, store.submit(drafter, id)).await.unwrap();
    let delegate = |to: UserId, days: (i32, i32)| {
        sqlx::query(
            "INSERT INTO approval_delegations (org_id, delegator_user_id, delegate_user_id, valid_from, valid_to, reason, created_by) \
             SELECT $1, $2, $3, k.today + $4, k.today + $5, 'leave', $2 FROM (SELECT (now() AT TIME ZONE 'Asia/Seoul')::date AS today) k",
        )
        .bind(*org.as_uuid())
        .bind(*absent.as_uuid())
        .bind(*to.as_uuid())
        .bind(days.0)
        .bind(days.1)
        .execute(&pool)
    };
    let waiting = || async {
        let page = scope_org(org, store.list(ListFilter::default()))
            .await
            .unwrap();
        let detail = scope_org(org, store.get(id)).await.unwrap();
        let listed = serde_json::to_value(&page.items[0]).unwrap()["waitingOn"].clone();
        let step = serde_json::to_value(&detail.approval_steps[0]).unwrap();
        assert_eq!(
            listed["assignedDelegateName"], step["assignedDelegateName"],
            "the list and the record name the same person"
        );
        assert_eq!(listed["assignedUserName"], "MEMBER absent");
        listed["assignedDelegateName"].clone()
    };

    // Neither a delegation of last week nor one to the drafter lets anyone decide today.
    delegate(stands_in, (-7, -1)).await.unwrap();
    delegate(drafter, (0, 3)).await.unwrap();
    assert_eq!(waiting().await, json!(null));

    delegate(stands_in, (0, 3)).await.unwrap();
    assert_eq!(waiting().await, "MEMBER stands in");

    sqlx::query("UPDATE approval_delegations SET revoked_at = now(), revoked_by = $1 WHERE delegate_user_id = $2")
        .bind(*admin.as_uuid())
        .bind(*stands_in.as_uuid())
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(waiting().await, json!(null));
}
