// SPDX-License-Identifier: LicenseRef-Proprietary
//! The record as it is with one act undone.

use console_hr_domain::import::plan::ENTITY_UNDECIDED;
use console_hr_domain::lifecycle::event::{
    EmployeeForLifecycle, NormalizedEmployeeLifecycleTransition,
};

use super::classification::restore_classification;
use super::void::Original;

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
