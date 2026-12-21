// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! A salary account written while its owner is on a run not yet paid: the run's approvers and the
//! other Bank edit holders over the person are told, linked to the run; the writer and anyone
//! else are not, and a paid run tells nobody.
#[path = "support/bank_entered.rs"]
mod entered;
#[path = "../../crates/payroll/rest/tests/support/toggled_harness.rs"]
mod harness;
#[path = "../../crates/payroll/rest/tests/fixtures/pay_view.rs"]
mod pay_view;
#[path = "support/bank_step_up.rs"]
mod step_up;

use console_kernel_core::UserId;
use console_platform_test_support::soft_passkey::passkey_service;
use entered::{entered, input, keyring, principal, seen, vault};
use harness::Harness;
use sqlx::PgPool;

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
    // rls-arming: ok owner finds the employee's run and names its approver.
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

    let passkeys = passkey_service();
    let mut keys = step_up::Keys::new();
    let mut replace = async || {
        let proof = keys.write(&h.pool, h.org, writer, employee).await;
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
    // rls-arming: ok owner counts the notices each account was sent about the run.
    let told = async |who: UserId| -> i64 {
        sqlx::query_scalar(
            "SELECT count(*) FROM notifications WHERE recipient_user_id = $1 \
               AND body = 'payroll.bank_account.changed_in_open_run.v1' \
               AND link->>'kind' = 'payroll_run' AND (link->>'id')::uuid = $2",
        )
        .bind(who.as_uuid())
        .bind(run)
        .fetch_one(&h.pool)
        .await
        .unwrap()
    };

    replace().await;
    assert_eq!(
        (
            told(approver).await,
            told(holder).await,
            told(writer).await,
            told(viewer).await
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
    assert_eq!((told(approver).await, told(holder).await), (1, 1));
}
