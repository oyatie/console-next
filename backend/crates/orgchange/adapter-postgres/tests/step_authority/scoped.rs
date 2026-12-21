// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
use console_kernel_core::UserId;
use console_orgchange_adapter_postgres::PgOrgChangeError;
use console_platform_authz::cedar_pbac::actions::approval_document_list;
use serde_json::json;
use uuid::Uuid;

async fn first_step(w: &World, id: Uuid) -> Uuid {
    sqlx::query_scalar(
        "SELECT id FROM org_change_approval_steps WHERE request_id=$1 AND step_order=1",
    )
    .bind(id)
    .fetch_one(&w.pool)
    .await
    .unwrap()
}

/// A refusal as its caller sees it.
fn refusal(result: Result<impl std::fmt::Debug, PgOrgChangeError>) -> String {
    format!("{:?}", result.expect_err("refused"))
}

/// The refusal a decision on a request that does not exist gets: out of scope must match it.
async fn unknown(w: &World, actor: UserId) -> String {
    let id = Uuid::new_v4();
    let random = scope_org(
        w.org,
        w.store.decide_step(actor, id, Uuid::new_v4(), true, None),
    )
    .await;
    let answer = refusal(random);
    assert!(answer.contains("NotFound"), "{answer}");
    let revealed = scope_org(w.org, w.store.reveal_decision(actor, id)).await;
    assert_eq!(refusal(revealed), answer);
    answer
}

