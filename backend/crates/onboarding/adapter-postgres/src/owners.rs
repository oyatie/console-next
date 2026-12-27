// SPDX-License-Identifier: LicenseRef-Proprietary
//! Persisted per-step owner assignments for the tenant onboarding checklist.

use std::collections::BTreeMap;

use console_kernel_core::{AuditAction, AuditClassification, AuditEvent, ErrorKind, OrgId};
use console_onboarding_domain::{StepOwner, is_valid_step_key};
use console_platform_authz::access::{AccessSlice, AccessSubject, NodePath};
use console_platform_db::with_phase_audits;
use serde::Serialize;
use serde_json::json;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::{OnboardingActor, PgOnboardingError, PgOnboardingStore, refused, viewer};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StepOwnerAssignment {
    pub step_key: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner: Option<StepOwner>,
}

pub(crate) async fn load_step_owners(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
) -> Result<BTreeMap<String, StepOwner>, sqlx::Error> {
    let rows: Vec<(String, Uuid, String)> = sqlx::query_as(
        "SELECT o.step_key, o.owner_user_id, \
                COALESCE(NULLIF(BTRIM(p.display_name), ''), o.owner_user_id::text) AS display_name \
         FROM tenant_setup_step_owners o \
         LEFT JOIN person_accounts_current p ON p.org_id = o.org_id AND p.id = o.owner_user_id \
         WHERE o.org_id = $1",
    )
    .bind(org.as_uuid())
    .fetch_all(tx.as_mut())
    .await?;
    Ok(rows
        .into_iter()
        .map(|(step_key, user_id, display_name)| {
            (
                step_key,
                StepOwner {
                    user_id: user_id.to_string(),
                    display_name,
                },
            )
        })
        .collect())
}

pub(crate) fn can_assign_step_owner(
    subject: &AccessSubject,
    slice: &AccessSlice,
    step_key: &str,
) -> bool {
    let tenant = NodePath::tenant(subject.org);
    if subject.is_ops && slice.allows("tenant::approve", &tenant) == Ok(true) {
        return true;
    }
    let needs = match step_key {
        "entity" | "workplace" | "org" => "org::edit",
        "employees" => "hr_basic::edit",
        "roles" | "logins" => "access::edit",
        "approval" => "settings::edit",
        "overtime" => "attendance::approve",
        "passkey" => "own_account",
        _ => "tenant_ops",
    };
    if matches!(needs, "tenant_ops" | "own_account") {
        return false;
    }
    if matches!(step_key, "entity" | "roles" | "logins") {
        return slice.allows(needs, &tenant) == Ok(true);
    }
    let has_direct = std::iter::once(tenant)
        .chain(subject.grants.iter().map(|g| g.scope.clone()))
        .any(|scope| slice.allows(needs, &scope) == Ok(true));
    if has_direct {
        return true;
    }
    step_key == "overtime"
        && subject
            .grants
            .iter()
            .any(|g| slice.allows("settings::edit", &g.scope) == Ok(true))
}

