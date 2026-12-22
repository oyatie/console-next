// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! The only holder of payroll approval approves a run they submitted on a recorded
//! sole-holder exception; without one, or with another holder who could decide, the
//! maker-checker rule stands.
#[path = "../../rest/tests/fixtures/pay_view.rs"]
mod pay_view;
#[path = "../../../../test-support/person_fixtures.rs"]
mod person_fixtures;

use console_kernel_core::{OrgId, UserId};
use console_payroll_adapter_postgres::approval_steps::{
    PayrollStepDecisionInput, SoleHolderOffer, decide_as_sole_holder_in_tx,
    decide_payroll_approval_step_in_tx, sole_holder_step_in_tx,
};
use console_payroll_adapter_postgres::lifecycle::LifecycleError;
use console_platform_test_support::{
    runtime_role_pool, seed_active_user, seed_org_and_super_admin,
};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

struct World {
    org: OrgId,
    maker: UserId,
    run: Uuid,
    step: Uuid,
}

async fn world(pool: &PgPool) -> World {
    let org = OrgId::from_uuid(Uuid::new_v4());
    let maker = seed_org_and_super_admin(pool, *org.as_uuid(), "sole-payroll").await;
    person_fixtures::bind_user_to_distinct_person(pool, maker).await;
    pay_view::grant_manage(pool, org, maker, None).await;
    let run: Uuid = sqlx::query_scalar(
        "INSERT INTO payroll_draft_runs (org_id,period_start,period_end,source_label,status,submitted_by,submitted_at) \
         VALUES ($1,'2026-11-01','2026-11-30',$2,'SUBMITTED',$3,now()) RETURNING id",
    )
    .bind(org.as_uuid()).bind(Uuid::new_v4().to_string()).bind(maker.as_uuid())
    .fetch_one(pool).await.unwrap();
    let step: Uuid = sqlx::query_scalar(
        "INSERT INTO payroll_run_approval_steps (org_id,run_id,round,step_order,step_kind,role_key,decision) \
         VALUES ($1,$2,1,1,'APPROVE','approver','PENDING') RETURNING id",
    )
    .bind(org.as_uuid()).bind(run)
    .fetch_one(pool).await.unwrap();
    World {
        org,
        maker,
        run,
        step,
    }
}

async fn tx<'a>(rt: &'a PgPool, org: OrgId) -> Transaction<'a, Postgres> {
    let mut tx = rt.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_org',$1,true)")
        .bind(org.to_string())
        .execute(tx.as_mut())
        .await
        .unwrap();
    tx
}

/// A recorded, consumed sole-holder exception, as the approval document records one.
async fn exception(pool: &PgPool, org: OrgId, run: Uuid, by: UserId) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO governed_exceptions (org_id,rule_code,risk,subject_type,subject_id,reason_code,fingerprint, \
           settings_snapshot,requested_by,step_up_assertion_id,status,fallback_kind,review_due_at,expires_at,consumed_at) \
         VALUES ($1,'PAYROLL_RUN_SOLE_HOLDER','HIGH','PAYROLL_RUN',$2,'SOLE_HOLDER',repeat('a',64),'{}'::jsonb,$3, \
           gen_random_uuid(),'RECORDED','SOLE_HOLDER',now()+interval '30 days',now()+interval '14 days',now()) RETURNING id",
    )
    .bind(org.as_uuid()).bind(run).bind(by.as_uuid())
    .fetch_one(pool).await.unwrap()
}

fn approve(w: &World, actor: UserId) -> PayrollStepDecisionInput<'static> {
    PayrollStepDecisionInput {
        run_id: w.run,
        actor: *actor.as_uuid(),
        decision: "APPROVE",
        reason_code: None,
        comment: None,
        expected_step_id: None,
        expected_version: None,
        verify: None,
        step_up_verified: true,
    }
}

