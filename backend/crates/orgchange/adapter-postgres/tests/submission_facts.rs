// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! PG18 integration tests for what the check tells a drafter before submission: who blocks the
//! change, who will decide it, and that a submission goes through only on what was shown.
#[path = "step_authority/support.rs"]
mod support;

use console_kernel_core::UserId;
use console_orgchange_adapter_postgres::{PgOrgChangeError, SubmitCheck};
use console_orgchange_domain::{OrgChangeDetail, OrgChangeStatus};
use console_platform_request_context::scope_org;
use serde_json::{Value, json};
use sqlx::PgPool;
use support::*;
use uuid::Uuid;

const NAMED: (&str, Option<&str>, Option<Uuid>) = ("GRANT_HOLDER", Some("org::approve"), None);

async fn member(w: &World, unit: Uuid, name: &str, number: &str) -> Uuid {
    let id = sqlx::query_scalar(
        "INSERT INTO employees (org_id, company, name, employee_number, source_filename, \
         source_sheet, source_row, source_key, hire_date, org_unit_id, employment_status) \
         VALUES ($1, 'ACME', $2, $3, 'fixture', 'People', 1, $3, '2026-01-02', $4, 'ACTIVE') \
         RETURNING id",
    )
    .bind(*w.org.as_uuid())
    .bind(name)
    .bind(number)
    .bind(unit)
    .fetch_one(&w.pool)
    .await
    .unwrap();
    // A name is read from the person record the employee is bound to.
    sqlx::query("SELECT console_bind_employee_person($1, $2)")
        .bind(*w.org.as_uuid())
        .bind(id)
        .execute(&w.pool)
        .await
        .unwrap();
    id
}

async fn propose(w: &World, drafter: UserId, unit: Uuid, ops: Value) -> Uuid {
    let id = draft(w, drafter, Some(unit)).await;
    sqlx::query("UPDATE org_change_requests SET kind = 'DISSOLVE', proposal = $2 WHERE id = $1")
        .bind(id)
        .bind(ops)
        .execute(&w.pool)
        .await
        .unwrap();
    id
}

async fn check(w: &World, reader: UserId, id: Uuid, confined: bool) -> OrgChangeDetail {
    scope_org(w.org, w.store.preflight(reader, id, confined))
        .await
        .unwrap()
}

