//! Validates a lifecycle event against the head it will meet.

use console_hr_domain::lifecycle::classification::{
    Classification, EmploymentWindow, classification_after, employment_window_after,
    project_classification,
};
use console_hr_domain::lifecycle::event::{
    EmployeeForLifecycle, NormalizedEmployeeLifecycleTransition,
};
use console_hr_domain::lifecycle::schedule::{SCHEDULABLE_LIFECYCLE_EVENT_TYPES, ScheduleChange};
use console_hr_domain::text::{normalize_enum_text, parse_yyyy_mm_dd};
use console_kernel_core::ChangeMode;
use sqlx::Postgres;
use time::Date;
use uuid::Uuid;

use super::classification::fill_classification;
use super::late::{KeptValue, head_met};
use super::lookups::Lookups;
use super::placement::{WorkplaceMove, receiving_label, resolve_workplace_move};
use super::rules::validate_lifecycle_transition;
use super::schedule_sql::replay_lifecycle_schedule;
use super::store::load_employee_for_lifecycle;
use super::title_reason::{fill_promote_title, promote_target_title};
use crate::HrError;

/// A lifecycle event validated against the head it will meet, ready to record.
/// `scheduled` is decided once, by the caller's single read of today (KST), so
/// validation and recording can never disagree across midnight.
pub struct PreparedLifecycleEvent {
    /// The head the event meets: live for an immediate event; for a scheduled
    /// one, the live head with every SCHEDULED event before it folded in.
    pub current: EmployeeForLifecycle,
    pub transition: NormalizedEmployeeLifecycleTransition,
    pub target: LifecycleTarget,
    pub scheduled: bool,
    /// The SCHEDULED event of the same kind and date this one corrects.
    pub replaces: Option<Uuid>,
    /// BW-11: the `lifecycle_cancel` code the explicit replacement records.
    pub replace_reason_code: Option<String>,
    /// BW-11: the APPLIED event this one corrects.
    pub voids_event_id: Option<Uuid>,
    /// A leave or transfer's admission (`SETUP` = a setup record, decisions
    /// #26); `None` for an act the phase does not govern.
    pub change_mode: Option<ChangeMode>,
}

/// Locks the employee and validates `transition` against the head it will
/// meet: the live head for an immediate event (exit last working day before
/// `today`, other events dated `today` or earlier, KST); for a scheduled one,
/// the live head with every SCHEDULED event before
/// it folded in (by date, then recording order; a same-kind same-date event
/// that no exit case owns is the one it replaces). The employee's later
/// SCHEDULED events are then re-validated against the head this event leaves,
/// and any that would no longer apply refuse the event (409
/// `lifecycle_schedule_conflict`, naming each). Resolves a CONTRACT_RENEWAL's
/// status against the head it meets.
pub async fn prepare_lifecycle_event(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org_uuid: Uuid,
    employee_id: Uuid,
    transition: NormalizedEmployeeLifecycleTransition,
    today: Date,
) -> Result<PreparedLifecycleEvent, HrError> {
    let lookups = &mut Lookups::default();
    prepare_lifecycle_event_with_context(
        tx,
        org_uuid,
        employee_id,
        transition,
        today,
        None,
        lookups,
    )
    .await
}

pub(crate) async fn prepare_lifecycle_event_with_context(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org_uuid: Uuid,
    employee_id: Uuid,
    mut transition: NormalizedEmployeeLifecycleTransition,
    today: Date,
    context: Option<(
        Option<&EmployeeForLifecycle>,
        &[console_hr_domain::lifecycle::schedule::ScheduledLifecycleRow],
    )>,
    lookups: &mut Lookups,
) -> Result<PreparedLifecycleEvent, HrError> {
    let change_mode = lookups
        .change_mode(tx, org_uuid, &transition.event_type)
        .await?;
    let live = match context {
        Some((head, _)) => head.cloned().ok_or_else(|| {
            HrError::from_kernel(console_kernel_core::KernelError::not_found(
                "employee not found",
            ))
        })?,
        None => load_employee_for_lifecycle(tx, org_uuid, employee_id).await?,
    };
    fill_promote_title(tx, org_uuid, &mut transition).await?;
    fill_classification(tx, org_uuid, &mut transition).await?;
    // Exit dates store the last working day: employment ends only after that day.
    let effective_date = parse_yyyy_mm_dd(&transition.effective_date)?;
    let scheduled = if matches!(transition.event_type.as_str(), "TERMINATE" | "OFFBOARD") {
        console_entity_adapter_postgres::employment_end::retirement_date(effective_date) > today
    } else {
        effective_date > today
    };
    if scheduled {
        if !SCHEDULABLE_LIFECYCLE_EVENT_TYPES.contains(&transition.event_type.as_str()) {
            return Err(HrError::validation(
                "ONBOARD cannot be scheduled; effective_date must not be in the future (KST)",
            ));
        }
        let change = ScheduleChange::Insert(&mut transition);
        let (current, replaces) = match context {
            Some((_, rows)) => super::schedule_sql::replay_loaded_schedule(rows, &live, change)?,
            None => replay_lifecycle_schedule(tx, org_uuid, employee_id, &live, change).await?,
        };
        let target =
            resolve_with(tx, org_uuid, employee_id, &current, &transition, lookups).await?;
        return Ok(PreparedLifecycleEvent {
            current,
            transition,
            target,
            scheduled,
            replaces,
            replace_reason_code: None,
            voids_event_id: None,
            change_mode,
        });
    }
    if transition.to_status.is_empty() {
        transition.to_status = normalize_enum_text(live.employment_status.clone());
    }
    let (current, late) = head_met(
        tx,
        org_uuid,
        employee_id,
        &live,
        &transition,
        lookups.replaced,
    )
    .await?;
    validate_lifecycle_transition(&current, &transition)?;
    super::store::require_issued_id_for_onboard(
        tx,
        org_uuid,
        employee_id,
        &live.employment_status,
        &transition.to_status,
    )
    .await?;
    let mut target =
        resolve_with(tx, org_uuid, employee_id, &current, &transition, lookups).await?;
    if late {
        target.keep_present(&live)?;
    }
    let mut after = live.clone();
    after.employment_status = transition.to_status.clone();
    after.company = target.company.clone();
    after.org_unit = target.present_org_unit.clone();
    after.position = target.position.clone();
    after.job_title_id = target.job_title_id;
    project_classification(&mut after, &transition);
    if let Some(binding) = target.rebind {
        after.org_unit_id = binding;
    }
    let change = ScheduleChange::Head(Box::new(after));
    match context {
        Some((_, rows)) => super::schedule_sql::replay_loaded_schedule(rows, &live, change)?,
        None => replay_lifecycle_schedule(tx, org_uuid, employee_id, &live, change).await?,
    };
    Ok(PreparedLifecycleEvent {
        current,
        transition,
        target,
        scheduled,
        replaces: None,
        replace_reason_code: None,
        voids_event_id: None,
        change_mode,
    })
}

