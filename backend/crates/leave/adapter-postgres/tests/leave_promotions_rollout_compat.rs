// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Rolling-deploy compatibility proof for `leave_promotions`.
//!
//! Verifies as `console_rt` (RLS enforced) that:
//! 1. The previous-release INSERT targeting `ON CONFLICT (org_id, target_employee_id, kind, round)`
//!    succeeds on the migrated schema without PostgreSQL error 42P10.
//! 2. Current-release `statutory_push` reconciles cleanly with rows written by a previous-release
//!    replica (`track IS NULL AND leave_period_end IS NULL`): same-period replays return
//!    idempotently, round-2 accepts the round-1 row as predecessor, and different-period pushes
//!    fail closed with Conflict without emitting an orphaned inbox document.
//! 3. Once a follow-up contract migration drops the legacy unique constraint, multi-period pushes
//!    succeed via `leave_promotions_period_key` without any application code change.

use std::sync::Arc;

use console_inbox_adapter_postgres::PgInboxStore;
use console_kernel_core::{ErrorKind, OrgId, TraceContext, UserId};
use console_leave_adapter_postgres::PgLeaveStore;
use console_leave_application::StatutoryPushCommand;
use console_leave_domain::{PromotionKind, PromotionTrack};
use console_platform_test_support::{grant_console_rt, runtime_role_pool};
use sqlx::PgPool;
use time::macros::{date, datetime};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

const LEGACY_PROMOTION_INSERT_SQL: &str = "INSERT INTO leave_promotions \
    (id, org_id, branch_id, target_user_id, target_employee_id, kind, round, \
     inbox_doc_id, legal_basis, created_by) \
    VALUES ($1, NULLIF(current_setting('app.current_org', true), '')::uuid, \
            $2, $3, $4, $5, $6, $7, $8, $9) \
    ON CONFLICT (org_id, target_employee_id, kind, round) DO NOTHING \
    RETURNING id";

struct Fixture {
    org: OrgId,
    branch_id: Uuid,
    actor: UserId,
    target: UserId,
    employee_id: Uuid,
}