async fn pending(w: &World, actor: UserId, scope: StepDecisionScope) -> Vec<Uuid> {
    let mut tx = w.store.pool().begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_org',$1,true)")
        .bind(w.org.to_string())
        .execute(tx.as_mut())
        .await
        .unwrap();
    step_decision_facts_in_tx(&mut tx, w.org, actor, scope)
        .await
        .unwrap()
        .into_iter()
        .filter(|row| {
            approval_document_list::decide(
                &actor.to_string(),
                &w.org.to_string(),
                &w.org.to_string(),
                row.approval_list_facts(),
                "pending",
            )
            .unwrap()
        })
        .map(|row| row.id)
        .collect()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn local_review_checks_target_and_every_proposal_node_before_listing_or_deciding(
    pool: PgPool,
) {
    let w = world(&pool, "local-review", RELEASED).await;
    let (maker, _) = person(&w, "maker", DRAFTS).await;
    person(&w, "tenant-reviewer", APPROVES).await;
    let (dept, _) = person(&w, "department", APPROVES).await;
    let (site, _) = person(&w, "workplace", APPROVES).await;
    let inside = unit(&w, None, None).await;
    let outside = unit(&w, None, None).await;
    org_change_scope::narrow(&pool, w.admin, dept, inside, false).await;
    org_change_scope::narrow(&pool, w.admin, site, inside, true).await;
    let own = draft(&w, maker, Some(inside)).await;
    let foreign = draft(&w, maker, Some(outside)).await;
    let mixed = draft(&w, maker, Some(inside)).await;
    for (id, op) in [
        (
            own,
            json!({"op":"CREATE_ORG_UNIT","kind":"DEPARTMENT","parentId":inside,"name":"Projects"}),
        ),
        (
            foreign,
            json!({"op":"RENAME_ORG_UNIT","orgUnitId":inside,"name":"Operations"}),
        ),
        (
            mixed,
            json!({"op":"MOVE_ORG_UNIT","orgUnitId":inside,"parentId":outside}),
        ),
    ] {
        // Seed the stored proposal after routing. This adapter fixture has no org-unit writer.
        scope_org(w.org, w.store.submit(maker, id)).await.unwrap();
        sqlx::query("UPDATE org_change_requests SET proposal=$2 WHERE id=$1")
            .bind(id)
            .bind(json!([op]))
            .execute(&pool)
            .await
            .unwrap();
    }
    for actor in [dept, site] {
        for scope in [
            StepDecisionScope::Submitted,
            StepDecisionScope::OpenQueue,
            StepDecisionScope::Requests(vec![foreign, own, mixed]),
        ] {
            assert_eq!(pending(&w, actor, scope).await, vec![own]);
        }
        for id in [foreign, mixed] {
            let denied = facts(&w, actor, id).await;
            assert!(!denied.read && !denied.decision.holds_permission);
            let before = snapshot(&pool, id).await;
            let refused = scope_org(
                w.org,
                w.store
                    .decide_step(actor, id, first_step(&w, id).await, true, None),
            )
            .await;
            assert_eq!(code(refused), Some("org_change.refuse.missing_grant"));
            let hidden = scope_org(w.org, w.store.reveal_decision(actor, id)).await;
            assert_eq!(refusal(hidden), unknown(&w, actor).await);
            assert_eq!(snapshot(&pool, id).await, before);
        }
    }
    let step = first_step(&w, own).await;
    for actor in [dept, site] {
        scope_org(w.org, w.store.reveal_decision(actor, own))
            .await
            .unwrap();
    }
    scope_org(w.org, w.store.decide_step(site, own, step, true, None))
        .await
        .unwrap();
    assert!(
        pending(&w, site, StepDecisionScope::OpenQueue)
            .await
            .is_empty()
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_local_head_and_their_delegate_lose_the_step_when_the_grant_is_revoked(pool: PgPool) {
    let w = world(&pool, "local-head", RELEASED).await;
    let (maker, _) = person(&w, "maker", DRAFTS).await;
    let (other, _) = person(&w, "other", APPROVES).await;
    let (head, employee) = person(&w, "head", APPROVES).await;
    let (cover, _) = person(&w, "cover", &[]).await;
    let inside = unit(&w, Some(employee), None).await;
    let elsewhere = unit(&w, None, None).await;
    org_change_scope::narrow(&pool, w.admin, head, inside, false).await;
    delegate(&w, head, cover).await;
    policy(&w, &[("ORG_UNIT_HEAD", None, None)]).await;
    let id = draft(&w, maker, Some(inside)).await;
    let submitted = scope_org(w.org, w.store.submit(maker, id)).await.unwrap();
    let step = &submitted.approval_steps[0];
    assert_eq!(step.assigned_user_id, Some(*head.as_uuid()));
    assert!(facts_of(&w, head, id).await);
    assert!(!facts_of(&w, other, id).await);
    assert!(facts(&w, cover, id).await.delegated);
    let foreign = draft(&w, maker, Some(elsewhere)).await;
    policy(&w, &[]).await;
    scope_org(w.org, w.store.submit(maker, foreign))
        .await
        .unwrap();
    assert_eq!(
        pending(&w, cover, StepDecisionScope::Submitted).await,
        vec![id]
    );
    sqlx::query("UPDATE access_grants SET status='REVOKED',revoked_at=now(),revoked_by=$2 WHERE account_id=$1 AND status='ACTIVE'")
        .bind(head.as_uuid()).bind(w.admin.as_uuid()).execute(&pool).await.unwrap();
    for actor in [head, cover] {
        assert!(
            pending(&w, actor, StepDecisionScope::Submitted)
                .await
                .is_empty()
        );
        let refused = scope_org(w.org, w.store.decide_step(actor, id, step.id, true, None)).await;
        assert_eq!(code(refused), Some("org_change.refuse.missing_grant"));
        let hidden = scope_org(w.org, w.store.reveal_decision(actor, id)).await;
        assert_eq!(refusal(hidden), unknown(&w, actor).await);
    }
    assert!(facts_of(&w, other, id).await);
}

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
    policy(&w, &[("GRANT_HOLDER", Some("org::approve"), None)]).await;
    let placed = unit(&w, None, None).await;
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
    assert_eq!(boxed(&w, approver, "pending").await, vec![ids[2]]);
    assert_eq!(
        pending(&w, approver, StepDecisionScope::OpenQueue).await,
        vec![ids[2]]
    );
}
