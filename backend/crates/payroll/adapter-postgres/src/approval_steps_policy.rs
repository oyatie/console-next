// SPDX-License-Identifier: LicenseRef-Proprietary
//! Policy-driven append-only step seeding, dated head resolution, due dates,
//! and delegation/co-head eligibility for payroll run approval steps.
use std::collections::BTreeSet;

use console_kernel_core::OrgId;
use console_platform_authz::{
    access::{NodeKind, NodeRef},
    cedar_pbac::visible::load_facts,
};
use console_platform_db::approval_heads::{
    CoHeadRule, HeadResolutionAnchor, HeadResolverKind, ResolveHeadError, ResolvedHeadStep,
    resolve_head_steps_in_tx, resolve_workplace_for_org_unit_in_tx,
};
use sqlx::{Postgres, Transaction};
use time::{Date, Duration, OffsetDateTime, Time, Weekday, macros::offset};
use uuid::Uuid;

use crate::lifecycle::LifecycleError;

const DEFAULT_DAYS: i64 = 3;
const MAX_EXPANDED_STEPS: usize = 100;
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

fn kst_eod(date: Date) -> OffsetDateTime {
    date.with_time(Time::from_hms(18, 0, 0).unwrap_or(Time::MIDNIGHT))
        .assume_offset(offset!(+9))
}

#[must_use]
pub(crate) fn add_kst_business_days(
    start: Date,
    days: i64,
    holidays: &BTreeSet<Date>,
) -> OffsetDateTime {
    let (mut cur, mut rem) = (start, days.max(1));
    while rem > 0 {
        cur = cur.saturating_add(Duration::days(1));
        if !matches!(cur.weekday(), Weekday::Saturday | Weekday::Sunday) && !holidays.contains(&cur)
        {
            rem -= 1;
        }
    }
    kst_eod(cur)
}

