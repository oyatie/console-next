// SPDX-License-Identifier: LicenseRef-Proprietary
//! The next regular payroll each person is on, for everyone the reader may pay, in one pass.
use std::collections::{HashMap, HashSet};

use console_kernel_core::{OrgId, UserId};
use console_payroll_domain::pay_groups::run_schedule::{derive_cutoff_date, upcoming_schedules};
use console_platform_authz::{Feature, cedar_pbac::visible::load_facts};
use sqlx::{Postgres, Transaction, types::Json};
use time::Date;
use uuid::Uuid;

use super::{PayGroup, RlsPayGroupFacts, work_calendar::WorkCalendar};
use crate::{PgPayrollError, exports::EXPORTABLE_STATUSES};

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
    /// That payroll needs no wage: a contract or a contract wage covers its period, or its amounts are approved.
    pub has_wage: bool,
}

struct Cycle {
    group: usize,
    month: Date,
    cutoff_on: Option<Date>,
    pay_on: Date,
    start: Date,
    end: Date,
    /// Its run is approved: what is earned no longer changes.
    approved: bool,
}

/// The first payroll each person is on that can still change, passed payday or not: a run being
/// worked on, or a month the run preview still offers. An approved run comes before it until its
/// payday, as its transfer file reads the salary account on the day it is made; nothing here says
/// when it was paid, so after that day it is taken to be. A payday before the company worked here,
/// with no run here, was paid elsewhere. Membership is the run roster's: the company's only group,
/// or the group the person is assigned to.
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
    // A company in set-up starts today; one that worked here before set-up existed has no first day on record.
    let live_on: Option<Date> = sqlx::query_scalar(
        "SELECT COALESCE((go_live_at AT TIME ZONE 'Asia/Seoul')::date,$2) FROM tenant_phase
         WHERE org_id=$1 AND (phase='SETUP' OR go_live_at IS NOT NULL)",
    )
    .bind(org.as_uuid())
    .bind(today)
    .fetch_optional(tx.as_mut())
    .await?;
    let mut cycles = Vec::new();
    for (index, Json(group)) in groups.iter().enumerate() {
        cycles.extend(group_cycles(tx, org, index, group, today, live_on).await?);
    }
    // The soonest payday first; on the same day, in the order of the groups.
    cycles.sort_by_key(|cycle| cycle.pay_on);
    let all = Members::load(tx, org).await?;
    Ok(all
        .people
        .iter()
        .flat_map(|&(employee_id, hire_on, exit_on)| {
            let mut mine = Vec::new();
            for cycle in &cycles {
                if !all.on_payroll(employee_id, hire_on, exit_on, &groups[cycle.group].0, cycle) {
                    continue;
                }
                mine.push(NextPayday {
                    employee_id,
                    pay_group: groups[cycle.group].0.name.clone(),
                    month: cycle.month,
                    cutoff_on: cycle.cutoff_on,
                    pay_on: cycle.pay_on,
                    has_wage: cycle.approved || all.has_wage(employee_id, cycle),
                });
                if !cycle.approved {
                    break;
                }
            }
            mine
        })
        .collect())
}

/// Rows of one table by the person they are of.
type ByPerson<T> = HashMap<Uuid, Vec<T>>;
/// From a day, until another that is no longer in it.
type Span = (Date, Option<Date>);
/// A contract, the one it corrects, and whose it is.
type Contract = (Uuid, Option<Uuid>, Uuid, Date, Option<Date>);

/// Everyone the payrolls may cover. Read one table at a time and matched here: until the server has statistics it
/// plans a join of these tables as if they were empty, and reads them again for every person.
struct Members {
    people: Vec<(Uuid, Option<Date>, Option<Date>)>,
    placed: ByPerson<(Uuid, Span)>,
    assigned: ByPerson<(Uuid, Span)>,
    /// Companies with one pay group, whose people need no assignment.
    one_group: HashSet<Uuid>,
    wages: HashMap<Uuid, Date>,
    /// Contracts in force, with their last day.
    contracts: ByPerson<Span>,
}

impl Members {
    async fn load(tx: &mut Transaction<'_, Postgres>, org: OrgId) -> Result<Self, PgPayrollError> {
        let org = *org.as_uuid();
        let people = sqlx::query_as(
            "SELECT id,hire_on,exit_on FROM employees WHERE org_id=$1 AND merged_into_employee_id IS NULL
               AND employment_status<>'VOIDED' AND NOT (employment_status='EXITED' AND exit_on IS NULL)",
        )
        .bind(org)
        .fetch_all(tx.as_mut())
        .await?;
        let placed = spans(
            tx,
            org,
            "SELECT employee_id,legal_entity_id,valid_from,valid_to FROM employment_assignments
             WHERE org_id=$1 AND superseded_at IS NULL AND legal_entity_id IS NOT NULL",
        )
        .await?;
        let assigned = spans(
            tx,
            org,
            "SELECT employee_id,pay_group_id,effective_from,effective_to_exclusive FROM employee_pay_group_assignments
             WHERE org_id=$1 AND superseded_at IS NULL",
        )
        .await?;
        let one_group = sqlx::query_scalar(
            "SELECT legal_entity_id FROM pay_groups WHERE org_id=$1 GROUP BY legal_entity_id HAVING count(*)=1",
        )
        .bind(org)
        .fetch_all(tx.as_mut())
        .await?;
        let wages: Vec<(Uuid, Date)> = sqlx::query_as(
            "SELECT employee_id,min(effective_from) FROM employee_contract_wages WHERE org_id=$1 GROUP BY employee_id",
        )
        .bind(org)
        .fetch_all(tx.as_mut())
        .await?;
        let written: Vec<Contract> = sqlx::query_as(
            "SELECT id,supersedes_id,employee_id,start_date,end_date FROM employee_contracts WHERE org_id=$1",
        )
        .bind(org)
        .fetch_all(tx.as_mut())
        .await?;
        let replaced: HashSet<Uuid> = written.iter().filter_map(|contract| contract.1).collect();
        let mut contracts = ByPerson::<Span>::new();
        for (id, _, employee, start, end) in written {
            if !replaced.contains(&id) {
                contracts.entry(employee).or_default().push((start, end));
            }
        }
        Ok(Self {
            people,
            placed,
            assigned,
            one_group: one_group.into_iter().collect(),
            wages: wages.into_iter().collect(),
            contracts,
        })
    }

