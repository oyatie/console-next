// SPDX-License-Identifier: LicenseRef-Proprietary
use console_kernel_core::{AuditEvent, Date, KernelError, LeavePromotionId, OrgId, UserId};
use console_leave_domain::PromotionTrack;
use console_platform_db::{with_audit, with_org_conn};
use console_platform_request_context::current_org;
use sqlx::Row;

use crate::{PgLeaveError, PgLeaveStore};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PromotionInsert {
    Inserted,
    Duplicate,
}

#[derive(Debug, Clone)]
pub(crate) struct PromotionRecord {
    pub(crate) id: LeavePromotionId,
    pub(crate) inbox_doc_id: uuid::Uuid,
    /// The KST date the notice was served — the anchor for the reply window
    /// and ordering checks.
    pub(crate) served_on: Date,
    /// The delivered notice's `source_id`, encoding the annual leave use period.
    pub(crate) source_id: Option<String>,
    /// The delivered notice's payload — the round-2 designation is read back
    /// from here rather than restated by the refusal's caller.
    pub(crate) payload: serde_json::Value,
}

pub(super) struct InsertPromotionRow<'a> {
    pub id: LeavePromotionId,
    pub branch_id: uuid::Uuid,
    pub target_user_id: uuid::Uuid,
    pub target_employee_id: uuid::Uuid,
    pub kind: &'a str,
    pub round: i16,
    pub track: &'a str,
    pub leave_period_end: Date,
    pub inbox_doc_id: uuid::Uuid,
    pub legal_basis: &'a str,
    pub actor: uuid::Uuid,
}

