// SPDX-License-Identifier: LicenseRef-Proprietary
use console_kernel_core::{OrgId, UserId};
use console_payroll_domain::pay_groups::run_schedule::exit_regular_pay_date;
use console_platform_authz::{Feature, cedar_pbac::visible::load_facts};
use console_platform_db::with_org_conn;
use sqlx::types::Json;
use time::Date;
use uuid::Uuid;

use super::{PayGroup, work_calendar::WorkCalendar};
use crate::{PgPayrollError, PgPayrollStore};

impl PgPayrollStore {
    /// Resolve payroll timing for an authorized HR case. The caller also needs
    /// visibility of the responsible group, including its sensitive clearance.
    pub async fn exit_payday(
        &self,
        org: OrgId,
        actor: UserId,
        employee: Uuid,
        last_day: Date,
    ) -> Result<Option<Date>, PgPayrollError> {
        with_org_conn(&self.pool, org, move |tx| {
            Box::pin(async move { visible_payday_in_tx(tx, org, actor, employee, last_day).await })
        })
        .await
    }
}

pub async fn visible_payday_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    org: OrgId,
    actor: UserId,
    employee: Uuid,
    last_day: Date,
) -> Result<Option<Date>, PgPayrollError> {
    let visible = load_facts(tx, org, *actor.as_uuid())
        .await?
        .visible_pay_groups(tx, Feature::PayrollRunRead, &super::RlsPayGroupFacts)
        .await?;
    if visible.is_empty() {
        return Ok(None);
    }
    let Some((group, snapshot)) = employee_cycle(tx, org, employee, last_day).await? else {
        return Ok(None);
    };
    if !visible.contains(&group) {
        return Ok(None);
    }
    cycle_date(tx, org, group, last_day, snapshot).await
}

pub(super) async fn cycle_date(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    org: OrgId,
    group_id: Uuid,
    last_day: Date,
    snapshot: Option<Date>,
) -> Result<Option<Date>, PgPayrollError> {
    if snapshot.is_some() {
        return Ok(snapshot);
    }
    let Json(group): Json<PayGroup> =
        sqlx::query_scalar("SELECT to_jsonb(g) FROM pay_groups g WHERE org_id=$1 AND id=$2")
            .bind(org.as_uuid())
            .bind(group_id)
            .fetch_one(tx.as_mut())
            .await?;
    let Some(calendar) = WorkCalendar::load(tx, org, group.id).await? else {
        return Ok(None);
    };
    match exit_regular_pay_date(last_day, group.pay_date_rule, group.base_period, |day| {
        calendar.business_day(day)
    }) {
        Ok(day) => Ok(Some(day)),
        Err(e) if e.code == Some("holiday_calendar_missing") => Ok(None),
        Err(e) => Err(e.into()),
    }
}

pub(super) async fn employee_cycle(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    org: OrgId,
    employee: Uuid,
    last_day: Date,
) -> Result<Option<(Uuid, Option<Date>)>, PgPayrollError> {
    // A materialized employee roster freezes its pay group and date,
    // including after a transfer or later membership correction.
    let snapshots: Vec<(Uuid, Date)> = sqlx::query_as(
        "SELECT DISTINCT r.pay_group_id,r.pay_date FROM payroll_draft_runs r
                 JOIN payroll_draft_lines l ON l.org_id=r.org_id AND l.run_id=r.id
                 WHERE r.org_id=$1 AND l.employee_id=$2 AND r.kind='REGULAR'
                 AND r.status<>'VOID' AND l.calculation_status<>'VOID'
                 AND $3 BETWEEN r.period_start AND r.period_end
                 AND r.pay_group_id IS NOT NULL AND r.pay_date>$3 LIMIT 2",
    )
    .bind(org.as_uuid())
    .bind(employee)
    .bind(last_day)
    .fetch_all(tx.as_mut())
    .await?;
    if let [(id, day)] = snapshots.as_slice() {
        return Ok(Some((*id, Some(*day))));
    }
    if !snapshots.is_empty() {
        return Ok(None);
    }
    let groups: Vec<Uuid> = sqlx::query_scalar("SELECT g.id FROM pay_groups g WHERE g.org_id=$1
                 AND EXISTS (SELECT 1 FROM employment_assignments e
                     WHERE e.org_id=g.org_id AND e.employee_id=$2 AND e.legal_entity_id=g.legal_entity_id
                     AND e.superseded_at IS NULL AND e.valid_from<=$3 AND (e.valid_to IS NULL OR e.valid_to>$3))
                 AND (EXISTS (SELECT 1 FROM employee_pay_group_assignments a
                     WHERE a.org_id=g.org_id AND a.employee_id=$2 AND a.pay_group_id=g.id
                     AND a.superseded_at IS NULL AND a.effective_from<=$3
                     AND (a.effective_to_exclusive IS NULL OR a.effective_to_exclusive>$3))
                   OR NOT EXISTS (SELECT 1 FROM pay_groups other WHERE other.org_id=g.org_id
                     AND other.legal_entity_id=g.legal_entity_id AND other.id<>g.id)) LIMIT 2"
            ).bind(org.as_uuid()).bind(employee).bind(last_day).fetch_all(tx.as_mut()).await?;
    Ok(match groups.as_slice() {
        [group] => Some((*group, None)),
        _ => None,
    })
}
