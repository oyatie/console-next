// SPDX-License-Identifier: LicenseRef-Proprietary
//! Validation helpers, audit builder, and row mapping for `approval_delegations`.

use crate::PgSettingsError;
use crate::approval_delegation::ApprovalDelegationView;
use crate::read::resolve_in_tx;
use console_kernel_core::{
    AuditAction, AuditEvent, AuditRequestContext, KernelError, OrgId, Timestamp, TraceContext,
    UserId,
};
use console_platform_db::DbError;
use console_settings_domain::SettingKey;
use console_settings_domain::approval_policy::DEFAULT_DELEGATION_MAX_DAYS;
use sqlx::{PgConnection, Row};
use time::Date;
use uuid::Uuid;

pub(crate) async fn delegation_max_days_in_tx(
    conn: &mut PgConnection,
    org: OrgId,
    now: Timestamp,
) -> Result<i64, KernelError> {
    let key = SettingKey::ApprovalDelegationMaxDays;
    Ok(resolve_in_tx(conn, org, &[key], None, now)
        .await?
        .get(&key)
        .and_then(|res| res.as_ref().ok())
        .and_then(|val| val.value.as_int())
        .unwrap_or(DEFAULT_DELEGATION_MAX_DAYS))
}

pub(crate) async fn ensure_delegation_allowed_in_tx(
    conn: &mut PgConnection,
    org: OrgId,
    classes: Option<&[String]>,
) -> Result<(), PgSettingsError> {
    let blocked: Option<String> = if let Some(target) = classes {
        sqlx::query_scalar(
            "SELECT doc_class FROM approval_policies
              WHERE org_id = $1 AND active = true AND allow_delegation = false
                AND doc_class = ANY($2)
              LIMIT 1",
        )
        .bind(org.as_uuid())
        .bind(target)
        .fetch_optional(&mut *conn)
        .await
        .map_err(DbError::Sqlx)?
    } else {
        sqlx::query_scalar(
            "SELECT doc_class FROM approval_policies
              WHERE org_id = $1 AND active = true AND allow_delegation = false
              LIMIT 1",
        )
        .bind(org.as_uuid())
        .fetch_optional(&mut *conn)
        .await
        .map_err(DbError::Sqlx)?
    };
    if let Some(doc_class) = blocked {
        return Err(KernelError::conflict(format!(
            "approval delegation is disabled by policy for {doc_class}"
        ))
        .with_code("approval_delegation_disabled")
        .with_field("doc_classes")
        .into());
    }
    Ok(())
}

pub(crate) async fn ensure_tenant_user_in_tx(
    conn: &mut PgConnection,
    org: OrgId,
    user_id: Uuid,
    field: &'static str,
) -> Result<(), PgSettingsError> {
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE org_id = $1 AND id = $2)")
            .bind(org.as_uuid())
            .bind(user_id)
            .fetch_one(&mut *conn)
            .await
            .map_err(DbError::Sqlx)?;
    if !exists {
        return Err(
            KernelError::validation(format!("{field} does not belong to this tenant"))
                .with_code("approval_delegation_user_not_found")
                .with_field(field)
                .into(),
        );
    }
    Ok(())
}

pub(crate) fn build_audit(
    org: OrgId,
    actor: UserId,
    action: &str,
    out: &ApprovalDelegationView,
    at: Timestamp,
    (trace, request): (TraceContext, AuditRequestContext),
) -> Result<AuditEvent, KernelError> {
    let after = serde_json::to_value(out).map_err(|e| KernelError::internal(e.to_string()))?;
    Ok(AuditEvent::new(
        Some(actor),
        AuditAction::new(action)?,
        "approval_delegation",
        out.id.to_string(),
        trace,
        at,
    )
    .with_org(org)
    .with_request_context(request)
    .with_snapshots(None, Some(after)))
}

pub(crate) fn map_row(
    row: &sqlx::postgres::PgRow,
) -> Result<ApprovalDelegationView, PgSettingsError> {
    let raw_classes: Option<Vec<String>> = row.try_get("doc_classes").map_err(DbError::Sqlx)?;
    let doc_classes = raw_classes
        .map(|list| list.into_iter().map(|s| s.parse()).collect())
        .transpose()?;
    let valid_from: Date = row.try_get("valid_from").map_err(DbError::Sqlx)?;
    let valid_to: Date = row.try_get("valid_to").map_err(DbError::Sqlx)?;
    Ok(ApprovalDelegationView {
        id: row.try_get("id").map_err(DbError::Sqlx)?,
        delegator_user_id: row.try_get("delegator_user_id").map_err(DbError::Sqlx)?,
        delegator_name: row.try_get("delegator_name").map_err(DbError::Sqlx)?,
        delegate_user_id: row.try_get("delegate_user_id").map_err(DbError::Sqlx)?,
        delegate_name: row.try_get("delegate_name").map_err(DbError::Sqlx)?,
        doc_classes,
        valid_from: valid_from.to_string(),
        valid_to: valid_to.to_string(),
        reason: row.try_get("reason").map_err(DbError::Sqlx)?,
        revoked_at: row.try_get("revoked_at").map_err(DbError::Sqlx)?,
        revoked_by: row.try_get("revoked_by").map_err(DbError::Sqlx)?,
        created_by: row.try_get("created_by").map_err(DbError::Sqlx)?,
        created_at: row.try_get("created_at").map_err(DbError::Sqlx)?,
    })
}
