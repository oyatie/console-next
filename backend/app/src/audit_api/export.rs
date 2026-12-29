// SPDX-License-Identifier: LicenseRef-Proprietary
//! Cursor-paginated SIEM audit export (`GET /api/v1/audit/export`) in JSONL or CSV.

use crate::error::AppError;
use crate::http::error::ApiError;
use crate::state::{AppState, DatabaseDependency};
use axum::extract::{Extension, Query, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use console_kernel_core::{KernelError, Timestamp};
use console_platform_authz::Principal;
use console_platform_authz::access::{AccessSlice, load_access_subject};
use console_platform_db::{DbError, with_audits};
use sqlx::{Postgres, QueryBuilder};
use tracing::Instrument;

use super::export_format::{
    encode_cursor, mask_record_for_export, render_export, sha256_hex, summarize_export_subjects,
};
use super::export_query::{
    AuditExportQuery, ExportAuditSummary, NormalizedExportQuery, audit_export_event,
    authorize_audit_export_with_access, normalize_export_query,
};
use super::{AuditRecord, AuditRowScope};

pub const AUDIT_EXPORT_ROUTE_PATH: &str = "/api/v1/audit/export";

struct ExportPayload {
    body: String,
    count: usize,
    next_cursor: Option<String>,
}

enum ExportError {
    Api(ApiError),
    Db(DbError),
}

impl From<DbError> for ExportError {
    fn from(value: DbError) -> Self {
        Self::Db(value)
    }
}

impl From<ApiError> for ExportError {
    fn from(value: ApiError) -> Self {
        Self::Api(value)
    }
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
    if principal.support.is_some() {
        return Err(ApiError::from_kernel(
            KernelError::forbidden("support sessions cannot export audit logs")
                .with_code("audit.export.support_forbidden"),
        ));
    }
    let query = normalize_export_query(query)?;
    let format = query.format;
    let limit = query.limit;
    let access_snapshot = console_platform_request_context::current_access_snapshot(
        principal.org_id,
        *principal.user_id.as_uuid(),
    );

    let payload = with_audits::<_, ExportPayload, ExportError>(pool, principal.org_id, move |tx| {
        Box::pin(async move {
            let row_scope = if let Some(snapshot) = access_snapshot.as_ref() {
                let (subject, slice) = snapshot
                    .permissions(principal.org_id, *principal.user_id.as_uuid())
                    .map_err(ApiError::from_kernel)?;
                authorize_audit_export_with_access(&principal, subject, slice)?
            } else {
                let subject = load_access_subject(
                    tx,
                    principal.org_id,
                    *principal.user_id.as_uuid(),
                    Timestamp::now_utc(),
                )
                .await
                .map_err(ApiError::from_kernel)?;
                let slice = AccessSlice::compile(&subject).map_err(|err| {
                    ApiError::internal(format!("access grants unavailable: {err}"))
                })?;
                authorize_audit_export_with_access(&principal, &subject, &slice)?
            };

            let mut items = fetch_export_records(tx.as_mut(), &row_scope, &query)
                .await
                .map_err(DbError::Sqlx)?;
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
            let (subjects_count, subjects, subjects_truncated) = summarize_export_subjects(&items);
            for row in &mut items {
                mask_record_for_export(row);
            }
            let row_count = items.len();
            let body = render_export(format, &items)?;
            let summary = ExportAuditSummary {
                row_count,
                subjects_count,
                subjects,
                subjects_truncated,
                content_sha256: sha256_hex(body.as_bytes()),
                has_more,
            };
            let audit_event =
                audit_export_event(&principal, row_scope.audit_event_branch(), &query, &summary)?;
            Ok((
                ExportPayload {
                    body,
                    count: row_count,
                    next_cursor,
                },
                vec![audit_event],
            ))
        })
    })
    .await
    .map_err(|err| match err {
        ExportError::Api(api) => api,
        ExportError::Db(db) => ApiError::from_app(AppError::from(db)),
    })?;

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
    if let Ok(val) = HeaderValue::from_str(&payload.count.to_string()) {
        headers.insert(HeaderName::from_static("x-export-count"), val);
    }
    if let Some(cursor) = payload.next_cursor
        && let Ok(val) = HeaderValue::from_str(&cursor)
    {
        headers.insert(HeaderName::from_static("x-next-cursor"), val);
    }
    Ok((StatusCode::OK, headers, payload.body).into_response())
}

async fn fetch_export_records(
    conn: &mut sqlx::PgConnection,
    row_scope: &AuditRowScope,
    query: &NormalizedExportQuery,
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
            source, change_mode, reason_code, audit_decision(setting_set, decision_snapshot) AS decision_snapshot, command_id,
            scope_ids, actor_kind, principal_type, session_id,
            outcome, actor_display, actor_employer, row_hash_version,
            actor_display IS NULL AND audit_actor_erased(actor) AS actor_erased, emptied_at,
            trace_id::text AS trace_id,
            span_id::text AS span_id, occurred_at
        FROM ordinary_audit_register
        WHERE
        "#,
    );
    row_scope.push_where_predicate(&mut builder);
    if let Some(target_type) = &query.target_type {
        builder.push(" AND target_type = ").push_bind(target_type);
    }
    if let Some(target_id) = &query.target_id {
        builder.push(" AND target_id = ").push_bind(target_id);
    }
    if let Some(actor) = query.actor {
        builder.push(" AND actor = ").push_bind(actor);
    }
    if let Some(trace_id) = &query.trace_id {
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
            db_statement = "SELECT audit_events",
        ))
        .await
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#[path = "export_tests.rs"]
mod tests;
