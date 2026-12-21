// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Payroll authority scoped to one legal entity works in the approval inbox:
//! its holder sees and decides runs inside the scope and never sees runs
//! outside it, and a delegation from a scoped holder reaches only as far as
//! that holder's own scope.
#[path = "support/approvals.rs"]
mod fixtures;
#[path = "../../test-support/org_change_fixtures.rs"]
mod grants;
#[path = "support/http.rs"]
mod http;
#[path = "../../crates/payroll/rest/tests/fixtures/pay_view.rs"]
mod pay_view;
#[path = "../../test-support/person_fixtures.rs"]
mod people;

use ::http::StatusCode;
use console_kernel_core::OrgId;
use sqlx::PgPool;
use uuid::Uuid;

/// Two submitted runs in different legal entities, each with an open approval step.
async fn runs_in_two_entities(pool: &PgPool, org: Uuid, maker: Uuid) -> (Uuid, Uuid) {
    let inside = fixtures::payroll_run(pool, org, maker, "SUBMITTED", "Inside").await;
    let outside = fixtures::payroll_run(pool, org, maker, "SUBMITTED", "Outside").await;
    for run in [inside, outside] {
        fixtures::payroll_step(pool, org, run, None).await;
    }
    (inside, outside)
}

async fn decided_for(pool: &PgPool, run: Uuid) -> (String, Option<Uuid>) {
    sqlx::query_as(
        "SELECT r.status, s.acted_as_delegate_for FROM payroll_draft_runs r \
         JOIN payroll_run_approval_steps s ON s.run_id = r.id WHERE r.id = $1",
    )
    .bind(run)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn expect_outside_unseen(ctx: &http::Ctx, outside: Uuid) {
    let (status, body) = ctx
        .call(
            "GET",
            &format!("/api/v1/approvals/payroll_run:{outside}"),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_holder_scoped_to_one_entity_sees_and_decides_its_runs_and_never_sees_another(
    pool: PgPool,
) {
    let (org, maker, holder) = fixtures::setup(&pool).await;
    pay_view::grant_manage(&pool, OrgId::from_uuid(org), maker, None).await;
    let (inside, outside) = runs_in_two_entities(&pool, org, *maker.as_uuid()).await;
    let entity = fixtures::run_entity(&pool, inside).await;
    pay_view::grant_manage(&pool, OrgId::from_uuid(org), holder, Some(entity)).await;

    let ctx = fixtures::ctx(&pool, org, holder, &["EXECUTIVE"], None).await;
    assert_eq!(
        fixtures::pending_payroll(&ctx).await,
        vec![format!("payroll_run:{inside}")]
    );
    expect_outside_unseen(&ctx, outside).await;
    let (status, decided) = fixtures::approve_in_inbox(&ctx, inside).await;
    assert_eq!(status, StatusCode::OK, "{decided}");
    assert_eq!(
        decided_for(&pool, inside).await,
        ("APPROVED".to_owned(), None)
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn losing_coverage_after_opening_a_document_blocks_the_whole_decision(pool: PgPool) {
    let (org, maker, holder) = fixtures::setup(&pool).await;
    pay_view::grant_manage(&pool, OrgId::from_uuid(org), maker, None).await;
    let (run, _) = runs_in_two_entities(&pool, org, *maker.as_uuid()).await;
    let entity = fixtures::run_entity(&pool, run).await;
    pay_view::grant_manage(&pool, OrgId::from_uuid(org), holder, Some(entity)).await;
    let ctx = fixtures::ctx(&pool, org, holder, &["EXECUTIVE"], None).await;
    let uri = format!("/api/v1/approvals/payroll_run:{run}");
    let (status, document) = ctx.call("GET", &uri, None).await;
    assert_eq!(status, StatusCode::OK, "{document}");

    // A line without a resolvable current assignment must never silently disappear
    // from the set for which the approver is taking responsibility.
    sqlx::query(
        "INSERT INTO payroll_draft_lines (org_id, run_id, employee_source_key, employee_display_name,
         employee_company, gross_pay_source_present, net_pay_source_present, bank_account_registered,
         nts_tax_row_status, calculation_status, legal_entity_id)
         VALUES ($1, $2, 'missing', 'Unresolved', 'Synthetic Co.', true, true, true,
                 'VERIFIED_SOURCE_ROW', 'READY_FOR_REVIEW', $3)",
    )
    .bind(org)
    .bind(run)
    .bind(entity)
    .execute(&pool)
    .await
    .unwrap();
    assert!(fixtures::pending_payroll(&ctx).await.is_empty());
    expect_outside_unseen(&ctx, run).await;
    let decision = serde_json::json!({
        "decision": "APPROVE", "seen_fingerprint": document["fingerprint"], "opinion": ""
    });
    let (status, body) = ctx
        .call("POST", &format!("{uri}/decision"), Some(decision))
        .await;
    assert!(
        matches!(status, StatusCode::NOT_FOUND | StatusCode::FORBIDDEN),
        "{status} {body}"
    );
    assert_eq!(decided_for(&pool, run).await, ("SUBMITTED".into(), None));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_scoped_delegators_delegation_counts_only_inside_the_delegators_scope(pool: PgPool) {
    let (org, maker, delegator) = fixtures::setup(&pool).await;
    pay_view::grant_manage(&pool, OrgId::from_uuid(org), maker, None).await;
    let (inside, outside) = runs_in_two_entities(&pool, org, *maker.as_uuid()).await;
    let entity = fixtures::run_entity(&pool, inside).await;
    pay_view::grant_manage(&pool, OrgId::from_uuid(org), delegator, Some(entity)).await;
    let delegate = http::add_user(&pool, org, &["MEMBER"]).await;
    people::bind_user_to_distinct_person(&pool, delegate).await;
    fixtures::delegate(&pool, org, *delegator.as_uuid(), *delegate.as_uuid()).await;

    let ctx = fixtures::ctx(&pool, org, delegate, &["MEMBER"], None).await;
    assert_eq!(
        fixtures::pending_payroll(&ctx).await,
        vec![format!("payroll_run:{inside}")]
    );
    expect_outside_unseen(&ctx, outside).await;
    let (status, decided) = fixtures::approve_in_inbox(&ctx, inside).await;
    assert_eq!(status, StatusCode::OK, "{decided}");
    assert_eq!(
        decided_for(&pool, inside).await,
        ("APPROVED".to_owned(), Some(*delegator.as_uuid())),
        "the authority used is the scoped delegator's"
    );
}

/// The inbox checks whole-run coverage only for the runs it lists, and still for every one
/// of them: a scoped holder's decided run stays in their completed box, and a completed run
/// of another entity never appears there or opens.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_scoped_holders_completed_box_keeps_its_own_runs_only(pool: PgPool) {
    let (org, maker, holder) = fixtures::setup(&pool).await;
    pay_view::grant_manage(&pool, OrgId::from_uuid(org), maker, None).await;
    let (inside, outside) = runs_in_two_entities(&pool, org, *maker.as_uuid()).await;
    let entity = fixtures::run_entity(&pool, inside).await;
    pay_view::grant_manage(&pool, OrgId::from_uuid(org), holder, Some(entity)).await;
    let ctx = fixtures::ctx(&pool, org, holder, &["EXECUTIVE"], None).await;
    let (status, decided) = fixtures::approve_in_inbox(&ctx, inside).await;
    assert_eq!(status, StatusCode::OK, "{decided}");
    sqlx::query("UPDATE payroll_draft_runs SET status = 'APPROVED' WHERE id = $1")
        .bind(outside)
        .execute(&pool)
        .await
        .unwrap();
    let (status, body) = ctx
        .call(
            "GET",
            "/api/v1/approvals?box=completed&source=payroll",
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let ids: Vec<&str> = body["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, vec![format!("payroll_run:{inside}")], "{body}");
    expect_outside_unseen(&ctx, outside).await;
}

/// A legal entity with one workplace.
async fn site(pool: &PgPool, org: Uuid, entity: Option<Uuid>) -> (Uuid, Uuid) {
    sqlx::query_as(
        "WITH e AS (INSERT INTO legal_entities (org_id, id, needs_confirmation, created_change_mode) \
         SELECT $1, gen_random_uuid(), true, 'MIGRATION' WHERE $2::uuid IS NULL RETURNING id), \
         le AS (SELECT id FROM e UNION ALL SELECT $2 WHERE $2 IS NOT NULL) \
         INSERT INTO workplaces (org_id, id, legal_entity_id, needs_confirmation, created_change_mode) \
         SELECT $1, gen_random_uuid(), id, true, 'MIGRATION' FROM le RETURNING legal_entity_id, id",
    )
    .bind(org)
    .bind(entity)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// The decision write re-reads whole-run reach in its own transaction. The person is moved to
/// another entity's workplace inside that transaction, after the request was admitted, by a
/// trigger on the step write: the decision is refused exactly as for a document that does not
/// exist, and the step stays open.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_line_moved_out_of_reach_after_admission_refuses_the_decision_write(pool: PgPool) {
    let (org, maker, holder) = fixtures::setup(&pool).await;
    pay_view::grant_manage(&pool, OrgId::from_uuid(org), maker, None).await;
    let run = fixtures::payroll_run(&pool, org, *maker.as_uuid(), "SUBMITTED", "Moved").await;
    fixtures::payroll_step(&pool, org, run, None).await;
    let entity = fixtures::run_entity(&pool, run).await;
    pay_view::grant_manage(&pool, OrgId::from_uuid(org), holder, Some(entity)).await;
    let (_, inside) = site(&pool, org, Some(entity)).await;
    site(&pool, org, None).await;
    let employee: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (org_id, company, name, source_filename, source_sheet, source_row, \
         source_key) VALUES ($1, 'ACME', 'Moved Synthetic', 'moved.xlsx', 'People', 1, 'moved') \
         RETURNING id",
    )
    .bind(org)
    .fetch_one(&pool)
    .await
    .unwrap();
    // rls-arming: ok owner seeds the placement before requests use console_rt.
    sqlx::query(
        "INSERT INTO employment_assignments (org_id, employee_id, legal_entity_id, workplace_id, \
         valid_from, cause, actor_id, command_id) \
         VALUES ($1, $2, $3, $4, '2020-01-02', 'HIRE', $5, gen_random_uuid())",
    )
    .bind(org)
    .bind(employee)
    .bind(entity)
    .bind(inside)
    .bind(maker.as_uuid())
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO payroll_draft_lines (org_id, run_id, employee_id, employee_source_key, \
         employee_display_name, employee_company, gross_pay_source_present, net_pay_source_present, \
         bank_account_registered, nts_tax_row_status, calculation_status, legal_entity_id, workplace_id) \
         VALUES ($1, $2, $3, 'moved', 'Moved Synthetic', 'Synthetic Co.', true, true, true, \
                 'VERIFIED_SOURCE_ROW', 'READY_FOR_REVIEW', $4, $5)",
    )
    .bind(org)
    .bind(run)
    .bind(employee)
    .bind(entity)
    .bind(inside)
    .execute(&pool)
    .await
    .unwrap();
    let ctx = fixtures::ctx(&pool, org, holder, &["EXECUTIVE"], None).await;
    assert_eq!(
        fixtures::pending_payroll(&ctx).await,
        vec![format!("payroll_run:{run}")],
        "the holder reaches every line before the move"
    );
    // The move runs inside the decision's own write, after admission: the step update fires it.
    // Every person on the run moves to a workplace of another entity of the tenant.
    sqlx::query(
        "CREATE FUNCTION move_out_after_admission() RETURNS trigger SECURITY DEFINER \
         LANGUAGE plpgsql AS $$ BEGIN \
           UPDATE employment_assignments a SET valid_to = entity_today() FROM payroll_draft_lines l \
            WHERE l.run_id = NEW.run_id AND a.employee_id = l.employee_id AND a.valid_to IS NULL; \
           INSERT INTO employment_assignments (org_id, employee_id, legal_entity_id, workplace_id, \
             valid_from, cause, actor_id, command_id) \
           SELECT l.org_id, l.employee_id, w.legal_entity_id, w.id, entity_today(), 'TRANSFER', \
                  r.submitted_by, gen_random_uuid() \
           FROM payroll_draft_lines l JOIN payroll_draft_runs r ON r.id = l.run_id \
           JOIN workplaces w ON w.org_id = l.org_id AND w.legal_entity_id <> l.legal_entity_id \
           WHERE l.run_id = NEW.run_id; \
           RETURN NEW; END $$",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "CREATE TRIGGER move_out_after_admission BEFORE UPDATE ON payroll_run_approval_steps \
         FOR EACH ROW EXECUTE FUNCTION move_out_after_admission()",
    )
    .execute(&pool)
    .await
    .unwrap();
    let (status, body) = fixtures::approve_in_inbox(&ctx, run).await;
    let random = format!("/api/v1/approvals/payroll_run:{}/decision", Uuid::new_v4());
    let approve =
        serde_json::json!({ "decision": "APPROVE", "seen_fingerprint": "x", "opinion": "" });
    let (absent, absent_body) = ctx.call("POST", &random, Some(approve)).await;
    assert_eq!(
        (status, &body["error"]["code"], &body["title"]),
        (absent, &absent_body["error"]["code"], &absent_body["title"]),
        "{body} / {absent_body}"
    );
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    let step: String =
        sqlx::query_scalar("SELECT decision FROM payroll_run_approval_steps WHERE run_id = $1")
            .bind(run)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        (step.as_str(), decided_for(&pool, run).await.0.as_str()),
        ("PENDING", "SUBMITTED")
    );
}
