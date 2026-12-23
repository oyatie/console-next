// SPDX-License-Identifier: LicenseRef-Proprietary
//! Which accounts count when an approver is alone: their own second one, those of people who left, and
//! however many others that decide elsewhere.
use crate::alone::{account, approve_alone};
use crate::{people, step_up::Keys, world::*};
use http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

/// Whether the lead is offered to approve their own request `id` alone.
async fn alone(w: &World, id: &str) -> bool {
    w.open(&w.lead, id).await["my_actions"]["sole_holder"].is_object()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_only_approver_may_approve_from_their_second_account(owner: PgPool) {
    let w = world(owner).await;
    let id = w.request(&w.lead, "2026-07-06", "2026-07-07", None).await;
    let (second, token) = w.unlinked_approver("second account", &Scope::Tenant).await;
    let person: Uuid = one(
        &w.owner,
        "SELECT person_id FROM users WHERE org_id = $1 AND display_name = 'TeamLead'",
    )
    .await;
    people::bind_user_to_person(&w.owner, second, person).await;
    let seen = w.open(&token, &id).await;
    let mut keys = Keys::new();
    let (status, body) = approve_alone(&w, (&token, second), &mut keys, &id, &seen, true).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(w.status(&id).await, ("approved".into(), 2));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_approver_who_left_decides_nothing_even_where_their_account_stays(owner: PgPool) {
    let w = world(owner).await;
    let id = w.request(&w.lead, "2026-07-06", "2026-07-06", None).await;
    assert!(alone(&w, &id).await);
    set(
        &w.owner,
        "UPDATE users SET roles = '{SUPER_ADMIN}' WHERE org_id = $1 AND display_name = 'Teammate'",
    )
    .await;
    assert!(!alone(&w, &id).await, "the teammate decides too");
    // The last holder of the operations role keeps an active account after their exit.
    set(&w.owner, "UPDATE employees SET employment_status = 'EXITED', exit_on = '2025-12-31', exit_date = '2025-12-31' WHERE org_id = $1 AND name = 'Teammate'").await;
    assert!(alone(&w, &id).await);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn any_number_of_approvers_elsewhere_leaves_an_approver_alone(owner: PgPool) {
    let w = world(owner).await;
    let id = w.request(&w.lead, "2026-07-06", "2026-07-06", None).await;
    let sales: Uuid = one(&w.owner, "SELECT org_unit_id FROM org_unit_revisions WHERE org_id = $1 AND attributes->>'name' = 'Sales'").await;
    for n in 0..21 {
        w.approver(&format!("elsewhere {n:02}"), &Scope::Unit(sales))
            .await;
    }
    assert!(alone(&w, &id).await);
    w.approver("here", &Scope::Tenant).await;
    assert!(!alone(&w, &id).await);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_filer_is_told_only_of_approvers_who_can_decide(owner: PgPool) {
    let w = world(owner).await;
    let path = "/api/v2/me/leave/approval-preview";
    let named = async || {
        let (status, preview) = w.call(&w.requester, "GET", path, None).await;
        assert_eq!(status, StatusCode::OK, "{preview}");
        let steps = preview["steps"].as_array().unwrap().clone();
        let step = |s: Value| (s["step_kind"].clone(), s["approver_name"].clone());
        steps.into_iter().map(step).collect::<Vec<_>>()
    };
    // An account not linked to its person yet decides nothing.
    w.unlinked_approver("unlinked", &Scope::Tenant).await;
    assert_eq!(named().await, [(json!("approver"), json!("TeamLead"))]);
    set(
        &w.owner,
        "UPDATE users SET roles = '{MEMBER}' WHERE org_id = $1 AND display_name = 'TeamLead'",
    )
    .await;
    assert_eq!(named().await, [(json!("nobody"), Value::Null)]);
}
