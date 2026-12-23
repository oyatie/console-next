// SPDX-License-Identifier: LicenseRef-Proprietary
//! A tenant-wide reviewer holds every request, including those whose units no longer reach the
//! tenant, and one unreadable stored request never fails the rest.
use super::scoped::pending;
use super::*;
use console_kernel_core::UserId;
use console_platform_authz::cedar_pbac::actions::approval_document_list;
use serde_json::json;
use uuid::Uuid;

/// Each approval document in `actor`'s `box_name` among the submitted requests.
async fn boxed(w: &World, actor: UserId, box_name: &str) -> Vec<Uuid> {
    let mut tx = w.store.pool().begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_org',$1,true)")
        .bind(w.org.to_string())
        .execute(tx.as_mut())
        .await
        .unwrap();
    let rows = step_decision_facts_in_tx(&mut tx, w.org, actor, StepDecisionScope::Submitted)
        .await
        .unwrap();
    rows.into_iter()
        .filter(|row| {
            approval_document_list::decide(
                &actor.to_string(),
                &w.org.to_string(),
                &w.org.to_string(),
                row.approval_list_facts(),
                box_name,
            )
            .unwrap()
        })
        .map(|row| row.id)
        .collect()
}

async fn decide_all(w: &World, actor: UserId, id: Uuid) {
    loop {
        let pending: Option<Uuid> = sqlx::query_scalar(
            "SELECT s.id FROM org_change_approval_steps s JOIN org_change_requests r ON r.id=s.request_id \
             WHERE s.request_id=$1 AND s.decision='PENDING' AND r.status='IN_APPROVAL' \
             ORDER BY s.round DESC, s.step_order LIMIT 1",
        )
        .bind(id)
        .fetch_optional(&w.pool)
        .await
        .unwrap();
        let Some(step) = pending else { break };
        scope_org(w.org, w.store.decide_step(actor, id, step, true, None))
            .await
            .unwrap();
    }
}