async fn resolve_anchor_in_tx(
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
    .bind(org_id).bind(run_id).fetch_one(tx.as_mut()).await?;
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
        .bind(org_id).bind(sub).bind(today).fetch_optional(tx.as_mut()).await?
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

async fn resolve_step_in_tx(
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
    let (role, uid) = if step.resolver_kind == "NAMED_USER" {
        let u = step.user_id.ok_or_else(|| {
            LifecycleError::ApprovalHeadUnresolved("named user step is missing user_id".into())
        })?;
        (explicit.unwrap_or("named_user"), Some(u))
    } else {
        (explicit.unwrap_or("executive"), step.user_id)
    };
    Ok((
        role.to_owned(),
        vec![ResolvedHeadStep {
            assigned_user_id: uid,
            eligible_user_ids: uid.map(|u| vec![u]),
        }],
    ))
}

pub(crate) async fn seed_steps_for_run_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    run_id: Uuid,
    pay_date: Option<Date>,
    submitter: Option<Uuid>,
) -> Result<(), LifecycleError> {
    let round: i16 = sqlx::query_scalar(
        "SELECT (COALESCE(MAX(round), 0) + 1)::smallint FROM payroll_run_approval_steps WHERE org_id = $1 AND run_id = $2",
    )
    .bind(org_id)
    .bind(run_id)
    .fetch_one(tx.as_mut())
    .await?;
    let policy: Option<(Uuid, String, i32)> = sqlx::query_as(
        "SELECT id, due_mode, default_step_business_days FROM approval_policies \
         WHERE org_id = $1 AND doc_class = 'payroll_run' AND active = true ORDER BY version DESC LIMIT 1",
    )
    .bind(org_id)
    .fetch_optional(tx.as_mut())
    .await?;
    let today = OffsetDateTime::now_utc().to_offset(offset!(+9)).date();
    let (due_mode, default_days, mut steps) = match policy {
        Some((pid, mode, days)) => (
            mode,
            i64::from(days).max(1),
            sqlx::query_as::<_, PolicyStepRow>(
                "SELECT step_kind, resolver_kind, role_key, user_id, business_days_override, allow_acting_head, co_head_rule \
                 FROM approval_policy_steps WHERE org_id = $1 AND policy_id = $2 ORDER BY step_order ASC",
            )
            .bind(org_id)
            .bind(pid)
            .fetch_all(tx.as_mut())
            .await?,
        ),
        None => ("LEGAL_DEADLINE".to_owned(), DEFAULT_DAYS, Vec::new()),
    };
    if steps.is_empty() {
        steps.push(PolicyStepRow {
            step_kind: "APPROVE".into(),
            resolver_kind: "ROLE".into(),
            role_key: Some("executive".into()),
            user_id: None,
            business_days_override: None,
            allow_acting_head: false,
            co_head_rule: "ANY".into(),
        });
    }
    let step_days = |ov: Option<i32>| ov.map_or(default_days, |d| i64::from(d).max(1));
    let total_days: i64 = steps
        .iter()
        .map(|r| step_days(r.business_days_override))
        .sum();
    let end = today.saturating_add(Duration::days((total_days.max(1) * 3) + 30));
    let holidays: BTreeSet<Date> = sqlx::query_scalar::<_, Date>(
        "SELECT holiday_date FROM attendance_public_holidays WHERE holiday_date >= $1 AND holiday_date <= $2",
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
    let (mut cum, mut order) = (0_i64, 0_i32);
    let mut planned = Vec::new();
    for s in &steps {
        cum += step_days(s.business_days_override);
        let due = if due_mode == "LEGAL_DEADLINE" && s.business_days_override.is_none() {
            pay_date.map(kst_eod)
        } else {
            None
        }
        .unwrap_or_else(|| add_kst_business_days(today, cum, &holidays));
        let (role_key, resolved) = resolve_step_in_tx(tx, org_id, s, anchor, today).await?;
        for item in resolved {
            order += 1;
            planned.push((order, s.step_kind.as_str(), role_key.clone(), item, due));
        }
    }
    if planned.len() > MAX_EXPANDED_STEPS {
        return Err(LifecycleError::Validation(format!(
            "expanded payroll route exceeds {MAX_EXPANDED_STEPS} steps"
        )));
    }
    for (ord, kind, role_key, item, due) in planned {
        sqlx::query(
            "INSERT INTO payroll_run_approval_steps (org_id, run_id, round, step_order, step_kind, role_key, assigned_user_id, eligible_user_ids, due_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
        )
        .bind(org_id).bind(run_id).bind(round).bind(ord).bind(kind)
        .bind(role_key).bind(item.assigned_user_id).bind(item.eligible_user_ids).bind(due)
        .execute(tx.as_mut())
        .await?;
    }
    Ok(())
}

pub(crate) async fn resolve_delegator_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    actor: Uuid,
    assigned: Option<Uuid>,
    eligible: Option<&[Uuid]>,
) -> Result<Option<Uuid>, LifecycleError> {
    let delegators: Vec<Uuid> = sqlx::query_scalar(
        "SELECT d.delegator_user_id FROM approval_delegations d \
         WHERE d.org_id = $1 AND d.delegate_user_id = $2 AND d.valid_from <= CURRENT_DATE \
           AND d.valid_to >= CURRENT_DATE AND d.revoked_at IS NULL \
           AND (d.doc_classes IS NULL OR 'payroll_run' = ANY(d.doc_classes)) \
           AND COALESCE((SELECT p.allow_delegation FROM approval_policies p \
             WHERE p.org_id = $1 AND p.doc_class = 'payroll_run' AND p.active = true ORDER BY p.version DESC LIMIT 1), true) \
         ORDER BY d.created_at DESC",
    )
    .bind(org_id)
    .bind(actor)
    .fetch_all(tx.as_mut())
    .await?;
    let holders: Vec<Uuid> = match eligible {
        Some(ids) if !ids.is_empty() => ids.to_vec(),
        _ => assigned.into_iter().collect(),
    };
    if !holders.is_empty() {
        if holders.contains(&actor) {
            return Ok(None);
        }
        return delegators
            .into_iter()
            .find(|d| holders.contains(d))
            .map(Some)
            .ok_or_else(|| {
                LifecycleError::InvalidState(
                    "approval step is assigned to another approver without active delegation"
                        .into(),
                )
            });
    }
    if delegators.is_empty() {
        return Ok(None);
    }
    let (org, node) = (
        OrgId::from_uuid(org_id),
        NodeRef {
            kind: NodeKind::Tenant,
            id: org_id,
        },
    );
    for (idx, uid) in std::iter::once(actor).chain(delegators).enumerate() {
        if load_facts(tx, org, uid)
            .await?
            .authorize("payroll_run_manage", node)
            .unwrap_or(false)
        {
            return Ok((idx > 0).then_some(uid));
        }
    }
    Ok(None)
}
