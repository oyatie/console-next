//! The half of a bulk lifecycle batch that writes nothing: the request's
//! per-kind rules, then every named employee validated by the single-event
//! rules (BW-11 guards, the two-year rule of a CONTRACT_RENEWAL). The commit
//! (`bulk`) and its preview (`bulk_preview`) run exactly this, so the counts
//! a preview shows are the ones the commit meets.

use std::collections::{BTreeMap, BTreeSet};

use console_hr_domain::lifecycle::classification::ClassificationChange;
use console_hr_domain::lifecycle::event::NormalizedEmployeeLifecycleTransition;
use console_hr_domain::text::{normalize_enum_text, parse_yyyy_mm_dd};
use console_kernel_core::OrgId;
use serde_json::Value;
use time::Date;
use uuid::Uuid;

use super::bulk_placement::{InitialPlacement, first_place, initial_placement};
use super::bulk_selection::{
    BulkSelection, BulkTransferLine, resolve_selection_in, validate_bulk_targets,
};
use super::fixed_term::check_fixed_term_renewal;
use super::guards::{RecordGuards, check_record_guards_with_facts};
use super::lookups::Lookups;
use super::normalize::{normalize_unexplained_lifecycle_transition, setup_note};
use super::prepare::{PreparedLifecycleEvent, prepare_lifecycle_event_with_context};
use super::requests::{BulkEmployeeLifecycleEventRequest, CreateEmployeeLifecycleEventRequest};
use super::schedule_sql::load_schedules_many;
use super::store::{LifecycleHead, load_employee_heads};
use super::title_reason::validate_lifecycle_reason;
use crate::HrError;
use crate::authz::HrReach;
use crate::directory::create::require_assignable_org_unit;

/// The kinds a batch takes. CONTRACT_RENEWAL (EMP-UI 8, E6-renew) runs the
/// single route's two-year rule per person; a batch carries no exception, so
/// a renewal past the limit is that person's `fixed_term_limit` refusal.
const BULK_KINDS: [&str; 5] = [
    "TRANSFER",
    "PROMOTE",
    "APPOINT",
    "EMPLOYMENT_TYPE_CHANGE",
    "CONTRACT_RENEWAL",
];

/// A checked batch request.
pub(super) struct BulkInput {
    pub transition: NormalizedEmployeeLifecycleTransition,
    pub units: BTreeMap<Uuid, Uuid>,
    pub lines: Vec<BulkTransferLine>,
    pub employee_ids: Vec<Uuid>,
    pub selection: Option<BulkSelection>,
    pub place_from_hire: bool,
}

/// Every employee of the batch, validated: `refusals` is empty exactly when
/// the commit may record `loaded` for `employee_ids`.
pub(super) struct BulkPlan {
    pub employee_ids: Vec<Uuid>,
    pub loaded: BTreeMap<Uuid, PreparedBulkEvent>,
    pub refusals: Vec<Value>,
}

pub(super) struct PreparedBulkEvent {
    pub event: PreparedLifecycleEvent,
    pub initial: Option<InitialPlacement>,
}

