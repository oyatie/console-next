// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn finding_failure_and_missing_branch_target_never_block_sole_holder_decision(pool: PgPool) {
    let mut w = world(&pool).await;
    enroll_integrity(&pool, w.org).await;
    sqlx::query("UPDATE org_change_requests SET target_kind='BRANCH', target_ref=$2 WHERE id=$1")
        .bind(w.id)
        .bind(Uuid::new_v4().to_string())
        .execute(&pool)
        .await
        .unwrap();
    let body = command(&pool, &mut w).await;
    scope_org(
        w.org,
        w.store.decide_step_command(w.actor, w.id, w.steps[0], body),
    )
    .await
    .expect("missing branch target must fall back to null branch_id");
    let branch_id: Option<Uuid> = sqlx::query_scalar(
        "SELECT branch_id FROM governance_findings WHERE org_id=$1 AND entity_id=$2",
    )
    .bind(w.org.as_uuid())
    .bind(w.steps[0].to_string())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(branch_id, None);

    sqlx::raw_sql(
        "CREATE FUNCTION fail_oc_finding() RETURNS trigger LANGUAGE plpgsql AS \
         $$ BEGIN RAISE EXCEPTION 'forced governance_findings failure'; END $$; \
         CREATE TRIGGER trg_fail_oc_finding BEFORE INSERT ON governance_findings \
         FOR EACH ROW EXECUTE FUNCTION fail_oc_finding();",
    )
    .execute(&pool)
    .await
    .unwrap();
    let body = command(&pool, &mut w).await;
    let done = scope_org(
        w.org,
        w.store.decide_step_command(w.actor, w.id, w.steps[1], body),
    )
    .await
    .expect("finding insert failure must not fail sole-holder decision");
    assert_eq!(
        done.approval_steps
            .iter()
            .filter(|s| s.decided_at.is_some())
            .count(),
        2
    );
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM governance_findings WHERE org_id=$1 AND entity_id=$2",
    )
    .bind(w.org.as_uuid())
    .bind(w.steps[1].to_string())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(count, 0);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn finding_read_failure_never_blocks_sole_holder_decision(pool: PgPool) {
    let mut w = world(&pool).await;
    enroll_integrity(&pool, w.org).await;
    sqlx::query("UPDATE org_change_requests SET target_kind='BRANCH', target_ref=$2 WHERE id=$1")
        .bind(w.id)
        .bind(Uuid::new_v4().to_string())
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("REVOKE SELECT ON branches FROM console_rt")
        .execute(&pool)
        .await
        .unwrap();

    let body = command(&pool, &mut w).await;
    let done = scope_org(
        w.org,
        w.store.decide_step_command(w.actor, w.id, w.steps[0], body),
    )
    .await
    .expect("finding branch-probe read failure must not fail sole-holder decision");
    assert_eq!(
        done.approval_steps
            .iter()
            .filter(|s| s.decided_at.is_some())
            .count(),
        1
    );
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM governance_findings WHERE org_id=$1 AND entity_id=$2",
    )
    .bind(w.org.as_uuid())
    .bind(w.steps[0].to_string())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(count, 0);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn unenrolled_or_opted_out_tenant_writes_no_sole_holder_finding(pool: PgPool) {
    let mut w = world(&pool).await;
    let body = command(&pool, &mut w).await;
    scope_org(
        w.org,
        w.store.decide_step_command(w.actor, w.id, w.steps[0], body),
    )
    .await
    .unwrap();
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM governance_findings WHERE org_id=$1 AND entity_id=$2",
    )
    .bind(w.org.as_uuid())
    .bind(w.steps[0].to_string())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(count, 0);

    enroll_integrity(&pool, w.org).await;
    sqlx::query(
        "INSERT INTO tenant_setting_overrides (org_id, key, value, set_by, reason_code) \
         VALUES ($1, 'module.integrity.enabled', 'false'::jsonb, $2, 'TEST')",
    )
    .bind(w.org.as_uuid())
    .bind(w.actor.as_uuid())
    .execute(&pool)
    .await
    .unwrap();
    let body = command(&pool, &mut w).await;
    scope_org(
        w.org,
        w.store.decide_step_command(w.actor, w.id, w.steps[1], body),
    )
    .await
    .unwrap();
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM governance_findings WHERE org_id=$1 AND entity_id=$2",
    )
    .bind(w.org.as_uuid())
    .bind(w.steps[1].to_string())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(count, 0);
}

/// A solo decision's finding waits for another person: the decider never sees it, the next approver does.
#[cfg(feature = "integrity")]
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_solo_decision_leaves_its_finding_for_the_next_approver(pool: PgPool) {
    let mut w = world(&pool).await;
    enroll_integrity(&pool, w.org).await;
    let body = command(&pool, &mut w).await;
    scope_org(
        w.org,
        w.store.decide_step_command(w.actor, w.id, w.steps[0], body),
    )
    .await
    .unwrap();
    let next = seed_active_user(&pool, *w.org.as_uuid(), "EXECUTIVE", "next-approver").await;
    crate::org_change_fixtures::grant_org_approve(&pool, next).await;
    let store = console_integrity::PgIntegrityStore::new(runtime_role_pool(&pool).await);
    let step = w.steps[0].to_string();
    let mut open = Vec::new();
    for caller in [w.actor, next] {
        let found = scope_org(
            w.org,
            store.list_findings(
                Some("OPEN"),
                &console_kernel_core::BranchAudience::all(),
                caller,
            ),
        )
        .await
        .unwrap();
        open.push(found.iter().filter(|f| f.entity_id == step).count());
    }
    assert_eq!(open, [0, 1], "the decider never reviews their own decision");
}
