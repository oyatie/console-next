// SPDX-License-Identifier: LicenseRef-Proprietary
//! Postgres persistence for versioned approval policies and ordered route steps.

use crate::PgSettingsError;
pub use crate::approval_due::compute_due_at_in_tx;
use console_kernel_core::{
    AuditAction, AuditEvent, AuditRequestContext, KernelError, OrgId, Timestamp, TraceContext,
    UserId,
};
use console_platform_db::{DbError, with_audits, with_org_conn};
use console_settings_domain::approval_policy::{
    ApprovalDocClass, ApprovalDueMode, ApprovalPolicySpec, ApprovalResolverKind, ApprovalStepKind,
    CoHeadRule, validate_policy_spec,
};
use serde::Serialize;
use sqlx::{PgPool, Row};
use std::collections::HashMap;
use uuid::Uuid;

pub const APPROVAL_POLICY_SAVE_AUDIT_ACTION: &str = "settings.approval_policy_save";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ApprovalPolicyStepView {
    pub id: Uuid,
    pub step_order: i32,
    pub step_kind: ApprovalStepKind,
    pub resolver_kind: ApprovalResolverKind,
    pub role_key: Option<String>,
    pub user_id: Option<Uuid>,
    pub business_days_override: Option<i32>,
    pub allow_acting_head: bool,
    pub co_head_rule: CoHeadRule,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ApprovalPolicyView {
    pub id: Option<Uuid>,
    pub doc_class: ApprovalDocClass,
    pub version: i32,
    pub due_mode: ApprovalDueMode,
    pub default_step_business_days: i32,
    pub allow_return: bool,
    pub allow_delegation: bool,
    pub active: bool,
    pub configured: bool,
    pub created_by: Option<Uuid>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub created_at: Option<Timestamp>,
    pub steps: Vec<ApprovalPolicyStepView>,
}

impl ApprovalPolicyView {
    #[must_use]
    pub fn default_for(doc_class: ApprovalDocClass) -> Self {
        let spec = doc_class.default_policy();
        Self {
            id: None,
            doc_class,
            version: 0,
            due_mode: spec.due_mode,
            default_step_business_days: spec.default_step_business_days,
            allow_return: spec.allow_return,
            allow_delegation: spec.allow_delegation,
            active: true,
            configured: false,
            created_by: None,
            created_at: None,
            steps: Vec::new(),
        }
    }
}

pub async fn list_active_policies(
    pool: &PgPool,
    org: OrgId,
) -> Result<Vec<ApprovalPolicyView>, PgSettingsError> {
    with_org_conn(pool, org, move |tx| {
        Box::pin(async move {
            let rows = sqlx::query(
                "SELECT id, doc_class, version, due_mode, default_step_business_days,
                        allow_return, allow_delegation, active, created_by, created_at
                   FROM approval_policies
                  WHERE org_id = $1 AND active = true
                  ORDER BY doc_class, version DESC",
            )
            .bind(org.as_uuid())
            .fetch_all(tx.as_mut())
            .await
            .map_err(DbError::Sqlx)?;

            let mut by_class: HashMap<ApprovalDocClass, ApprovalPolicyView> = HashMap::new();
            let mut policy_ids = Vec::with_capacity(rows.len());
            for row in rows {
                let policy = map_policy_row(&row)?;
                if let Some(id) = policy.id
                    && !by_class.contains_key(&policy.doc_class)
                {
                    policy_ids.push(id);
                    by_class.insert(policy.doc_class, policy);
                }
            }

            if !policy_ids.is_empty() {
                let step_rows = sqlx::query(
                    "SELECT id, policy_id, step_order, step_kind, resolver_kind, role_key,
                            user_id, business_days_override, allow_acting_head, co_head_rule
                       FROM approval_policy_steps
                      WHERE org_id = $1 AND policy_id = ANY($2)
                      ORDER BY policy_id, step_order ASC",
                )
                .bind(org.as_uuid())
                .bind(&policy_ids)
                .fetch_all(tx.as_mut())
                .await
                .map_err(DbError::Sqlx)?;
                let mut by_policy: HashMap<Uuid, Vec<ApprovalPolicyStepView>> = HashMap::new();
                for row in step_rows {
                    let pid: Uuid = row.try_get("policy_id").map_err(DbError::Sqlx)?;
                    by_policy.entry(pid).or_default().push(map_step_row(&row)?);
                }
                for policy in by_class.values_mut() {
                    if let Some(id) = policy.id
                        && let Some(steps) = by_policy.remove(&id)
                    {
                        policy.steps = steps;
                    }
                }
            }

            Ok(ApprovalDocClass::ALL
                .iter()
                .map(|&dc| {
                    by_class
                        .remove(&dc)
                        .unwrap_or_else(|| ApprovalPolicyView::default_for(dc))
                })
                .collect())
        })
    })
    .await
}

pub async fn save_policy_version(
    pool: &PgPool,
    org: OrgId,
    actor: UserId,
    spec: ApprovalPolicySpec,
    expected_version: Option<i32>,
    (trace, request): (TraceContext, AuditRequestContext),
) -> Result<ApprovalPolicyView, PgSettingsError> {
    validate_policy_spec(&spec)?;
    with_audits(pool, org, move |tx| {
        Box::pin(async move {
            sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
                .bind(format!(
                    "console.approval_policy|{}|{}",
                    org,
                    spec.doc_class.as_str()
                ))
                .execute(tx.as_mut())
                .await
                .map_err(DbError::Sqlx)?;

            // An editor names the version they opened (0: none saved yet); saving over a later
            // one would drop another editor's change unseen.
            if let Some(expected) = expected_version {
                let active: i32 = sqlx::query_scalar(
                    "SELECT COALESCE(MAX(version), 0) FROM approval_policies
                      WHERE org_id = $1 AND doc_class = $2 AND active = true",
                )
                .bind(org.as_uuid())
                .bind(spec.doc_class.as_str())
                .fetch_one(tx.as_mut())
                .await
                .map_err(DbError::Sqlx)?;
                if active != expected {
                    return Err(KernelError::conflict(
                        "the approval policy changed after it was opened; reload it and save again",
                    )
                    .with_code("stale_revision")
                    .into());
                }
            }
            let current_max: i32 = sqlx::query_scalar(
                "SELECT COALESCE(MAX(version), 0) FROM approval_policies
                  WHERE org_id = $1 AND doc_class = $2",
            )
            .bind(org.as_uuid())
            .bind(spec.doc_class.as_str())
            .fetch_one(tx.as_mut())
            .await
            .map_err(DbError::Sqlx)?;
            let next_version = current_max
                .checked_add(1)
                .ok_or_else(|| KernelError::internal("approval policy version overflow"))?;

            sqlx::query(
                "UPDATE approval_policies SET active = false
                  WHERE org_id = $1 AND doc_class = $2 AND active = true",
            )
            .bind(org.as_uuid())
            .bind(spec.doc_class.as_str())
            .execute(tx.as_mut())
            .await
            .map_err(DbError::Sqlx)?;

            let row = sqlx::query(
                "INSERT INTO approval_policies
                     (org_id, doc_class, version, due_mode, default_step_business_days,
                      allow_return, allow_delegation, active, created_by)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, true, $8)
                 RETURNING id, doc_class, version, due_mode, default_step_business_days,
                           allow_return, allow_delegation, active, created_by, created_at",
            )
            .bind(org.as_uuid())
            .bind(spec.doc_class.as_str())
            .bind(next_version)
            .bind(spec.due_mode.as_str())
            .bind(spec.default_step_business_days)
            .bind(spec.allow_return)
            .bind(spec.allow_delegation)
            .bind(actor.as_uuid())
            .fetch_one(tx.as_mut())
            .await
            .map_err(DbError::Sqlx)?;

            let mut out = map_policy_row(&row)?;
            let policy_id = out
                .id
                .ok_or_else(|| KernelError::internal("inserted approval policy missing id"))?;
            let created_at = out
                .created_at
                .ok_or_else(|| KernelError::internal("inserted policy missing created_at"))?;

            let mut steps = Vec::with_capacity(spec.steps.len());
            for step in &spec.steps {
                let role_key = step.role_key.as_deref().map(str::trim).filter(|s| !s.is_empty());
                let step_row = sqlx::query(
                    "INSERT INTO approval_policy_steps (org_id, policy_id, step_order, step_kind, resolver_kind, role_key, user_id, business_days_override, allow_acting_head, co_head_rule) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) RETURNING id, step_order, step_kind, resolver_kind, role_key, user_id, business_days_override, allow_acting_head, co_head_rule",
                )
                .bind(org.as_uuid())
                .bind(policy_id)
                .bind(step.step_order)
                .bind(step.step_kind.as_str())
                .bind(step.resolver_kind.as_str())
                .bind(role_key)
                .bind(step.user_id)
                .bind(step.business_days_override)
                .bind(step.allow_acting_head)
                .bind(step.co_head_rule.as_str())
                .fetch_one(tx.as_mut())
                .await
                .map_err(DbError::Sqlx)?;
                steps.push(map_step_row(&step_row)?);
            }
            out.steps = steps;

            let after =
                serde_json::to_value(&out).map_err(|e| KernelError::internal(e.to_string()))?;
            let event = AuditEvent::new(
                Some(actor),
                AuditAction::new(APPROVAL_POLICY_SAVE_AUDIT_ACTION)?,
                "approval_policy",
                policy_id.to_string(),
                trace,
                created_at,
            )
            .with_org(org)
            .with_request_context(request)
            .with_snapshots(None, Some(after));
            Ok((out, vec![event]))
        })
    })
    .await
}

