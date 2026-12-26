//! Advancing a close job on (or after) its closure date, in the caller's
//! transaction, all-or-none: each department the plan moves goes under its
//! new workplace first, then each transfer is recorded as the single-event
//! path records it (prepare, BW-11 guards, record: a dated TRANSFER with the
//! assignment split, `to_workplace_id` naming the workplace the unit sits at
//! on the day). While an exit the plan opened or a group transfer it recorded
//! is not in effect, the job WAITS (the moves and transfers stay done); once
//! nobody is left, the plan's departments are dissolved and the workplace
//! closes as a direct close does.

use console_entity_adapter_postgres::OrgUnitSetupWritePort;
use console_entity_adapter_postgres::workplace_close_plan::{self as entity, CloseActor};
use console_kernel_core::{AuditEvent, OrgId, UserId};
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use time::Date;
use uuid::Uuid;

use super::rows::{self, Head, Line};
use super::transfers;
use super::types::{entity_error, plan_refused};
use crate::HrError;

/// The note on every transfer of a closing.
pub(super) const NOTE: &str = "사업장 폐쇄";

type Tx<'a, 'b> = &'a mut Transaction<'b, Postgres>;

/// Where an advance left the job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Advanced {
    Applied,
    /// The people whose exit is not in effect yet.
    Waiting(Vec<Uuid>),
}

/// Advance `job` as of `today` (the date its transfers are judged against:
/// the real KST date, or the closure date for a planning dry run). A refused
/// line returns 422 `close_plan_refused` naming every refused line; the
/// caller rolls back.
pub(crate) async fn advance(
    tx: Tx<'_, '_>,
    org: OrgId,
    job: &Head,
    today: Date,
    port: &dyn OrgUnitSetupWritePort,
    events: &mut Vec<AuditEvent>,
) -> Result<Advanced, HrError> {
    let who = CloseActor {
        org,
        user: UserId::from_uuid(job.actor_id),
        command: job.command_id,
    };
    let lines = rows::lines(tx, job.id).await?;
    for l in lines.iter().filter(|l| !l.done && l.action == "MOVE") {
        let (unit, parent) = (
            l.org_unit_id.unwrap_or_default(),
            l.target_unit_id.unwrap_or_default(),
        );
        events.push(
            entity::reparent(tx, who, unit, parent, port)
                .await
                .map_err(entity_error)?,
        );
        rows::mark_done(tx, job.id, &[(l.seq, None)]).await?;
    }
    let transfers: Vec<&Line> = lines
        .iter()
        .filter(|l| !l.done && l.action == "TRANSFER")
        .collect();
    let refusals = transfers::record(tx, org, job, &transfers, today, events).await?;
    if !refusals.is_empty() {
        return Err(plan_refused("close_plan_refused", refusals));
    }
    let mut waiting = Vec::new();
    for l in lines
        .iter()
        .filter(|l| !l.done && matches!(l.action.as_str(), "EXIT" | "GROUP_TRANSFER"))
    {
        let employee = l.employee_id.unwrap_or_default();
        // An exit is in effect once the person has exited; a group transfer once its event applied.
        let gone: bool = sqlx::query_scalar(
            "SELECT CASE WHEN $2::uuid IS NULL THEN e.employment_status = 'EXITED' \
                    ELSE EXISTS (SELECT 1 FROM employee_lifecycle_events l WHERE l.id = $2 AND l.state = 'APPLIED') END \
             FROM person_employees_current e WHERE e.id = $1",
        )
        .bind(employee)
        .bind(l.lifecycle_event_id.filter(|_| l.action == "GROUP_TRANSFER"))
        .fetch_one(tx.as_mut())
        .await?;
        if gone {
            rows::mark_done(tx, job.id, &[(l.seq, None)]).await?;
        } else {
            waiting.push(employee);
        }
    }
    if !waiting.is_empty() {
        return Ok(Advanced::Waiting(waiting));
    }
    for l in lines.iter().filter(|l| !l.done && l.action == "DISSOLVE") {
        events.push(
            entity::dissolve(tx, who, l.org_unit_id.unwrap_or_default(), port)
                .await
                .map_err(entity_error)?,
        );
        rows::mark_done(tx, job.id, &[(l.seq, None)]).await?;
    }
    let scope = entity::scope(tx, job.workplace_id, true)
        .await
        .map_err(entity_error)?;
    entity::close(tx, who, &scope, job.closed_on, port)
        .await
        .map_err(entity_error)?;
    Ok(Advanced::Applied)
}

pub(super) fn line_refusal(employee: Uuid, e: HrError) -> Value {
    let mut r = json!({ "employee_id": employee, "code": e.code, "message": e.message });
    if let Some(field) = e
        .refusals
        .as_ref()
        .and_then(|x| x.get(0))
        .and_then(|x| x.get("field"))
    {
        r["field"] = field.clone();
    }
    r
}

pub(super) async fn open_trails(
    tx: Tx<'_, '_>,
    org: OrgId,
    recorded: &[(Uuid, Uuid)],
    register: &console_compliance_domain::statutory::StatutoryRegister,
) -> Result<Vec<Value>, HrError> {
    let ids: Vec<_> = recorded.iter().map(|(_, id)| *id).collect();
    let mut sp = sqlx::Acquire::begin(&mut *tx).await?;
    match crate::cases::open::events_with_register(&mut sp, *org.as_uuid(), &ids, Some(register))
        .await
    {
        Ok(()) => {
            sp.commit().await?;
            Ok(Vec::new())
        }
        Err(e) if e.status.is_client_error() => {
            sp.rollback().await?;
            // Preserve each line's refusal even when a batch's dated checklist cannot open.
            let mut refusals = Vec::new();
            for &(employee, id) in recorded {
                let mut sp = sqlx::Acquire::begin(&mut *tx).await?;
                match crate::cases::open::event_with_register(
                    &mut sp,
                    *org.as_uuid(),
                    id,
                    Some(register),
                )
                .await
                {
                    Ok(()) => sp.commit().await?,
                    Err(e) if e.status.is_client_error() => {
                        sp.rollback().await?;
                        refusals.push(line_refusal(employee, e));
                    }
                    Err(e) => return Err(e),
                }
            }
            Ok(refusals)
        }
        Err(e) => Err(e),
    }
}
