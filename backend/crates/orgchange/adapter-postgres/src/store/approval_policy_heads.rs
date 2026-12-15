// SPDX-License-Identifier: LicenseRef-Proprietary
//! Anchor discovery and head-appointment step resolution for org-change policies.
use crate::*;
use console_orgchange_domain::validate_approval_role_key;
use console_platform_authz::access::parse_action_group;
use console_platform_db::approval_heads::{
    CoHeadRule, HeadResolutionAnchor, HeadResolverKind, ResolveHeadError, ResolvedHeadStep,
    resolve_head_steps_in_tx, resolve_workplace_for_org_unit_in_tx,
};

#[derive(sqlx::FromRow)]
pub(super) struct PolicyStepRow {
    pub resolver_kind: String,
    pub role_key: Option<String>,
    pub user_id: Option<Uuid>,
    pub business_days_override: Option<i32>,
    pub allow_acting_head: bool,
    pub co_head_rule: String,
}

fn proposal_org_unit(proposal: &[OrgProposalOp]) -> Option<Uuid> {
    for op in proposal {
        match op {
            OrgProposalOp::RenameOrgUnit { org_unit_id, .. }
            | OrgProposalOp::MoveOrgUnit { org_unit_id, .. }
            | OrgProposalOp::DissolveOrgUnit { org_unit_id, .. } => return Some(*org_unit_id),
            OrgProposalOp::CreateOrgUnit {
                parent_id: Some(pid),
                ..
            } => return Some(*pid),
            OrgProposalOp::ReassignOrgUnit { from_org_unit, .. } => {
                if let Ok(uid) = Uuid::parse_str(from_org_unit.trim()) {
                    return Some(uid);
                }
            }
            _ => {}
        }
    }
    None
}

async fn unit_for_workplace_in_tx(
    tx: Tx<'_, '_>,
    org_id: Uuid,
    workplace_id: Uuid,
) -> Result<Option<Uuid>, PgOrgChangeError> {
    Ok(sqlx::query_scalar(
        "SELECT org_unit_id FROM org_unit_placements \
         WHERE org_id = $1 AND workplace_id = $2 AND represents_workplace AND valid_to IS NULL \
         LIMIT 1",
    )
    .bind(org_id)
    .bind(workplace_id)
    .fetch_optional(tx.as_mut())
    .await?)
}

pub(super) async fn resolve_org_change_anchor_in_tx(
    tx: Tx<'_, '_>,
    org: OrgId,
    request: &RequestRow,
    today_kst: Date,
) -> Result<HeadResolutionAnchor, PgOrgChangeError> {
    let org_id = *org.as_uuid();
    let mut org_unit_id: Option<Uuid> = None;
    let mut workplace_id: Option<Uuid> = None;

    if let Ok(target_uuid) = Uuid::parse_str(request.target.target_ref.trim()) {
        match request.target.kind {
            TargetKind::OrgUnit => {
                let exists: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM org_units WHERE org_id = $1 AND id = $2)",
                )
                .bind(org_id)
                .bind(target_uuid)
                .fetch_one(tx.as_mut())
                .await?;
                if exists {
                    org_unit_id = Some(target_uuid);
                }
            }
            TargetKind::Site => {
                let is_unit: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM org_units WHERE org_id = $1 AND id = $2)",
                )
                .bind(org_id)
                .bind(target_uuid)
                .fetch_one(tx.as_mut())
                .await?;
                if is_unit {
                    org_unit_id = Some(target_uuid);
                } else {
                    let is_wp: bool = sqlx::query_scalar(
                        "SELECT EXISTS(SELECT 1 FROM workplaces WHERE org_id = $1 AND id = $2 AND voided_at IS NULL)",
                    )
                    .bind(org_id)
                    .bind(target_uuid)
                    .fetch_one(tx.as_mut())
                    .await?;
                    if is_wp {
                        workplace_id = Some(target_uuid);
                        org_unit_id = unit_for_workplace_in_tx(tx, org_id, target_uuid).await?;
                    }
                }
            }
            TargetKind::Branch => {
                workplace_id = sqlx::query_scalar(
                    "SELECT id FROM workplaces WHERE org_id = $1 AND default_branch_id = $2 AND voided_at IS NULL LIMIT 1",
                )
                .bind(org_id)
                .bind(target_uuid)
                .fetch_optional(tx.as_mut())
                .await?;
                if let Some(wp) = workplace_id {
                    org_unit_id = unit_for_workplace_in_tx(tx, org_id, wp).await?;
                }
            }
            TargetKind::Entity | TargetKind::Region => {}
        }
    }

    if org_unit_id.is_none() {
        org_unit_id = proposal_org_unit(&request.proposal);
    }

    if org_unit_id.is_none() || workplace_id.is_none() {
        let drafter: Option<(Option<Uuid>, Option<Uuid>)> = sqlx::query_as(
            "SELECT e.org_unit_id, \
                    (SELECT a.workplace_id FROM employment_assignments a \
                     WHERE a.org_id = u.org_id AND a.employee_id = u.employee_id \
                       AND a.superseded_at IS NULL AND a.workplace_id IS NOT NULL \
                       AND a.valid_from <= $3 AND (a.valid_to IS NULL OR a.valid_to > $3) \
                     ORDER BY a.valid_from DESC, a.created_at DESC LIMIT 1) \
             FROM users u LEFT JOIN employees e ON e.org_id = u.org_id AND e.id = u.employee_id \
             WHERE u.org_id = $1 AND u.id = $2",
        )
        .bind(org_id)
        .bind(request.drafted_by)
        .bind(today_kst)
        .fetch_optional(tx.as_mut())
        .await?;
        if let Some((draft_unit, draft_wp)) = drafter {
            org_unit_id = org_unit_id.or(draft_unit);
            workplace_id = workplace_id.or(draft_wp);
        }
    }

    if workplace_id.is_none()
        && let Some(uid) = org_unit_id
    {
        workplace_id = resolve_workplace_for_org_unit_in_tx(tx, org_id, uid).await?;
    }

    Ok(HeadResolutionAnchor {
        org_unit_id,
        workplace_id,
    })
}

