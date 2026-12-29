// SPDX-License-Identifier: LicenseRef-Proprietary
//! Policy-driven append-only step seeding, dated head resolution, and canonical
//! KST due dates for payroll run approval steps.
use std::collections::HashSet;

use console_platform_db::approval_heads::{
    HeadResolutionAnchor, HeadResolverKind, ResolvedHeadStep,
};
use console_settings_domain::approval_policy::{
    ApprovalDueMode, DEFAULT_STEP_BUSINESS_DAYS, MAX_EXPANDED_APPROVAL_STEPS,
    compute_step_due_at_kst,
};
use sqlx::{Postgres, Transaction};
use time::{Date, Duration};
use uuid::Uuid;

use crate::lifecycle::LifecycleError;

pub(crate) const DEFAULT_PAYROLL_GRANT_ROLE_KEY: &str = "payroll_run_manage";
type Tx<'a> = Transaction<'a, Postgres>;

#[derive(sqlx::FromRow)]
struct PolicyStepRow {
    step_kind: String,
    resolver_kind: String,
    role_key: Option<String>,
    user_id: Option<Uuid>,
    business_days_override: Option<i32>,
    allow_acting_head: bool,
    co_head_rule: String,
}

#[path = "approval_steps_heads.rs"]
mod heads;
use heads::{resolve_anchor_in_tx, resolve_step_in_tx};

/// Refuses RETURN when the active payroll policy turned it off; a tenant
/// without a policy may return.
pub(crate) async fn refuse_disabled_return_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    decision: &str,
) -> Result<(), LifecycleError> {
    if decision != "RETURN" {
        return Ok(());
    }
    let allowed: Option<bool> = sqlx::query_scalar(
        "SELECT allow_return FROM approval_policies \
         WHERE org_id = $1 AND doc_class = 'payroll_run' AND active = true \
         ORDER BY version DESC LIMIT 1",
    )
    .bind(org_id)
    .fetch_optional(tx.as_mut())
    .await?;
    if allowed == Some(false) {
        return Err(LifecycleError::InvalidState(
            "the payroll approval policy does not allow returning a run".into(),
        ));
    }
    Ok(())
}

/// The named deciders who can decide the step: not the submitter, not the sole
/// decider of an earlier step of this round (separation of duties would refuse
/// them), and nobody without payroll authority over the run or the step's
/// grant. `None` when the step names people and none of them remain; a step
/// that names nobody stays open to every authorized approver.
async fn deciders_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    (org_id, run_id, submitter): (Uuid, Uuid, Option<Uuid>),
    named: &mut HashSet<Uuid>,
    role_key: &str,
    item: ResolvedHeadStep,
) -> Result<Option<ResolvedHeadStep>, LifecycleError> {
    let holders: Vec<Uuid> = match &item.eligible_user_ids {
        Some(ids) if !ids.is_empty() => ids.clone(),
        _ => item.assigned_user_id.into_iter().collect(),
    };
    if holders.is_empty() {
        return Ok(Some(item));
    }
    let grant = super::delegation::required_grant(role_key);
    let mut kept = Vec::new();
    for user in holders {
        let same_as_submitter = match submitter {
            Some(maker) => sqlx::query_scalar(
                "SELECT ($2 = $3) OR COALESCE(d.maker_person IS NOT NULL AND d.maker_person = d.checker_person, false) \
                 FROM public.console_decision_people($1, $2, $3) d",
            )
            .bind(org_id)
            .bind(maker)
            .bind(user)
            .fetch_one(tx.as_mut())
            .await?,
            None => false,
        };
        if !same_as_submitter
            && !named.contains(&user)
            && super::delegation::decides_in_tx(tx, org_id, run_id, user, grant).await?
        {
            kept.push(user);
        }
    }
    if let [only] = kept.as_slice() {
        named.insert(*only);
    }
    if kept.is_empty() {
        return Ok(None);
    }
    Ok(Some(ResolvedHeadStep {
        assigned_user_id: item.assigned_user_id.filter(|a| kept.contains(a)),
        eligible_user_ids: item.eligible_user_ids.map(|_| kept),
    }))
}