impl PgOnboardingStore {
    /// Assigns or clears the persisted owner account for one onboarding setup step.
    ///
    /// # Errors
    /// Validation failure on unknown step key or inactive/missing user, forbidden without
    /// step/tenant ops access, or database faults.
    pub async fn set_step_owner(
        &self,
        actor: &OnboardingActor,
        step_key: &str,
        owner_user_id: Option<Uuid>,
    ) -> Result<StepOwnerAssignment, PgOnboardingError> {
        if !is_valid_step_key(step_key) {
            return self
                .audit_refusal(
                    actor,
                    Err(refused(ErrorKind::Validation, "invalid_step_key", None)),
                )
                .await;
        }
        let refusal_actor = actor.clone();
        let actor = actor.clone();
        let key = step_key.to_owned();
        let result = with_phase_audits(&self.pool, actor.org, move |tx| {
            Box::pin(async move {
                let (subject, slice) = viewer::load_permissions(tx, &actor).await?;
                if !can_assign_step_owner(&subject, &slice, &key) {
                    return Err(refused(
                        ErrorKind::Forbidden,
                        "forbidden",
                        Some("request_setup_permission"),
                    ));
                }
                let p = crate::phase(tx, false).await?;
                let previous: Option<Uuid> = sqlx::query_scalar(
                    "SELECT owner_user_id FROM tenant_setup_step_owners WHERE org_id = $1 AND step_key = $2",
                )
                .bind(actor.org.as_uuid())
                .bind(&key)
                .fetch_optional(tx.as_mut())
                .await?;

                let owner = if let Some(uid) = owner_user_id {
                    let display_name: Option<String> = sqlx::query_scalar(
                        "SELECT COALESCE(NULLIF(BTRIM(display_name), ''), id::text) \
                         FROM person_accounts_current \
                         WHERE org_id = $1 AND id = $2 AND is_active",
                    )
                    .bind(actor.org.as_uuid())
                    .bind(uid)
                    .fetch_optional(tx.as_mut())
                    .await?;
                    let Some(display_name) = display_name else {
                        return Err(refused(
                            ErrorKind::Validation,
                            "owner_user_not_found",
                            None,
                        ));
                    };
                    sqlx::query(
                        "INSERT INTO tenant_setup_step_owners (org_id, step_key, owner_user_id, assigned_by, assigned_at) \
                         VALUES ($1, $2, $3, $4, now()) \
                         ON CONFLICT (org_id, step_key) DO UPDATE \
                         SET owner_user_id = EXCLUDED.owner_user_id, \
                             assigned_by = EXCLUDED.assigned_by, \
                             assigned_at = now()",
                    )
                    .bind(actor.org.as_uuid())
                    .bind(&key)
                    .bind(uid)
                    .bind(*actor.user.as_uuid())
                    .execute(tx.as_mut())
                    .await?;
                    Some(StepOwner {
                        user_id: uid.to_string(),
                        display_name,
                    })
                } else {
                    sqlx::query(
                        "DELETE FROM tenant_setup_step_owners WHERE org_id = $1 AND step_key = $2",
                    )
                    .bind(actor.org.as_uuid())
                    .bind(&key)
                    .execute(tx.as_mut())
                    .await?;
                    None
                };

                let action = if owner.is_some() {
                    "tenant.setup_step_owner_set"
                } else {
                    "tenant.setup_step_owner_clear"
                };
                let audit = AuditEvent::new(
                    Some(actor.user),
                    AuditAction::new(action)?,
                    "tenant_setup_step_owners",
                    format!("{}:{}", actor.org.as_uuid(), key),
                    actor.trace.clone(),
                    time::OffsetDateTime::now_utc(),
                )
                .with_org(actor.org)
                .with_snapshots(
                    Some(json!({ "step_key": key, "owner_user_id": previous })),
                    Some(json!({ "step_key": key, "owner_user_id": owner_user_id })),
                )
                .with_classification(AuditClassification {
                    badges: (p == console_kernel_core::TenantPhase::Setup)
                        .then(|| vec!["setup".to_owned()]),
                    anomaly: None,
                    reason: None,
                });

                Ok((
                    StepOwnerAssignment {
                        step_key: key,
                        owner,
                    },
                    vec![audit],
                ))
            })
        })
        .await;
        self.audit_refusal(&refusal_actor, result).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use console_kernel_core::{BranchScope, TenantPhase};
    use console_platform_authz::access::{Domain, HeldGrant, Level, RoleLine};

    fn base_subject(is_ops: bool) -> AccessSubject {
        AccessSubject {
            org: OrgId::new(),
            account: Uuid::new_v4(),
            is_ops,
            phase: TenantPhase::Setup,
            grants: Vec::new(),
        }
    }

    #[test]
    fn ops_holder_can_assign_any_step_owner() {
        let s = base_subject(true);
        let slice = AccessSlice::compile(&s).unwrap();
        for key in console_onboarding_domain::SETUP_STEP_KEYS {
            assert!(can_assign_step_owner(&s, &slice, key), "{key}");
        }
    }

    #[test]
    fn hr_edit_holder_can_assign_only_employees_step() {
        let mut s = base_subject(false);
        s.grants.push(HeldGrant {
            grant_id: Uuid::new_v4(),
            role_id: Uuid::new_v4(),
            role_version: 1,
            lines: vec![RoleLine {
                domain: Domain::HrBasic,
                levels: vec![Level::Edit],
            }],
            scope: NodePath::tenant(s.org),
            branches: BranchScope::All,
        });
        let slice = AccessSlice::compile(&s).unwrap();
        assert!(can_assign_step_owner(&s, &slice, "employees"));
        assert!(!can_assign_step_owner(&s, &slice, "entity"));
        assert!(!can_assign_step_owner(&s, &slice, "golive"));
    }

    #[test]
    fn rejects_unknown_step_keys() {
        assert!(is_valid_step_key("entity"));
        assert!(is_valid_step_key("golive"));
        assert!(!is_valid_step_key("unknown"));
    }
}
