// SPDX-License-Identifier: LicenseRef-Proprietary
//! Query normalization, Cedar `Audit Export` authorization, and audit-event logging for SIEM export.

use crate::http::error::ApiError;
use crate::telemetry::current_trace_context;
use console_kernel_core::{AuditAction, AuditEvent, BranchId, KernelError};
use console_platform_authz::Principal;
use console_platform_authz::access::{
    AccessSlice, AccessSubject, Domain, Level, NodeKind, action_group, scope_path,
};
use serde::Deserialize;
use serde_json::json;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use super::AuditRowScope;
use super::export_format::{AuditExportFormat, decode_cursor};

const DEFAULT_EXPORT_LIMIT: i64 = 500;
const MAX_EXPORT_LIMIT: i64 = 1000;

#[derive(Debug, Deserialize, Clone)]
pub(crate) struct AuditExportQuery {
    pub(crate) format: Option<String>,
    pub(crate) limit: Option<i64>,
    pub(crate) cursor: Option<String>,
    pub(crate) target_type: Option<String>,
    pub(crate) target_id: Option<String>,
    pub(crate) actor: Option<Uuid>,
    pub(crate) trace_id: Option<String>,
    pub(crate) from: Option<String>,
    pub(crate) to: Option<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct NormalizedExportQuery {
    pub(crate) format: AuditExportFormat,
    pub(crate) limit: i64,
    pub(crate) cursor: Option<(OffsetDateTime, Uuid)>,
    pub(crate) target_type: Option<String>,
    pub(crate) target_id: Option<String>,
    pub(crate) actor: Option<Uuid>,
    pub(crate) trace_id: Option<String>,
    pub(crate) from: Option<OffsetDateTime>,
    pub(crate) to: Option<OffsetDateTime>,
}

pub(crate) struct ExportAuditSummary {
    pub(crate) row_count: usize,
    pub(crate) subjects_count: usize,
    pub(crate) subjects: Vec<String>,
    pub(crate) subjects_truncated: bool,
    pub(crate) content_sha256: String,
    pub(crate) has_more: bool,
}

fn parse_rfc3339(raw: Option<String>, field: &str) -> Result<Option<OffsetDateTime>, ApiError> {
    match raw.map(|v| v.trim().to_owned()).filter(|v| !v.is_empty()) {
        None => Ok(None),
        Some(value) => OffsetDateTime::parse(&value, &Rfc3339)
            .map(Some)
            .map_err(|_| ApiError::validation(format!("{field} must be an RFC3339 timestamp"))),
    }
}

pub(crate) fn normalize_export_query(
    query: AuditExportQuery,
) -> Result<NormalizedExportQuery, ApiError> {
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

/// Require tenant-wide Cedar `Audit Export` authority (`audit:export`); deny
/// support sessions, identity mismatches, narrower grants
/// (`scope_tenant_wide_only`), empty scopes, and `Audit View`-only callers.
pub(crate) fn authorize_audit_export_with_access(
    principal: &Principal,
    row_scope: &AuditRowScope,
    subject: &AccessSubject,
    slice: &AccessSlice,
) -> Result<(), ApiError> {
    if principal.support.is_some() {
        return Err(ApiError::from_kernel(
            KernelError::forbidden("support sessions cannot export audit logs")
                .with_code("audit.export.support_forbidden"),
        ));
    }
    if subject.org != principal.org_id || subject.account != *principal.user_id.as_uuid() {
        return Err(ApiError::from_kernel(
            KernelError::forbidden("authorization snapshot identity mismatch")
                .with_code("audit.export.identity_mismatch"),
        ));
    }
    let export_action = action_group(Domain::Audit, Level::Export);
    let tenant = scope_path(principal.org_id, NodeKind::Tenant, None, None);
    if !slice.allows(&export_action, &tenant).unwrap_or(false) {
        let holds_narrow = subject
            .grants
            .iter()
            .any(|grant| slice.allows(&export_action, &grant.scope).unwrap_or(false));
        if holds_narrow {
            return Err(ApiError::from_kernel(
                KernelError::forbidden("audit export requires a tenant-wide audit:export grant")
                    .with_code("scope_tenant_wide_only"),
            ));
        }
        return Err(ApiError::from_kernel(
            KernelError::forbidden("audit export requires audit:export access")
                .with_code("audit.export.forbidden"),
        ));
    }
    if row_scope.is_empty() {
        return Err(ApiError::from_kernel(
            KernelError::forbidden("caller holds no active branch scope for audit export")
                .with_code("audit.export.scope_empty"),
        ));
    }
    Ok(())
}

pub(crate) fn audit_export_event(
    principal: &Principal,
    branch_id: Option<BranchId>,
    query: &NormalizedExportQuery,
    summary: &ExportAuditSummary,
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
            "row_count": summary.row_count,
            "subjects_count": summary.subjects_count,
            "subjects": summary.subjects,
            "subjects_truncated": summary.subjects_truncated,
            "content_sha256": summary.content_sha256,
            "has_more": summary.has_more,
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
