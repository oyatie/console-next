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

#[path = "leave_promotions_rollout_compat/fixture.rs"]
mod fixture;

use std::sync::Arc;

use console_inbox_adapter_postgres::PgInboxStore;
use console_kernel_core::ErrorKind;
use console_leave_adapter_postgres::PgLeaveStore;
use console_platform_test_support::{grant_console_rt, runtime_role_pool};
use fixture::{inbox_doc_count, legacy_insert, seed_fixture, seed_legacy_notice};
use sqlx::PgPool;
use time::macros::{date, datetime};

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
