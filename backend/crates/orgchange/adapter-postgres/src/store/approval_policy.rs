// SPDX-License-Identifier: LicenseRef-Proprietary
//! Approval step deadlines (KST business days skipping holidays), tenant policy
//! step loading (append-only rounds + head resolution), and active delegation.
use crate::*;
use console_platform_authz::{
    access::{NodeKind, NodeRef},
    cedar_pbac::visible::load_facts,
};
use console_platform_db::approval_heads::{HeadResolutionAnchor, HeadResolverKind};
use std::collections::BTreeSet;
use time::{Duration, Time, Weekday};

#[path = "approval_policy_heads.rs"]
mod heads;

const DEFAULT_STEP_BUSINESS_DAYS: i64 = 3;
const MAX_EXPANDED_STEPS: usize = 100;

#[derive(Debug, Clone)]
pub(crate) struct PlannedStep {
    pub step_order: i16,
    pub role_key: String,
    pub assigned_user_id: Option<Uuid>,
    pub eligible_user_ids: Option<Vec<Uuid>>,
    pub due_at: OffsetDateTime,
}

/// Pure KST business-day advance skipping Saturday, Sunday, and `holidays`,
/// returning 18:00:00 KST on the resulting business date.
#[must_use]
pub(crate) fn add_kst_business_days(
    start_kst: Date,
    business_days: i64,
    holidays: &BTreeSet<Date>,
) -> OffsetDateTime {
    let mut cursor = start_kst;
    let mut remaining = business_days.max(1);
    while remaining > 0 {
        cursor = cursor.saturating_add(Duration::days(1));
        if matches!(cursor.weekday(), Weekday::Saturday | Weekday::Sunday)
            || holidays.contains(&cursor)
        {
            continue;
        }
        remaining -= 1;
    }
    cursor
        .with_time(Time::from_hms(18, 0, 0).unwrap_or(Time::MIDNIGHT))
        .assume_offset(offset!(+9))
}

async fn load_holidays_in_tx(
    tx: Tx<'_, '_>,
    start_kst: Date,
    max_business_days: i64,
) -> Result<BTreeSet<Date>, PgOrgChangeError> {
    let span = (max_business_days.max(1) * 3) + 30;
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
/// `org_structure` when present, or the canonical 4-step chain at +3 KST business
/// days per step otherwise.
pub(crate) async fn plan_steps_in_tx(
    tx: Tx<'_, '_>,
    org: OrgId,
    request: &RequestRow,
    start_kst: Date,
) -> Result<Vec<PlannedStep>, PgOrgChangeError> {
    let policy: Option<(Uuid, i32)> = sqlx::query_as(
        "SELECT id, default_step_business_days FROM approval_policies \
         WHERE org_id = $1 AND doc_class = 'org_structure' AND active = true \
         ORDER BY version DESC LIMIT 1",
    )
    .bind(*org.as_uuid())
    .fetch_optional(tx.as_mut())
    .await?;

    let default_days = policy
        .map(|(_, d)| i64::from(d).max(1))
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
        let total_days = default_days * i64::try_from(ApprovalRoleKey::ORDER.len()).unwrap_or(4);
        let holidays = load_holidays_in_tx(tx, start_kst, total_days).await?;
        let mut cumulative = 0_i64;
        let mut planned = Vec::with_capacity(ApprovalRoleKey::ORDER.len());
        for (idx, role) in ApprovalRoleKey::ORDER.into_iter().enumerate() {
            cumulative += default_days;
            planned.push(PlannedStep {
                step_order: i16::try_from(idx + 1).unwrap_or(i16::MAX),
                role_key: role.as_db().to_owned(),
                assigned_user_id: None,
                eligible_user_ids: None,
                due_at: add_kst_business_days(start_kst, cumulative, &holidays),
            });
        }
        return Ok(planned);
    }

    let total_days: i64 = policy_rows
        .iter()
        .map(|r| {
            r.business_days_override
                .map_or(default_days, |d| i64::from(d).max(1))
        })
        .sum();
    let holidays = load_holidays_in_tx(tx, start_kst, total_days).await?;
    let anchor = if policy_rows
        .iter()
        .any(|r| HeadResolverKind::parse(&r.resolver_kind).is_some())
    {
        heads::resolve_org_change_anchor_in_tx(tx, org, request, start_kst).await?
    } else {
        HeadResolutionAnchor::default()
    };

    let mut cumulative = 0_i64;
    let mut order = 0_i16;
    let mut planned = Vec::new();
    for step in &policy_rows {
        cumulative += step
            .business_days_override
            .map_or(default_days, |d| i64::from(d).max(1));
        let due_at = add_kst_business_days(start_kst, cumulative, &holidays);
        let (role_key, resolved) =
            heads::resolve_policy_step_in_tx(tx, org, step, anchor, start_kst).await?;
        for item in resolved {
            order = order.saturating_add(1);
            planned.push(PlannedStep {
                step_order: order,
                role_key: role_key.clone(),
                assigned_user_id: item.assigned_user_id,
                eligible_user_ids: item.eligible_user_ids,
                due_at,
            });
        }
    }
    if planned.len() > MAX_EXPANDED_STEPS {
        return Err(KernelError::validation(format!(
            "expanded approval route exceeds maximum of {MAX_EXPANDED_STEPS} steps"
        ))
        .into());
    }
    Ok(planned)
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
              due_at, assigned_user_id, eligible_user_ids) \
             VALUES ($1, $2, $3, $4, $5, 'PENDING', $6, $7, $8)",
        )
        .bind(*org.as_uuid())
        .bind(request_id)
        .bind(next_round)
        .bind(step.step_order)
        .bind(&step.role_key)
        .bind(step.due_at)
        .bind(step.assigned_user_id)
        .bind(&step.eligible_user_ids)
        .execute(tx.as_mut())
        .await?;
    }
    Ok(())
}

