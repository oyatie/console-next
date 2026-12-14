// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Verifies scheduler retry backoff respects the claimed request version across
//! concurrent reschedules after an apply transaction rolls back.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use console_kernel_core::{KernelError, OrgId, UserId};
use console_orgchange_adapter_postgres::{
    DraftPatch, OrgUnitWriteFuture, OrgUnitWritePort, PgOrgChangeStore,
};
use console_orgchange_domain::{OrgProposalOp, OrgUnitKind};
use console_platform_request_context::scope_org;
use console_platform_test_support::{runtime_role_pool, seed_org_and_super_admin};
use serde_json::Value;
use sqlx::{PgPool, Postgres, Transaction, postgres::PgPoolOptions};
use time::{Date, Duration, OffsetDateTime, UtcOffset, macros::offset};
use tokio::sync::Notify;
use uuid::Uuid;

fn today_kst() -> Date {
    OffsetDateTime::now_utc().to_offset(offset!(+9)).date()
}

fn end_of_kst_day_utc(day: Date) -> OffsetDateTime {
    day.with_hms(23, 59, 0)
        .unwrap()
        .assume_offset(offset!(+9))
        .to_offset(UtcOffset::UTC)
}

struct FailingOrgUnitPort {
    arm_next_acquire: Option<Arc<AtomicBool>>,
}

impl OrgUnitWritePort for FailingOrgUnitPort {
    fn write<'tx>(
        &self,
        _tx: &'tx mut Transaction<'_, Postgres>,
        _org: OrgId,
        _actor: UserId,
        _command_id: Uuid,
        _org_unit_id: Option<Uuid>,
        _attributes: Value,
    ) -> OrgUnitWriteFuture<'tx> {
        let arm = self.arm_next_acquire.clone();
        Box::pin(async move {
            if let Some(flag) = arm {
                flag.store(true, Ordering::Release);
            }
            Err(KernelError::conflict("simulated org-unit apply refusal"))
        })
    }
}

async fn seed_due_approved_request(
    pool: &PgPool,
    org: OrgId,
    actor: UserId,
    effective_date: Date,
    code: &str,
) -> Uuid {
    let id = Uuid::new_v4();
    let proposal = serde_json::to_value(vec![OrgProposalOp::CreateOrgUnit {
        kind: OrgUnitKind::Department,
        parent_id: None,
        name: "Scheduled Department".into(),
    }])
    .unwrap();
    let fingerprint = format!("{:064x}", id.as_u128());
    sqlx::query(
        "INSERT INTO org_change_requests \
         (id, org_id, code, kind, status, target_kind, target_ref, target_label, \
          effective_date, reason, proposal, drafted_by, idempotency_key, request_fingerprint) \
         VALUES ($1,$2,$3,'REORG','APPROVED','ORG_UNIT',$4,'Org',$5,'Scheduled',$6,$7,$8,$9)",
    )
    .bind(id)
    .bind(*org.as_uuid())
    .bind(code)
    .bind(org.as_uuid().to_string())
    .bind(effective_date)
    .bind(&proposal)
    .bind(*actor.as_uuid())
    .bind(format!("sched-{id}"))
    .bind(&fingerprint)
    .execute(pool)
    .await
    .unwrap();
    id
}

