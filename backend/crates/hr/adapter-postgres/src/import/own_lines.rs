// SPDX-License-Identifier: LicenseRef-Proprietary
//! Whose lines an import and its undo leave to somebody else.

use std::collections::BTreeSet;

use console_hr_domain::import::plan::PlannedRow;
use console_hr_domain::import::plan_own::{MAKERS_RECORD, OWN_RECORD};
use console_hr_domain::import::rollback::{Blocker, InverseRow};
use console_kernel_core::{OrgId, UserId};
use console_platform_authz::Feature;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::HrError;
use crate::own_record::{OwnRecord, own_record_decisions_many};

#[derive(Default)]
pub(crate) struct OwnLines {
    /// Left to somebody else.
    pub left: BTreeSet<Uuid>,
    /// Written by the operations account that is the only holder, for the write to flag.
    pub passed: Vec<(UserId, Uuid)>,
}

/// The records of `who` among `people`, answered as [`crate::own_record::own_record_guard`]
/// answers the same change on the record itself.
pub(crate) async fn own_lines(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    who: BTreeSet<UserId>,
    people: &[Uuid],
) -> Result<OwnLines, HrError> {
    let mut own = OwnLines::default();
    for who in who {
        let feature = Feature::EmployeeDirectoryManage;
        for (employee, answer) in own_record_decisions_many(tx, org, who, people, feature).await? {
            match answer {
                OwnRecord::NotOwn => {}
                OwnRecord::Refused => _ = own.left.insert(employee),
                OwnRecord::SoleHolderOps => own.passed.push((who, employee)),
            }
        }
    }
    own.passed
        .retain(|(_, employee)| !own.left.contains(employee));
    Ok(own)
}

/// Everybody who made the run what it is: its uploader, whoever planned or applied it, and `actor` now.
pub(crate) async fn makers(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    run: Uuid,
    actor: UserId,
) -> Result<BTreeSet<UserId>, HrError> {
    let before: Vec<Uuid> = sqlx::query_scalar(
        "SELECT u FROM data_import_runs r, unnest(r.planned_by || ARRAY[r.created_by, r.applied_by]) AS u \
         WHERE r.org_id = $1 AND r.id = $2 AND u IS NOT NULL",
    )
    .bind(org.as_uuid())
    .bind(run)
    .fetch_all(tx.as_mut())
    .await?;
    Ok((before.into_iter().map(UserId::from_uuid))
        .chain([actor])
        .collect())
}

/// Tells the reader `me` their own held lines from those of the others who made the run.
pub(super) async fn say_whose(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    me: UserId,
    rows: &mut [PlannedRow],
) -> Result<(), HrError> {
    let held = |row: &PlannedRow| row.deferred.iter().any(|d| d.route == OWN_RECORD);
    let people: Vec<Uuid> = (rows.iter())
        .filter(|row| held(row))
        .filter_map(|row| row.employee_id)
        .collect();
    let mine = own_lines(tx, org, [me].into(), &people).await?.left;
    for row in rows.iter_mut().filter(|row| held(row)) {
        if row.employee_id.is_none_or(|id| !mine.contains(&id)) {
            row.deferred
                .iter_mut()
                .for_each(|d| d.route = MAKERS_RECORD);
        }
    }
    Ok(())
}

/// Takes the line of `who` out of the undo, with what would hold it, unless they are the
/// operations account that is the only holder: that line is returned apart, to be flagged.
pub(super) async fn leave_own(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    who: UserId,
    (rows, blockers): &mut (Vec<InverseRow>, Vec<Blocker>),
) -> Result<(Vec<InverseRow>, Vec<(UserId, Uuid)>), HrError> {
    let people: Vec<Uuid> = rows.iter().map(|row| row.employee_id).collect();
    let OwnLines { left, passed } = own_lines(tx, org, [who].into(), &people).await?;
    blockers.retain(|blocker| !left.contains(&blocker.employee_id));
    let (own, others) = std::mem::take(rows)
        .into_iter()
        .partition(|row| left.contains(&row.employee_id));
    *rows = others;
    Ok((own, passed))
}