/// The request's own rules (no database).
pub(super) fn bulk_input(body: BulkEmployeeLifecycleEventRequest) -> Result<BulkInput, HrError> {
    let event_type = normalize_enum_text(body.event_type.clone());
    if !BULK_KINDS.contains(&event_type.as_str()) {
        return Err(HrError::validation(
            "bulk event_type must be TRANSFER, PROMOTE, APPOINT, EMPLOYMENT_TYPE_CHANGE or CONTRACT_RENEWAL",
        ));
    }
    let per_line = !body.lines.is_empty();
    if per_line && event_type != "TRANSFER" {
        return Err(HrError::validation("lines are only allowed for TRANSFER"));
    }
    if per_line && body.to_org_unit_id.is_some() {
        return Err(HrError::validation(
            "to_org_unit_id is given per line when lines are used",
        ));
    }
    if event_type == "TRANSFER" && !per_line && body.to_org_unit_id.is_none() {
        return Err(HrError::validation(
            "to_org_unit_id is required for TRANSFER",
        ));
    }
    if event_type != "PROMOTE" && (body.to_position.is_some() || body.to_job_title_id.is_some()) {
        return Err(HrError::validation(
            "to_position is only allowed for PROMOTE",
        ));
    }
    if event_type != "TRANSFER" && body.to_org_unit_id.is_some() {
        return Err(HrError::validation(
            "to_org_unit_id is only allowed for TRANSFER",
        ));
    }
    validate_bulk_targets(&body.employee_ids, &body.lines, body.selection.as_ref())?;
    let units = body
        .lines
        .iter()
        .map(|line| (line.employee_id, line.to_org_unit_id))
        .collect();
    let place_from_hire = body.place_from_hire;
    if place_from_hire && event_type != "TRANSFER" {
        return Err(HrError::validation(
            "place_from_hire is only allowed for TRANSFER",
        ));
    }
    // A blank note is kept blank here: `setup_note` refuses it after go-live, in the write's transaction.
    let transition =
        normalize_unexplained_lifecycle_transition(CreateEmployeeLifecycleEventRequest {
            event_type,
            to_status: None,
            to_company: None,
            to_org_unit: None,
            to_org_unit_id: body.to_org_unit_id,
            to_position: body.to_position,
            expected_return_date: None,
            contract_end_date: body.contract_end_date,
            leave_type: None,
            to_job_title_id: body.to_job_title_id,
            reason_code: body.reason_code,
            exception_id: None,
            to_workplace_id: None,
            group_transfer: None,
            guards: RecordGuards::default(),
            classify: ClassificationChange {
                to_grade_id: body.to_grade_id,
                to_position_kind_id: body.to_position_kind_id,
                vacate_position_kind: body.vacate_position_kind,
                to_job_id: body.to_job_id,
                to_job: body.to_job,
                to_job_family_id: body.to_job_family_id,
                to_employment_type: body.to_employment_type,
                ..ClassificationChange::default()
            },
            effective_date: body.effective_date,
            comment: body.comment,
            signoffs: body.signoffs,
        })?;
    Ok(BulkInput {
        transition,
        units,
        lines: body.lines,
        employee_ids: body.employee_ids,
        selection: body.selection,
        place_from_hire,
    })
}

/// A personnel order's selection as the caller's roster showed it, bound to the stamp they confirmed.
pub(super) async fn resolve_confirmed(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    selection: &BulkSelection,
    principal: &console_platform_authz::Principal,
) -> Result<Vec<Uuid>, HrError> {
    let reach = HrReach::from(&principal.branch_scope);
    resolve_selection_in(tx, selection, reach, Some(principal)).await
}

