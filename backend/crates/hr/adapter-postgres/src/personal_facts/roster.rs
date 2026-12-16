// SPDX-License-Identifier: LicenseRef-Proprietary
//! The roster facts' checks against the record a correction locked.

use console_hr_domain::personal::{validate_first_hire, validate_residence_nationality};
use console_hr_domain::text::parse_yyyy_mm_dd;
use time::Date;

use super::row::PersonalRow;
use crate::HrError;
use crate::corrections::FieldValue;
use crate::lifecycle::title_reason::coded;

/// A first hire date in force on or before the hire date in force (checked when
/// either changes, so a record that already disagrees never blocks an unrelated
/// correction), and a residence status only beside a foreign nationality in
/// force (recorded together is fine; a nationality changed to KR or cleared
/// under a recorded status is refused).
pub(crate) fn check(
    fields: &[FieldValue],
    stored: &PersonalRow,
    hire_changes: bool,
    hire: Option<Date>,
) -> Result<(), HrError> {
    let value = |name: &str| {
        (fields.iter())
            .find(|(field, _)| field == name)
            .map(|(_, value)| value.as_deref())
    };
    let first = match value("first_hire_date") {
        Some(first) => first,
        None if hire_changes => stored.stored("first_hire_date"),
        None => None,
    };
    if let Some(first) = first.and_then(|raw| parse_yyyy_mm_dd(raw.trim()).ok()) {
        validate_first_hire(first, hire).map_err(coded)?;
    }
    // Either side may change: the status and the nationality in force must agree afterwards.
    if value("residence_status").is_some() || value("nationality").is_some() {
        let residence =
            value("residence_status").unwrap_or_else(|| stored.stored("residence_status"));
        let nationality = value("nationality").unwrap_or_else(|| stored.stored("nationality"));
        if residence.is_some() {
            validate_residence_nationality(nationality).map_err(coded)?;
        }
    }
    Ok(())
}
