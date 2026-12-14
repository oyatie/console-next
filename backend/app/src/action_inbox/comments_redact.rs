// SPDX-License-Identifier: LicenseRef-Proprietary
//! Author redaction and privacy erasure helpers for action inbox comments.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::{Extension, Json};
use console_kernel_core::{AuditAction, AuditEvent, KernelError, OrgId, UserId};
use console_platform_authz::Principal;
use console_platform_db::{DbError, with_audit};
use serde_json::json;
use sqlx::{Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use super::super::super::{ActionInboxState, error::InboxError};
use super::{CommentRow, InboxComment, row_to_comment, verify_item_access};

/// Replacement text persisted when an action inbox comment is redacted or erased.
pub(crate) const REDACTED_COMMENT_BODY: &str = "[redacted]";

/// Redacts all unredacted comments authored by `author_id` within `org` (for privacy erasure).
#[allow(dead_code)]
pub(crate) async fn redact_author_comments_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    author_id: UserId,
    actor_id: UserId,
) -> Result<u64, sqlx::Error> {
    let result = sqlx::query(
        "UPDATE action_inbox_comments \
         SET body = $1, redacted_at = COALESCE(redacted_at, now()), redacted_by = COALESCE(redacted_by, $2) \
         WHERE org_id = $3 AND author_id = $4 AND redacted_at IS NULL",
    )
    .bind(REDACTED_COMMENT_BODY)
    .bind(actor_id.as_uuid())
    .bind(org.as_uuid())
    .bind(author_id.as_uuid())
    .execute(tx.as_mut())
    .await?;
    Ok(result.rows_affected())
}

// console-gate: state-changing-handler
pub(in crate::action_inbox::tabs) async fn remove(
    State(state): State<ActionInboxState>,
    Extension(principal): Extension<Principal>,
    Path((id, comment_id)): Path<(String, Uuid)>,
) -> Result<(StatusCode, Json<InboxComment>), InboxError> {
    verify_item_access(&state, &principal, &id).await?;
    let now: OffsetDateTime = sqlx::query_scalar("SELECT clock_timestamp()")
        .fetch_one(&state.pool)
        .await
        .map_err(|error| KernelError::internal(format!("comment clock: {error}")))?;
    let org = principal.org_id;
    let author = principal.user_id;
    let event = AuditEvent::new(
        Some(author),
        AuditAction::new("action_inbox.comment.redact")?,
        "action_inbox_comments",
        &id,
        crate::telemetry::current_trace_context(),
        now,
    )
    .with_org(org)
    .with_snapshots(None, Some(json!({ "comment_id": comment_id })));

    let item_id = id.clone();
    let updated: Option<CommentRow> = with_audit::<_, _, DbError>(&state.pool, event, move |tx| {
        Box::pin(async move {
            Ok(sqlx::query_as(
                "UPDATE action_inbox_comments c \
                 SET body = $1, \
                     redacted_at = COALESCE(c.redacted_at, now()), \
                     redacted_by = COALESCE(c.redacted_by, $2) \
                 FROM (SELECT $2::uuid AS actor_id) a \
                 LEFT JOIN person_accounts_current p ON p.org_id = $3 AND p.id = a.actor_id \
                 WHERE c.org_id = $3 AND c.item_id = $4 AND c.id = $5 AND c.author_id = $2 \
                 RETURNING c.id, c.item_id, c.author_id, p.display_name, c.body, c.created_at, c.redacted_at",
            )
            .bind(REDACTED_COMMENT_BODY)
            .bind(author.as_uuid())
            .bind(org.as_uuid())
            .bind(&item_id)
            .bind(comment_id)
            .fetch_optional(tx.as_mut())
            .await?)
        })
    })
    .await
    .map_err(|error| KernelError::internal(format!("comment redact: {error:?}")))?;

    let row = updated.ok_or_else(|| {
        KernelError::not_found("no such comment authored by caller")
            .with_code("inbox_comment_not_found")
    })?;
    Ok((StatusCode::OK, Json(row_to_comment(row))))
}
