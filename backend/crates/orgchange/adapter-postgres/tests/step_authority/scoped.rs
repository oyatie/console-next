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

pub(super) async fn pending(w: &World, actor: UserId, scope: StepDecisionScope) -> Vec<Uuid> {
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
