// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
use console_kernel_core::OrgId;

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
    // An operator is handling the reply, and an earlier request already has a decision.
    let operator = Uuid::new_v4();
    sqlx::query("INSERT INTO users (id, org_id, display_name, roles) VALUES ($1, $2, 'Support operator', ARRAY['SUPER_ADMIN'])")
        .bind(operator)
        .bind(OrgId::platform().as_uuid())
        .execute(&owner)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO platform_request_assignments (position,revision,actor_id,claimed)
         SELECT position,1,$2,true FROM platform_request_waiting WHERE request_id=$1",
    )
    .bind(id)
    .bind(operator)
    .execute(&owner)
    .await
    .unwrap();
    sqlx::query(
        "WITH opened AS (
           INSERT INTO platform_request_events
             (org_id,id,request_id,revision,requester_id,actor_id,vendor,category,action,message)
           VALUES ($1,$2,$2,1,$3,$3,false,'FEATURE','OPEN','Please add a report')
           RETURNING org_id,id,requester_id)
         INSERT INTO platform_request_events
           (org_id,id,request_id,revision,requester_id,actor_id,vendor,category,action,message,disposition)
         SELECT org_id,$4,id,2,requester_id,$5,true,'FEATURE','RESOLVE','On the roadmap','PLANNED' FROM opened",
    )
    .bind(org)
    .bind(Uuid::new_v4())
    .bind(asker)
    .bind(Uuid::new_v4())
    .bind(operator)
    .execute(&owner)
    .await
    .unwrap();
    // A vendor reply leaves the asker this notice, which they may have muted.
    sqlx::query(
        "INSERT INTO notifications (org_id, recipient_user_id, category, body)
         VALUES ($1, $2, 'platform.request.update', 'platform_request.updated.v1')",
    )
    .bind(org)
    .bind(asker)
    .execute(&owner)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO notification_policies (org_id, user_id, scope, category)
         VALUES ($1, $2, 'category', 'platform.request.update')",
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
        "SELECT count(*) FROM platform_request_assignments WHERE $1::uuid IS NOT NULL",
        "SELECT count(*) FROM notifications WHERE org_id=$1",
        "SELECT count(*) FROM notification_policies WHERE org_id=$1",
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