pub(super) async fn resolve_policy_step_in_tx(
    tx: Tx<'_, '_>,
    org: OrgId,
    step: &PolicyStepRow,
    anchor: HeadResolutionAnchor,
    start_kst: Date,
) -> Result<(String, Option<String>, Vec<ResolvedHeadStep>), PgOrgChangeError> {
    let explicit_role = step
        .role_key
        .as_deref()
        .map(str::trim)
        .filter(|r| !r.is_empty());
    if let Some(head_kind) = HeadResolverKind::parse(&step.resolver_kind) {
        let resolved = resolve_head_steps_in_tx(
            tx,
            *org.as_uuid(),
            head_kind,
            anchor,
            start_kst,
            step.allow_acting_head,
            CoHeadRule::parse(&step.co_head_rule),
        )
        .await
        .map_err(|err| match err {
            ResolveHeadError::Unresolved(msg) => PgOrgChangeError::from(
                KernelError::conflict(msg).with_code("approval_head_unresolved"),
            ),
            ResolveHeadError::Db(db_err) => PgOrgChangeError::from(db_err),
        })?;
        let role_key =
            validate_approval_role_key(explicit_role.unwrap_or(head_kind.default_role_key()))?;
        return Ok((role_key, None, resolved));
    }
    if step.resolver_kind == "NAMED_USER" {
        let uid = step.user_id.ok_or_else(|| {
            KernelError::conflict("named user step is missing target user_id")
                .with_code("approval_head_unresolved")
        })?;
        let role_key = validate_approval_role_key(explicit_role.unwrap_or("named_user"))?;
        return Ok((
            role_key,
            None,
            vec![ResolvedHeadStep {
                assigned_user_id: Some(uid),
                eligible_user_ids: Some(vec![uid]),
            }],
        ));
    }
    if step.resolver_kind == "GRANT_HOLDER" {
        let raw_role = explicit_role.ok_or_else(|| {
            KernelError::conflict("grant-holder step is missing role_key")
                .with_code("approval_head_unresolved")
        })?;
        // The step is decided by whoever holds the named grant, checked when it is decided.
        if parse_action_group(raw_role).is_none() {
            return Err(KernelError::conflict(
                "grant-holder step names a grant the access catalog does not offer",
            )
            .with_code("approval_head_unresolved")
            .into());
        }
        let role_key = validate_approval_role_key(raw_role)?;
        return Ok((
            role_key.clone(),
            Some(role_key),
            vec![ResolvedHeadStep {
                assigned_user_id: None,
                eligible_user_ids: None,
            }],
        ));
    }
    Err(KernelError::conflict(format!(
        "unsupported approval resolver kind: {}",
        step.resolver_kind
    ))
    .with_code("approval_head_unresolved")
    .into())
}