/// Lists active delegators who have granted `actor` substitute approval authority
/// for `org_structure` today when tenant policy permits delegation.
pub(crate) async fn active_delegators_in_tx(
    tx: Tx<'_, '_>,
    org: OrgId,
    actor: UserId,
) -> Result<Vec<Uuid>, PgOrgChangeError> {
    let rows: Vec<Uuid> = sqlx::query_scalar(
        "SELECT d.delegator_user_id FROM approval_delegations d \
         WHERE d.org_id = $1 AND d.delegate_user_id = $2 \
           AND d.valid_from <= CURRENT_DATE AND d.valid_to >= CURRENT_DATE \
           AND d.revoked_at IS NULL \
           AND (d.doc_classes IS NULL OR 'org_structure' = ANY(d.doc_classes)) \
           AND COALESCE((SELECT p.allow_delegation FROM approval_policies p \
                         WHERE p.org_id = $1 AND p.doc_class = 'org_structure' AND p.active = true \
                         ORDER BY p.version DESC LIMIT 1), true) \
         ORDER BY d.created_at DESC",
    )
    .bind(*org.as_uuid())
    .bind(*actor.as_uuid())
    .fetch_all(tx.as_mut())
    .await?;
    Ok(rows)
}

/// Finds the first active delegator of `actor` who holds `org_change_approve`.
pub(crate) async fn delegated_approver_in_tx(
    tx: Tx<'_, '_>,
    org: OrgId,
    actor: UserId,
) -> Result<Option<Uuid>, PgOrgChangeError> {
    let delegators = active_delegators_in_tx(tx, org, actor).await?;
    if delegators.is_empty() {
        return Ok(None);
    }
    let node = NodeRef {
        kind: NodeKind::Tenant,
        id: *org.as_uuid(),
    };
    for delegator in delegators {
        let access = load_facts(tx, org, delegator).await?;
        if access
            .authorize("org_change_approve", node)
            .unwrap_or(false)
        {
            return Ok(Some(delegator));
        }
    }
    Ok(None)
}

/// Resolves `acted_as_delegate_for` for a step decision, honoring co-head `eligible_user_ids`.
pub(crate) async fn resolve_step_delegator_in_tx(
    tx: Tx<'_, '_>,
    org: OrgId,
    actor: UserId,
    assigned_user_id: Option<Uuid>,
    eligible_user_ids: Option<&[Uuid]>,
) -> Result<Option<Uuid>, PgOrgChangeError> {
    let holders: Vec<Uuid> = match eligible_user_ids {
        Some(ids) if !ids.is_empty() => ids.to_vec(),
        _ => assigned_user_id.into_iter().collect(),
    };
    if !holders.is_empty() {
        if holders.contains(actor.as_uuid()) {
            return Ok(None);
        }
        let delegators = active_delegators_in_tx(tx, org, actor).await?;
        if let Some(holder) = delegators.iter().find(|d| holders.contains(d)).copied() {
            return Ok(Some(holder));
        }
        return Err(KernelError::forbidden(
            "approval step is assigned to another approver without active delegation",
        )
        .with_code("org_change.refuse.missing_grant")
        .into());
    }
    let node = NodeRef {
        kind: NodeKind::Tenant,
        id: *org.as_uuid(),
    };
    let access = load_facts(tx, org, *actor.as_uuid()).await?;
    if access
        .authorize("org_change_approve", node)
        .unwrap_or(false)
    {
        return Ok(None);
    }
    delegated_approver_in_tx(tx, org, actor).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::date;

    #[test]
    fn kst_business_days_skip_weekends_and_holidays() {
        let wed = date!(2026 - 12 - 09);
        let due = add_kst_business_days(wed, 3, &BTreeSet::new());
        assert_eq!(due.date(), date!(2026 - 12 - 14));
        assert_eq!(due.offset(), offset!(+9));

        let mut holidays = BTreeSet::new();
        holidays.insert(date!(2026 - 12 - 14));
        let due_with_holiday = add_kst_business_days(wed, 3, &holidays);
        assert_eq!(due_with_holiday.date(), date!(2026 - 12 - 15));
    }
}