async fn schedule_state(pool: &PgPool, id: Uuid) -> (Date, i32, Option<OffsetDateTime>, i64, i64) {
    let (effective_date, attempts, next_attempt_at): (Date, i32, Option<OffsetDateTime>) =
        sqlx::query_as(
            "SELECT effective_date, schedule_attempt_count, schedule_next_attempt_at \
             FROM org_change_requests WHERE id = $1",
        )
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap();
    let refused_events: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM org_change_events \
         WHERE request_id = $1 AND action = 'effectuate.refused'",
    )
    .bind(id)
    .fetch_one(pool)
    .await
    .unwrap();
    let reschedule_events: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM org_change_events \
         WHERE request_id = $1 AND action = 'reschedule'",
    )
    .bind(id)
    .fetch_one(pool)
    .await
    .unwrap();
    (
        effective_date,
        attempts,
        next_attempt_at,
        refused_events,
        reschedule_events,
    )
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn reschedule_after_failed_apply_is_not_overwritten_by_stale_backoff(pool: PgPool) {
    let org = OrgId::new();
    let actor = seed_org_and_super_admin(&pool, *org.as_uuid(), "sched-race").await;
    let today = today_kst();
    let tomorrow = today + Duration::days(1);
    let now = end_of_kst_day_utc(today);
    let id = seed_due_approved_request(&pool, org, actor, today, "OC-2026-9001").await;

    let arm_next_acquire = Arc::new(AtomicBool::new(false));
    let paused = Arc::new(Notify::new());
    let resume = Arc::new(Notify::new());

    // Deterministic barrier: pause the scheduler's pool acquisition right after
    // `effectuate_in_tx` rolls back and right before `record_attempt_failure`
    // opens its connection, allowing an operator reschedule to commit first.
    let options = pool.connect_options().as_ref().clone();
    let arm_hook = Arc::clone(&arm_next_acquire);
    let paused_hook = Arc::clone(&paused);
    let resume_hook = Arc::clone(&resume);
    let scheduler_pool = PgPoolOptions::new()
        .max_connections(1)
        .after_connect(|conn, _meta| {
            Box::pin(async move {
                sqlx::query("SET ROLE console_rt").execute(conn).await?;
                Ok(())
            })
        })
        .before_acquire(move |_conn, _meta| {
            let arm = Arc::clone(&arm_hook);
            let paused = Arc::clone(&paused_hook);
            let resume = Arc::clone(&resume_hook);
            Box::pin(async move {
                if arm.swap(false, Ordering::AcqRel) {
                    paused.notify_one();
                    resume.notified().await;
                }
                Ok(true)
            })
        })
        .connect_with(options)
        .await
        .unwrap();

    let scheduler_store =
        PgOrgChangeStore::new(scheduler_pool).with_org_unit_write(Arc::new(FailingOrgUnitPort {
            arm_next_acquire: Some(Arc::clone(&arm_next_acquire)),
        }));
    let operator_store = PgOrgChangeStore::new(runtime_role_pool(&pool).await);

    let scheduler_task =
        tokio::spawn(async move { scheduler_store.effectuate_due_at(today, now).await });

    // Wait until the failed apply transaction has rolled back and released the row lock.
    paused.notified().await;

    // Operator reschedules to tomorrow while the row is unlocked.
    scope_org(
        org,
        operator_store.update_draft(
            actor,
            id,
            DraftPatch {
                effective_date: Some(tomorrow),
                reason: Some("Moved to tomorrow after precheck".into()),
                ..Default::default()
            },
        ),
    )
    .await
    .unwrap();

    // Let `record_attempt_failure` proceed against the freshly rescheduled row.
    resume.notify_one();
    let applied = scheduler_task.await.unwrap().unwrap();
    assert_eq!(applied, 0);

    let (effective_date, attempts, next_attempt_at, refused_events, reschedule_events) =
        schedule_state(&pool, id).await;
    assert_eq!(effective_date, tomorrow);
    assert_eq!(
        attempts, 0,
        "stale failure must not re-apply backoff over a fresh reschedule"
    );
    assert_eq!(
        next_attempt_at, None,
        "fresh reschedule must keep schedule_next_attempt_at cleared"
    );
    assert_eq!(
        refused_events, 0,
        "stale failure must not append effectuate.refused after reschedule"
    );
    assert_eq!(reschedule_events, 1);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn unmodified_failed_apply_records_backoff_and_refusal_once(pool: PgPool) {
    let org = OrgId::new();
    let actor = seed_org_and_super_admin(&pool, *org.as_uuid(), "sched-backoff").await;
    let today = today_kst();
    let now1 = end_of_kst_day_utc(today);
    let id = seed_due_approved_request(&pool, org, actor, today, "OC-2026-9002").await;

    let store = PgOrgChangeStore::new(runtime_role_pool(&pool).await).with_org_unit_write(
        Arc::new(FailingOrgUnitPort {
            arm_next_acquire: None,
        }),
    );

    let applied = store.effectuate_due_at(today, now1).await.unwrap();
    assert_eq!(applied, 0);
    let (effective_date, attempts, next_attempt_at, refused_events, _) =
        schedule_state(&pool, id).await;
    assert_eq!(effective_date, today);
    assert_eq!(attempts, 1);
    assert_eq!(next_attempt_at, Some(now1 + Duration::minutes(5)));
    assert_eq!(refused_events, 1);

    let now2 = now1 + Duration::minutes(6);
    let applied_second = store.effectuate_due_at(today, now2).await.unwrap();
    assert_eq!(applied_second, 0);
    let (_, attempts2, next_attempt_at2, refused_events2, _) = schedule_state(&pool, id).await;
    assert_eq!(attempts2, 2);
    assert_eq!(next_attempt_at2, Some(now2 + Duration::minutes(10)));
    assert_eq!(refused_events2, 1);
}