async fn seed_fixture(owner_pool: &PgPool) -> Fixture {
    let org = OrgId::one();
    let org_uuid = *org.as_uuid();
    let mut tx = owner_pool.begin().await.unwrap();
    sqlx::query("SET LOCAL row_security = off")
        .execute(&mut *tx)
        .await
        .unwrap();
    let region_id: Uuid =
        sqlx::query_scalar("INSERT INTO regions (name, org_id) VALUES ($1, $2) RETURNING id")
            .bind(format!("Region {}", Uuid::new_v4()))
            .bind(org_uuid)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    let branch_id: Uuid = sqlx::query_scalar(
        "INSERT INTO branches (region_id, name, org_id) VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(region_id)
    .bind(format!("Branch {}", Uuid::new_v4()))
    .bind(org_uuid)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let (actor, target) = (UserId::new(), UserId::new());
    for user in [actor, target] {
        sqlx::query(
            "INSERT INTO users (id, display_name, roles, org_id, is_active) \
             VALUES ($1, $2, ARRAY['ADMIN']::text[], $3, true)",
        )
        .bind(user.as_uuid())
        .bind(format!("User {}", user.as_uuid()))
        .bind(org_uuid)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();

    let employee_id = Uuid::new_v4();
    let mut def = owner_pool.begin().await.unwrap();
    sqlx::query("SET LOCAL ROLE console_leave_definer")
        .execute(&mut *def)
        .await
        .unwrap();
    sqlx::query("SELECT set_config('app.current_org', $1, true)")
        .bind(org_uuid.to_string())
        .execute(&mut *def)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO employees \
         (id, org_id, company, name, source_filename, source_sheet, source_row, source_key, \
          leave_accrued, leave_used, leave_remaining, identity_review_required) \
         VALUES ($1, $2, 'SAE', $3, 'roster.xlsx', 'Sheet1', 1, $4, 15.0, 2.0, 13.0, false)",
    )
    .bind(employee_id)
    .bind(org_uuid)
    .bind(format!("Employee {employee_id}"))
    .bind(format!("emp-{employee_id}"))
    .execute(&mut *def)
    .await
    .unwrap();
    def.commit().await.unwrap();

    sqlx::query("UPDATE users SET employee_id = $2 WHERE id = $1 AND org_id = $3")
        .bind(target.as_uuid())
        .bind(employee_id)
        .bind(org_uuid)
        .execute(owner_pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO user_branches (user_id, branch_id, org_id) VALUES ($1, $2, $3)")
        .bind(target.as_uuid())
        .bind(branch_id)
        .bind(org_uuid)
        .execute(owner_pool)
        .await
        .unwrap();
    Fixture {
        org,
        branch_id,
        actor,
        target,
        employee_id,
    }
}

async fn seed_legacy_notice(rt: &PgPool, fx: &Fixture, source_id: &str) -> Uuid {
    let doc_id = Uuid::new_v4();
    let mut tx = rt.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_org', $1, true)")
        .bind(fx.org.as_uuid().to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO inbox_docs \
         (id, org_id, recipient_user_id, kind, notice_type, title, payload, \
          legal_basis, source_kind, source_id, dedup_key) \
         VALUES ($1, $2, $3, 'legal_notice', 'leave_promotion', 'Statutory notice', \
                 '{\"round\":1,\"leave_period_end\":\"2026-12-31\"}'::jsonb, \
                 'LSA Art. 61', 'leave_promotion', $4, $4)",
    )
    .bind(doc_id)
    .bind(fx.org.as_uuid())
    .bind(fx.target.as_uuid())
    .bind(source_id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    doc_id
}

async fn legacy_insert(rt: &PgPool, fx: &Fixture, inbox_doc_id: Uuid) -> Option<Uuid> {
    let mut tx = rt.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_org', $1, true)")
        .bind(fx.org.as_uuid().to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    let inserted: Option<Uuid> = sqlx::query_scalar(LEGACY_PROMOTION_INSERT_SQL)
        .bind(Uuid::new_v4())
        .bind(fx.branch_id)
        .bind(fx.target.as_uuid())
        .bind(fx.employee_id)
        .bind("promotion")
        .bind(1_i16)
        .bind(inbox_doc_id)
        .bind("LSA Art. 61")
        .bind(fx.actor.as_uuid())
        .fetch_optional(&mut *tx)
        .await
        .expect("previous-release ON CONFLICT clause must never fail with 42P10");
    tx.commit().await.unwrap();
    inserted
}

impl Fixture {
    async fn push(
        &self,
        store: &PgLeaveStore,
        round: i16,
        end: Date,
        at: OffsetDateTime,
        dates: Vec<Date>,
    ) -> Result<
        console_leave_application::StatutoryPushView,
        console_leave_adapter_postgres::PgLeaveError,
    > {
        console_platform_request_context::scope_org(
            self.org,
            store.statutory_push(StatutoryPushCommand {
                actor: self.actor,
                branch_id: self.branch_id,
                target_user_id: self.target,
                target_employee_id: self.employee_id,
                target_name: "Test Worker".to_owned(),
                kind: PromotionKind::Promotion,
                round,
                track: PromotionTrack::Annual,
                leave_period_end: end,
                designated_dates: dates,
                trace: TraceContext::generate(),
                occurred_at: at,
            }),
        )
        .await
    }
}

async fn inbox_doc_count(owner_pool: &PgPool, recipient: UserId) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM inbox_docs WHERE recipient_user_id = $1")
        .bind(recipient.as_uuid())
        .fetch_one(owner_pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn previous_release_insert_and_current_release_reconcile_across_rollout(owner_pool: PgPool) {
    grant_console_rt(
        &owner_pool,
        &[
            "GRANT SELECT, INSERT, UPDATE ON leave_promotions TO console_rt",
            "GRANT SELECT, INSERT, UPDATE ON inbox_docs TO console_rt",
            "GRANT SELECT, INSERT ON audit_events TO console_rt",
            "GRANT SELECT ON employees TO console_rt",
            "GRANT SELECT ON users TO console_rt",
            "GRANT SELECT ON user_branches TO console_rt",
            "GRANT SELECT ON branches TO console_rt",
            "GRANT SELECT ON organizations TO console_rt",
        ],
    )
    .await;
    let rt = runtime_role_pool(&owner_pool).await;
    let store = PgLeaveStore::new(rt.clone(), Arc::new(PgInboxStore::new(rt.clone())));
    let fx = seed_fixture(&owner_pool).await;

    let (p26, p27) = (date!(2026 - 12 - 31), date!(2027 - 12 - 31));
    let source_2026 = format!("leave-promotion-{}-r1-annual-2026-12-31", fx.employee_id);
    let legacy_doc = seed_legacy_notice(&rt, &fx, &source_2026).await;

    // 1. Exact previous-release INSERT succeeds on first write and returns None on duplicate.
    let first = legacy_insert(&rt, &fx, legacy_doc).await.unwrap();
    assert!(legacy_insert(&rt, &fx, legacy_doc).await.is_none());
    let mut tx = owner_pool.begin().await.unwrap();
    sqlx::query("SET LOCAL row_security = off")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("UPDATE leave_promotions SET created_at = $1 WHERE id = $2")
        .bind(datetime!(2026-07-01 10:00:00 +9))
        .bind(first)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    // 2a. Same-period replay reconciles idempotently with the previous-release row.
    let replay = fx
        .push(&store, 1, p26, datetime!(2026-07-02 10:00:00 +9), vec![])
        .await
        .unwrap();
    assert_eq!(
        (*replay.id.as_uuid(), replay.inbox_doc_id),
        (first, legacy_doc)
    );
    assert_eq!(inbox_doc_count(&owner_pool, fx.target).await, 1);

    // 2b. Round 2 accepts the previous-release round 1 row as a valid predecessor.
    let r2 = fx
        .push(
            &store,
            2,
            p26,
            datetime!(2026-10-31 10:00:00 +9),
            vec![date!(2026 - 12 - 23)],
        )
        .await
        .unwrap();
    assert_eq!(r2.round, 2);
    assert_eq!(inbox_doc_count(&owner_pool, fx.target).await, 2);

    // 2c. Different period against the previous-release row fails closed with Conflict.
    let diff = fx
        .push(&store, 1, p27, datetime!(2027-07-01 10:00:00 +9), vec![])
        .await
        .unwrap_err();
    assert_eq!(diff.kind(), ErrorKind::Conflict);
    assert!(
        matches!(
            &diff,
            console_leave_adapter_postgres::PgLeaveError::Domain(err)
                if err.code == Some("leave.promotion.period_slot_occupied")
                    && !err.message.contains("leave_promotions_org_id")
        ),
        "expected stable period_slot_occupied code without raw constraint name, got {diff:?}"
    );
    assert_eq!(inbox_doc_count(&owner_pool, fx.target).await, 2);

    // 3. Period-populated row fails closed while legacy constraint exists, then permits
    //    multi-period writes once a follow-up contract migration retires that constraint.
    let fx2 = seed_fixture(&owner_pool).await;
    let first_new = fx2
        .push(&store, 1, p26, datetime!(2026-07-01 10:00:00 +9), vec![])
        .await
        .unwrap();
    let blocked = fx2
        .push(&store, 1, p27, datetime!(2027-07-01 10:00:00 +9), vec![])
        .await
        .unwrap_err();
    assert_eq!(blocked.kind(), ErrorKind::Conflict);
    assert!(
        matches!(
            &blocked,
            console_leave_adapter_postgres::PgLeaveError::Domain(err)
                if err.code == Some("leave.promotion.period_slot_occupied")
                    && !err.message.contains("leave_promotions_org_id")
        ),
        "expected stable period_slot_occupied code without raw constraint name, got {blocked:?}"
    );
    assert_eq!(inbox_doc_count(&owner_pool, fx2.target).await, 1);

    sqlx::query(
        "ALTER TABLE leave_promotions \
         DROP CONSTRAINT leave_promotions_org_id_target_employee_id_kind_round_key",
    )
    .execute(&owner_pool)
    .await
    .unwrap();
    let allowed = fx2
        .push(&store, 1, p27, datetime!(2027-07-01 10:00:00 +9), vec![])
        .await
        .unwrap();
    assert_ne!(allowed.id, first_new.id);
    assert_ne!(allowed.inbox_doc_id, first_new.inbox_doc_id);
}