/// The employee head a lifecycle event leaves behind.
pub struct LifecycleTarget {
    pub company: String,
    /// The department the event names, or the one they had.
    pub org_unit: Option<String>,
    /// The department on the record afterwards: one recorded late leaves the present one.
    pub present_org_unit: Option<String>,
    /// What stays on the record although the event names another value.
    pub kept: Vec<KeptValue>,
    pub position: Option<String>,
    /// The catalog title after the event (BW-13).
    pub job_title_id: Option<Uuid>,
    /// `Some(binding)` when the record's unit binding changes.
    pub rebind: Option<Option<Uuid>>,
    /// E-S3b: the workplace a TRANSFER moves the employee to (a workplace transfer).
    pub workplace: Option<WorkplaceMove>,
    /// MR-25: the grade, position, job, job family after the event.
    pub classification: Classification,
    /// MR-24: the employment type and window an employment type change leaves.
    pub employment: Option<EmploymentWindow>,
}

pub async fn resolve_lifecycle_target(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org_uuid: Uuid,
    employee_id: Uuid,
    current: &EmployeeForLifecycle,
    transition: &NormalizedEmployeeLifecycleTransition,
) -> Result<LifecycleTarget, HrError> {
    let lookups = &mut Lookups::default();
    resolve_with(tx, org_uuid, employee_id, current, transition, lookups).await
}

async fn resolve_with(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org_uuid: Uuid,
    employee_id: Uuid,
    current: &EmployeeForLifecycle,
    transition: &NormalizedEmployeeLifecycleTransition,
    lookups: &mut Lookups,
) -> Result<LifecycleTarget, HrError> {
    // Binding change: a unit id rebinds (name projected into the text
    // column); a free-text-only org change drops a now-stale binding;
    // anything else keeps the current binding.
    let (org_unit, rebind) = match transition.to_org_unit_id {
        Some(org_unit_id) => {
            let name = lookups.unit_name(tx, org_uuid, org_unit_id).await?;
            (Some(name), Some(Some(org_unit_id)))
        }
        None if transition.to_org_unit.is_some() => (transition.to_org_unit.clone(), Some(None)),
        None => (current.org_unit.clone(), None),
    };
    let job_title_id = promote_target_title(tx, org_uuid, current, transition).await?;
    let workplace = resolve_workplace_move(
        tx,
        org_uuid,
        employee_id,
        transition,
        transition.to_org_unit_id,
        lookups,
    )
    .await?;
    let classification = classification_after(current, transition);
    // A transfer asked for where the employee already works, with no unit or recorded place change.
    if transition.to_workplace_id.is_some()
        && workplace.is_none()
        && transition
            .to_org_unit_id
            .is_none_or(|unit| current.org_unit_id == Some(unit))
        && classification == current.classification
    {
        return Err(HrError::lifecycle_noop(&transition.event_type));
    }
    Ok(LifecycleTarget {
        company: match (transition.event_type.as_str(), workplace) {
            // Group transfer: the display snapshot follows the receiving legal entity (ED §3.9).
            ("GROUP_TRANSFER", Some(to)) => {
                receiving_label(tx, org_uuid, to, &transition.effective_date)
                    .await?
                    .unwrap_or_else(|| current.company.clone())
            }
            _ => transition
                .to_company
                .clone()
                .unwrap_or_else(|| current.company.clone()),
        },
        present_org_unit: org_unit.clone(),
        kept: Vec::new(),
        org_unit,
        position: transition
            .to_position
            .clone()
            .or_else(|| current.position.clone()),
        job_title_id,
        rebind,
        workplace,
        classification,
        employment: employment_window_after(transition),
    })
}
