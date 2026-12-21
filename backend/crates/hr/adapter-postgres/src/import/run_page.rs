// SPDX-License-Identifier: LicenseRef-Proprietary
//! Shared keyset pagination after the caller's visibility filter.
use super::{EmployeeImportRun, EmployeeImportRunPage, HrError};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use uuid::Uuid;

pub(super) fn cursor(value: &str) -> Result<(OffsetDateTime, Uuid), HrError> {
    let bad = || HrError::validation("after is not an employee import run cursor");
    let (at, id) = value.split_once('_').ok_or_else(bad)?;
    Ok((
        OffsetDateTime::parse(at, &Rfc3339).map_err(|_| bad())?,
        Uuid::parse_str(id).map_err(|_| bad())?,
    ))
}

pub(super) fn page(
    mut items: Vec<EmployeeImportRun>,
    limit: i64,
) -> Result<EmployeeImportRunPage, HrError> {
    let more = i64::try_from(items.len()).unwrap_or(i64::MAX) > limit;
    if more {
        items.pop();
    }
    let next_cursor = items
        .last()
        .filter(|_| more)
        .map(|last| {
            let at = last
                .applied_at
                .ok_or_else(|| HrError::internal("applied run has no applied_at"))?;
            let at = at
                .format(&Rfc3339)
                .map_err(|_| HrError::internal("import cursor date"))?;
            Ok::<_, HrError>(format!("{at}_{}", last.id))
        })
        .transpose()?;
    Ok(EmployeeImportRunPage { items, next_cursor })
}
