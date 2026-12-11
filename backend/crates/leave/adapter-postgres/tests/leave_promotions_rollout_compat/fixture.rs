// SPDX-License-Identifier: LicenseRef-Proprietary
use console_kernel_core::{OrgId, TraceContext, UserId};
use console_leave_adapter_postgres::PgLeaveStore;
use console_leave_application::StatutoryPushCommand;
use console_leave_domain::{PromotionKind, PromotionTrack};
use sqlx::PgPool;
use time::{Date, OffsetDateTime};
use uuid::Uuid;

const LEGACY_PROMOTION_INSERT_SQL: &str = "INSERT INTO leave_promotions \
    (id, org_id, branch_id, target_user_id, target_employee_id, kind, round, \
     inbox_doc_id, legal_basis, created_by) \
    VALUES ($1, NULLIF(current_setting('app.current_org', true), '')::uuid, \
            $2, $3, $4, $5, $6, $7, $8, $9) \
    ON CONFLICT (org_id, target_employee_id, kind, round) DO NOTHING \
    RETURNING id";

pub(super) struct Fixture {
    pub(super) org: OrgId,
    pub(super) branch_id: Uuid,
    pub(super) actor: UserId,
    pub(super) target: UserId,
    pub(super) employee_id: Uuid,
}

pub(super) async fn seed_fixture(owner_pool: &PgPool) -> Fixture {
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

pub(super) async fn seed_legacy_notice(rt: &PgPool, fx: &Fixture, source_id: &str) -> Uuid {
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

pub(super) async fn legacy_insert(rt: &PgPool, fx: &Fixture, inbox_doc_id: Uuid) -> Option<Uuid> {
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
    pub(super) async fn push(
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

pub(super) async fn inbox_doc_count(owner_pool: &PgPool, recipient: UserId) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM inbox_docs WHERE recipient_user_id = $1")
        .bind(recipient.as_uuid())
        .fetch_one(owner_pool)
        .await
        .unwrap()
}
