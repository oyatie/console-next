// SPDX-License-Identifier: LicenseRef-Proprietary
//! The record as it is with one act undone.

use console_hr_domain::import::plan::ENTITY_UNDECIDED;
use console_hr_domain::lifecycle::classification::{
    ClassificationChange, ClassificationColumns, EmploymentWindow,
};
use console_hr_domain::lifecycle::event::{
    EmployeeForLifecycle, NormalizedEmployeeLifecycleTransition,
};
use console_ontology_canonical_adapter_postgres::employment_job_title::set_employee_job_title;
use sqlx::Postgres;
use time::Date;
use uuid::Uuid;

use super::classification::{write_classification, write_window, write_worksite};
use super::void::Original;
use crate::HrError;

/// The head with `original` undone (in memory), or about to make place for the `replacement` of a correction.
pub(super) fn restored_head(
    live: &EmployeeForLifecycle,
    original: &Original,
    replacement: Option<&NormalizedEmployeeLifecycleTransition>,
) -> EmployeeForLifecycle {
    let mut head = live.clone();
    if let Some(status) = &original.from_status {
        head.employment_status.clone_from(status);
    }
    // "Undecided" is no company to go back to: whoever is placed now keeps their legal entity's
    // name. A group transfer undone is placed again, which names the company it goes back to.
    if let Some(company) = &original.from_company
        && (company != ENTITY_UNDECIDED || original.event_type == "GROUP_TRANSFER")
    {
        head.company.clone_from(company);
    }
    match &original.later {
        // Recorded late, it left the present department alone, unless an earlier version made its own
        // the present one.
        Some(later) if live.org_unit_id == original.to_org_unit_id => {
            (head.org_unit_id, head.org_unit) = later.clone();
        }
        Some(_) => {}
        None => {
            head.org_unit.clone_from(&original.from_org_unit);
            if matches!(original.event_type.as_str(), "TRANSFER" | "GROUP_TRANSFER")
                && original.to_org_unit_id.is_some()
            {
                head.org_unit_id = original.from_org_unit_id;
            }
        }
    }
    // A title that is no longer the one the act wrote was put right since, and stays, unless the
    // replacement names one: the history then needs the one before the act. The words of a catalog
    // title may have changed with its entry.
    let promoted = original.event_type == "PROMOTE";
    if live.position == original.to_position
        || promoted && live.job_title_id.is_some() && live.job_title_id == original.to_job_title_id
        || replacement.is_some_and(|to| to.to_position.is_some() || to.to_job_title_id.is_some())
    {
        head.position.clone_from(&original.from_position);
        if promoted {
            head.job_title_id = original.from_job_title_id;
        }
    }
    restore_classification(
        &mut head,
        &original.event_type,
        &original.before,
        replacement.map(|to| &to.classify),
    );
    head
}

/// The head with a voided PROMOTE (grade), APPOINT or employment type change undone, in memory. A
/// value that is no longer the one the event wrote was put right since, and stays, unless the
/// `replacement` of a correction names it: the history then needs the one before the event.
fn restore_classification(
    head: &mut EmployeeForLifecycle,
    event_type: &str,
    (before, from_end): &(ClassificationColumns, Option<Date>),
    replacement: Option<&ClassificationChange>,
) {
    let named = |field: fn(&ClassificationChange) -> bool| replacement.is_some_and(field);
    match event_type {
        "PROMOTE"
            if before.to_grade_id.is_some()
                && (head.classification.grade_id == before.to_grade_id
                    || named(|to| to.to_grade_id.is_some())) =>
        {
            head.classification.grade_id = before.from_grade_id;
        }
        "APPOINT" => {
            let c = &mut head.classification;
            if c.position_kind_id == before.to_position_kind_id
                || named(|to| to.vacate_position_kind || to.to_position_kind_id.is_some())
            {
                c.position_kind_id = before.from_position_kind_id;
            }
            // The words of a catalog job may have changed with its entry; only a job without one is told by them.
            if c.job_id == before.to_job_id && (c.job_id.is_some() || c.job == before.to_job)
                || named(|to| to.to_job_id.is_some() || to.to_job.is_some())
            {
                c.job_id = before.from_job_id;
                c.job.clone_from(&before.from_job);
            }
            if c.job_family_id == before.to_job_family_id
                || named(|to| to.to_job_family_id.is_some())
            {
                c.job_family_id = before.from_job_family_id;
            }
        }
        "EMPLOYMENT_TYPE_CHANGE"
            if head.employment_type == before.to_employment_type || replacement.is_some() =>
        {
            head.employment_type
                .clone_from(&before.from_employment_type);
            head.contract_start_date = before.from_contract_start_date;
            head.contract_end_date = *from_end;
        }
        "TRANSFER"
            if before.to_worksite_name.is_some()
                && ((
                    &head.classification.worksite_name,
                    &head.classification.worksite_address,
                ) == (&before.to_worksite_name, &before.to_worksite_address)
                    || named(|to| to.to_worksite_name.is_some())) =>
        {
            let c = &mut head.classification;
            c.worksite_name.clone_from(&before.from_worksite_name);
            c.worksite_address.clone_from(&before.from_worksite_address);
        }
        _ => {}
    }
}

/// Writes the restored head of a voided PROMOTE (title and grade), APPOINT, employment
/// type change or TRANSFER (the recorded place of work it named).
pub(super) async fn write_restored(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org: Uuid,
    employee: Uuid,
    (event_type, before): (&str, &ClassificationColumns),
    head: &EmployeeForLifecycle,
) -> Result<(), HrError> {
    match (event_type, &head.employment_type) {
        ("TRANSFER", _) if before.to_worksite_name.is_some() => {
            write_worksite(tx, org, employee, &head.classification).await
        }
        ("PROMOTE", _) => {
            set_employee_job_title(tx, org, employee, head.job_title_id).await?;
            write_classification(tx, org, employee, &head.classification).await
        }
        ("APPOINT", _) => write_classification(tx, org, employee, &head.classification).await,
        ("EMPLOYMENT_TYPE_CHANGE", Some(employment_type)) => {
            let window = EmploymentWindow {
                employment_type: employment_type.clone(),
                contract_start_date: head.contract_start_date,
                contract_end_date: head.contract_end_date,
            };
            write_window(tx, org, employee, &window).await
        }
        _ => Ok(()),
    }
}
