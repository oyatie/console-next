// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]
//! Submitting a payroll run plans its approval route. A step whose named
//! deciders can never decide it (the submitter, or someone without payroll
//! authority over the run) is refused at submit, naming the step, and the run
//! stays calculated with no route; a decider who can decide is kept.

#[path = "support/toggled_harness.rs"]
mod harness;
#[path = "fixtures/pay_view.rs"]
mod pay_view;
#[path = "../../../../test-support/person_fixtures.rs"]
mod person_fixtures;

use console_kernel_core::UserId;
use harness::{Harness, call};
use http::StatusCode;
use sqlx::PgPool;
use uuid::Uuid;

/// A calculated run whose only line is ready for review.
// rls-arming: ok owner seeds the calculation before requests use console_rt.
async fn calculated_run(h: &Harness, submitter: UserId) -> Uuid {
    let (run, _) = h.run_with_line("CALCULATED", submitter).await;
    sqlx::query(
        "INSERT INTO payroll_line_calculations (org_id, run_id, line_id, version, gross_won, \
         deductions, total_deductions_won, net_won, tax_table_version) \
         SELECT org_id, run_id, id, 1, 2300000, '[]', 300000, 2000000, 'NTS-2026' \
         FROM payroll_draft_lines WHERE run_id = $1",
    )
    .bind(run)
    .execute(&h.pool)
    .await
    .unwrap();
    run
}

/// Activates policy `version`, whose one step names `user`.
// rls-arming: ok owner saves the policy before requests use console_rt.
async fn named_step_policy(h: &Harness, version: i32, user: UserId) {
    let policy: Uuid = sqlx::query_scalar(
        "INSERT INTO approval_policies (org_id, doc_class, version, created_by) \
         VALUES ($1, 'payroll_run', $2, $3) RETURNING id",
    )
    .bind(h.org.as_uuid())
    .bind(version)
    .bind(user.as_uuid())
    .fetch_one(&h.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO approval_policy_steps (org_id, policy_id, step_order, resolver_kind, user_id) \
         VALUES ($1, $2, 1, 'NAMED_USER', $3)",
    )
    .bind(h.org.as_uuid())
    .bind(policy)
    .bind(user.as_uuid())
    .execute(&h.pool)
    .await
    .unwrap();
}

