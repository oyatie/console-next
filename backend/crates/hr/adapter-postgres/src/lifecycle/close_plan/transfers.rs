// SPDX-License-Identifier: LicenseRef-Proprietary
//! The transfers of a close plan, recorded together: what all of them ask is read once, each line
//! is judged by the single event's own rules, and what is left is written in one statement per
//! table. A workplace of thousands closes in one transaction, which the serving role ends after its
//! limit, so the number of statements must not grow with the people.

use std::collections::BTreeSet;

use console_kernel_core::{AuditEvent, OrgId, UserId};
use console_platform_authz::Feature::EmployeeDirectoryManage;
use console_platform_db::PERIOD_LOCKED;
use console_platform_db::statutory_read::load_statutory_register;
use serde_json::Value;
use sqlx::{Postgres, Transaction};
use time::Date;
use uuid::Uuid;

use super::apply::{NOTE, open_trails};
use super::rows::{self, Head, Line};
use super::types::locked_periods;
use crate::HrError;
use crate::lifecycle::guards::{RecordGuards, check_record_guards_with_facts};
use crate::lifecycle::hooks::LifecycleTrailHooks;
use crate::lifecycle::insert::insert_lifecycle_rows;
use crate::lifecycle::lookups::Lookups;
use crate::lifecycle::normalize::normalize_lifecycle_transition;
use crate::lifecycle::prepare::{PreparedLifecycleEvent, prepare_lifecycle_event_with_context};
use crate::lifecycle::record_write::{apply_together_in_tx, prepare_record_in_tx};
use crate::lifecycle::requests::CreateEmployeeLifecycleEventRequest;
use crate::lifecycle::schedule_sql::load_schedules_many;
use crate::lifecycle::store::{LifecycleHead, load_employee_heads};
use crate::own_record::{
    OwnRecord, own_record_decisions_many, own_record_forbidden, record_break_glass,
};

type Tx<'a, 'b> = &'a mut Transaction<'b, Postgres>;

/// Records the transfer of every line and marks it done. Returns the refused lines, each with its
/// person, and a locked period once: the caller rolls back unless there is none.
pub(super) async fn record(
    tx: Tx<'_, '_>,
    org: OrgId,
    job: &Head,
    lines: &[&Line],
    today: Date,
    events: &mut Vec<AuditEvent>,
) -> Result<Vec<Value>, HrError> {
    if lines.is_empty() {
        return Ok(Vec::new());
    }
    let (org_uuid, actor) = (*org.as_uuid(), UserId::from_uuid(job.actor_id));
    let register = load_statutory_register(tx.as_mut())
        .await
        .map_err(|e| HrError::internal(e.to_string()))?;
    let people: Vec<Uuid> = lines.iter().filter_map(|l| l.employee_id).collect();
    let mut heads = load_employee_heads(tx, org_uuid, &people).await?;
    let mut schedules = load_schedules_many(tx, org_uuid, &people).await?;
    let mut lookups = Lookups::of_people(tx, org_uuid, &people, job.closed_on).await?;
    let own = own_record_decisions_many(tx, org, actor, &people, EmployeeDirectoryManage).await?;
    let (mut prepared, mut refusals) = (Vec::new(), Vec::new());
    for l in lines {
        let person = l.employee_id.unwrap_or_default();
        let known = (
            heads.remove(&person),
            schedules.remove(&person).unwrap_or_default(),
        );
        let event = match prepare(tx, org, job, l, today, known, &mut lookups).await {
            Ok(event) => event,
            Err(e) if e.status.is_client_error() => {
                refusals.push(e.naming(person));
                continue;
            }
            Err(e) => return Err(e),
        };
        match own.get(&person) {
            Some(OwnRecord::NotOwn) => {}
            Some(OwnRecord::SoleHolderOps) => {
                record_break_glass(tx, org, actor, person, EmployeeDirectoryManage, None).await?;
            }
            Some(OwnRecord::Refused) | None => {
                refusals.push(own_record_forbidden().naming(person));
                continue;
            }
        }
        let (id, audit) =
            prepare_record_in_tx(tx, org, actor, person, &event, Some(job.id)).await?;
        events.push(audit);
        prepared.push((l.seq, id, person, event));
    }
    let records: Vec<_> = prepared
        .iter()
        .map(|(_, id, person, event)| (*id, *person, event))
        .collect();
    insert_lifecycle_rows(tx, (org_uuid, job.actor_id, Some(job.id)), &records).await?;
    let hooks = LifecycleTrailHooks {
        register: Some(&register),
        defer_cases: true,
    };
    let refused = match apply_together_in_tx(tx, (org_uuid, job.actor_id), &records, &hooks).await {
        Err(e) if e.code == PERIOD_LOCKED => {
            let locked = locked_periods(tx, &BTreeSet::from([job.closed_on])).await?;
            // No refusal means applied, so one that names no period stays the fault it is.
            if locked.is_empty() {
                return Err(e);
            }
            refusals.extend(locked);
            return Ok(refusals);
        }
        applied => applied?,
    };
    for (person, e) in refused {
        if !e.status.is_client_error() {
            return Err(e);
        }
        prepared.retain(|(_, _, p, _)| *p != person);
        refusals.push(e.naming(person));
    }
    let done: Vec<_> = prepared
        .iter()
        .map(|(seq, id, _, _)| (*seq, Some(*id)))
        .collect();
    rows::mark_done(tx, job.id, &done).await?;
    metrics::counter!("hr_employee_lifecycle_events_total", "event_type" => "TRANSFER")
        .increment(done.len() as u64);
    let recorded: Vec<_> = prepared.iter().map(|(_, id, p, _)| (*p, *id)).collect();
    refusals.extend(open_trails(tx, org, &recorded, &register).await?);
    Ok(refusals)
}

/// One line's event, judged as the single-event route judges it.
async fn prepare(
    tx: Tx<'_, '_>,
    org: OrgId,
    job: &Head,
    l: &Line,
    today: Date,
    (head, schedule): (
        Option<LifecycleHead>,
        Vec<console_hr_domain::lifecycle::schedule::ScheduledLifecycleRow>,
    ),
    lookups: &mut Lookups,
) -> Result<PreparedLifecycleEvent, HrError> {
    let person = l.employee_id.unwrap_or_default();
    let transition = normalize_lifecycle_transition(CreateEmployeeLifecycleEventRequest {
        event_type: "TRANSFER".to_owned(),
        to_status: None,
        to_company: None,
        to_org_unit: None,
        to_org_unit_id: l.target_unit_id,
        to_position: None,
        expected_return_date: None,
        contract_end_date: None,
        leave_type: None,
        to_job_title_id: None,
        reason_code: Some("REORGANIZATION".to_owned()),
        exception_id: None,
        to_workplace_id: l.target_workplace_id,
        group_transfer: None,
        guards: RecordGuards::default(),
        classify: Default::default(),
        effective_date: job.closed_on.to_string(),
        comment: NOTE.to_owned(),
        signoffs: Default::default(),
    })?;
    let known = Some((head.as_ref().map(|h| &h.current), schedule.as_slice()));
    let mut prepared = prepare_lifecycle_event_with_context(
        tx,
        *org.as_uuid(),
        person,
        transition,
        today,
        known,
        lookups,
    )
    .await?;
    let facts = head.ok_or_else(|| HrError::internal("a prepared person was not loaded"))?;
    let guards = RecordGuards::default();
    check_record_guards_with_facts(tx, org, person, &mut prepared, &guards, facts.guards).await?;
    Ok(prepared)
}
