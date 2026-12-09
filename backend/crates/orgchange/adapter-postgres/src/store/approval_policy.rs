// SPDX-License-Identifier: LicenseRef-Proprietary
//! Approval step deadlines (KST business days skipping holidays), tenant policy
//! step loading, and active delegation resolution for org-change approvals.
use crate::*;
use console_platform_authz::{
    access::{NodeKind, NodeRef},
    cedar_pbac::visible::load_facts,
};
use std::collections::BTreeSet;
use time::{Duration, Time, Weekday};

const DEFAULT_STEP_BUSINESS_DAYS: i64 = 3;

#[derive(Debug, Clone)]
pub(crate) struct PlannedStep {
    pub step_order: i16,
    pub role_key: ApprovalRoleKey,
    pub assigned_user_id: Option<Uuid>,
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

    let mut raw_steps: Vec<(ApprovalRoleKey, Option<Uuid>, i64)> = Vec::new();
    if let Some((policy_id, _)) = policy {
        let rows: Vec<(Option<String>, Option<Uuid>, Option<i32>)> = sqlx::query_as(
            "SELECT role_key, user_id, business_days_override \
             FROM approval_policy_steps \
             WHERE org_id = $1 AND policy_id = $2 AND step_kind IN ('APPROVE', 'AGREE') \
             ORDER BY step_order ASC",
        )
        .bind(*org.as_uuid())
        .bind(policy_id)
        .fetch_all(tx.as_mut())
        .await?;
        for (role_key, user_id, override_days) in rows {
            let parsed_role = role_key
                .as_deref()
                .and_then(|r| ApprovalRoleKey::from_db(r).ok())
                .unwrap_or(ApprovalRoleKey::Executive);
            let step_days = override_days.map_or(default_days, |d| i64::from(d).max(1));
            raw_steps.push((parsed_role, user_id, step_days));
        }
    }

    if raw_steps.is_empty() {
        for role in ApprovalRoleKey::ORDER {
            raw_steps.push((role, None, default_days));
        }
    }

    let total_days: i64 = raw_steps.iter().map(|(_, _, d)| *d).sum();
    let holidays = load_holidays_in_tx(tx, start_kst, total_days).await?;
    let mut cumulative = 0_i64;
    let mut planned = Vec::with_capacity(raw_steps.len());
    for (idx, (role_key, assigned_user_id, step_days)) in raw_steps.into_iter().enumerate() {
        cumulative += step_days;
        planned.push(PlannedStep {
            step_order: i16::try_from(idx + 1).unwrap_or(i16::MAX),
            role_key,
            assigned_user_id,
            due_at: add_kst_business_days(start_kst, cumulative, &holidays),
        });
    }
    Ok(planned)
}

/// Inserts or resets approval steps cleanly when submitting or resubmitting a
/// `RETURNED` request.
pub(crate) async fn upsert_steps_in_tx(
    tx: Tx<'_, '_>,
    org: OrgId,
    request_id: Uuid,
    steps: &[PlannedStep],
) -> Result<(), PgOrgChangeError> {
    for step in steps {
        sqlx::query(
            "INSERT INTO org_change_approval_steps \
             (org_id, request_id, step_order, role_key, decision, decided_by, decided_at, \
              memo, reason_code, sole_holder_exception_id, due_at, assigned_user_id, \
              acted_as_delegate_for) \
             VALUES ($1, $2, $3, $4, 'PENDING', NULL, NULL, NULL, NULL, NULL, $5, $6, NULL) \
             ON CONFLICT (org_id, request_id, step_order) DO UPDATE SET \
               role_key = EXCLUDED.role_key, \
               decision = 'PENDING', \
               decided_by = NULL, \
               decided_at = NULL, \
               memo = NULL, \
               reason_code = NULL, \
               sole_holder_exception_id = NULL, \
               due_at = EXCLUDED.due_at, \
               assigned_user_id = EXCLUDED.assigned_user_id, \
               acted_as_delegate_for = NULL",
        )
        .bind(*org.as_uuid())
        .bind(request_id)
        .bind(step.step_order)
        .bind(step.role_key.as_db())
        .bind(step.due_at)
        .bind(step.assigned_user_id)
        .execute(tx.as_mut())
        .await?;
    }
    Ok(())
}