pub(crate) async fn seed_steps_for_run_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    run_id: Uuid,
    pay_date: Option<Date>,
    submitter: Option<Uuid>,
) -> Result<(), LifecycleError> {
    let round: i16 = sqlx::query_scalar(
        "SELECT (COALESCE(MAX(round), 0) + 1)::smallint FROM payroll_run_approval_steps \
         WHERE org_id = $1 AND run_id = $2",
    )
    .bind(org_id)
    .bind(run_id)
    .fetch_one(tx.as_mut())
    .await?;
    let policy: Option<(Uuid, String, i32)> = sqlx::query_as(
        "SELECT id, due_mode, default_step_business_days FROM approval_policies \
         WHERE org_id = $1 AND doc_class = 'payroll_run' AND active = true \
         ORDER BY version DESC LIMIT 1",
    )
    .bind(org_id)
    .fetch_optional(tx.as_mut())
    .await?;
    let today = super::today_kst();
    let default_fallback_days = u32::try_from(DEFAULT_STEP_BUSINESS_DAYS).unwrap_or(3);
    let (due_mode, default_days, mut steps) = match policy {
        Some((pid, mode, days)) => (
            mode.parse::<ApprovalDueMode>()
                .unwrap_or(ApprovalDueMode::LegalDeadline),
            u32::try_from(days)
                .map(|d| d.max(1))
                .unwrap_or(default_fallback_days),
            sqlx::query_as::<_, PolicyStepRow>(
                "SELECT step_kind, resolver_kind, role_key, user_id, business_days_override, allow_acting_head, co_head_rule \
                 FROM approval_policy_steps WHERE org_id = $1 AND policy_id = $2 ORDER BY step_order ASC",
            )
            .bind(org_id)
            .bind(pid)
            .fetch_all(tx.as_mut())
            .await?,
        ),
        None => (
            ApprovalDueMode::LegalDeadline,
            default_fallback_days,
            Vec::new(),
        ),
    };
    if steps.is_empty() {
        steps.push(PolicyStepRow {
            step_kind: "APPROVE".into(),
            resolver_kind: "GRANT_HOLDER".into(),
            role_key: Some(DEFAULT_PAYROLL_GRANT_ROLE_KEY.into()),
            user_id: None,
            business_days_override: None,
            allow_acting_head: false,
            co_head_rule: "ANY".into(),
        });
    }
    let step_days = |ov: Option<i32>| {
        ov.and_then(|d| u32::try_from(d).ok())
            .map_or(default_days, |d| d.max(1))
    };
    let total_days: u32 = steps
        .iter()
        .map(|r| step_days(r.business_days_override))
        .fold(0_u32, u32::saturating_add);
    let end = today.saturating_add(Duration::days((i64::from(total_days.max(1)) * 3) + 30));
    let holidays: HashSet<Date> = sqlx::query_scalar::<_, Date>(
        "SELECT holiday_date FROM attendance_public_holidays \
         WHERE holiday_date >= $1 AND holiday_date <= $2",
    )
    .bind(today)
    .bind(end)
    .fetch_all(tx.as_mut())
    .await?
    .into_iter()
    .collect();
    let anchor = if steps
        .iter()
        .any(|s| HeadResolverKind::parse(&s.resolver_kind).is_some())
    {
        resolve_anchor_in_tx(tx, org_id, run_id, submitter, today).await?
    } else {
        HeadResolutionAnchor::default()
    };
    let (mut cum, mut order) = (0_u32, 0_i32);
    let mut planned = Vec::new();
    let mut named = HashSet::new();
    for s in &steps {
        cum = cum.saturating_add(step_days(s.business_days_override));
        let effective_mode =
            if due_mode == ApprovalDueMode::LegalDeadline && s.business_days_override.is_none() {
                ApprovalDueMode::LegalDeadline
            } else {
                ApprovalDueMode::BusinessDays
            };
        let due = compute_step_due_at_kst(today, cum, &holidays, pay_date, effective_mode);
        let (role_key, resolved) = resolve_step_in_tx(tx, org_id, s, anchor, today).await?;
        for item in resolved {
            order = order.saturating_add(1);
            if !matches!(s.step_kind.as_str(), "APPROVE" | "AGREE") {
                planned.push((order, s.step_kind.as_str(), role_key.clone(), item, due));
                continue;
            }
            let item = deciders_in_tx(
                tx,
                (org_id, run_id, submitter),
                &mut named,
                &role_key,
                item,
            )
            .await?
            .ok_or_else(|| {
                LifecycleError::ApprovalHeadUnresolved(format!(
                    "approval step {order} ({}) has nobody who can decide it: each person it names \
                     submitted this run, decides an earlier step, or lacks payroll authority over it",
                    s.resolver_kind
                ))
            })?;
            planned.push((order, s.step_kind.as_str(), role_key.clone(), item, due));
        }
    }
    if planned.len() > MAX_EXPANDED_APPROVAL_STEPS {
        return Err(LifecycleError::Validation(format!(
            "expanded payroll route exceeds {MAX_EXPANDED_APPROVAL_STEPS} steps"
        )));
    }
    for (ord, kind, role_key, item, due) in planned {
        sqlx::query(
            "INSERT INTO payroll_run_approval_steps \
             (org_id, run_id, round, step_order, step_kind, role_key, assigned_user_id, eligible_user_ids, due_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
        )
        .bind(org_id)
        .bind(run_id)
        .bind(round)
        .bind(ord)
        .bind(kind)
        .bind(role_key)
        .bind(item.assigned_user_id)
        .bind(item.eligible_user_ids)
        .bind(due)
        .execute(tx.as_mut())
        .await?;
    }
    Ok(())
}

