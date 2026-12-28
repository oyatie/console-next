// SPDX-License-Identifier: LicenseRef-Proprietary
//! The recorded value a bulk correction is compared with.
use console_hr_domain::profile::mask::RevealField;

use crate::corrections::LockedEmployee;

/// The recorded value of `field` in the form `normalize_value` gives: the
/// legacy `base_pay` column is NUMERIC(14,2) ("3000000.00") while a
/// correction carries whole won ("3000000").
fn stored_form<'a>(field: &str, value: Option<&'a str>) -> Option<&'a str> {
    match (field, value) {
        ("base_pay", Some(won)) => Some(won.strip_suffix(".00").unwrap_or(won)),
        (_, value) => value,
    }
}

pub(super) fn current<'a>(head: &'a LockedEmployee, field: &str) -> Option<&'a str> {
    stored_form(field, head.current(field))
}

/// The recorded value as a preview shows it: a field the reveal governs as its mask.
pub(super) fn shown(head: &LockedEmployee, field: &str) -> Option<String> {
    current(head, field).map(|value| {
        RevealField::from_column(field).map_or_else(|| value.to_owned(), |f| f.masked(value))
    })
}

/// Whether `value` is a write: it differs from the record, or it lands on a
/// value the reveal governs, where dropping it as unchanged would confirm a guess.
pub(super) fn writes(head: &LockedEmployee, field: &str, value: Option<&str>) -> bool {
    let recorded = current(head, field);
    recorded != value || (recorded.is_some() && RevealField::from_column(field).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recorded_pay_compares_as_whole_won() {
        assert_eq!(stored_form("base_pay", Some("3000000.00")), Some("3000000"));
        assert_eq!(stored_form("base_pay", Some("0.00")), Some("0"));
        assert_eq!(stored_form("job", Some("1.00")), Some("1.00"));
        assert_eq!(stored_form("base_pay", None), None);
    }
}
