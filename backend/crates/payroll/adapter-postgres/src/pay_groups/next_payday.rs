// SPDX-License-Identifier: LicenseRef-Proprietary
//! The next regular payroll each person is on, for everyone the reader may pay, in one pass.
use console_kernel_core::{OrgId, UserId};
use console_payroll_domain::pay_groups::run_schedule::{derive_cutoff_date, upcoming_schedules};
use console_platform_authz::{Feature, cedar_pbac::visible::load_facts};
use sqlx::{Postgres, Transaction, types::Json};
use time::Date;
use uuid::Uuid;

use super::{PayGroup, RlsPayGroupFacts, work_calendar::WorkCalendar};
use crate::PgPayrollError;

/// shortcut: someone who starts more than a year ahead has no payroll here; raise it if hires are
/// ever recorded that early.
const CYCLES: usize = 12;

#[derive(Debug, Clone)]
pub struct NextPayday {
    pub employee_id: Uuid,
    pub pay_group: String,
    /// The month the pay is for.
    pub month: Date,
    pub cutoff_on: Option<Date>,
    pub pay_on: Date,
    /// A contract or a contract wage covers that payroll's period.
    pub has_wage: bool,
}

struct Cycle {
    group: usize,
    month: Date,
    cutoff_on: Option<Date>,
    pay_on: Date,
    start: Date,
    end: Date,
}

/// A run already made keeps its own dates; the rest come from the group's rules, as the run
/// preview derives them. Membership is the run roster's: the company's only group, or the group
/// the person is assigned to.
pub async fn next_paydays_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    reader: UserId,
    today: Date,
) -> Result<Vec<NextPayday>, PgPayrollError> {
    let visible = load_facts(tx, org, *reader.as_uuid())
        .await?
        .visible_pay_groups(tx, Feature::PayrollRunRead, &RlsPayGroupFacts)
        .await?;
    let groups: Vec<Json<PayGroup>> =
        sqlx::query_scalar("SELECT to_jsonb(g) FROM pay_groups g WHERE org_id=$1 AND id=ANY($2)")
            .bind(org.as_uuid())
            .bind(&visible)
            .fetch_all(tx.as_mut())
            .await?;
    let mut cycles = Vec::new();
    for (index, Json(group)) in groups.iter().enumerate() {
        cycles.extend(group_cycles(tx, org, index, group, today).await?);
    }
    let column = |of: fn(&Cycle) -> Date| cycles.iter().map(of).collect::<Vec<_>>();
    let rows: Vec<(Uuid, i64, bool)> = sqlx::query_as(
        "WITH next AS (
           SELECT DISTINCT ON (m.id) m.id, c.ord, c.start_on, c.end_on
           FROM unnest($2::uuid[],$3::date[],$4::date[],$5::date[]) WITH ORDINALITY c(group_id,start_on,end_on,pay_on,ord)
           JOIN pay_groups g ON g.org_id=$1 AND g.id=c.group_id
           JOIN employment_assignments a ON a.org_id=$1 AND a.legal_entity_id=g.legal_entity_id
             AND a.superseded_at IS NULL AND a.valid_from<=c.end_on AND (a.valid_to IS NULL OR a.valid_to>c.start_on)
           JOIN employees m ON m.org_id=$1 AND m.id=a.employee_id
             AND m.merged_into_employee_id IS NULL AND m.employment_status<>'VOIDED'
             AND (m.hire_on IS NULL OR m.hire_on<=c.end_on) AND (m.exit_on IS NULL OR m.exit_on>=c.start_on)
             AND NOT (m.employment_status='EXITED' AND m.exit_on IS NULL)
           WHERE NOT EXISTS (SELECT 1 FROM pay_groups o WHERE o.org_id=$1 AND o.legal_entity_id=g.legal_entity_id AND o.id<>g.id)
              OR EXISTS (SELECT 1 FROM employee_pay_group_assignments p WHERE p.org_id=$1 AND p.employee_id=m.id
                AND p.pay_group_id=g.id AND p.superseded_at IS NULL AND p.effective_from<=LEAST(c.end_on,m.exit_on)
                AND (p.effective_to_exclusive IS NULL OR p.effective_to_exclusive>GREATEST(c.start_on,m.hire_on)))
           ORDER BY m.id, c.pay_on, c.ord)
         SELECT n.id, n.ord,
           EXISTS (SELECT 1 FROM employee_contract_wages w WHERE w.org_id=$1 AND w.employee_id=n.id AND w.effective_from<=n.end_on)
           OR EXISTS (SELECT 1 FROM employee_contracts k WHERE k.org_id=$1 AND k.employee_id=n.id
             AND k.start_date<=n.end_on AND (k.end_date IS NULL OR k.end_date>=n.start_on)
             AND NOT EXISTS (SELECT 1 FROM employee_contracts s WHERE s.org_id=$1 AND s.supersedes_id=k.id))
         FROM next n",
    )
    .bind(org.as_uuid())
    .bind(cycles.iter().map(|c| groups[c.group].0.id).collect::<Vec<_>>())
    .bind(column(|c| c.start))
    .bind(column(|c| c.end))
    .bind(column(|c| c.pay_on))
    .fetch_all(tx.as_mut())
    .await?;
    Ok(rows
        .into_iter()
        .filter_map(|(employee_id, ord, has_wage)| {
            let cycle = cycles.get(usize::try_from(ord - 1).ok()?)?;
            Some(NextPayday {
                employee_id,
                pay_group: groups[cycle.group].0.name.clone(),
                month: cycle.month,
                cutoff_on: cycle.cutoff_on,
                pay_on: cycle.pay_on,
                has_wage,
            })
        })
        .collect())
}

async fn group_cycles(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    index: usize,
    group: &PayGroup,
    today: Date,
) -> Result<Vec<Cycle>, PgPayrollError> {
    let made: Vec<(Date, Date, Date, Date, Option<Date>, bool)> = sqlx::query_as(
        "SELECT attribution_month,pay_date,period_start,period_end,attendance_cutoff_date,status IN ('PAID','ISSUED')
         FROM payroll_draft_runs WHERE org_id=$1 AND pay_group_id=$2 AND kind='REGULAR' AND status<>'VOID'
           AND attribution_month>=date_trunc('month',$3::date)-interval '3 months'",
    )
    .bind(org.as_uuid())
    .bind(group.id)
    .bind(today)
    .fetch_all(tx.as_mut())
    .await?;
    let derived = match WorkCalendar::load(tx, org, group.id).await? {
        Some(calendar) => upcoming_schedules(
            today,
            group.pay_date_rule,
            group.base_period,
            group.variable_period,
            CYCLES,
            |day| calendar.business_day(day),
        )?,
        None => Vec::new(),
    };
    let mut cycles: Vec<Cycle> = made
        .iter()
        .filter(|(_, pay_on, .., paid)| *pay_on >= today && !paid)
        .map(|&(month, pay_on, start, end, cutoff_on, _)| Cycle {
            group: index,
            month,
            cutoff_on,
            pay_on,
            start,
            end,
        })
        .collect();
    for (month, run) in derived {
        if made.iter().any(|(made, ..)| *made == month) {
            continue;
        }
        cycles.push(Cycle {
            group: index,
            month,
            cutoff_on: group
                .attendance_cutoff_rule
                .map(|rule| derive_cutoff_date(month, rule, run.pay_date))
                .transpose()?,
            pay_on: run.pay_date,
            start: run.base_start,
            end: run.base_end,
        });
    }
    Ok(cycles)
}