/// Checks whether active delegation is permitted by the tenant's `org_structure`
/// policy (defaults to true when no explicit policy row exists).
async fn delegation_allowed_in_tx(tx: Tx<'_, '_>, org: OrgId) -> Result<bool, PgOrgChangeError> {
    let allowed: Option<bool> = sqlx::query_scalar(
        "SELECT allow_delegation FROM approval_policies \
         WHERE org_id = $1 AND doc_class = 'org_structure' AND active = true \
         ORDER BY version DESC LIMIT 1",
    )
    .bind(*org.as_uuid())
    .fetch_optional(tx.as_mut())
    .await?;
    Ok(allowed.unwrap_or(true))
}

/// Lists active delegators who have granted `actor` substitute approval authority
/// for `org_structure` today.
pub(crate) async fn active_delegators_in_tx(
    tx: Tx<'_, '_>,
    org: OrgId,
    actor: UserId,
) -> Result<Vec<Uuid>, PgOrgChangeError> {
    if !delegation_allowed_in_tx(tx, org).await? {
        return Ok(Vec::new());
    }
    let rows: Vec<Uuid> = sqlx::query_scalar(
        "SELECT delegator_user_id FROM approval_delegations \
         WHERE org_id = $1 \
           AND delegate_user_id = $2 \
           AND valid_from <= CURRENT_DATE \
           AND valid_to >= CURRENT_DATE \
           AND revoked_at IS NULL \
           AND (doc_classes IS NULL OR 'org_structure' = ANY(doc_classes)) \
         ORDER BY created_at DESC",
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

/// Resolves `acted_as_delegate_for` for a step decision.
pub(crate) async fn resolve_step_delegator_in_tx(
    tx: Tx<'_, '_>,
    org: OrgId,
    actor: UserId,
    assigned_user_id: Option<Uuid>,
) -> Result<Option<Uuid>, PgOrgChangeError> {
    if let Some(holder) = assigned_user_id {
        if holder == *actor.as_uuid() {
            return Ok(None);
        }
        let delegators = active_delegators_in_tx(tx, org, actor).await?;
        if delegators.contains(&holder) {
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

/// Returns `step_id` for the first round or a fresh UUID when a prior round
/// already recorded `step_id` in `gov_approvals` before return and resubmit.
pub(crate) async fn gov_approval_ref_in_tx(
    tx: Tx<'_, '_>,
    org: OrgId,
    step_id: Uuid,
) -> Result<Uuid, PgOrgChangeError> {
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM gov_approvals WHERE org_id = $1 AND request_ref = $2)",
    )
    .bind(*org.as_uuid())
    .bind(step_id)
    .fetch_one(tx.as_mut())
    .await?;
    Ok(if exists { Uuid::new_v4() } else { step_id })
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::date;

    #[test]
    fn kst_business_days_skip_weekends_and_holidays() {
        // 2026-12-09 is Wednesday; +3 business days skips Sat/Sun -> Mon 2026-12-14.
        let wed = date!(2026 - 12 - 09);
        let due = add_kst_business_days(wed, 3, &BTreeSet::new());
        assert_eq!(due.date(), date!(2026 - 12 - 14));
        assert_eq!(due.offset(), offset!(+9));

        // Adding Monday 2026-12-14 as a public holiday pushes due date to Tuesday 2026-12-15.
        let mut holidays = BTreeSet::new();
        holidays.insert(date!(2026 - 12 - 14));
        let due_with_holiday = add_kst_business_days(wed, 3, &holidays);
        assert_eq!(due_with_holiday.date(), date!(2026 - 12 - 15));
    }
}
