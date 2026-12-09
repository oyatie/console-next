// SPDX-License-Identifier: LicenseRef-Proprietary
//! Cursor-paginated SIEM audit export (`GET /api/v1/audit/export`) in JSONL or CSV.

use crate::error::AppError;
use crate::http::error::ApiError;
use crate::state::{AppState, DatabaseDependency};
use crate::telemetry::current_trace_context;
use axum::extract::{Extension, Query, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use console_kernel_core::{AuditAction, AuditEvent, BranchId, BranchScope};
use console_platform_authz::Principal;
use console_platform_db::with_audit;
use serde::Deserialize;
use serde_json::json;
use sqlx::{Postgres, QueryBuilder};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tracing::Instrument;
use uuid::Uuid;

use super::export_format::{AuditExportFormat, decode_cursor, encode_cursor, render_export};
use super::{AuditRecord, audit_event_branch, authorize_audit_read};

pub const AUDIT_EXPORT_ROUTE_PATH: &str = "/api/v1/audit/export";

const DEFAULT_EXPORT_LIMIT: i64 = 500;
const MAX_EXPORT_LIMIT: i64 = 1000;

#[derive(Debug, Deserialize, Clone)]
pub(crate) struct AuditExportQuery {
    format: Option<String>,
    limit: Option<i64>,
    cursor: Option<String>,
    target_type: Option<String>,
    target_id: Option<String>,
    actor: Option<Uuid>,
    trace_id: Option<String>,
    from: Option<String>,
    to: Option<String>,
}

#[derive(Debug, Clone)]
struct NormalizedExportQuery {
    format: AuditExportFormat,
    limit: i64,
    cursor: Option<(OffsetDateTime, Uuid)>,
    target_type: Option<String>,
    target_id: Option<String>,
    actor: Option<Uuid>,
    trace_id: Option<String>,
    from: Option<OffsetDateTime>,
    to: Option<OffsetDateTime>,
}

fn parse_rfc3339(raw: Option<String>, field: &str) -> Result<Option<OffsetDateTime>, ApiError> {
    match raw.map(|v| v.trim().to_owned()).filter(|v| !v.is_empty()) {
        None => Ok(None),
        Some(value) => OffsetDateTime::parse(&value, &Rfc3339)
            .map(Some)
            .map_err(|_| ApiError::validation(format!("{field} must be an RFC3339 timestamp"))),
    }
}

fn normalize_export_query(query: AuditExportQuery) -> Result<NormalizedExportQuery, ApiError> {
    let format = AuditExportFormat::parse(query.format.as_deref())?;
    let limit = query.limit.unwrap_or(DEFAULT_EXPORT_LIMIT);
    if !(1..=MAX_EXPORT_LIMIT).contains(&limit) {
        return Err(ApiError::validation(format!(
            "limit must be between 1 and {MAX_EXPORT_LIMIT}"
        )));
    }
    let cursor = query
        .cursor
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(decode_cursor)
        .transpose()?;
    let from = parse_rfc3339(query.from, "from")?;
    let to = parse_rfc3339(query.to, "to")?;
    if let (Some(f), Some(t)) = (from, to)
        && f > t
    {
        return Err(ApiError::validation("from must not be after to"));
    }
    let trim_opt = |v: Option<String>| v.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
    Ok(NormalizedExportQuery {
        format,
        limit,
        cursor,
        target_type: trim_opt(query.target_type),
        target_id: trim_opt(query.target_id),
        actor: query.actor,
        trace_id: trim_opt(query.trace_id),
        from,
        to,
    })
}

fn audit_export_event(
    principal: &Principal,
    branch_id: Option<BranchId>,
    query: &NormalizedExportQuery,
) -> Result<AuditEvent, ApiError> {
    let event = AuditEvent::new(
        Some(principal.user_id),
        AuditAction::new("audit.export").map_err(ApiError::from_kernel)?,
        "audit_log",
        query.format.as_str(),
        current_trace_context(),
        OffsetDateTime::now_utc(),
    )
    .with_org(principal.org_id)
    .with_snapshots(
        None,
        Some(json!({
            "format": query.format.as_str(),
            "limit": query.limit,
            "has_cursor": query.cursor.is_some(),
            "target_type": query.target_type,
            "has_target_id": query.target_id.is_some(),
            "has_actor": query.actor.is_some(),
            "has_trace_id": query.trace_id.is_some(),
            "has_from": query.from.is_some(),
            "has_to": query.to.is_some(),
        })),
    );
    Ok(match branch_id {
        Some(branch_id) => event.with_branch(branch_id),
        None => event,
    })
}

pub(crate) async fn audit_export(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Query(query): Query<AuditExportQuery>,
) -> Result<Response, ApiError> {
    let pool = match &state.database {
        DatabaseDependency::Postgres(pool) => pool,
        DatabaseDependency::NotConfigured => {
            return Err(ApiError::service_unavailable(
                "database is not configured for audit access",
            ));
        }
    };
    authorize_audit_read(&principal)?;
    let query = normalize_export_query(query)?;
    let branch_scope = principal.branch_scope.clone();
    let audit_event = audit_export_event(&principal, audit_event_branch(&branch_scope), &query)?;
    let format = query.format;
    let limit = query.limit;

    let mut items = with_audit::<_, Vec<AuditRecord>, AppError>(pool, audit_event, |tx| {
        Box::pin(async move {
            fetch_export_records(tx.as_mut(), branch_scope, query)
                .await
                .map_err(AppError::Database)
        })
    })
    .await
    .map_err(ApiError::from_app)?;

    let limit_usize = usize::try_from(limit).unwrap_or(usize::MAX);
    let has_more = items.len() > limit_usize;
    if has_more {
        items.truncate(limit_usize);
    }
    let next_cursor = if has_more {
        items
            .last()
            .map(|row| encode_cursor(row.occurred_at, row.id))
    } else {
        None
    };
    let count = items.len();
    let body = render_export(format, &items)?;
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(format.content_type()),
    );
    headers.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_static(format.content_disposition()),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        HeaderName::from_static("access-control-expose-headers"),
        HeaderValue::from_static("X-Next-Cursor, X-Export-Count"),
    );
    if let Ok(val) = HeaderValue::from_str(&count.to_string()) {
        headers.insert(HeaderName::from_static("x-export-count"), val);
    }
    if let Some(cursor) = next_cursor
        && let Ok(val) = HeaderValue::from_str(&cursor)
    {
        headers.insert(HeaderName::from_static("x-next-cursor"), val);
    }
    Ok((StatusCode::OK, headers, body).into_response())
}

