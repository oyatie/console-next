// SPDX-License-Identifier: LicenseRef-Proprietary
//! Comments on an action inbox item (`/api/v1/me/action-inbox/items/{id}/comments`).
//! Access is verified through the caller's own inbox resolution so another person's item or an
//! unknown item always answers 404. Supports caller-supplied idempotency keys and author/erasure
//! redaction.

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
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

#[path = "comments_redact.rs"]
pub(super) mod redact;

const LIMIT: i64 = 200;
const MAX_BODY_CHARS: usize = 2000;
const MAX_IDEMPOTENCY_KEY_CHARS: usize = 128;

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
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "time::serde::rfc3339::option"
    )]
    pub redacted_at: Option<OffsetDateTime>,
}

#[derive(Debug, Serialize)]
pub(super) struct InboxCommentsPage {
    pub items: Vec<InboxComment>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CreateCommentBody {
    pub body: String,
    #[serde(default)]
    pub idempotency_key: Option<String>,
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

fn normalize_idempotency_key(
    headers: &HeaderMap,
    body_key: Option<&str>,
) -> Result<Option<String>, KernelError> {
    let header_key = match headers.get("idempotency-key") {
        None => None,
        Some(value) => {
            let text = value.to_str().map_err(|_| {
                KernelError::validation("Idempotency-Key must be valid UTF-8")
                    .with_code("comment_idempotency_key_invalid")
            })?;
            Some(text)
        }
    };
    let clean = |raw: &str| -> Result<String, KernelError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.chars().count() > MAX_IDEMPOTENCY_KEY_CHARS {
            return Err(KernelError::validation(
                "idempotency_key must be between 1 and 128 characters",
            )
            .with_code("comment_idempotency_key_invalid")
            .with_field("idempotency_key"));
        }
        Ok(trimmed.to_owned())
    };
    match (
        header_key.map(clean).transpose()?,
        body_key.map(clean).transpose()?,
    ) {
        (Some(h), Some(b)) if h != b => Err(KernelError::validation(
            "Idempotency-Key header and body idempotency_key must match",
        )
        .with_code("comment_idempotency_key_mismatch")
        .with_field("idempotency_key")),
        (Some(k), _) | (None, Some(k)) => Ok(Some(k)),
        (None, None) => Ok(None),
    }
}

/// The item's link kind once the caller's own inbox holds the item.
pub(super) async fn verify_item_access(
    state: &ActionInboxState,
    principal: &Principal,
    id: &str,
) -> Result<String, InboxError> {
    match resolve(state, principal, id, false).await? {
        Resolved::Found(item) => Ok(item["links"][0]["kind"]
            .as_str()
            .unwrap_or_default()
            .to_owned()),
        Resolved::Missing => Err(KernelError::not_found("no such inbox item")
            .with_code("inbox_item_not_found")
            .into()),
        Resolved::Unavailable => Err(KernelError::unavailable("inbox sources unavailable").into()),
    }
}

type CommentRow = (
    Uuid,
    String,
    Uuid,
    Option<String>,
    String,
    OffsetDateTime,
    Option<OffsetDateTime>,
);

pub(super) fn row_to_comment(row: CommentRow) -> InboxComment {
    let (id, item_id, author_id, author_name, body, created_at, redacted_at) = row;
    InboxComment {
        id,
        item_id,
        author_id,
        author_name,
        body,
        created_at,
        redacted_at,
    }
}

pub(super) async fn list(
    State(state): State<ActionInboxState>,
    Extension(principal): Extension<Principal>,
    Path(id): Path<String>,
) -> Result<Json<InboxCommentsPage>, InboxError> {
    let link_kind = verify_item_access(&state, &principal, &id).await?;
    let (org, user) = (principal.org_id, principal.user_id);
    let viewer = *user.as_uuid();
    let item_id = id.clone();
    let rows: Vec<CommentRow> = with_org_conn::<_, _, DbError>(&state.pool, org, move |tx| {
        Box::pin(async move {
            let conceal =
                super::super::activity::concealed(tx, org, user, &link_kind).await;
            let rows: Vec<CommentRow> = sqlx::query_as(
                "SELECT c.id, c.item_id, c.author_id, p.display_name, c.body, c.created_at, c.redacted_at \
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
            .await?;
            // The wire needs an author id, so another participant reads as the nil account.
            Ok(rows
                .into_iter()
                .map(|(id, item, author, name, body, at, redacted)| {
                    if conceal && author != viewer {
                        (id, item, Uuid::nil(), None, body, at, redacted)
                    } else {
                        (id, item, author, name, body, at, redacted)
                    }
                })
                .collect())
        })
    })
    .await
    .map_err(|error| KernelError::internal(format!("comment read: {error:?}")))?;

    Ok(Json(InboxCommentsPage {
        items: rows.into_iter().map(row_to_comment).collect(),
    }))
}

enum CreateOutcome {
    Created(InboxComment),
    Replayed(InboxComment),
    IdempotencyConflict,
}

// console-gate: state-changing-handler
pub(super) async fn create(
    State(state): State<ActionInboxState>,
    Extension(principal): Extension<Principal>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(payload): Json<CreateCommentBody>,
) -> Result<(StatusCode, Json<InboxComment>), InboxError> {
    let body = normalize_body(&payload.body)?;
    let idem_key = normalize_idempotency_key(&headers, payload.idempotency_key.as_deref())?;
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
    let outcome = with_audit::<_, _, DbError>(&state.pool, event, move |tx| {
        Box::pin(async move {
            let inserted: Option<OffsetDateTime> = sqlx::query_scalar(
                "INSERT INTO action_inbox_comments \
                 (id, org_id, item_id, author_id, body, idempotency_key) \
                 VALUES ($1, $2, $3, $4, $5, $6) \
                 ON CONFLICT (org_id, item_id, author_id, idempotency_key) DO NOTHING \
                 RETURNING created_at",
            )
            .bind(comment_id)
            .bind(org.as_uuid())
            .bind(&item_id)
            .bind(author.as_uuid())
            .bind(&body_insert)
            .bind(&idem_key)
            .fetch_optional(tx.as_mut())
            .await?;
            let author_name: Option<String> = sqlx::query_scalar(
                "SELECT display_name FROM person_accounts_current WHERE org_id = $1 AND id = $2",
            )
            .bind(org.as_uuid())
            .bind(author.as_uuid())
            .fetch_optional(tx.as_mut())
            .await?;
            if let Some(created_at) = inserted {
                return Ok(CreateOutcome::Created(InboxComment {
                    id: comment_id,
                    item_id,
                    author_id: *author.as_uuid(),
                    author_name,
                    body: body_insert,
                    created_at,
                    redacted_at: None,
                }));
            }
            let existing: CommentRow = sqlx::query_as(
                "SELECT c.id, c.item_id, c.author_id, p.display_name, c.body, c.created_at, c.redacted_at \
                 FROM action_inbox_comments c \
                 LEFT JOIN person_accounts_current p ON p.org_id = c.org_id AND p.id = c.author_id \
                 WHERE c.org_id = $1 AND c.item_id = $2 AND c.author_id = $3 AND c.idempotency_key = $4",
            )
            .bind(org.as_uuid())
            .bind(&item_id)
            .bind(author.as_uuid())
            .bind(&idem_key)
            .fetch_one(tx.as_mut())
            .await?;
            let comment = row_to_comment(existing);
            if comment.body == body_insert && comment.redacted_at.is_none() {
                Ok(CreateOutcome::Replayed(comment))
            } else {
                Ok(CreateOutcome::IdempotencyConflict)
            }
        })
    })
    .await
    .map_err(|error| KernelError::internal(format!("comment write: {error:?}")))?;

    match outcome {
        CreateOutcome::Created(comment) => Ok((StatusCode::CREATED, Json(comment))),
        CreateOutcome::Replayed(comment) => Ok((StatusCode::OK, Json(comment))),
        CreateOutcome::IdempotencyConflict => Err(KernelError::conflict(
            "idempotency_key was already used for a different comment body",
        )
        .with_code("comment_idempotency_conflict")
        .into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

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

    #[test]
    fn normalizes_idempotency_key_from_header_or_body_and_rejects_mismatch() {
        let mut headers = HeaderMap::new();
        assert_eq!(normalize_idempotency_key(&headers, None).unwrap(), None);
        assert_eq!(
            normalize_idempotency_key(&headers, Some("  key-1  ")).unwrap(),
            Some("key-1".to_owned())
        );
        headers.insert("idempotency-key", HeaderValue::from_static("key-1"));
        assert_eq!(
            normalize_idempotency_key(&headers, Some("key-1")).unwrap(),
            Some("key-1".to_owned())
        );
        assert_eq!(
            normalize_idempotency_key(&headers, Some("key-2"))
                .unwrap_err()
                .code,
            Some("comment_idempotency_key_mismatch")
        );
        assert_eq!(
            normalize_idempotency_key(&HeaderMap::new(), Some("   "))
                .unwrap_err()
                .code,
            Some("comment_idempotency_key_invalid")
        );
    }
}
