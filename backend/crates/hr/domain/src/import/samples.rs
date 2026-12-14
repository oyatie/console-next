// SPDX-License-Identifier: LicenseRef-Proprietary
//! A column's first values as the column editor shows them, in the preview
//! response only (never stored). A registration number or a mobile number in
//! any column, and every restricted, birth-date or address column, are masked
//! as the personnel card masks them; other text is shown as typed, cut short.

use super::classification::{
    is_dropped_employee_import_header, is_location_header, is_restricted_employee_import_header,
};
use super::roster_cells::import_phone;
use super::rrn::is_rrn_value;
use crate::profile::mask::{self, RevealField};

/// Data rows below the header a column's samples are read from.
pub const SAMPLE_ROWS: usize = 3;
/// The longest sample shown; longer text is cut with an ellipsis.
const SAMPLE_CHARS: usize = 40;
const HIDDEN: &str = "••••";

/// One cell as a sample, `None` when it is empty.
#[must_use]
pub fn sample_text(label: &str, target: Option<&str>, text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let mobile = import_phone(text).filter(|e164| e164.starts_with("+8210"));
    Some(if target == Some("rrn") || is_rrn_value(text) {
        mask::rrn()
    } else if target == Some("phone") || mobile.is_some() {
        RevealField::Phone.masked(mobile.as_deref().unwrap_or(text))
    } else if target == Some("birth_date") {
        mask::birth().to_owned()
    } else if target == Some("worksite_address")
        || is_dropped_employee_import_header(label)
        || is_restricted_employee_import_header(label)
        || is_location_header(label)
    {
        HIDDEN.to_owned()
    } else {
        match text.char_indices().nth(SAMPLE_CHARS) {
            Some((at, _)) => format!("{}…", &text[..at]),
            None => text.to_owned(),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::sample_text;

    #[test]
    fn restricted_and_dated_columns_are_masked_and_long_text_is_cut() {
        assert_eq!(sample_text("Shift", None, "  "), None);
        assert_eq!(
            sample_text("Shift", None, " Night ").as_deref(),
            Some("Night")
        );
        assert_eq!(
            sample_text("salary", None, "Night").as_deref(),
            Some("••••")
        );
        assert_eq!(
            sample_text("Born", Some("birth_date"), "2000-01-01").as_deref(),
            Some("••••-••-••")
        );
        assert_eq!(
            sample_text("Contact", Some("phone"), "1").as_deref(),
            Some("••••")
        );
        // A registration number typed as a number loses its leading zero: still masked, in any column.
        assert_eq!(
            sample_text("Note", None, "101013456789").as_deref(),
            Some("••••••-•••••••")
        );
        assert_eq!(
            sample_text("Note", None, &"x".repeat(41)),
            Some(format!("{}…", "x".repeat(40)))
        );
    }
}