async fn fetch_export_records(
    conn: &mut sqlx::PgConnection,
    branch_scope: BranchScope,
    query: NormalizedExportQuery,
) -> Result<Vec<AuditRecord>, sqlx::Error> {
    let mut builder = QueryBuilder::<Postgres>::new(
        r#"
        SELECT
            id, actor, action, target_type, target_id, branch_id,
            before_snap,
            CASE WHEN action = 'access_log_review.start'
                 THEN after_snap - 'evidence' - 'evidence_header' - 'chunk_ends'
                 ELSE after_snap END AS after_snap,
            ip, user_agent, auth_method, device,
            classification_badges, anomaly, reason,
            source, change_mode, reason_code, decision_snapshot, command_id,
            scope_ids, actor_kind, principal_type, session_id,
            outcome, actor_display, actor_employer, row_hash_version,
            trace_id::text AS trace_id,
            span_id::text AS span_id, occurred_at
        FROM ordinary_audit_register
        WHERE
        "#,
    );
    match branch_scope {
        BranchScope::All => {
            builder.push("TRUE");
        }
        BranchScope::Branches(branches) if branches.is_empty() => {
            builder.push("FALSE");
        }
        BranchScope::Branches(branches) => {
            let branch_ids: Vec<Uuid> = branches.into_iter().map(|b| *b.as_uuid()).collect();
            builder
                .push("branch_id = ANY(")
                .push_bind(branch_ids)
                .push(")");
        }
    }
    if let Some(target_type) = query.target_type {
        builder.push(" AND target_type = ").push_bind(target_type);
    }
    if let Some(target_id) = query.target_id {
        builder.push(" AND target_id = ").push_bind(target_id);
    }
    if let Some(actor) = query.actor {
        builder.push(" AND actor = ").push_bind(actor);
    }
    if let Some(trace_id) = query.trace_id {
        builder.push(" AND trace_id::text = ").push_bind(trace_id);
    }
    if let Some(from) = query.from {
        builder.push(" AND occurred_at >= ").push_bind(from);
    }
    if let Some(to) = query.to {
        builder.push(" AND occurred_at <= ").push_bind(to);
    }
    if let Some((cursor_at, cursor_id)) = query.cursor {
        builder
            .push(" AND (occurred_at, id) < (")
            .push_bind(cursor_at)
            .push(", ")
            .push_bind(cursor_id)
            .push(")");
    }
    builder
        .push(" ORDER BY occurred_at DESC, id DESC LIMIT ")
        .push_bind(query.limit.saturating_add(1));

    builder
        .build_query_as::<AuditRecord>()
        .fetch_all(conn)
        .instrument(tracing::info_span!(
            "db.query",
            db_system = "postgresql",
            db_operation = "SELECT",
            db_statement = "SELECT audit_events export",
        ))
        .await
}

#[cfg(test)]
#[path = "export_tests.rs"]
mod tests;