async fn run_state(h: &Harness, run: Uuid) -> (String, i64) {
    sqlx::query_as(
        "SELECT r.status, (SELECT count(*) FROM payroll_run_approval_steps s WHERE s.run_id = r.id) \
         FROM payroll_draft_runs r WHERE r.id = $1",
    )
    .bind(run)
    .fetch_one(&h.pool)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn submit_refuses_a_step_nobody_can_decide_and_keeps_one_that_can(pool: PgPool) {
    let h = Harness::new(pool, "route-submit").await;
    let submitter = h.user("submitter").await;
    pay_view::grant_pay_levels(&h.pool, h.org, submitter, &["view", "edit"]).await;
    let outsider = h.user("outsider").await;
    let approver = h.user("approver").await;
    pay_view::grant_pay_levels(&h.pool, h.org, approver, &["view", "edit"]).await;
    let app = h.app(&[]).await;
    let token = h.token(submitter).await;

    for (version, named) in [(1, submitter), (2, outsider)] {
        named_step_policy(&h, version, named).await;
        let run = calculated_run(&h, submitter).await;
        let (status, body) = call(
            &app,
            &token,
            "POST",
            &format!("/api/v1/payroll/runs/{run}/submit"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "policy {version}: {body}");
        assert_eq!(body["error"]["code"], "approval_head_unresolved", "{body}");
        assert!(
            body["error"]["message"]
                .as_str()
                .unwrap()
                .contains("step 1"),
            "{body}"
        );
        assert_eq!(run_state(&h, run).await, ("CALCULATED".to_owned(), 0));
    }

    named_step_policy(&h, 3, approver).await;
    let run = calculated_run(&h, submitter).await;
    let (status, body) = call(
        &app,
        &token,
        "POST",
        &format!("/api/v1/payroll/runs/{run}/submit"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let assigned: Option<Uuid> = sqlx::query_scalar(
        "SELECT assigned_user_id FROM payroll_run_approval_steps WHERE run_id = $1",
    )
    .bind(run)
    .fetch_one(&h.pool)
    .await
    .unwrap();
    assert_eq!(assigned, Some(*approver.as_uuid()));
}

/// Activates policy `version`, whose one step is open to holders of `grant`.
// rls-arming: ok owner saves the policy before requests use console_rt.
async fn grant_step_policy(h: &Harness, version: i32, grant: &str, by: UserId) {
    let policy: Uuid = sqlx::query_scalar(
        "INSERT INTO approval_policies (org_id, doc_class, version, created_by) \
         VALUES ($1, 'payroll_run', $2, $3) RETURNING id",
    )
    .bind(h.org.as_uuid())
    .bind(version)
    .bind(by.as_uuid())
    .fetch_one(&h.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO approval_policy_steps (org_id, policy_id, step_order, resolver_kind, role_key) \
         VALUES ($1, $2, 1, 'GRANT_HOLDER', $3)",
    )
    .bind(h.org.as_uuid())
    .bind(policy)
    .bind(grant)
    .execute(&h.pool)
    .await
    .unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_step_open_to_a_grant_is_decided_only_by_its_holders(pool: PgPool) {
    let h = Harness::new(pool, "route-grant").await;
    let submitter = h.user("submitter").await;
    pay_view::grant_pay_levels(&h.pool, h.org, submitter, &["view", "edit"]).await;
    let clerk = h.user("clerk").await;
    pay_view::grant_pay_levels(&h.pool, h.org, clerk, &["view", "edit"]).await;
    // A tenant-wide holder decides a run whose pay group sits under a legal entity.
    let approver = h.user("approver").await;
    pay_view::grant_pay_levels(&h.pool, h.org, approver, &["view", "edit", "approve"]).await;
    for user in [submitter, clerk, approver] {
        // Payroll decisions are made by people bound to a person record.
        person_fixtures::bind_user_to_distinct_person(&h.pool, user).await;
    }
    let app = h.app(&[]).await;

    grant_step_policy(&h, 1, "pay::approve", submitter).await;
    let run = calculated_run(&h, submitter).await;
    let submit = format!("/api/v1/payroll/runs/{run}/submit");
    let (status, body) = call(&app, &h.token(submitter).await, "POST", &submit, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let decide = format!("/api/v1/payroll/runs/{run}/decision");
    let version = &body["decision_version"];
    let approve = Some(serde_json::json!({ "decision": "APPROVE", "expected_version": version }));
    let (status, body) = call(
        &app,
        &h.token(clerk).await,
        "POST",
        &decide,
        approve.clone(),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(run_state(&h, run).await, ("SUBMITTED".to_owned(), 1));
    let (status, body) = call(&app, &h.token(approver).await, "POST", &decide, approve).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(run_state(&h, run).await.0, "APPROVED");
}

/// A run paid after someone left still names that person's line. A named
/// approver scoped to the legal entity they left from keeps the step.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_named_entity_approver_decides_a_run_with_a_leaver(pool: PgPool) {
    let h = Harness::new(pool, "route-leaver").await;
    let submitter = h.user("submitter").await;
    pay_view::grant_pay_levels(&h.pool, h.org, submitter, &["view", "edit"]).await;
    let approver = h.user("approver").await;
    let run = calculated_run(&h, submitter).await;
    let (entity, employee): (Uuid, Uuid) = sqlx::query_as(
        "SELECT g.legal_entity_id, l.employee_id FROM payroll_draft_runs r \
         JOIN pay_groups g ON g.id = r.pay_group_id JOIN payroll_draft_lines l ON l.run_id = r.id \
         WHERE r.id = $1",
    )
    .bind(run)
    .fetch_one(&h.pool)
    .await
    .unwrap();
    pay_view::grant_manage(&h.pool, h.org, approver, Some(entity)).await;
    let site = Uuid::new_v4();
    // rls-arming: ok owner places the leaver before requests use console_rt.
    sqlx::query(
        "INSERT INTO workplaces (org_id, id, legal_entity_id, needs_confirmation, created_change_mode) \
         VALUES ($1, $2, $3, true, 'MIGRATION')",
    )
    .bind(h.org.as_uuid())
    .bind(site)
    .bind(entity)
    .execute(&h.pool)
    .await
    .unwrap();
    // The last day was 2026-11-15: the exit closed the assignment the day after.
    sqlx::query(
        "INSERT INTO employment_assignments (org_id, employee_id, legal_entity_id, workplace_id, \
         valid_from, valid_to, cause, actor_id, command_id) \
         VALUES ($1, $2, $3, $4, '2020-01-02', '2026-11-16', 'HIRE', $5, gen_random_uuid())",
    )
    .bind(h.org.as_uuid())
    .bind(employee)
    .bind(entity)
    .bind(site)
    .bind(submitter.as_uuid())
    .execute(&h.pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE payroll_draft_lines SET legal_entity_id = $2, workplace_id = $3 WHERE run_id = $1",
    )
    .bind(run)
    .bind(entity)
    .bind(site)
    .execute(&h.pool)
    .await
    .unwrap();
    named_step_policy(&h, 1, approver).await;
    let app = h.app(&[]).await;
    let submit = format!("/api/v1/payroll/runs/{run}/submit");
    let (status, body) = call(&app, &h.token(submitter).await, "POST", &submit, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let assigned: Option<Uuid> = sqlx::query_scalar(
        "SELECT assigned_user_id FROM payroll_run_approval_steps WHERE run_id = $1",
    )
    .bind(run)
    .fetch_one(&h.pool)
    .await
    .unwrap();
    assert_eq!(assigned, Some(*approver.as_uuid()));
    // The view still reads under the caller's row-level security.
    let options: Vec<String> = sqlx::query_scalar(
        "SELECT unnest(reloptions) FROM pg_class WHERE relname = 'payroll_line_placements'",
    )
    .fetch_all(&h.pool)
    .await
    .unwrap();
    assert!(
        options.contains(&"security_invoker=true".to_owned()),
        "{options:?}"
    );
}

/// The run decision route admits only tenant-wide pay authority, which reaches every line: an
/// approver scoped to the run's legal entity cannot approve a run here at all (scoped approvers
/// decide through the approvals inbox, whose write re-checks every line).
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_scoped_approver_cannot_approve_a_run_with_a_line_out_of_reach(pool: PgPool) {
    let h = Harness::new(pool, "route-reach").await;
    let submitter = h.user("submitter").await;
    pay_view::grant_pay_levels(&h.pool, h.org, submitter, &["view", "edit"]).await;
    let approver = h.user("approver").await;
    for user in [submitter, approver] {
        person_fixtures::bind_user_to_distinct_person(&h.pool, user).await;
    }
    let run = calculated_run(&h, submitter).await;
    let entity: Uuid = sqlx::query_scalar(
        "SELECT g.legal_entity_id FROM payroll_draft_runs r JOIN pay_groups g ON g.id = r.pay_group_id WHERE r.id = $1",
    )
    .bind(run)
    .fetch_one(&h.pool)
    .await
    .unwrap();
    pay_view::grant_pay_levels_in(
        &h.pool,
        h.org,
        approver,
        entity,
        &["view", "edit", "approve"],
    )
    .await;
    let app = h.app(&[]).await;
    let submit = format!("/api/v1/payroll/runs/{run}/submit");
    let (status, body) = call(&app, &h.token(submitter).await, "POST", &submit, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // The run's only line has no workplace placement: nothing scoped reaches it.
    let decide = format!("/api/v1/payroll/runs/{run}/decision");
    let version = &body["decision_version"];
    let approve = Some(serde_json::json!({ "decision": "APPROVE", "expected_version": version }));
    let (status, body) = call(&app, &h.token(approver).await, "POST", &decide, approve).await;
    assert_ne!(status, StatusCode::OK, "{body}");
    assert_eq!(run_state(&h, run).await.0, "SUBMITTED");
}