    fn on_payroll(
        &self,
        employee: Uuid,
        hire_on: Option<Date>,
        exit_on: Option<Date>,
        group: &PayGroup,
        cycle: &Cycle,
    ) -> bool {
        let of = |spans: &ByPerson<(Uuid, Span)>, id: Uuid, first: Date, last: Date| {
            spans.get(&employee).is_some_and(|spans| {
                spans.iter().any(|&(at, (from, until))| {
                    at == id && from <= last && until.is_none_or(|until| until > first)
                })
            })
        };
        let first = hire_on.map_or(cycle.start, |on| on.max(cycle.start));
        let last = exit_on.map_or(cycle.end, |on| on.min(cycle.end));
        hire_on.is_none_or(|on| on <= cycle.end)
            && exit_on.is_none_or(|on| on >= cycle.start)
            && of(&self.placed, group.legal_entity_id, cycle.start, cycle.end)
            && (self.one_group.contains(&group.legal_entity_id)
                || of(&self.assigned, group.id, first, last))
    }

    fn has_wage(&self, employee: Uuid, cycle: &Cycle) -> bool {
        self.wages.get(&employee).is_some_and(|on| *on <= cycle.end)
            || self.contracts.get(&employee).is_some_and(|contracts| {
                contracts.iter().any(|&(start, end)| {
                    start <= cycle.end && end.is_none_or(|end| end >= cycle.start)
                })
            })
    }
}

/// What each person belongs to, and when.
async fn spans(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    query: &'static str,
) -> Result<ByPerson<(Uuid, Span)>, PgPayrollError> {
    let rows: Vec<(Uuid, Uuid, Date, Option<Date>)> = sqlx::query_as(query)
        .bind(org)
        .fetch_all(tx.as_mut())
        .await?;
    let mut by_person = ByPerson::<(Uuid, Span)>::new();
    for (employee, id, from, until) in rows {
        by_person
            .entry(employee)
            .or_default()
            .push((id, (from, until)));
    }
    Ok(by_person)
}

async fn group_cycles(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    index: usize,
    group: &PayGroup,
    today: Date,
    live_on: Option<Date>,
) -> Result<Vec<Cycle>, PgPayrollError> {
    let made: Vec<(Date, Date, Date, Date, Option<Date>, String)> = sqlx::query_as(
        "SELECT attribution_month,pay_date,period_start,period_end,attendance_cutoff_date,status
         FROM payroll_draft_runs WHERE org_id=$1 AND pay_group_id=$2 AND kind='REGULAR' AND status<>'VOID'",
    )
    .bind(org.as_uuid())
    .bind(group.id)
    .fetch_all(tx.as_mut())
    .await?;
    let approved = |status: &str| EXPORTABLE_STATUSES.contains(&status);
    let last_approved = made
        .iter()
        .filter(|(.., status)| approved(status))
        .map(|run| run.0)
        .max();
    let occupied: Vec<Date> = made.iter().map(|run| run.0).collect();
    let derived = match WorkCalendar::load(tx, org, group.id).await? {
        Some(calendar) => upcoming_schedules(
            today,
            group.pay_date_rule,
            group.base_period,
            group.variable_period,
            &occupied,
            CYCLES,
            |day| calendar.business_day(day),
        )?,
        None => Vec::new(),
    };
    let mut cycles: Vec<Cycle> = made
        .iter()
        .filter(|(month, pay_on, .., status)| match status.as_str() {
            "PAID" | "ISSUED" => false,
            status if approved(status) => *pay_on >= today,
            // An old run nobody finished is behind everyone once a later one is approved.
            _ => last_approved.is_none_or(|last| *month > last),
        })
        .map(
            |&(month, pay_on, start, end, cutoff_on, ref status)| Cycle {
                group: index,
                month,
                cutoff_on,
                pay_on,
                start,
                end,
                approved: approved(status),
            },
        )
        .collect();
    for (month, run) in derived
        .into_iter()
        .filter(|(_, run)| live_on.is_none_or(|on| run.pay_date >= on))
    {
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
            approved: false,
        });
    }
    Ok(cycles)
}
