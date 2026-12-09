// SPDX-License-Identifier: LicenseRef-Proprietary
//! Postgres persistence for approval substitute-approver delegations
//! (`approval_delegations`), bounded by `SettingKey::ApprovalDelegationMaxDays`.

use crate::PgSettingsError;
use crate::read::resolve_in_tx;
use console_kernel_core::{
    AuditAction, AuditEvent, AuditRequestContext, KernelError, OrgId, Timestamp, TraceContext,
    UserId,
};
use console_platform_db::{DbError, with_audits, with_org_conn};
use console_settings_domain::SettingKey;
use console_settings_domain::approval_policy::{
    ApprovalDelegationInput, ApprovalDocClass, DEFAULT_DELEGATION_MAX_DAYS, validate_delegation,
};
use serde::Serialize;
use sqlx::{PgConnection, PgPool, Row};
use time::Date;
use uuid::Uuid;

pub const APPROVAL_DELEGATION_CREATE_AUDIT_ACTION: &str = "settings.approval_delegation_create";
pub const APPROVAL_DELEGATION_REVOKE_AUDIT_ACTION: &str = "settings.approval_delegation_revoke";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ApprovalDelegationView {
    pub id: Uuid,
    pub delegator_user_id: Uuid,
    pub delegator_name: Option<String>,
    pub delegate_user_id: Uuid,
    pub delegate_name: Option<String>,
    pub doc_classes: Option<Vec<ApprovalDocClass>>,
    pub valid_from: String,
    pub valid_to: String,
    pub reason: String,
    #[serde(with = "time::serde::rfc3339::option")]
    pub revoked_at: Option<Timestamp>,
    pub revoked_by: Option<Uuid>,
    pub created_by: Uuid,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ApprovalDelegationsList {
    pub items: Vec<ApprovalDelegationView>,
    pub max_days: i64,
}

async fn delegation_max_days_in_tx(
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

pub async fn list_delegations(
    pool: &PgPool,
    org: OrgId,
    scope_user: Option<UserId>,
) -> Result<ApprovalDelegationsList, PgSettingsError> {
    with_org_conn(pool, org, move |tx| {
        Box::pin(async move {
            let now: Timestamp = sqlx::query_scalar("SELECT now()")
                .fetch_one(tx.as_mut())
                .await
                .map_err(DbError::Sqlx)?;
            let max_days = delegation_max_days_in_tx(tx.as_mut(), org, now).await?;
            let scope_id = scope_user.map(|u| *u.as_uuid());
            let rows = sqlx::query(
                "SELECT d.id, d.delegator_user_id, d.delegate_user_id, d.doc_classes,
                        d.valid_from, d.valid_to, d.reason, d.revoked_at, d.revoked_by,
                        d.created_by, d.created_at,
                        du.display_name AS delegator_name, su.display_name AS delegate_name
                   FROM approval_delegations d
                   LEFT JOIN person_accounts_current du
                     ON du.org_id = d.org_id AND du.id = d.delegator_user_id
                   LEFT JOIN person_accounts_current su
                     ON su.org_id = d.org_id AND su.id = d.delegate_user_id
                  WHERE d.org_id = $1
                    AND ($2::uuid IS NULL OR d.delegator_user_id = $2 OR d.delegate_user_id = $2)
                  ORDER BY d.revoked_at NULLS FIRST, d.valid_from DESC, d.created_at DESC",
            )
            .bind(org.as_uuid())
            .bind(scope_id)
            .fetch_all(tx.as_mut())
            .await
            .map_err(DbError::Sqlx)?;
            let items = rows.iter().map(map_row).collect::<Result<Vec<_>, _>>()?;
            Ok(ApprovalDelegationsList { items, max_days })
        })
    })
    .await
}

pub async fn create_delegation(
    pool: &PgPool,
    org: OrgId,
    actor: UserId,
    input: ApprovalDelegationInput,
    audit: (TraceContext, AuditRequestContext),
) -> Result<ApprovalDelegationView, PgSettingsError> {
    with_audits(pool, org, move |tx| {
        Box::pin(async move {
            sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
                .bind(format!(
                    "console.approval_delegation|{org}|{}",
                    input.delegator_user_id
                ))
                .execute(tx.as_mut())
                .await
                .map_err(DbError::Sqlx)?;

            let now: Timestamp = sqlx::query_scalar("SELECT now()")
                .fetch_one(tx.as_mut())
                .await
                .map_err(DbError::Sqlx)?;
            let max_days = delegation_max_days_in_tx(tx.as_mut(), org, now).await?;
            validate_delegation(&input, max_days)?;

            let classes: Option<Vec<String>> = input
                .doc_classes
                .as_ref()
                .map(|list| list.iter().map(|c| c.as_str().to_owned()).collect());
            let overlaps: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM approval_delegations
                  WHERE org_id = $1 AND delegator_user_id = $2 AND revoked_at IS NULL
                    AND valid_from <= $4 AND valid_to >= $3
                    AND (doc_classes IS NULL OR $5::text[] IS NULL OR doc_classes && $5::text[]))",
            )
            .bind(org.as_uuid())
            .bind(input.delegator_user_id)
            .bind(input.valid_from)
            .bind(input.valid_to)
            .bind(classes.as_deref())
            .fetch_one(tx.as_mut())
            .await
            .map_err(DbError::Sqlx)?;
            if overlaps {
                return Err(KernelError::conflict("active delegation overlaps period")
                    .with_code("approval_delegation_overlap")
                    .with_field("valid_from")
                    .into());
            }

            let row = sqlx::query(
                "INSERT INTO approval_delegations
                     (org_id, delegator_user_id, delegate_user_id, doc_classes,
                      valid_from, valid_to, reason, created_by)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
                 RETURNING id, delegator_user_id, delegate_user_id, doc_classes,
                           valid_from, valid_to, reason, revoked_at, revoked_by,
                           created_by, created_at,
                           (SELECT display_name FROM person_accounts_current
                             WHERE org_id = $1 AND id = $2) AS delegator_name,
                           (SELECT display_name FROM person_accounts_current
                             WHERE org_id = $1 AND id = $3) AS delegate_name",
            )
            .bind(org.as_uuid())
            .bind(input.delegator_user_id)
            .bind(input.delegate_user_id)
            .bind(classes.as_deref())
            .bind(input.valid_from)
            .bind(input.valid_to)
            .bind(input.reason.trim())
            .bind(actor.as_uuid())
            .fetch_one(tx.as_mut())
            .await
            .map_err(DbError::Sqlx)?;

            let out = map_row(&row)?;
            let ev = build_audit(
                org,
                actor,
                APPROVAL_DELEGATION_CREATE_AUDIT_ACTION,
                &out,
                out.created_at,
                audit,
            )?;
            Ok((out, vec![ev]))
        })
    })
    .await
}

