// SPDX-License-Identifier: LicenseRef-Proprietary
use super::{DbError, KernelError, internal};
use serde::Serialize;
use sqlx::{Postgres, Row, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

/// Effective policy and its last executed receipt. No ticket content is loaded here.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SupportRetentionReview {
    pub status: String,
    pub disposition: Option<String>,
    pub trigger_event: Option<String>,
    pub days: Option<i64>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub due_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub applied_at: Option<OffsetDateTime>,
    pub applied_disposition: Option<String>,
}

pub async fn support_retention_review(
    tx: &mut Transaction<'_, Postgres>,
    ticket_id: Uuid,
) -> Result<SupportRetentionReview, DbError> {
    let query = "SELECT coalesce(p.review_status,CASE WHEN r.disposition='SUPPORT_ERASE_TICKET' THEN 'APPLIED' ELSE 'UNCONFIGURED' END) AS status,
        coalesce(p.disposition,r.disposition) AS disposition,coalesce(p.trigger_event,r.trigger_event) AS trigger_event,
        coalesce(p.days,r.retention_days) AS days,coalesce(p.due_at,r.due_at) AS due_at,r.applied_at,r.disposition AS applied_disposition
        FROM (SELECT 1) base LEFT JOIN support_retention_review($1) p ON true
        LEFT JOIN LATERAL (SELECT disposition,trigger_event,retention_days,due_at,applied_at FROM support_disposition_receipts
            WHERE ticket_id=$1 ORDER BY applied_at DESC LIMIT 1) r ON true";
    let row = sqlx::query(query)
        .bind(ticket_id)
        .fetch_one(tx.as_mut())
        .await
        .map_err(DbError::Sqlx)?;
    Ok(SupportRetentionReview {
        status: row.try_get("status")?,
        disposition: row.try_get("disposition")?,
        trigger_event: row.try_get("trigger_event")?,
        days: row.try_get("days")?,
        due_at: row.try_get("due_at")?,
        applied_at: row.try_get("applied_at")?,
        applied_disposition: row.try_get("applied_disposition")?,
    })
}

pub(super) async fn require_disposition(
    tx: &mut Transaction<'_, Postgres>,
    id: Uuid,
    next: &str,
) -> Result<(), KernelError> {
    let query = "SELECT EXISTS(SELECT 1 FROM support_retention_review($1)
                 WHERE review_status='ELIGIBLE' AND next_state=$2)";
    let eligible: bool = sqlx::query_scalar(query)
        .bind(id)
        .bind(next)
        .fetch_one(tx.as_mut())
        .await
        .map_err(|error| internal(DbError::Sqlx(error)))?;
    if !eligible {
        return Err(KernelError::conflict(
            "the approved support retention policy, service status or hold prevents this disposition",
        ));
    }
    Ok(())
}
