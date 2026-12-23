// SPDX-License-Identifier: LicenseRef-Proprietary
use super::{DEFAULT_PAYROLL_GRANT_ROLE_KEY, PolicyStepRow, Tx};
use crate::lifecycle::LifecycleError;
use console_platform_db::approval_heads::{
    CoHeadRule, HeadResolutionAnchor, HeadResolverKind, ResolveHeadError, ResolvedHeadStep,
    resolve_head_steps_in_tx, resolve_workplace_for_org_unit_in_tx,
};
use time::Date;
use uuid::Uuid;

pub(super) async fn resolve_anchor_in_tx(
    tx: &mut Tx<'_>,
    org_id: Uuid,
    run_id: Uuid,
    submitter: Option<Uuid>,
    today: Date,
) -> Result<HeadResolutionAnchor, LifecycleError> {
    let (u_cnt, u1, w_cnt, w1): (i64, Option<Uuid>, i64, Option<Uuid>) = sqlx::query_as(
        "SELECT count(DISTINCT org_unit_id), (array_agg(DISTINCT org_unit_id) FILTER (WHERE org_unit_id IS NOT NULL))[1], \
                count(DISTINCT workplace_id), (array_agg(DISTINCT workplace_id) FILTER (WHERE workplace_id IS NOT NULL))[1] \
         FROM payroll_draft_lines WHERE org_id = $1 AND run_id = $2 AND calculation_status <> 'VOID'",
    )
    .bind(org_id)
    .bind(run_id)
    .fetch_one(tx.as_mut())
    .await?;
    let (mut org_unit_id, mut workplace_id) = (
        (u_cnt == 1).then_some(u1).flatten(),
        (w_cnt == 1).then_some(w1).flatten(),
    );
    if let Some(sub) = submitter
        && (org_unit_id.is_none() || workplace_id.is_none())
        && let Some((su, sw)) = sqlx::query_as::<_, (Option<Uuid>, Option<Uuid>)>(
            "SELECT e.org_unit_id, (SELECT a.workplace_id FROM employment_assignments a \
               WHERE a.org_id = u.org_id AND a.employee_id = u.employee_id AND a.superseded_at IS NULL \
                 AND a.workplace_id IS NOT NULL AND a.valid_from <= $3 AND (a.valid_to IS NULL OR a.valid_to > $3) \
               ORDER BY a.valid_from DESC, a.created_at DESC LIMIT 1) \
             FROM users u LEFT JOIN employees e ON e.org_id = u.org_id AND e.id = u.employee_id \
             WHERE u.org_id = $1 AND u.id = $2",
        )
        .bind(org_id)
        .bind(sub)
        .bind(today)
        .fetch_optional(tx.as_mut())
        .await?
    {
        (org_unit_id, workplace_id) = (org_unit_id.or(su), workplace_id.or(sw));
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

pub(super) async fn resolve_step_in_tx(
    tx: &mut Tx<'_>,
    org_id: Uuid,
    step: &PolicyStepRow,
    anchor: HeadResolutionAnchor,
    today: Date,
) -> Result<(String, Vec<ResolvedHeadStep>), LifecycleError> {
    let explicit = step
        .role_key
        .as_deref()
        .map(str::trim)
        .filter(|r| !r.is_empty());
    if let Some(kind) = HeadResolverKind::parse(&step.resolver_kind) {
        let rule = CoHeadRule::parse(&step.co_head_rule);
        let res = resolve_head_steps_in_tx(
            tx,
            org_id,
            kind,
            anchor,
            today,
            step.allow_acting_head,
            rule,
        )
        .await
        .map_err(|e| match e {
            ResolveHeadError::Unresolved(msg) => LifecycleError::ApprovalHeadUnresolved(msg),
            ResolveHeadError::Db(err) => LifecycleError::from(err),
        })?;
        return Ok((explicit.unwrap_or(kind.default_role_key()).to_owned(), res));
    }
    if step.resolver_kind == "NAMED_USER" {
        let u = step.user_id.ok_or_else(|| {
            LifecycleError::ApprovalHeadUnresolved("named user step is missing user_id".into())
        })?;
        return Ok((
            explicit.unwrap_or("named_user").to_owned(),
            vec![ResolvedHeadStep {
                assigned_user_id: Some(u),
                eligible_user_ids: Some(vec![u]),
            }],
        ));
    }
    if step.resolver_kind == "GRANT_HOLDER" {
        let role = explicit.ok_or_else(|| {
            LifecycleError::ApprovalHeadUnresolved("grant-holder step is missing role_key".into())
        })?;
        if role != DEFAULT_PAYROLL_GRANT_ROLE_KEY
            && super::super::delegation::required_grant(role).is_none()
        {
            return Err(LifecycleError::ApprovalHeadUnresolved(format!(
                "grant-holder step names {role}, a grant the access catalog does not offer"
            )));
        }
        return Ok((
            role.to_owned(),
            vec![ResolvedHeadStep {
                assigned_user_id: step.user_id,
                eligible_user_ids: step.user_id.map(|u| vec![u]),
            }],
        ));
    }
    Err(LifecycleError::ApprovalHeadUnresolved(format!(
        "unsupported approval resolver kind: {}",
        step.resolver_kind
    )))
}