async fn run_row(pool: &PgPool, run: Uuid) -> (String, Option<Uuid>, Option<Uuid>, Option<Uuid>) {
    sqlx::query_as(
        "SELECT r.status, r.decided_by, r.sole_holder_exception_id, s.sole_holder_exception_id \
         FROM payroll_draft_runs r JOIN payroll_run_approval_steps s ON s.run_id = r.id WHERE r.id = $1",
    )
    .bind(run).fetch_one(pool).await.unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_only_holder_approves_their_own_run_on_a_recorded_exception(pool: PgPool) {
    let w = world(&pool).await;
    let rt = runtime_role_pool(&pool).await;
    let mut t = tx(&rt, w.org).await;
    let offer = sole_holder_step_in_tx(&mut t, w.run, *w.maker.as_uuid())
        .await
        .unwrap();
    assert!(
        matches!(offer, Some(SoleHolderOffer::Step(step)) if step.step_id == w.step),
        "{offer:?}"
    );
    // The ordinary path still refuses the maker.
    let refused = decide_payroll_approval_step_in_tx(&mut t, approve(&w, w.maker)).await;
    assert!(
        matches!(refused, Err(LifecycleError::SodViolation)),
        "{refused:?}"
    );
    t.rollback().await.unwrap();

    let receipt = exception(&pool, w.org, w.run, w.maker).await;
    let mut t = tx(&rt, w.org).await;
    let done = decide_as_sole_holder_in_tx(&mut t, approve(&w, w.maker), receipt)
        .await
        .unwrap();
    t.commit().await.unwrap();
    assert_eq!(done.run_status, "APPROVED");
    assert_eq!(
        run_row(&pool, w.run).await,
        (
            "APPROVED".into(),
            Some(*w.maker.as_uuid()),
            Some(receipt),
            Some(receipt)
        )
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_receipt_for_another_run_or_decider_is_refused_and_writes_nothing(pool: PgPool) {
    let w = world(&pool).await;
    let other = world(&pool).await;
    let rt = runtime_role_pool(&pool).await;
    let elsewhere = exception(&pool, w.org, Uuid::new_v4(), w.maker).await;
    let mut t = tx(&rt, w.org).await;
    let refused = decide_as_sole_holder_in_tx(&mut t, approve(&w, w.maker), elsewhere).await;
    assert!(
        matches!(refused, Err(LifecycleError::SodViolation)),
        "{refused:?}"
    );
    t.rollback().await.unwrap();
    assert_eq!(
        run_row(&pool, w.run).await,
        ("SUBMITTED".into(), None, None, None)
    );
    // The database holds the rule too: a decider equal to the submitter needs the receipt.
    let raw = sqlx::query("UPDATE payroll_draft_runs SET status='APPROVED', decided_by=submitted_by, decided_at=now() WHERE id=$1")
        .bind(other.run).execute(&pool).await;
    assert!(
        raw.is_err(),
        "the maker-checker CHECK and trigger refuse a decision without a receipt"
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn another_holder_ends_the_offer_linked_or_not_and_an_unlinked_actor_has_none(pool: PgPool) {
    let w = world(&pool).await;
    let rt = runtime_role_pool(&pool).await;
    // An account not linked to anyone could decide once linked: the maker is not offered the
    // exception, and is told whom to ask instead.
    let unlinked = seed_active_user(&pool, *w.org.as_uuid(), "ADMIN", "unlinked").await;
    pay_view::grant_manage(&pool, w.org, unlinked, None).await;
    let mut t = tx(&rt, w.org).await;
    assert_eq!(
        sole_holder_step_in_tx(&mut t, w.run, *w.maker.as_uuid())
            .await
            .unwrap(),
        Some(SoleHolderOffer::AskToLink(vec![*unlinked.as_uuid()]))
    );
    assert!(
        sole_holder_step_in_tx(&mut t, w.run, *unlinked.as_uuid())
            .await
            .unwrap()
            .is_none()
    );
    t.rollback().await.unwrap();
    // A linked, independent holder could decide: nobody is offered the exception.
    let checker = seed_active_user(&pool, *w.org.as_uuid(), "ADMIN", "checker").await;
    person_fixtures::bind_user_to_distinct_person(&pool, checker).await;
    pay_view::grant_manage(&pool, w.org, checker, None).await;
    let mut t = tx(&rt, w.org).await;
    assert!(
        sole_holder_step_in_tx(&mut t, w.run, *w.maker.as_uuid())
            .await
            .unwrap()
            .is_none()
    );
    // And the checker needs none.
    assert!(
        sole_holder_step_in_tx(&mut t, w.run, *checker.as_uuid())
            .await
            .unwrap()
            .is_none()
    );
}

/// The runtime role writes only the step columns it is granted: an ordinary decision names
/// none of the exception columns, and one on a receipt names the receipt's.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_ordinary_decision_by_another_holder_is_written_by_the_runtime_role(pool: PgPool) {
    let w = world(&pool).await;
    let rt = runtime_role_pool(&pool).await;
    let checker = seed_active_user(&pool, *w.org.as_uuid(), "ADMIN", "checker").await;
    person_fixtures::bind_user_to_distinct_person(&pool, checker).await;
    pay_view::grant_manage(&pool, w.org, checker, None).await;
    let mut t = tx(&rt, w.org).await;
    let done = decide_payroll_approval_step_in_tx(&mut t, approve(&w, checker))
        .await
        .unwrap();
    t.commit().await.unwrap();
    assert_eq!(
        (done.run_status.as_str(), run_row(&pool, w.run).await),
        (
            "APPROVED",
            ("APPROVED".into(), Some(*checker.as_uuid()), None, None)
        )
    );
}

/// The database takes a receipt only when it is this run's spent payroll exception,
/// requested by the decider: not another rule's, another run's, or someone else's.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_database_refuses_a_receipt_that_is_not_the_runs_own(pool: PgPool) {
    let w = world(&pool).await;
    let foreign: Uuid = sqlx::query_scalar(
        "INSERT INTO governed_exceptions (org_id,rule_code,risk,subject_type,subject_id,reason_code,fingerprint, \
           settings_snapshot,requested_by,step_up_assertion_id,status,fallback_kind,review_due_at,expires_at,consumed_at) \
         VALUES ($1,'ORG_CHANGE_SOLE_HOLDER','HIGH','ORG_CHANGE',$2,'SOLE_HOLDER',repeat('b',64),'{}'::jsonb,$3, \
           gen_random_uuid(),'RECORDED','SOLE_HOLDER',now()+interval '30 days',now()+interval '14 days',now()) RETURNING id",
    )
    .bind(w.org.as_uuid()).bind(Uuid::new_v4()).bind(w.maker.as_uuid())
    .fetch_one(&pool).await.unwrap();
    let other_run = exception(&pool, w.org, Uuid::new_v4(), w.maker).await;
    let own = exception(&pool, w.org, w.run, w.maker).await;
    let decide = |receipt: Uuid| {
        sqlx::query("UPDATE payroll_run_approval_steps SET decision='APPROVED', decided_by=$2, decided_at=now(), \
                     sole_holder_exception_id=$3 WHERE id=$1")
            .bind(w.step).bind(w.maker.as_uuid()).bind(receipt)
    };
    for wrong in [foreign, other_run] {
        let refused = decide(wrong).execute(&pool).await;
        assert!(refused.is_err(), "receipt {wrong} was taken");
    }
    decide(own).execute(&pool).await.unwrap();
}

/// Another account of the person a step of the round was decided for could not decide the one
/// left, so it does not end the only holder's offer.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_delegators_other_account_does_not_end_the_offer(pool: PgPool) {
    let w = world(&pool).await;
    let org = *w.org.as_uuid();
    let delegate = seed_active_user(&pool, org, "MEMBER", "delegate").await;
    person_fixtures::bind_user_to_distinct_person(&pool, delegate).await;
    let delegator = seed_active_user(&pool, org, "MEMBER", "delegator").await;
    let (_, person) = person_fixtures::bind_user_to_distinct_person(&pool, delegator).await;
    let twin = seed_active_user(&pool, org, "MEMBER", "delegator-twin").await;
    person_fixtures::bind_user_to_person(&pool, twin, person).await;
    pay_view::grant_manage(&pool, w.org, twin, None).await;
    sqlx::query(
        "INSERT INTO payroll_run_approval_steps \
         (org_id,run_id,round,step_order,step_kind,role_key,decision,decided_by,acted_as_delegate_for,decided_at) \
         VALUES ($1,$2,1,(SELECT step_order + 1 FROM payroll_run_approval_steps WHERE id = $5),'APPROVE','approver','APPROVED',$3,$4,now())",
    )
    .bind(org)
    .bind(w.run)
    .bind(delegate.as_uuid())
    .bind(delegator.as_uuid())
    .bind(w.step)
    .execute(&pool)
    .await
    .unwrap();
    let rt = runtime_role_pool(&pool).await;
    let mut t = tx(&rt, w.org).await;
    let offer = sole_holder_step_in_tx(&mut t, w.run, *w.maker.as_uuid())
        .await
        .unwrap();
    assert!(
        matches!(offer, Some(SoleHolderOffer::Step(step)) if step.step_id == w.step),
        "{offer:?}"
    );
}
