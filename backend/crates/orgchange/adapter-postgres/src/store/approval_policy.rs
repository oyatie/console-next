// SPDX-License-Identifier: LicenseRef-Proprietary
//! Approval step deadlines (delegating to canonical settings domain KST business-day
//! math) and tenant policy step loading (append-only rounds + head resolution).
use crate::*;
use console_platform_db::approval_heads::{
    HeadResolutionAnchor, HeadResolverKind, ResolvedHeadStep,
};
use console_settings_domain::approval_policy::{
    ApprovalDueMode, MAX_EXPANDED_APPROVAL_STEPS, compute_step_due_at_kst,
};
use std::collections::HashSet;
use time::Duration;

#[path = "approval_policy_delegation.rs"]
mod delegation;
#[path = "approval_policy_heads.rs"]
mod heads;

pub(crate) use delegation::{
    active_delegators_in_tx, delegate_name, delegations, delegator_violates_sod_in_tx,
    same_person_in_tx,
};

const DEFAULT_STEP_BUSINESS_DAYS: u32 = 3;

#[derive(Debug, Clone)]
pub(crate) struct PlannedStep {
    pub step_order: i16,
    pub role_key: String,
    pub assigned_user_id: Option<Uuid>,
    pub eligible_user_ids: Option<Vec<Uuid>>,
    pub required_grant: Option<String>,
    pub due_at: OffsetDateTime,
}

async fn load_holidays_in_tx(
    tx: Tx<'_, '_>,
    start_kst: Date,
    max_business_days: u32,
) -> Result<HashSet<Date>, PgOrgChangeError> {
    let span = (i64::from(max_business_days.max(1)) * 3) + 30;
    let end_kst = start_kst.saturating_add(Duration::days(span));
    let rows: Vec<Date> = sqlx::query_scalar(
        "SELECT holiday_date FROM attendance_public_holidays \
         WHERE holiday_date >= $1 AND holiday_date <= $2",
    )
    .bind(start_kst)
    .bind(end_kst)
    .fetch_all(tx.as_mut())
    .await?;
    Ok(rows.into_iter().collect())
}

/// Plans org-change approval steps using the active `approval_policies` row for
/// `org_structure` when policies are released and one is saved, or the canonical
/// 4-step chain at +3 KST business days per step otherwise.
pub(crate) async fn plan_steps_in_tx(
    tx: Tx<'_, '_>,
    org: OrgId,
    request: &RequestRow,
    nodes: &super::draft_admission::RequestNodes,
    start_kst: Date,
    policies: bool,
) -> Result<Vec<PlannedStep>, PgOrgChangeError> {
    if !policies {
        return builtin_chain_in_tx(tx, start_kst, DEFAULT_STEP_BUSINESS_DAYS).await;
    }
    let policy: Option<(Uuid, i32)> = sqlx::query_as(
        "SELECT id, default_step_business_days FROM approval_policies \
         WHERE org_id = $1 AND doc_class = 'org_structure' AND active = true \
         ORDER BY version DESC LIMIT 1",
    )
    .bind(*org.as_uuid())
    .fetch_optional(tx.as_mut())
    .await?;

    let default_days: u32 = policy
        .and_then(|(_, d)| u32::try_from(d).ok())
        .map(|d| d.max(1))
        .unwrap_or(DEFAULT_STEP_BUSINESS_DAYS);

    let policy_rows: Vec<heads::PolicyStepRow> = if let Some((policy_id, _)) = policy {
        sqlx::query_as(
            "SELECT resolver_kind, role_key, user_id, business_days_override, \
                    allow_acting_head, co_head_rule \
             FROM approval_policy_steps \
             WHERE org_id = $1 AND policy_id = $2 AND step_kind IN ('APPROVE', 'AGREE') \
             ORDER BY step_order ASC",
        )
        .bind(*org.as_uuid())
        .bind(policy_id)
        .fetch_all(tx.as_mut())
        .await?
    } else {
        Vec::new()
    };

    if policy_rows.is_empty() {
        return builtin_chain_in_tx(tx, start_kst, default_days).await;
    }

    let total_days: u32 = policy_rows
        .iter()
        .map(|r| {
            r.business_days_override
                .and_then(|d| u32::try_from(d).ok())
                .map_or(default_days, |d| d.max(1))
        })
        .fold(0_u32, u32::saturating_add);
    let holidays = load_holidays_in_tx(tx, start_kst, total_days).await?;
    let anchor = if policy_rows
        .iter()
        .any(|r| HeadResolverKind::parse(&r.resolver_kind).is_some())
    {
        heads::resolve_org_change_anchor_in_tx(tx, org, request, start_kst).await?
    } else {
        HeadResolutionAnchor::default()
    };

    let mut cumulative = 0_u32;
    let mut order = 0_i16;
    let mut planned = Vec::new();
    let mut named = HashSet::new();
    for step in &policy_rows {
        let step_days = step
            .business_days_override
            .and_then(|d| u32::try_from(d).ok())
            .map_or(default_days, |d| d.max(1));
        cumulative = cumulative.saturating_add(step_days);
        let due_at = compute_step_due_at_kst(
            start_kst,
            cumulative,
            &holidays,
            None,
            ApprovalDueMode::BusinessDays,
        );
        let (role_key, required_grant, resolved) =
            heads::resolve_policy_step_in_tx(tx, org, step, anchor, start_kst).await?;
        for item in resolved {
            let (assigned_user_id, eligible_user_ids) =
                deciders_in_tx(tx, org, request.drafted_by, nodes, &mut named, item).await?;
            order = order.saturating_add(1);
            planned.push(PlannedStep {
                step_order: order,
                role_key: role_key.clone(),
                assigned_user_id,
                eligible_user_ids,
                required_grant: required_grant.clone(),
                due_at,
            });
        }
    }
    if planned.len() > MAX_EXPANDED_APPROVAL_STEPS {
        return Err(KernelError::validation(format!(
            "expanded approval route exceeds maximum of {MAX_EXPANDED_APPROVAL_STEPS} steps"
        ))
        .into());
    }
    Ok(planned)
}

