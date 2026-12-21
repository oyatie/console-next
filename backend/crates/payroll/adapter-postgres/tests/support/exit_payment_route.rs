// SPDX-License-Identifier: LicenseRef-Proprietary
//! A final-pay run's approval route: a named approver over the legal entity the person left keeps the step.
use super::*;

/// Final pay is submitted after the last day. A named approver scoped to the
/// legal entity the person left keeps the step, so the run gets its route.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn final_pay_after_the_last_day_keeps_a_named_entity_approver(pool: PgPool) {
    let site = Uuid::new_v4();
    let f = leaver(&pool, "exit-named", Some(site)).await;
    let approver = seed_active_user(&pool, *f.org.as_uuid(), "MEMBER", "entity-approver").await;
    pay_access::grant_manage(&pool, f.org, approver, Some(f.entity)).await;
    // rls-arming: ok owner saves the policy before the runtime submit.
    let policy: Uuid = sqlx::query_scalar("INSERT INTO approval_policies (org_id, doc_class, version, created_by) VALUES ($1, 'payroll_run', 1, $2) RETURNING id")
        .bind(f.org.as_uuid()).bind(f.verifier.as_uuid()).fetch_one(&pool).await.unwrap();
    sqlx::query("INSERT INTO approval_policy_steps (org_id, policy_id, step_order, resolver_kind, user_id) VALUES ($1, $2, 1, 'NAMED_USER', $3)")
        .bind(f.org.as_uuid()).bind(policy).bind(approver.as_uuid()).execute(&pool).await.unwrap();
    let (run, created) = submit_final_pay(&f, 4900).await.unwrap();
    assert!(created);
    let placed: (Option<Uuid>, Option<Uuid>, Option<Uuid>) = sqlx::query_as(
        "SELECT l.legal_entity_id, l.workplace_id, s.assigned_user_id FROM payroll_draft_lines l \
         JOIN payroll_run_approval_steps s ON s.run_id = l.run_id WHERE l.run_id = $1",
    )
    .bind(run)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        placed,
        (Some(f.entity), Some(site), Some(*approver.as_uuid()))
    );
}