impl PgLeaveStore {
    /// Verify the statutory-push target is the employee linked to the target
    /// user and that the user is assigned to the branch being managed.
    pub async fn verify_statutory_push_target(
        &self,
        branch_id: uuid::Uuid,
        target_user_id: UserId,
        target_employee_id: uuid::Uuid,
    ) -> Result<(), PgLeaveError> {
        let org = current_org().map_err(KernelError::from)?;
        let user_id = *target_user_id.as_uuid();
        let matches_target = with_org_conn::<_, _, PgLeaveError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                Ok(sqlx::query_scalar::<_, bool>(
                    "SELECT EXISTS(
                         SELECT 1
                         FROM users u
                         JOIN user_branches ub
                           ON ub.user_id = u.id
                          AND ub.org_id = u.org_id
                         JOIN employees e
                           ON e.id = u.employee_id
                          AND e.org_id = u.org_id
                         WHERE u.id = $1
                           AND u.employee_id = $2
                           AND ub.branch_id = $3
                           AND e.id = $2
                     )",
                )
                .bind(user_id)
                .bind(target_employee_id)
                .bind(branch_id)
                .fetch_one(tx.as_mut())
                .await?)
            })
        })
        .await?;

        if matches_target {
            Ok(())
        } else {
            Err(KernelError::forbidden(
                "statutory-push target user/employee must match and belong to the target branch",
            )
            .into())
        }
    }

    pub(super) async fn insert_promotion_row(
        &self,
        event: AuditEvent,
        row: InsertPromotionRow<'_>,
    ) -> Result<PromotionInsert, PgLeaveError> {
        let (kind, track, legal_basis) = (
            row.kind.to_owned(),
            row.track.to_owned(),
            row.legal_basis.to_owned(),
        );
        with_audit::<_, PromotionInsert, PgLeaveError>(&self.pool, event, move |tx| {
            Box::pin(async move {
                let inserted = sqlx::query(
                    "INSERT INTO leave_promotions \
                     (id, org_id, branch_id, target_user_id, target_employee_id, kind, round, \
                      track, leave_period_end, inbox_doc_id, legal_basis, created_by) \
                     VALUES ($1, NULLIF(current_setting('app.current_org', true), '')::uuid, \
                             $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) \
                     ON CONFLICT DO NOTHING \
                     RETURNING id",
                )
                .bind(row.id.as_uuid())
                .bind(row.branch_id)
                .bind(row.target_user_id)
                .bind(row.target_employee_id)
                .bind(kind)
                .bind(row.round)
                .bind(track)
                .bind(row.leave_period_end)
                .bind(row.inbox_doc_id)
                .bind(legal_basis)
                .bind(row.actor)
                .fetch_optional(tx.as_mut())
                .await?;
                Ok(match inserted {
                    Some(_) => PromotionInsert::Inserted,
                    None => PromotionInsert::Duplicate,
                })
            })
        })
        .await
    }

    pub(super) async fn unused_leave_days(
        &self,
        org: OrgId,
        target_employee_id: uuid::Uuid,
    ) -> Result<String, PgLeaveError> {
        let row = with_org_conn::<_, _, PgLeaveError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                Ok(sqlx::query_scalar::<_, Option<String>>(
                    "SELECT trim_scale(leave_remaining)::text FROM employees WHERE id = $1",
                )
                .bind(target_employee_id)
                .fetch_optional(tx.as_mut())
                .await?)
            })
        })
        .await?;
        match row {
            None => {
                Err(KernelError::not_found("target employee not found for leave promotion").into())
            }
            Some(None) => Err(KernelError::conflict(
                "대상 근로자의 미사용 연차 일수가 확정되지 않아 §61 통지를 발송할 수 \
                 없습니다 (근로기준법 제61조제1항제1호는 미사용 휴가 일수의 고지를 \
                 요구합니다)",
            )
            .into()),
            Some(Some(days)) => Ok(days),
        }
    }

    pub(super) async fn find_promotion(
        &self,
        org: OrgId,
        target_employee_id: uuid::Uuid,
        kind: &str,
        round: i16,
        track: PromotionTrack,
        leave_period_end: Date,
    ) -> Result<Option<PromotionRecord>, PgLeaveError> {
        let (kind, track) = (kind.to_owned(), track.as_str());
        let row = with_org_conn::<_, _, PgLeaveError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                Ok(sqlx::query(
                    "SELECT p.id, p.inbox_doc_id, \
                            (p.created_at AT TIME ZONE 'Asia/Seoul')::date AS served_on, \
                            d.source_id, d.payload \
                       FROM leave_promotions p \
                       JOIN inbox_docs d ON d.id = p.inbox_doc_id AND d.org_id = p.org_id \
                      WHERE p.target_employee_id = $1 AND p.kind = $2 AND p.round = $3 \
                        AND ((p.track = $4 AND p.leave_period_end = $5) \
                             OR (p.track IS NULL AND p.leave_period_end IS NULL)) \
                      ORDER BY (p.track IS NOT NULL) DESC, p.created_at DESC \
                      LIMIT 1",
                )
                .bind(target_employee_id)
                .bind(kind)
                .bind(round)
                .bind(track)
                .bind(leave_period_end)
                .fetch_optional(tx.as_mut())
                .await?)
            })
        })
        .await?;
        row.map(|row| {
            Ok(PromotionRecord {
                id: LeavePromotionId::from_uuid(row.try_get("id")?),
                inbox_doc_id: row.try_get("inbox_doc_id")?,
                served_on: row.try_get("served_on")?,
                source_id: row.try_get("source_id")?,
                payload: row.try_get("payload")?,
            })
        })
        .transpose()
    }

    pub(super) async fn legacy_promotion_slot_occupied(
        &self,
        org: OrgId,
        target_employee_id: uuid::Uuid,
        kind: &str,
        round: i16,
    ) -> Result<bool, PgLeaveError> {
        let kind = kind.to_owned();
        with_org_conn::<_, _, PgLeaveError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                Ok(sqlx::query_scalar::<_, bool>(
                    "SELECT EXISTS ( \
                         SELECT 1 \
                           FROM leave_promotions p \
                          WHERE p.target_employee_id = $1 \
                            AND p.kind = $2 \
                            AND p.round = $3 \
                            AND EXISTS ( \
                                SELECT 1 \
                                  FROM pg_constraint con \
                                  JOIN pg_class rel ON rel.oid = con.conrelid \
                                  JOIN pg_namespace nsp ON nsp.oid = rel.relnamespace \
                                 WHERE nsp.nspname = 'public' \
                                   AND rel.relname = 'leave_promotions' \
                                   AND con.conname = 'leave_promotions_org_id_target_employee_id_kind_round_key' \
                            ) \
                     )",
                )
                .bind(target_employee_id)
                .bind(kind)
                .bind(round)
                .fetch_one(tx.as_mut())
                .await?)
            })
        })
        .await
    }
}
