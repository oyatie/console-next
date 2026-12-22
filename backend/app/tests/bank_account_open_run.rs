// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! A salary account written while its owner is on a run not yet paid: the run's approvers and the
//! other Bank edit holders over the person are told, linked to the run; the writer and anyone
//! else are not, and a paid run tells nobody. A change the employee reports tells every Bank edit
//! holder over them, linked to the person, and the approvers of their open runs.
#[path = "support/bank_entered.rs"]
mod entered;
#[path = "../../crates/payroll/rest/tests/support/toggled_harness.rs"]
mod harness;
#[path = "../../crates/payroll/rest/tests/fixtures/pay_view.rs"]
mod pay_view;
#[path = "support/bank_step_up.rs"]
mod step_up;

use std::collections::BTreeSet;

use console_kernel_core::{BranchScope, UserId};
use console_platform_authz::{Principal, Role};
use console_platform_test_support::soft_passkey::passkey_service;
use entered::{employee_user, entered, input, keyring, principal, seen, vault};
use harness::Harness;
use serde_json::json;
use sqlx::PgPool;

/// The employee's run, with `approver` named on its current round.
// rls-arming: ok owner finds the employee's run and names its approver.
async fn run_approved_by(h: &Harness, employee: uuid::Uuid, approver: UserId) -> uuid::Uuid {
    let run: uuid::Uuid =
        sqlx::query_scalar("SELECT run_id FROM payroll_draft_lines WHERE employee_id = $1")
            .bind(employee)
            .fetch_one(&h.pool)
            .await
            .unwrap();
    sqlx::query(
        "INSERT INTO payroll_run_approval_steps (org_id, run_id, step_order, role_key, assigned_user_id) \
         VALUES ($1, $2, 1, 'payroll', $3)",
    )
    .bind(h.org.as_uuid())
    .bind(run)
    .bind(approver.as_uuid())
    .execute(&h.pool)
    .await
    .unwrap();
    run
}

/// How many `body` notices `who` was sent, linked to the `kind` object `id`.
// rls-arming: ok owner counts the notices each account was sent.
async fn told(h: &Harness, who: UserId, body: &str, kind: &str, id: uuid::Uuid) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM notifications WHERE recipient_user_id = $1 AND body = $2 \
           AND link->>'kind' = $3 AND (link->>'id')::uuid = $4",
    )
    .bind(who.as_uuid())
    .bind(body)
    .bind(kind)
    .bind(id)
    .fetch_one(&h.pool)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_change_on_an_open_run_tells_its_approvers_and_bank_holders(pool: PgPool) {
    let h = Harness::new(pool, "bank-open-run").await;
    let (hr, writer, employee) = entered(&h, vault(keyring("k1", &[("k1", 0x51)]))).await;
    let (approver, holder, viewer) = (
        h.user("approver").await,
        h.user("bank-hr-2").await,
        h.user("bank-viewer").await,
    );
    pay_view::grant_bank_levels(&h.pool, h.org, holder, &["view", "edit"]).await;
    pay_view::grant_bank_levels(&h.pool, h.org, viewer, &["view"]).await;
    let run = run_approved_by(&h, employee, approver).await;

    let passkeys = passkey_service();
    let mut keys = step_up::Keys::new();
    let mut replace = async || {
        let proof = keys
            .write(&h.pool, h.org, writer, employee, step_up::ENTRY)
            .await;
        let seen = seen(&h, employee).await;
        hr.record_bank_account(
            principal(h.org, writer),
            employee,
            input(proof, seen),
            Some(&passkeys),
        )
        .await
        .unwrap();
    };
    let notified = async |who: UserId| {
        told(
            &h,
            who,
            "payroll.bank_account.changed_in_open_run.v1",
            "payroll_run",
            run,
        )
        .await
    };

    replace().await;
    assert_eq!(
        (
            notified(approver).await,
            notified(holder).await,
            notified(writer).await,
            notified(viewer).await
        ),
        (1, 1, 0, 0)
    );

    // A paid run is past the reach of an account change.
    // rls-arming: ok owner marks the run paid.
    sqlx::query("UPDATE payroll_draft_runs SET status = 'PAID' WHERE id = $1")
        .bind(run)
        .execute(&h.pool)
        .await
        .unwrap();
    replace().await;
    assert_eq!((notified(approver).await, notified(holder).await), (1, 1));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_reported_change_tells_the_bank_holders_and_the_open_runs_approvers(pool: PgPool) {
    let h = Harness::new(pool, "bank-report").await;
    let (hr, entered_by, employee) = entered(&h, vault(keyring("k1", &[("k1", 0x51)]))).await;
    let (approver, holder, viewer) = (
        h.user("approver").await,
        h.user("bank-hr-2").await,
        h.user("bank-viewer").await,
    );
    pay_view::grant_bank_levels(&h.pool, h.org, holder, &["view", "edit"]).await;
    pay_view::grant_bank_levels(&h.pool, h.org, viewer, &["view"]).await;
    let run = run_approved_by(&h, employee, approver).await;
    let me = employee_user(&h, employee).await;
    let proof = step_up::Keys::new()
        .write(&h.pool, h.org, me, employee, "REPORT")
        .await;
    let report = json!({"bank_account": {"report": true, "step_up": proof, "expected_recorded_at": seen(&h, employee).await}});
    hr.update_me_profile(
        Principal::new(me, h.org, BTreeSet::from([Role::Member]), BranchScope::All),
        serde_json::from_value(report).unwrap(),
        Some(&passkey_service()),
    )
    .await
    .unwrap();

    let reported = async |who: UserId| {
        told(
            &h,
            who,
            "employee.bank_account.reported.v1",
            "employee",
            employee,
        )
        .await
    };
    assert_eq!(
        (
            reported(entered_by).await,
            reported(holder).await,
            reported(viewer).await,
            reported(me).await,
            reported(approver).await
        ),
        (1, 1, 0, 0, 0),
        "every Bank edit holder over the person, and nobody else"
    );
    let in_run = async |who: UserId| {
        told(
            &h,
            who,
            "payroll.bank_account.reported_in_open_run.v1",
            "payroll_run",
            run,
        )
        .await
    };
    assert_eq!(
        (
            in_run(approver).await,
            in_run(holder).await,
            in_run(me).await
        ),
        (1, 0, 0),
        "the run's approvers, told once each"
    );
}