/// A newer revision that dissolves `unit`: its path no longer reaches the tenant.
async fn dissolve(w: &World, unit: Uuid) {
    sqlx::query("INSERT INTO org_unit_revisions (org_id,org_unit_id,version,command_id,actor_id,payload_digest,attributes,receipt) \
                 SELECT org_id,org_unit_id,version+1,gen_random_uuid(),$2,$3,attributes || '{\"status\":\"dissolved\"}','{}' \
                 FROM org_unit_revisions WHERE org_unit_id=$1 ORDER BY version DESC LIMIT 1")
        .bind(unit)
        .bind(w.admin.as_uuid())
        .bind(vec![1_u8; 32])
        .execute(&w.pool)
        .await
        .unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_tenant_wide_reviewer_keeps_requests_on_dissolved_units_and_workplace_sites(
    pool: PgPool,
) {
    let w = world(&pool, "tenant-keeps", RELEASED).await;
    let (maker, _) = person(&w, "maker", DRAFTS).await;
    let (approver, _) = person(&w, "approver", APPROVES).await;
    let (local, _) = person(&w, "workplace", APPROVES).await;
    let placed = unit(&w, None, None).await;
    let (site_unit, workplace) =
        org_change_scope::department(&pool, *w.org.as_uuid(), w.admin).await;
    org_change_scope::narrow(&pool, w.admin, local, site_unit, true).await;
    // One step for every holder of the approval grant, so one reviewer completes a request.
    policy(&w, &[("GRANT_HOLDER", Some("org::approve"), None)]).await;
    let done = draft(&w, maker, Some(placed)).await;
    let open = draft(&w, maker, Some(placed)).await;
    for id in [done, open] {
        scope_org(w.org, w.store.submit(maker, id)).await.unwrap();
    }
    decide_all(&w, approver, done).await;
    dissolve(&w, placed).await;
    for actor in [maker, approver] {
        assert_eq!(boxed(&w, actor, "completed").await, vec![done], "{actor}");
    }
    let held = facts(&w, approver, open).await;
    assert!(held.read && held.decision.holds_permission);
    assert_eq!(boxed(&w, approver, "pending").await, vec![open]);
    decide_all(&w, approver, open).await;

    // A SITE target may name the workplace itself.
    let site = draft(&w, maker, Some(site_unit)).await;
    sqlx::query("UPDATE org_change_requests SET target_kind='SITE',target_ref=$2 WHERE id=$1")
        .bind(site)
        .bind(workplace.to_string())
        .execute(&pool)
        .await
        .unwrap();
    scope_org(w.org, w.store.submit(maker, site)).await.unwrap();
    for actor in [approver, local] {
        let held = facts(&w, actor, site).await;
        assert!(held.read && held.decision.holds_permission, "{actor}");
    }
    decide_all(&w, local, site).await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_unreadable_stored_request_is_skipped_and_the_others_still_list(pool: PgPool) {
    let w = world(&pool, "unreadable", RELEASED).await;
    let (maker, _) = person(&w, "maker", DRAFTS).await;
    let (approver, _) = person(&w, "approver", APPROVES).await;
    let (local, _) = person(&w, "local", APPROVES).await;
    policy(&w, &[("GRANT_HOLDER", Some("org::approve"), None)]).await;
    let placed = unit(&w, None, None).await;
    org_change_scope::narrow(&pool, w.admin, local, placed, false).await;
    let mut ids = Vec::new();
    for _ in 0..3 {
        let id = draft(&w, maker, Some(placed)).await;
        scope_org(w.org, w.store.submit(maker, id)).await.unwrap();
        ids.push(id);
    }
    for (id, proposal) in [
        (ids[0], json!([{"op":"NOT_AN_OP"}])),
        (
            ids[1],
            json!([{"op":"REASSIGN_ORG_UNIT","fromOrgUnit":"team-a","toOrgUnit":"team-b","scope":{"company":"A"}}]),
        ),
    ] {
        sqlx::query("UPDATE org_change_requests SET proposal=$2 WHERE id=$1")
            .bind(id)
            .bind(proposal)
            .execute(&pool)
            .await
            .unwrap();
    }
    let sorted = |mut v: Vec<Uuid>| {
        v.sort_unstable();
        v
    };
    // A proposal that cannot be read is left out for everyone. One that names its units by
    // label reaches no node: a tenant-wide reviewer keeps and decides it, a scoped one does not.
    let kept = sorted(vec![ids[1], ids[2]]);
    assert_eq!(sorted(boxed(&w, approver, "pending").await), kept);
    let queue = pending(&w, approver, StepDecisionScope::OpenQueue).await;
    assert_eq!(sorted(queue), kept);
    assert_eq!(boxed(&w, local, "pending").await, vec![ids[2]]);
    decide_all(&w, approver, ids[1]).await;
}

/// Void a workplace, as a mistaken setup record is voided.
async fn void(w: &World, workplace: Uuid) {
    sqlx::query("UPDATE workplaces SET voided_at=now(), void_reason_code='DUPLICATE' WHERE org_id=$1 AND id=$2")
        .bind(w.org.as_uuid())
        .bind(workplace)
        .execute(&w.pool)
        .await
        .unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_local_drafter_and_approver_keep_a_dissolution_once_it_applies(pool: PgPool) {
    let w = world(&pool, "local-dissolve", RELEASED).await;
    let (maker, _) = person(&w, "maker", DRAFTS).await;
    let (head, _) = person(&w, "head", APPROVES).await;
    let (outsider, _) = person(&w, "outsider", APPROVES).await;
    let department = unit(&w, None, None).await;
    let elsewhere = unit(&w, None, None).await;
    for (actor, at) in [
        (maker, department),
        (head, department),
        (outsider, elsewhere),
    ] {
        org_change_scope::narrow(&pool, w.admin, actor, at, false).await;
    }
    policy(&w, &[("GRANT_HOLDER", Some("org::approve"), None)]).await;
    let id = draft(&w, maker, Some(department)).await;
    scope_org(w.org, w.store.submit(maker, id)).await.unwrap();
    decide_all(&w, head, id).await;
    dissolve(&w, department).await;
    // The people who made the change keep its record; a reviewer of another unit never had it.
    for actor in [maker, head] {
        assert_eq!(boxed(&w, actor, "completed").await, vec![id], "{actor}");
    }
    assert!(boxed(&w, outsider, "completed").await.is_empty());
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_tenant_wide_reviewer_keeps_requests_under_a_voided_workplace(pool: PgPool) {
    let w = world(&pool, "voided", RELEASED).await;
    let (maker, _) = person(&w, "maker", DRAFTS).await;
    let (approver, _) = person(&w, "approver", APPROVES).await;
    policy(&w, &[("GRANT_HOLDER", Some("org::approve"), None)]).await;
    let (placed, workplace) = org_change_scope::department(&pool, *w.org.as_uuid(), w.admin).await;
    let on_unit = draft(&w, maker, Some(placed)).await;
    let on_site = draft(&w, maker, Some(placed)).await;
    sqlx::query("UPDATE org_change_requests SET target_kind='SITE',target_ref=$2 WHERE id=$1")
        .bind(on_site)
        .bind(workplace.to_string())
        .execute(&pool)
        .await
        .unwrap();
    for id in [on_unit, on_site] {
        scope_org(w.org, w.store.submit(maker, id)).await.unwrap();
    }
    void(&w, workplace).await;
    for id in [on_unit, on_site] {
        let held = facts(&w, approver, id).await;
        assert!(held.read && held.decision.holds_permission, "{id}");
        decide_all(&w, approver, id).await;
    }
}
