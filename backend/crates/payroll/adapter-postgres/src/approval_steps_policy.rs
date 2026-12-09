// SPDX-License-Identifier: LicenseRef-Proprietary
//! Policy-driven step seeding, KST business-day due dates, and delegation
//! resolution for payroll run approval steps.
use std::collections::BTreeSet;

use console_kernel_core::OrgId;
use console_platform_authz::{
    access::{NodeKind, NodeRef},
    cedar_pbac::visible::load_facts,
};
use sqlx::{Postgres, Transaction};
use time::{Date, Duration, OffsetDateTime, Time, Weekday, macros::offset};
use uuid::Uuid;

use crate::lifecycle::LifecycleError;

const DEFAULT_STEP_BUSINESS_DAYS: i64 = 3;

#[derive(sqlx::FromRow)]
struct PolicyStepRow {
    step_kind: String,
    role_key: Option<String>,
    user_id: Option<Uuid>,
    business_days_override: Option<i32>,
}

struct PlannedPayrollStep {
    order: i32,
    kind: String,
    role_key: String,
    assigned_user_id: Option<Uuid>,
    due_at: OffsetDateTime,
}

fn kst_end_of_day(date: Date) -> OffsetDateTime {
    date.with_time(Time::from_hms(18, 0, 0).unwrap_or(Time::MIDNIGHT))
        .assume_offset(offset!(+9))
}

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
    kst_end_of_day(cursor)
}

async fn load_holidays_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    start_kst: Date,
    total_days: i64,
) -> Result<BTreeSet<Date>, LifecycleError> {
    let end_kst = start_kst.saturating_add(Duration::days((total_days.max(1) * 3) + 30));
    let dates: Vec<Date> = sqlx::query_scalar(
        "SELECT holiday_date FROM attendance_public_holidays \
         WHERE holiday_date >= $1 AND holiday_date <= $2",
    )
    .bind(start_kst)
    .bind(end_kst)
    .fetch_all(tx.as_mut())
    .await?;
    Ok(dates.into_iter().collect())
}