fn blocker(detail: &OrgChangeDetail, code: &str) -> Value {
    let report = serde_json::to_value(detail.preflight.as_ref().unwrap()).unwrap();
    report["blockers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["code"] == code)
        .cloned()
        .unwrap_or(Value::Null)
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_dissolution_names_the_people_left_behind_to_a_reader_who_may_open_them(pool: PgPool) {
    let w = world(&pool, "left-behind", RELEASED).await;
    let team = unit(&w, None, None).await;
    let kim = member(&w, team, "Kim", "E-2").await;
    let lee = member(&w, team, "Lee", "E-1").await;
    let dissolve = json!([{"op": "DISSOLVE_ORG_UNIT", "orgUnitId": team}]);

    let hr = [DRAFTS[0], ("hr_basic", &["view"][..])];
    let (reader, _) = person(&w, "reader", &hr).await;
    let id = propose(&w, reader, team, dissolve.clone()).await;
    let shown = blocker(
        &check(&w, reader, id, false).await,
        "ORG_UNIT_ACTIVE_MEMBERS",
    );
    assert_eq!(shown["count"], 2);
    assert_eq!(
        shown["people"],
        json!([
            {"employeeId": lee, "name": "Lee", "employeeNumber": "E-1"},
            {"employeeId": kim, "name": "Kim", "employeeNumber": "E-2"},
        ])
    );

    // The right to change the organization is not a right to look its people up.
    let (outsider, _) = person(&w, "outsider", DRAFTS).await;
    let id = propose(&w, outsider, team, dissolve).await;
    let shown = blocker(
        &check(&w, outsider, id, false).await,
        "ORG_UNIT_ACTIVE_MEMBERS",
    );
    assert_eq!(shown["count"], 2);
    assert_eq!(shown.get("people"), None, "{shown}");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn only_the_people_a_change_leaves_behind_are_named(pool: PgPool) {
    let w = world(&pool, "carried", RELEASED).await;
    let (team, next) = (unit(&w, None, None).await, unit(&w, None, None).await);
    let kim = member(&w, team, "Kim", "E-1").await;
    let lee = member(&w, team, "Lee", "E-2").await;
    let hr = [DRAFTS[0], ("hr_basic", &["view"][..])];
    let (reader, _) = person(&w, "reader", &hr).await;
    let ops = json!([
        {"op": "REASSIGN_ORG_UNIT", "fromOrgUnit": team, "toOrgUnit": next,
         "scope": {"company": "ACME"}, "employeeIds": [kim]},
        {"op": "DISSOLVE_ORG_UNIT", "orgUnitId": team},
    ]);
    let id = propose(&w, reader, team, ops).await;
    let shown = blocker(
        &check(&w, reader, id, false).await,
        "ORG_UNIT_ACTIVE_MEMBERS",
    );
    assert_eq!(shown["count"], 1);
    assert_eq!(
        shown["people"],
        json!([{"employeeId": lee, "name": "Lee", "employeeNumber": "E-2"}])
    );
}

/// (order, role, name, deadline) of each step, as planned or as created.
fn line(steps: &Value) -> Vec<Value> {
    steps
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            json!([
                s["stepOrder"],
                s["roleKey"],
                s.get("assignedUserName"),
                s["dueAt"]
            ])
        })
        .collect()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_check_shows_the_line_a_submission_creates(pool: PgPool) {
    let w = world(&pool, "line-shown", RELEASED).await;
    let (drafter, _) = person(&w, "drafter", DRAFTS).await;
    let (first, _) = person(&w, "first", APPROVES).await;
    person(&w, "second", APPROVES).await;
    policy(&w, &[("NAMED_USER", None, Some(*first.as_uuid())), NAMED]).await;
    let id = draft(&w, drafter, None).await;

    let checked = check(&w, drafter, id, false).await;
    let planned = serde_json::to_value(checked.planned_steps.as_ref().unwrap()).unwrap();
    assert_eq!(planned[0]["assignedUserName"], "MEMBER first");
    assert_eq!(planned[1].get("assignedUserName"), None, "{planned}");
    assert!(
        checked
            .preflight
            .unwrap()
            .passed
            .contains(&"APPROVAL_LINE".to_owned())
    );
    // A drafter confined to one department is told the steps, not who holds them.
    let (local, _) = person(&w, "local", DRAFTS).await;
    let team = unit(&w, None, None).await;
    org_change_scope::narrow(&pool, w.admin, local, team, false).await;
    let own = draft(&w, local, Some(team)).await;
    let hidden = check(&w, local, own, true).await.planned_steps.unwrap();
    assert_eq!(hidden.len(), 2);
    assert!(hidden.iter().all(|s| s.assigned_user_name.is_none()));

    let submitted = scope_org(w.org, w.store.submit(drafter, id)).await.unwrap();
    assert_eq!(submitted.planned_steps, None);
    assert_eq!(
        line(&planned),
        line(&serde_json::to_value(submitted.approval_steps).unwrap())
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_line_nobody_can_decide_blocks_the_check_as_it_does_the_submission(pool: PgPool) {
    let w = world(&pool, "line-blocked", RELEASED).await;
    let (drafter, _) = person(&w, "drafter", DRAFTS).await;
    policy(&w, &[("GRANT_HOLDER", Some("pay::approve"), None)]).await;
    let id = draft(&w, drafter, None).await;
    let before = snapshot(&pool, id).await;
    let checked = check(&w, drafter, id, false).await;
    assert_eq!(blocker(&checked, "approval_step_undecidable")["count"], 1);
    assert_eq!(checked.planned_steps, None);
    assert_eq!(
        snapshot(&pool, id).await,
        before,
        "the check writes nothing"
    );
    let refused = scope_org(w.org, w.store.submit(drafter, id)).await;
    assert_eq!(code(refused), Some("approval_step_undecidable"));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_submission_stops_when_what_the_check_showed_has_changed(pool: PgPool) {
    let w = world(&pool, "check-changed", RELEASED).await;
    let (drafter, _) = person(&w, "drafter", DRAFTS).await;
    let (first, _) = person(&w, "first", APPROVES).await;
    person(&w, "second", APPROVES).await;
    policy(&w, &[("NAMED_USER", None, Some(*first.as_uuid()))]).await;
    let id = draft(&w, drafter, None).await;
    let seen = |detail: OrgChangeDetail| SubmitCheck {
        receipt: detail.preflight.unwrap().receipt,
        acknowledged: Vec::new(),
        confined: false,
    };
    let stale = seen(check(&w, drafter, id, false).await);

    // The approver the drafter was shown leaves before the submission.
    sqlx::query("UPDATE users SET is_active = false WHERE id = $1")
        .bind(*first.as_uuid())
        .execute(&pool)
        .await
        .unwrap();
    let before = snapshot(&pool, id).await;
    let refused = scope_org(w.org, w.store.submit_checked(drafter, id, stale)).await;
    assert_eq!(code(refused), Some("org_change.refuse.check_changed"));
    assert_eq!(snapshot(&pool, id).await, before, "nothing is written");

    // Someone else edits the draft after it was checked.
    let stale = seen(check(&w, drafter, id, false).await);
    sqlx::query(
        "UPDATE org_change_requests SET reason = 'Edited', updated_at = now() WHERE id = $1",
    )
    .bind(id)
    .execute(&pool)
    .await
    .unwrap();
    let refused = scope_org(w.org, w.store.submit_checked(drafter, id, stale)).await;
    assert_eq!(code(refused), Some("org_change.refuse.check_changed"));

    let fresh = seen(check(&w, drafter, id, false).await);
    let submitted = scope_org(w.org, w.store.submit_checked(drafter, id, fresh))
        .await
        .unwrap();
    assert_eq!(submitted.summary.status, OrgChangeStatus::InApproval);
}

/// The previous release sends no receipt: its submission is judged as before.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_submission_without_a_receipt_still_goes_through(pool: PgPool) {
    let w = world(&pool, "no-receipt", RELEASED).await;
    let (drafter, _) = person(&w, "drafter", DRAFTS).await;
    person(&w, "first", APPROVES).await;
    let id = draft(&w, drafter, None).await;
    let submitted: Result<_, PgOrgChangeError> =
        scope_org(w.org, w.store.submit(drafter, id)).await;
    assert_eq!(
        submitted.unwrap().summary.status,
        OrgChangeStatus::InApproval
    );
}
