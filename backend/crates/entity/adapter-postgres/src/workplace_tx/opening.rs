// SPDX-License-Identifier: LicenseRef-Proprietary
//! A workplace whose opening date nobody entered: checked as if it opened today, recorded without one.

use console_entity_domain::workplace::WorkplaceInput;

/// An opening date left out or blank.
pub(super) fn blank(opened_on: Option<&str>) -> bool {
    opened_on.is_none_or(|d| d.trim().is_empty())
}

/// The input to check: as if it opened today when nobody entered its opening date.
pub(super) fn checked(
    input: &WorkplaceInput,
    unentered: bool,
    today: time::Date,
) -> WorkplaceInput {
    WorkplaceInput {
        opened_on: if unentered {
            Some(today.to_string())
        } else {
            input.opened_on.clone()
        },
        ..input.clone()
    }
}