fn map_policy_row(row: &sqlx::postgres::PgRow) -> Result<ApprovalPolicyView, PgSettingsError> {
    let class_raw: String = row.try_get("doc_class").map_err(DbError::Sqlx)?;
    let mode_raw: String = row.try_get("due_mode").map_err(DbError::Sqlx)?;
    Ok(ApprovalPolicyView {
        id: Some(row.try_get("id").map_err(DbError::Sqlx)?),
        doc_class: class_raw.parse()?,
        version: row.try_get("version").map_err(DbError::Sqlx)?,
        due_mode: mode_raw.parse()?,
        default_step_business_days: row
            .try_get("default_step_business_days")
            .map_err(DbError::Sqlx)?,
        allow_return: row.try_get("allow_return").map_err(DbError::Sqlx)?,
        allow_delegation: row.try_get("allow_delegation").map_err(DbError::Sqlx)?,
        active: row.try_get("active").map_err(DbError::Sqlx)?,
        configured: true,
        created_by: row.try_get("created_by").map_err(DbError::Sqlx)?,
        created_at: Some(row.try_get("created_at").map_err(DbError::Sqlx)?),
        steps: Vec::new(),
    })
}

fn map_step_row(row: &sqlx::postgres::PgRow) -> Result<ApprovalPolicyStepView, PgSettingsError> {
    let kind_raw: String = row.try_get("step_kind").map_err(DbError::Sqlx)?;
    let resolver_raw: String = row.try_get("resolver_kind").map_err(DbError::Sqlx)?;
    let co_head_raw: String = row.try_get("co_head_rule").map_err(DbError::Sqlx)?;
    Ok(ApprovalPolicyStepView {
        id: row.try_get("id").map_err(DbError::Sqlx)?,
        step_order: row.try_get("step_order").map_err(DbError::Sqlx)?,
        step_kind: kind_raw.parse()?,
        resolver_kind: resolver_raw.parse()?,
        role_key: row.try_get("role_key").map_err(DbError::Sqlx)?,
        user_id: row.try_get("user_id").map_err(DbError::Sqlx)?,
        business_days_override: row
            .try_get("business_days_override")
            .map_err(DbError::Sqlx)?,
        allow_acting_head: row.try_get("allow_acting_head").map_err(DbError::Sqlx)?,
        co_head_rule: co_head_raw.parse()?,
    })
}
