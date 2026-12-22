// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn removing_an_empty_tenant_removes_its_requests(owner: PgPool) {
    // A tenant whose first account asked for help before recording anything.
    let (org, asker, id) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    sqlx::query("INSERT INTO organizations (id, slug, name) VALUES ($1, $2, 'Empty trial')")
        .bind(org)
        .bind(format!("empty-{}", &org.simple().to_string()[..8]))
        .execute(&owner)
        .await
        .unwrap();
    sqlx::query("INSERT INTO users (id, org_id, display_name, roles, is_tenant_ops) VALUES ($1, $2, 'Trial admin', ARRAY['SUPER_ADMIN'], true)")
        .bind(asker)
        .bind(org)
        .execute(&owner)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO platform_request_events
         (org_id,id,request_id,revision,requester_id,actor_id,vendor,category,action,message)
         VALUES ($1,$2,$2,1,$3,$3,false,'SUPPORT','OPEN','How do I set up?')",
    )
    .bind(org)
    .bind(id)
    .bind(asker)
    .execute(&owner)
    .await
    .unwrap();
    sqlx::query("SELECT platform_request_waiting_sync($1, $2)")
        .bind(org)
        .bind(id)
        .execute(&owner)
        .await
        .unwrap();
    // A vendor reply leaves the asker this notice.
    sqlx::query(
        "INSERT INTO notifications (org_id, recipient_user_id, category, body)
         VALUES ($1, $2, 'platform.request.update', 'platform_request.updated.v1')",
    )
    .bind(org)
    .bind(asker)
    .execute(&owner)
    .await
    .unwrap();
    let facts: (bool, Option<String>) =
        sqlx::query_as("SELECT removable, removal_refusal FROM platform_tenant_facts($1)")
            .bind(org)
            .fetch_one(&owner)
            .await
            .unwrap();
    assert_eq!(facts, (true, None), "a request is not tenant data");
    let rt = console_platform_test_support::runtime_role_pool(&owner).await;
    let outcome: String = sqlx::query_scalar("SELECT platform_remove_organization($1)")
        .bind(org)
        .fetch_one(&rt)
        .await
        .unwrap();
    assert_eq!(outcome, "removed");
    for sql in [
        "SELECT count(*) FROM platform_request_events WHERE org_id=$1",
        "SELECT count(*) FROM platform_request_waiting WHERE customer_id=$1",
        "SELECT count(*) FROM notifications WHERE org_id=$1",
        "SELECT count(*) FROM organizations WHERE id=$1",
    ] {
        let left: i64 = sqlx::query_scalar(sql)
            .bind(org)
            .fetch_one(&owner)
            .await
            .unwrap();
        assert_eq!(left, 0, "{sql}");
    }
}
