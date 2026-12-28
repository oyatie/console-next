// SPDX-License-Identifier: LicenseRef-Proprietary
//! Whose missing detail the reader may record: the same rights, places and own-record rule that
//! each detail's own write goes by, so nothing is offered here that the write then refuses.
use std::collections::HashSet;

use console_platform_authz::{Feature, Principal};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::data_health_types::DataHealthWorkRow;
use crate::HrError;
use crate::authz::{APPOINTMENT_KEYS, hr_reach, people_in_reach};
use crate::bank_account::bank_edited_in_tx;
use crate::lifecycle::action_refusals::may_appoint_in_bulk;
use crate::own_record::own_records_refused;

/// `manages`: the reader manages every record of the tenant, which a resident number asks for.
pub(super) async fn mark_recordable(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    manages: bool,
    rows: &mut [DataHealthWorkRow],
) -> Result<(), HrError> {
    let ids: HashSet<Uuid> = rows
        .iter()
        .flat_map(|row| row.employee_ids.iter().copied())
        .collect();
    let ids: Vec<Uuid> = ids.into_iter().collect();
    let (org, actor) = (principal.org_id, principal.user_id);
    let manage = Feature::EmployeeDirectoryManage;
    let records = reached(tx, principal, &[manage], &ids).await?;
    let appoints = reached(tx, principal, &APPOINTMENT_KEYS, &ids).await?;
    let accounts = bank_edited_in_tx(tx, org, *actor.as_uuid(), &ids).await?;
    let places = may_appoint_in_bulk(tx, principal).await?;
    let own = own_records_refused(tx, org, actor, &ids, manage).await?;
    for row in rows {
        let may = |id: &Uuid| match row.field.as_str() {
            "rrn_missing" => manages,
            "bank_account_missing" | "bank_account_check" => accounts.contains(id),
            // Settled where they arose: there is no value to record.
            "identity_review" | "failed_action" | "emergency_contact_pending" => false,
            _ if own.contains(id) => false,
            "unplaced" | "department_missing" => places,
            "contractEnd" | "contract_ending" => appoints.contains(id),
            _ => records.contains(id),
        };
        row.recordable_ids = row.employee_ids.iter().copied().filter(may).collect();
    }
    Ok(())
}

/// Of `ids`, the people the reader holds any of `features` over.
async fn reached(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    features: &[Feature],
    ids: &[Uuid],
) -> Result<HashSet<Uuid>, HrError> {
    let mut all = HashSet::new();
    for feature in features {
        if let Ok(reach) = hr_reach(principal, *feature) {
            all.extend(people_in_reach(tx, &reach, ids).await?);
        }
    }
    Ok(all)
}
