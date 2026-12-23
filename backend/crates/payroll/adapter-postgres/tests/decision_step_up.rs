// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! A tenant that approves payroll runs only with a fresh passkey step-up is
//! held to it by the decision's own write transaction: the canonical action
//! path, which carries no passkey, cannot approve, and a rejection still can.
#[path = "../../../../test-support/person_fixtures.rs"]
mod person_fixtures;

use console_kernel_core::OrgId;
use console_payroll_adapter_postgres::lifecycle::decide_run_in_tx;
use console_platform_test_support::{
    runtime_role_pool, seed_active_user, seed_org_and_super_admin,
};
use sqlx::PgPool;
use uuid::Uuid;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_approval_without_the_required_step_up_is_refused_in_the_write(pool: PgPool) {
    let org = OrgId::from_uuid(Uuid::new_v4());
    let maker = seed_org_and_super_admin(&pool, *org.as_uuid(), "step-up-payroll").await;
    person_fixtures::bind_user_to_distinct_person(&pool, maker).await;
    let checker = seed_active_user(&pool, *org.as_uuid(), "ADMIN", "checker").await;
    person_fixtures::bind_user_to_distinct_person(&pool, checker).await;
    sqlx::query(
        "INSERT INTO tenant_setting_overrides \
         (org_id, key, value, effective_from, set_by, reason_code, direction, onboarding_exempt) \
         VALUES ($1, 'approval.step_up.payroll_run', to_jsonb(true), now(), $2, 'policy_update', 'tighten', true)",
    )
    .bind(org.as_uuid())
    .bind(maker.as_uuid())
    .execute(&pool)
    .await
    .unwrap();
    let rt = runtime_role_pool(&pool).await;
    for (decision, refused) in [("APPROVE", true), ("REJECT", false)] {
        let run: Uuid = sqlx::query_scalar(
            "INSERT INTO payroll_draft_runs (org_id, period_start, period_end, source_label, status, submitted_by) \
             VALUES ($1, '2026-01-01', '2026-01-31', $2, 'SUBMITTED', $3) RETURNING id",
        )
        .bind(org.as_uuid())
        .bind(Uuid::new_v4().to_string())
        .bind(maker.as_uuid())
        .fetch_one(&pool)
        .await
        .unwrap();
        let mut tx = rt.begin().await.unwrap();
        sqlx::query("SELECT set_config('app.current_org', $1, true)")
            .bind(org.to_string())
            .execute(tx.as_mut())
            .await
            .unwrap();
        let result =
            decide_run_in_tx(&mut tx, run, *checker.as_uuid(), decision, Some("review")).await;
        if refused {
            assert_eq!(
                result.err().map(|e| e.to_string()).as_deref(),
                Some("approval requires a fresh passkey step-up"),
                "{decision}"
            );
            tx.rollback().await.unwrap();
        } else {
            result.unwrap();
            tx.commit().await.unwrap();
        }
        let status: String =
            sqlx::query_scalar("SELECT status FROM payroll_draft_runs WHERE id = $1")
                .bind(run)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(
            status,
            if refused { "SUBMITTED" } else { "REJECTED" },
            "{decision}"
        );
    }
}