/// An approval waits for a fresh passkey where the tenant asks for one, read in the write
/// transaction so a setting turned on after the caller's read still holds; and for a
/// recalculation where the closed attendance the run read has changed since, days that no run
/// lists came up, or the run did not ask about time that nobody approved.
pub(super) async fn refuse_unready_approval_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    input: &super::PayrollStepDecisionInput<'_>,
) -> Result<(), LifecycleError> {
    if !input.decision.trim().eq_ignore_ascii_case("APPROVE") {
        return Ok(());
    }
    if !input.step_up_verified && step_up_required_in_tx(tx, org_id).await? {
        return Err(LifecycleError::StepUpRequired);
    }
    if crate::roster::attendance_changed_in_tx(tx, input.run_id).await? {
        return Err(crate::roster::attendance_changed());
    }
    crate::roster::refuse_days_not_listed_in_tx(tx, input.run_id).await?;
    crate::lifecycle::open_time::refuse_unasked_in_tx(tx, input.run_id).await
}

/// Whether the tenant approves payroll runs only with a fresh passkey step-up.
pub(super) async fn step_up_required_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
) -> Result<bool, LifecycleError> {
    use console_platform_db::settings_read::{SettingKey, SettingValue, resolve_in_tx};
    let now: time::OffsetDateTime = sqlx::query_scalar("SELECT now()")
        .fetch_one(tx.as_mut())
        .await?;
    let key = SettingKey::ApprovalStepUpPayrollRun;
    let resolved = resolve_in_tx(
        tx.as_mut(),
        console_kernel_core::OrgId::from_uuid(org_id),
        &[key],
        None,
        now,
    )
    .await
    .map_err(|err| {
        LifecycleError::InvalidState(format!("payroll approval policy is unavailable: {err}"))
    })?;
    Ok(matches!(
        resolved.get(&key),
        Some(Ok(v)) if matches!(v.value, SettingValue::Bool(true))
    ))
}