/// Resolves and locks (id order, deadlock-free against a concurrent batch)
/// every employee and validates each one; a client refusal is the
/// employee's, a server fault the request's.
pub(super) async fn plan_bulk(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    org: OrgId,
    input: &BulkInput,
    principal: &console_platform_authz::Principal,
    today: Date,
) -> Result<BulkPlan, HrError> {
    let org_uuid = *org.as_uuid();
    validate_lifecycle_reason(tx, org, &input.transition).await?;
    let mut batch = input.transition.clone();
    setup_note(tx, org_uuid, &mut batch).await?;
    let employee_ids = match &input.selection {
        Some(selection) => resolve_confirmed(tx, selection, principal).await?,
        None if !input.lines.is_empty() => {
            input.lines.iter().map(|line| line.employee_id).collect()
        }
        None => input.employee_ids.clone(),
    };
    let destinations: BTreeSet<Uuid> = input
        .transition
        .to_org_unit_id
        .into_iter()
        .chain(input.units.values().copied())
        .collect();
    for org_unit_id in destinations {
        require_assignable_org_unit(tx, org_uuid, org_unit_id).await?;
    }
    let distinct: BTreeSet<Uuid> = employee_ids.iter().copied().collect();
    let mut heads = load_employee_heads(tx, org_uuid, &employee_ids).await?;
    let mut schedules = load_schedules_many(tx, org_uuid, &employee_ids).await?;
    let on = parse_yyyy_mm_dd(&batch.effective_date)?;
    // Only a transfer asks where they work, and locks it.
    let mut lookups = if batch.event_type == "TRANSFER" {
        Lookups::of_people(tx, org_uuid, &employee_ids, on).await?
    } else {
        Lookups::default()
    };
    let (mut loaded, mut refusals) = (BTreeMap::new(), Vec::new());
    for employee_id in distinct {
        let transition = transition_for(&batch, &input.units, employee_id);
        match prepare_one(
            tx,
            org,
            employee_id,
            (transition, input.place_from_hire),
            today,
            (
                heads.remove(&employee_id),
                schedules.remove(&employee_id).unwrap_or_default(),
            ),
            &mut lookups,
        )
        .await
        {
            Ok(prepared) => {
                loaded.insert(employee_id, prepared);
            }
            Err(error) if error.status.is_client_error() => {
                refusals.push(error.naming(employee_id));
            }
            Err(error) => return Err(error),
        }
    }
    Ok(BulkPlan {
        employee_ids,
        loaded,
        refusals,
    })
}

async fn prepare_one(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    org: OrgId,
    employee_id: Uuid,
    (mut transition, from_hire): (NormalizedEmployeeLifecycleTransition, bool),
    today: Date,
    (head, schedule): (
        Option<LifecycleHead>,
        Vec<console_hr_domain::lifecycle::schedule::ScheduledLifecycleRow>,
    ),
    lookups: &mut Lookups,
) -> Result<PreparedBulkEvent, HrError> {
    let org_uuid = *org.as_uuid();
    let on = parse_yyyy_mm_dd(&transition.effective_date)?;
    // Whoever works somewhere that day has a first placement: known from the read of everybody together.
    let first = if transition.event_type == "TRANSFER"
        && lookups
            .placement(tx, org_uuid, employee_id, on)
            .await?
            .is_none()
    {
        first_place(tx, org_uuid, employee_id, &transition).await?
    } else {
        None
    };
    transition.unplaced = first.is_some();
    let context = (head.as_ref().map(|head| &head.current), schedule.as_slice());
    let mut prepared = prepare_lifecycle_event_with_context(
        tx,
        org_uuid,
        employee_id,
        transition,
        today,
        Some(context),
        lookups,
    )
    .await?;
    let head = head.ok_or_else(|| HrError::internal("prepared bulk employee was not loaded"))?;
    // BW-11: the hire-date floor and no silent supersede, per employee.
    check_record_guards_with_facts(
        tx,
        org,
        employee_id,
        &mut prepared,
        &RecordGuards::default(),
        head.guards,
    )
    .await?;
    if prepared.transition.event_type == "CONTRACT_RENEWAL" {
        check_fixed_term_renewal(tx, org_uuid, employee_id, &prepared.transition, None).await?;
    }
    let initial = match first {
        Some(first) => Some(initial_placement(tx, org_uuid, &prepared, first, from_hire).await?),
        None => None,
    };
    Ok(PreparedBulkEvent {
        event: prepared,
        initial,
    })
}

/// The employee's own transition: the batch's, with its line's unit when the
/// batch is per line.
fn transition_for(
    batch: &NormalizedEmployeeLifecycleTransition,
    units: &BTreeMap<Uuid, Uuid>,
    employee_id: Uuid,
) -> NormalizedEmployeeLifecycleTransition {
    let mut transition = batch.clone();
    if let Some(unit) = units.get(&employee_id) {
        transition.to_org_unit_id = Some(*unit);
    }
    transition
}
