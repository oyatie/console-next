//! Who a bulk appointment names (hr-polish A4, A5; data-display-and-realtime
//! §6.1 bulk selection): an explicit id list, per-line destination units
//! (a pasted TRANSFER sheet across units, still one all-or-nothing batch), or
//! "Select all {n} matching the filter" — a server-side selection by the
//! list filters minus exclusions, checked against the count the user
//! confirmed.

use std::collections::BTreeSet;

use console_kernel_core::BranchScope;
use http::StatusCode;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::requests::MAX_BULK_EMPLOYEES;
use crate::HrError;
use crate::authz::HrReach;
use crate::directory::read_filters::{EmployeeListFilters, EmployeeListQuery, counted_employees};

/// The most employees one selection by query may name.
// a fixed technical bound — every employee is locked, validated and
// recorded in one transaction under `transaction_timeout`; move the batch to a
// job (LRO-1) before raising it.
pub const MAX_BULK_SELECTION: usize = 3_000;

/// One line of a per-line TRANSFER: this employee moves to this unit.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BulkTransferLine {
    pub employee_id: Uuid,
    pub to_org_unit_id: Uuid,
}

/// Every employee the list filters admit, minus the excluded ones.
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BulkSelection {
    /// The `GET /employees` filters (paging fields are ignored).
    pub query: EmployeeListQuery,
    #[serde(default)]
    pub exclude_employee_ids: Vec<Uuid>,
    /// The count the confirmation showed; a different resolved count is 409.
    pub expected_count: usize,
    /// The roster stamp (`GET /employees?with_roster_stamp=true`) of the people the confirmation showed: required
    /// wherever the caller is the reader, so a same-count swap since the review is refused like a changed count.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_roster_stamp: Option<String>,
}

/// Versioned, fixed-width inputs. IDs are in PostgreSQL UUID order, before exclusions and paging.
/// This is a comparison with the confirmation screen. Live authorization always runs separately.
pub(crate) fn roster_stamp(reader: &console_platform_authz::Principal, ids: &[Uuid]) -> String {
    let mut hash = Sha256::new();
    hash.update(b"console-employee-roster-v1");
    hash.update(reader.org_id.as_uuid().as_bytes());
    hash.update(reader.user_id.as_uuid().as_bytes());
    for id in ids {
        hash.update(id.as_bytes());
    }
    hex::encode(hash.finalize())
}

/// Exactly one of `employee_ids`, `lines` or `selection`, within its cap and
/// without repeats (`lines` vs the batch unit is checked by the caller).
pub fn validate_bulk_targets(
    employee_ids: &[Uuid],
    lines: &[BulkTransferLine],
    selection: Option<&BulkSelection>,
) -> Result<(), HrError> {
    let repeats =
        |ids: &mut dyn Iterator<Item = Uuid>, len: usize| ids.collect::<BTreeSet<_>>().len() != len;
    match (employee_ids.is_empty(), lines.is_empty(), selection) {
        (true, true, None) => Err(HrError::validation(
            "employee_ids must list 1 to 500 employees",
        )),
        (false, true, None) => {
            if employee_ids.len() > MAX_BULK_EMPLOYEES {
                return Err(HrError::validation(
                    "employee_ids must list 1 to 500 employees",
                ));
            }
            if repeats(&mut employee_ids.iter().copied(), employee_ids.len()) {
                return Err(HrError::validation(
                    "employee_ids must not repeat an employee",
                ));
            }
            Ok(())
        }
        (true, false, None) => {
            if lines.len() > MAX_BULK_EMPLOYEES {
                return Err(HrError::validation("lines must list 1 to 500 employees"));
            }
            if repeats(&mut lines.iter().map(|line| line.employee_id), lines.len()) {
                return Err(HrError::validation("lines must not repeat an employee"));
            }
            Ok(())
        }
        (true, true, Some(selection)) => {
            if selection.expected_count == 0 || selection.expected_count > MAX_BULK_SELECTION {
                return Err(HrError::validation(format!(
                    "a selection must name 1 to {MAX_BULK_SELECTION} employees"
                )));
            }
            Ok(())
        }
        _ => Err(HrError::validation(
            "name the employees with exactly one of employee_ids, lines or selection",
        )),
    }
}

/// 409 `bulk_selection_changed`: the filters now admit a different number of
/// employees than the confirmation showed; nothing was recorded.
pub fn bulk_selection_changed(expected: usize, found: usize) -> HrError {
    HrError {
        errors: None,
        status: StatusCode::CONFLICT,
        code: "bulk_selection_changed",
        message: format!(
            "the selection now matches {found} employees, not the {expected} confirmed; nothing was recorded"
        ),
        refusals: None,
    }
}

/// The selection's employee ids in id order, read in the batch transaction
/// under the caller's branch scope.
pub async fn resolve_selection(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    selection: &BulkSelection,
    scope: &BranchScope,
) -> Result<Vec<Uuid>, HrError> {
    resolve_selection_in(tx, selection, HrReach::from(scope), None).await
}

/// [`resolve_selection`] within `reach`, the caller's reach for the act's key. With `seen_by`, only the people that
/// reader's roster shows (its live visibility), so the count is the one the roster showed them.
pub async fn resolve_selection_in(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    selection: &BulkSelection,
    reach: HrReach,
    seen_by: Option<&console_platform_authz::Principal>,
) -> Result<Vec<Uuid>, HrError> {
    let mut filters = EmployeeListFilters::from_query_for_reach(&selection.query, reach)?;
    if let Some(reader) = seen_by {
        filters
            .load_visibility(
                tx,
                reader,
                console_platform_authz::Feature::EmployeeDirectoryRead,
            )
            .await?;
    }
    let mut query = counted_employees("SELECT e.id", &filters);
    if seen_by.is_none() && !selection.exclude_employee_ids.is_empty() {
        query.push(" AND NOT (e.id = ANY(");
        query.push_bind(selection.exclude_employee_ids.clone());
        query.push("))");
    }
    query.push(" ORDER BY e.id");
    let mut ids: Vec<Uuid> = query.build_query_scalar().fetch_all(tx.as_mut()).await?;
    if let Some(reader) = seen_by {
        let stamp = roster_stamp(reader, &ids);
        if selection.expected_roster_stamp.as_deref() != Some(stamp.as_str()) {
            return Err(HrError {
                message: "roster membership changed or was not confirmed; refresh the selection"
                    .to_owned(),
                ..bulk_selection_changed(selection.expected_count, ids.len())
            });
        }
        let excluded: BTreeSet<_> = selection.exclude_employee_ids.iter().copied().collect();
        ids.retain(|id| !excluded.contains(id));
    }
    if ids.len() == selection.expected_count {
        Ok(ids)
    } else {
        Err(bulk_selection_changed(selection.expected_count, ids.len()))
    }
}