pub async fn revoke_delegation(
    pool: &PgPool,
    org: OrgId,
    actor: UserId,
    id: Uuid,
    is_manager: bool,
    audit: (TraceContext, AuditRequestContext),
) -> Result<ApprovalDelegationView, PgSettingsError> {
    with_audits(pool, org, move |tx| {
        Box::pin(async move {
            let existing = sqlx::query(
                "SELECT delegator_user_id, revoked_at FROM approval_delegations
                  WHERE org_id = $1 AND id = $2 FOR UPDATE",
            )
            .bind(org.as_uuid())
            .bind(id)
            .fetch_optional(tx.as_mut())
            .await
            .map_err(DbError::Sqlx)?;
            let Some(existing) = existing else {
                return Err(KernelError::not_found("approval delegation not found")
                    .with_code("approval_delegation_not_found")
                    .into());
            };
            let delegator_id: Uuid = existing
                .try_get("delegator_user_id")
                .map_err(DbError::Sqlx)?;
            let revoked_at: Option<Timestamp> =
                existing.try_get("revoked_at").map_err(DbError::Sqlx)?;
            if !is_manager && delegator_id != *actor.as_uuid() {
                return Err(KernelError::forbidden(
                    "only delegator or settings manager may revoke delegation",
                )
                .into());
            }
            if revoked_at.is_some() {
                return Err(KernelError::conflict("approval delegation already revoked")
                    .with_code("approval_delegation_already_revoked")
                    .into());
            }
            let row = sqlx::query(
                "UPDATE approval_delegations d SET revoked_at = now(), revoked_by = $3
                  WHERE d.org_id = $1 AND d.id = $2
                 RETURNING d.id, d.delegator_user_id, d.delegate_user_id, d.doc_classes,
                           d.valid_from, d.valid_to, d.reason, d.revoked_at, d.revoked_by,
                           d.created_by, d.created_at,
                           (SELECT display_name FROM person_accounts_current
                             WHERE org_id = $1 AND id = d.delegator_user_id) AS delegator_name,
                           (SELECT display_name FROM person_accounts_current
                             WHERE org_id = $1 AND id = d.delegate_user_id) AS delegate_name",
            )
            .bind(org.as_uuid())
            .bind(id)
            .bind(actor.as_uuid())
            .fetch_one(tx.as_mut())
            .await
            .map_err(DbError::Sqlx)?;
            let out = map_row(&row)?;
            let at = out
                .revoked_at
                .ok_or_else(|| KernelError::internal("revoked delegation missing revoked_at"))?;
            let ev = build_audit(
                org,
                actor,
                APPROVAL_DELEGATION_REVOKE_AUDIT_ACTION,
                &out,
                at,
                audit,
            )?;
            Ok((out, vec![ev]))
        })
    })
    .await
}

fn build_audit(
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

fn map_row(row: &sqlx::postgres::PgRow) -> Result<ApprovalDelegationView, PgSettingsError> {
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