pub(crate) async fn seed_steps_for_run_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    run_id: Uuid,
    pay_date: Option<Date>,
) -> Result<(), LifecycleError> {
    sqlx::query("DELETE FROM payroll_run_approval_steps WHERE org_id = $1 AND run_id = $2")
        .bind(org_id)
        .bind(run_id)
        .execute(tx.as_mut())
        .await?;

    let policy: Option<(Uuid, String, i32)> = sqlx::query_as(
        "SELECT id, due_mode, default_step_business_days FROM approval_policies \
         WHERE org_id = $1 AND doc_class = 'payroll_run' AND active = true \
         ORDER BY version DESC LIMIT 1",
    )
    .bind(org_id)
    .fetch_optional(tx.as_mut())
    .await?;

    let start_kst = OffsetDateTime::now_utc().to_offset(offset!(+9)).date();
    let (due_mode, default_days, policy_steps) = if let Some((policy_id, mode, days)) = policy {
        let rows: Vec<PolicyStepRow> = sqlx::query_as(
            "SELECT step_kind, role_key, user_id, business_days_override \
             FROM approval_policy_steps \
             WHERE org_id = $1 AND policy_id = $2 \
             ORDER BY step_order ASC",
        )
        .bind(org_id)
        .bind(policy_id)
        .fetch_all(tx.as_mut())
        .await?;
        (mode, i64::from(days).max(1), rows)
    } else {
        (
            "LEGAL_DEADLINE".to_owned(),
            DEFAULT_STEP_BUSINESS_DAYS,
            Vec::new(),
        )
    };

    let planned: Vec<PlannedPayrollStep> = if policy_steps.is_empty() {
        let due_at = match pay_date {
            Some(d) => kst_end_of_day(d),
            None => {
                let holidays = load_holidays_in_tx(tx, start_kst, default_days).await?;
                add_kst_business_days(start_kst, default_days, &holidays)
            }
        };
        vec![PlannedPayrollStep {
            order: 1,
            kind: "APPROVE".to_owned(),
            role_key: "executive".to_owned(),
            assigned_user_id: None,
            due_at,
        }]
    } else {
        let total_days: i64 = policy_steps
            .iter()
            .map(|r| {
                r.business_days_override
                    .map_or(default_days, |d| i64::from(d).max(1))
            })
            .sum();
        let holidays = load_holidays_in_tx(tx, start_kst, total_days).await?;
        let mut cumulative = 0_i64;
        policy_steps
            .into_iter()
            .enumerate()
            .map(|(idx, step)| {
                let step_days = step
                    .business_days_override
                    .map_or(default_days, |d| i64::from(d).max(1));
                cumulative += step_days;
                let due_at =
                    if due_mode == "LEGAL_DEADLINE" && step.business_days_override.is_none() {
                        pay_date.map(kst_end_of_day).unwrap_or_else(|| {
                            add_kst_business_days(start_kst, cumulative, &holidays)
                        })
                    } else {
                        add_kst_business_days(start_kst, cumulative, &holidays)
                    };
                let role_key = step
                    .role_key
                    .filter(|r| !r.trim().is_empty())
                    .unwrap_or_else(|| "executive".to_owned());
                PlannedPayrollStep {
                    order: i32::try_from(idx + 1).unwrap_or(i32::MAX),
                    kind: step.step_kind,
                    role_key,
                    assigned_user_id: step.user_id,
                    due_at,
                }
            })
            .collect()
    };

    for step in planned {
        sqlx::query(
            "INSERT INTO payroll_run_approval_steps \
             (org_id, run_id, step_order, step_kind, role_key, assigned_user_id, due_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(org_id)
        .bind(run_id)
        .bind(step.order)
        .bind(step.kind)
        .bind(step.role_key)
        .bind(step.assigned_user_id)
        .bind(step.due_at)
        .execute(tx.as_mut())
        .await?;
    }
    Ok(())
}

pub(crate) async fn resolve_delegator_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    actor: Uuid,
    assigned_user_id: Option<Uuid>,
) -> Result<Option<Uuid>, LifecycleError> {
    let allow_delegation: Option<bool> = sqlx::query_scalar(
        "SELECT allow_delegation FROM approval_policies \
         WHERE org_id = $1 AND doc_class = 'payroll_run' AND active = true \
         ORDER BY version DESC LIMIT 1",
    )
    .bind(org_id)
    .fetch_optional(tx.as_mut())
    .await?;
    let delegators: Vec<Uuid> = if allow_delegation.unwrap_or(true) {
        sqlx::query_scalar(
            "SELECT delegator_user_id FROM approval_delegations \
             WHERE org_id = $1 \
               AND delegate_user_id = $2 \
               AND valid_from <= CURRENT_DATE \
               AND valid_to >= CURRENT_DATE \
               AND revoked_at IS NULL \
               AND (doc_classes IS NULL OR 'payroll_run' = ANY(doc_classes)) \
             ORDER BY created_at DESC",
        )
        .bind(org_id)
        .bind(actor)
        .fetch_all(tx.as_mut())
        .await?
    } else {
        Vec::new()
    };

    if let Some(holder) = assigned_user_id {
        if holder == actor {
            return Ok(None);
        }
        if delegators.contains(&holder) {
            return Ok(Some(holder));
        }
        return Err(LifecycleError::InvalidState(
            "approval step is assigned to another approver without active delegation".to_owned(),
        ));
    }

    let org = OrgId::from_uuid(org_id);
    let node = NodeRef {
        kind: NodeKind::Tenant,
        id: org_id,
    };
    let actor_access = load_facts(tx, org, actor).await?;
    if actor_access
        .authorize("payroll_run_manage", node)
        .unwrap_or(false)
    {
        return Ok(None);
    }
    for delegator in delegators {
        let delegator_access = load_facts(tx, org, delegator).await?;
        if delegator_access
            .authorize("payroll_run_manage", node)
            .unwrap_or(false)
        {
            return Ok(Some(delegator));
        }
    }
    Ok(None)
}
