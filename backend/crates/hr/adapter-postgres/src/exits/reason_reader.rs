// SPDX-License-Identifier: LicenseRef-Proprietary
//! Who reads why somebody left ([`REASON_READERS`]); everybody else is given the date only.

use console_platform_authz::{Principal, access::exit::REASON_READERS};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::types::EmployeeExitCaseResponse;
use crate::HrError;
use crate::authz::{Tier, authorize_hr_scoped_write, hr_may_person_in};

/// Whether `principal` reads the reason one person left for, on a door that answers per person.
pub(crate) async fn reads_reason(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    employee: Uuid,
) -> Result<bool, HrError> {
    for feature in REASON_READERS {
        if hr_may_person_in(tx, principal, feature, employee, Tier::Branch).await? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Clears the reason, the words written with it and what only a reason tells.
pub(super) fn mask_for_reader(case: &mut EmployeeExitCaseResponse, principal: &Principal) {
    let reads = REASON_READERS
        .iter()
        .any(|feature| authorize_hr_scoped_write(principal, *feature, case.branch_id).is_ok());
    if reads {
        return;
    }
    case.site_manager_note.clear();
    case.reason_missing = case.exit_reason_code.is_none();
    case.exit_reason_code = None;
    case.involuntary = false;
    case.notice_required = false;
    case.closed_reason = None;
    case.reason_withheld = true;
}
