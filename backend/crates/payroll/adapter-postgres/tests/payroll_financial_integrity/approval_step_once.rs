// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use console_payroll_adapter_postgres::PgPayrollError;
use console_platform_db::with_org_conn;
use console_platform_test_support::runtime_role_pool;
use sqlx::PgPool;
use uuid::Uuid;

use super::fixture::{seed_org_and_actor, seed_run};

/// The runtime role writes only an approval step's decision, once: the planned route
/// (role, named deciders, order) cannot be rewritten and a decided step cannot be
/// decided again.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_approval_step_is_decided_once_and_its_plan_never_changes(pool: PgPool) {
    let ctx = seed_org_and_actor(&pool, "approval-step-once").await;
    let run_id = seed_run(&pool, ctx.org, "approval-step-once", "SUBMITTED").await;
    // rls-arming: ok owner seeds the route the submit would have planned.
    let step: Uuid = sqlx::query_scalar(
        "INSERT INTO payroll_run_approval_steps (org_id, run_id, round, step_order, step_kind, role_key) \
         VALUES ($1, $2, 1, 1, 'APPROVE', 'payroll_run_manage') RETURNING id",
    )
    .bind(ctx.org.as_uuid())
    .bind(run_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let rt = runtime_role_pool(&pool).await;
    let write = |sql: &'static str| {
        let rt = rt.clone();
        let (org, actor) = (ctx.org, ctx.actor);
        async move {
            with_org_conn::<_, u64, PgPayrollError>(&rt, org, move |tx| {
                Box::pin(async move {
                    Ok(sqlx::query(sql)
                        .bind(step)
                        .bind(actor)
                        .execute(tx.as_mut())
                        .await?
                        .rows_affected())
                })
            })
            .await
        }
    };
    assert!(write("UPDATE payroll_run_approval_steps SET role_key = 'pay::approve' WHERE id = $1 AND $2::uuid IS NOT NULL").await.is_err());
    assert!(
        write("UPDATE payroll_run_approval_steps SET assigned_user_id = $2 WHERE id = $1")
            .await
            .is_err()
    );
    let decide = "UPDATE payroll_run_approval_steps SET decision = 'APPROVED', decided_by = $2, decided_at = now() WHERE id = $1";
    assert_eq!(write(decide).await.unwrap(), 1);
    assert!(write("UPDATE payroll_run_approval_steps SET decision = 'REJECTED', decided_by = $2 WHERE id = $1").await.is_err());
}
