// SPDX-License-Identifier: LicenseRef-Proprietary
//! Append-only comments on an action inbox item (`/api/v1/me/action-inbox/items/{id}/comments`).
//! Access is verified through the caller's own inbox resolution so another person's item or an
//! unknown item always answers 404.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::{Extension, Json};
use console_kernel_core::{AuditAction, AuditEvent, KernelError};
use console_platform_authz::Principal;
use console_platform_db::{DbError, with_audit, with_org_conn};
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::OffsetDateTime;
use uuid::Uuid;

use super::super::activity::{Resolved, resolve};
use super::super::{ActionInboxState, error::InboxError};

const LIMIT: i64 = 200;
const MAX_BODY_CHARS: usize = 2000;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub(super) struct InboxComment {
    pub id: Uuid,
    pub item_id: String,
    pub author_id: Uuid,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author_name: Option<String>,
    pub body: String,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

#[derive(Debug, Serialize)]
pub(super) struct InboxCommentsPage {
    pub items: Vec<InboxComment>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CreateCommentBody {
    pub body: String,
}

fn normalize_body(raw: &str) -> Result<String, KernelError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(KernelError::validation("comment body must not be empty")
            .with_code("comment_body_required")
            .with_field("body"));
    }
    if trimmed.chars().count() > MAX_BODY_CHARS {
        return Err(
            KernelError::validation("comment body exceeds 2000 characters")
                .with_code("comment_body_too_long")
                .with_field("body"),
        );
    }
    Ok(trimmed.to_owned())
}

async fn verify_item_access(
    state: &ActionInboxState,
    principal: &Principal,
    id: &str,
) -> Result<(), InboxError> {
    match resolve(state, principal, id, false).await? {
        Resolved::Found(_) => Ok(()),
        Resolved::Missing => Err(KernelError::not_found("no such inbox item")
            .with_code("inbox_item_not_found")
            .into()),
        Resolved::Unavailable => Err(KernelError::unavailable("inbox sources unavailable").into()),
    }
}

pub(super) async fn list(
    State(state): State<ActionInboxState>,
    Extension(principal): Extension<Principal>,
    Path(id): Path<String>,
) -> Result<Json<InboxCommentsPage>, InboxError> {
    verify_item_access(&state, &principal, &id).await?;
    let org = principal.org_id;
    let item_id = id.clone();
    let rows: Vec<(Uuid, String, Uuid, Option<String>, String, OffsetDateTime)> =
        with_org_conn::<_, _, DbError>(&state.pool, org, move |tx| {
            Box::pin(async move {
                Ok(sqlx::query_as(
                    "SELECT c.id, c.item_id, c.author_id, p.display_name, c.body, c.created_at \
                     FROM action_inbox_comments c \
                     LEFT JOIN person_accounts_current p ON p.org_id = c.org_id AND p.id = c.author_id \
                     WHERE c.org_id = $1 AND c.item_id = $2 \
                     ORDER BY c.created_at ASC, c.id ASC \
                     LIMIT $3",
                )
                .bind(org.as_uuid())
                .bind(&item_id)
                .bind(LIMIT)
                .fetch_all(tx.as_mut())
                .await?)
            })
        })
        .await
        .map_err(|error| KernelError::internal(format!("comment read: {error:?}")))?;

    Ok(Json(InboxCommentsPage {
        items: rows
            .into_iter()
            .map(
                |(comment_id, item_id, author_id, author_name, body, created_at)| InboxComment {
                    id: comment_id,
                    item_id,
                    author_id,
                    author_name,
                    body,
                    created_at,
                },
            )
            .collect(),
    }))
}

// console-gate: state-changing-handler
pub(super) async fn create(
    State(state): State<ActionInboxState>,
    Extension(principal): Extension<Principal>,
    Path(id): Path<String>,
    Json(payload): Json<CreateCommentBody>,
) -> Result<(StatusCode, Json<InboxComment>), InboxError> {
    let body = normalize_body(&payload.body)?;
    verify_item_access(&state, &principal, &id).await?;
    let now: OffsetDateTime = sqlx::query_scalar("SELECT clock_timestamp()")
        .fetch_one(&state.pool)
        .await
        .map_err(|error| KernelError::internal(format!("comment clock: {error}")))?;
    let comment_id = Uuid::new_v4();
    let org = principal.org_id;
    let author = principal.user_id;
    let event = AuditEvent::new(
        Some(author),
        AuditAction::new("action_inbox.comment.create")?,
        "action_inbox_comments",
        &id,
        crate::telemetry::current_trace_context(),
        now,
    )
    .with_org(org)
    .with_snapshots(
        None,
        Some(json!({ "comment_id": comment_id, "body_len": body.chars().count() })),
    );

    let item_id = id.clone();
    let body_insert = body.clone();
    let (created_at, author_name): (OffsetDateTime, Option<String>) =
        with_audit::<_, _, DbError>(&state.pool, event, move |tx| {
            Box::pin(async move {
                let created_at: OffsetDateTime = sqlx::query_scalar(
                    "INSERT INTO action_inbox_comments (id, org_id, item_id, author_id, body) \
                     VALUES ($1, $2, $3, $4, $5) \
                     RETURNING created_at",
                )
                .bind(comment_id)
                .bind(org.as_uuid())
                .bind(&item_id)
                .bind(author.as_uuid())
                .bind(&body_insert)
                .fetch_one(tx.as_mut())
                .await?;
                let author_name: Option<String> = sqlx::query_scalar(
                    "SELECT display_name FROM person_accounts_current WHERE org_id = $1 AND id = $2",
                )
                .bind(org.as_uuid())
                .bind(author.as_uuid())
                .fetch_optional(tx.as_mut())
                .await?;
                Ok((created_at, author_name))
            })
        })
        .await
        .map_err(|error| KernelError::internal(format!("comment write: {error:?}")))?;

    Ok((
        StatusCode::CREATED,
        Json(InboxComment {
            id: comment_id,
            item_id: id,
            author_id: *author.as_uuid(),
            author_name,
            body,
            created_at,
        }),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_empty_and_whitespace_comments() {
        assert_eq!(
            normalize_body("   \n\t ").unwrap_err().code,
            Some("comment_body_required")
        );
    }

    #[test]
    fn accepts_trimmed_and_max_length_comments() {
        assert_eq!(
            normalize_body("  confirmed with payroll  ").unwrap(),
            "confirmed with payroll"
        );
        let max_body = "a".repeat(MAX_BODY_CHARS);
        assert_eq!(
            normalize_body(&max_body).unwrap().chars().count(),
            MAX_BODY_CHARS
        );
    }

    #[test]
    fn rejects_overlong_comments() {
        let too_long = "a".repeat(MAX_BODY_CHARS + 1);
        assert_eq!(
            normalize_body(&too_long).unwrap_err().code,
            Some("comment_body_too_long")
        );
    }
}