async fn builtin_chain_in_tx(
    tx: Tx<'_, '_>,
    start_kst: Date,
    step_days: u32,
) -> Result<Vec<PlannedStep>, PgOrgChangeError> {
    let total_days =
        step_days.saturating_mul(u32::try_from(ApprovalRoleKey::ORDER.len()).unwrap_or(4));
    let holidays = load_holidays_in_tx(tx, start_kst, total_days).await?;
    let mut cumulative = 0_u32;
    let mut planned = Vec::with_capacity(ApprovalRoleKey::ORDER.len());
    for (idx, role) in ApprovalRoleKey::ORDER.into_iter().enumerate() {
        cumulative = cumulative.saturating_add(step_days);
        planned.push(PlannedStep {
            step_order: i16::try_from(idx + 1).unwrap_or(i16::MAX),
            role_key: role.as_db().to_owned(),
            assigned_user_id: None,
            eligible_user_ids: None,
            required_grant: None,
            due_at: compute_step_due_at_kst(
                start_kst,
                cumulative,
                &holidays,
                None,
                ApprovalDueMode::BusinessDays,
            ),
        });
    }
    Ok(planned)
}

/// The resolved deciders who could decide the step: not anyone who cannot approve
/// now, the drafter, or anyone named on an earlier step of this round, whom
/// separation of duties would refuse. A step left with none falls to every approver.
async fn deciders_in_tx(
    tx: Tx<'_, '_>,
    org: OrgId,
    drafted_by: Uuid,
    nodes: &super::draft_admission::RequestNodes,
    named: &mut HashSet<Uuid>,
    item: ResolvedHeadStep,
) -> Result<(Option<Uuid>, Option<Vec<Uuid>>), PgOrgChangeError> {
    let gate =
        super::step_authority::StepGate::new(item.assigned_user_id, item.eligible_user_ids, None);
    let mut kept = Vec::new();
    for user in gate.holders {
        if !named.contains(&user)
            && !same_person_in_tx(tx, org, drafted_by, user).await?
            && super::step_authority::can_approve_in_tx(tx, org, user, nodes).await?
        {
            kept.push(user);
        }
    }
    named.extend(kept.iter().copied());
    let only = match kept.as_slice() {
        [only] => Some(*only),
        _ => None,
    };
    let assigned = item.assigned_user_id.filter(|a| kept.contains(a)).or(only);
    Ok((assigned, (!kept.is_empty()).then_some(kept)))
}

/// Appends a new submission round of approval steps without mutating or deleting
/// prior rounds (`next_round = COALESCE(MAX(round), 0) + 1`).
pub(crate) async fn insert_round_steps_in_tx(
    tx: Tx<'_, '_>,
    org: OrgId,
    request_id: Uuid,
    steps: &[PlannedStep],
) -> Result<(), PgOrgChangeError> {
    let next_round: i16 = sqlx::query_scalar(
        "SELECT (COALESCE(MAX(round), 0) + 1)::smallint \
         FROM org_change_approval_steps WHERE org_id = $1 AND request_id = $2",
    )
    .bind(*org.as_uuid())
    .bind(request_id)
    .fetch_one(tx.as_mut())
    .await?;

    for step in steps {
        sqlx::query(
            "INSERT INTO org_change_approval_steps \
             (org_id, request_id, round, step_order, role_key, decision, \
              due_at, assigned_user_id, eligible_user_ids, required_grant) \
             VALUES ($1, $2, $3, $4, $5, 'PENDING', $6, $7, $8, $9)",
        )
        .bind(*org.as_uuid())
        .bind(request_id)
        .bind(next_round)
        .bind(step.step_order)
        .bind(&step.role_key)
        .bind(step.due_at)
        .bind(step.assigned_user_id)
        .bind(&step.eligible_user_ids)
        .bind(&step.required_grant)
        .execute(tx.as_mut())
        .await?;
    }
    Ok(())
}
