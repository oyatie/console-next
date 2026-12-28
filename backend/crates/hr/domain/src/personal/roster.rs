// SPDX-License-Identifier: LicenseRef-Proprietary
//! The roster facts beside nationality: residence status and its last day, first hire date,
//! annual-leave base date and settlement basis, work arrangement,
//! qualifications and the severance interim-settlement date.

use console_kernel_core::KernelError;
use time::{Date, Month};

use super::{collapse, invalid};

/// The dated items that are plain days with no rule beyond the 1900 floor
/// (the first hire date also stays on or before the hire date).
pub const PERSONAL_DATE_FIELDS: [&str; 4] = [
    "residence_end_date",
    "first_hire_date",
    "leave_base_date",
    "severance_interim_date",
];

/// Annual-leave settlement basis: each person's hire anniversary or the
/// company's fiscal year.
pub const LEAVE_SETTLEMENT_BASES: [&str; 2] = ["HIRE_DATE", "FISCAL_YEAR"];

/// Work arrangement: the working-time scheme, the same kinds the attendance
/// patterns name (Labor Standards Act §§51, 52, 58 for the flexible,
/// selective, deemed and discretionary schemes).
pub const WORK_ARRANGEMENTS: [&str; 7] = [
    "WEEKLY",
    "STAGGERED",
    "ROTATION",
    "FLEXIBLE",
    "SELECTIVE",
    "DEEMED",
    "DISCRETIONARY",
];

/// Most qualifications one employee lists, and the longest name.
pub const MAX_QUALIFICATIONS: usize = 20;
const MAX_QUALIFICATION_CHARS: usize = 100;

/// Residence status: the top-level code of the official catalog (`E-9`),
/// read from how a roster writes it (`e9`, `E-7-1`, a label with `(E-9)`).
/// The catalog lists no subcategories, so `E-7-1` is recorded as `E-7`.
/// Membership is checked against the dated catalog in the write.
///
/// # Errors
/// Validation when no status code can be read.
pub fn normalize_residence_status(raw: &str) -> Result<Option<String>, KernelError> {
    let text = raw.trim().to_ascii_uppercase();
    if text.is_empty() {
        return Ok(None);
    }
    let bytes = text.as_bytes();
    // The first letter that stands alone (not inside a longer word) and is followed by its number.
    for (at, letter) in bytes.iter().enumerate() {
        if !letter.is_ascii_uppercase()
            || bytes
                .get(at.wrapping_sub(1))
                .is_some_and(u8::is_ascii_alphanumeric)
        {
            continue;
        }
        let rest = &text[at + 1..];
        let rest = rest.strip_prefix('-').unwrap_or(rest);
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        if !digits.is_empty() && !digits.starts_with('0') {
            return Ok(Some(format!("{}-{digits}", *letter as char)));
        }
    }
    Err(invalid(
        "residence_status",
        "residence_status must be a residence status code such as E-9",
    ))
}

/// A residence status belongs to a foreign national: the nationality in force
/// must be recorded and not KR.
///
/// # Errors
/// `residence_status_nationality_required` with no nationality,
/// `residence_status_not_applicable` for a Korean national.
pub fn validate_residence_nationality(nationality: Option<&str>) -> Result<(), KernelError> {
    match nationality {
        None => Err(invalid(
            "residence_status",
            "a residence status needs the nationality recorded first",
        )
        .with_code("residence_status_nationality_required")),
        Some("KR") => Err(invalid(
            "residence_status",
            "a Korean national has no residence status",
        )
        .with_code("residence_status_not_applicable")),
        Some(_) => Ok(()),
    }
}

/// A coded item (`leave_settlement_basis`, `work_arrangement`): its code in
/// any case; `None` when blank.
///
/// # Errors
/// Validation when the value is not one of the field's codes, or the field
/// is not a coded item.
pub fn normalize_coded(field: &str, raw: &str) -> Result<Option<String>, KernelError> {
    let codes: &[&str] = match field {
        "leave_settlement_basis" => &LEAVE_SETTLEMENT_BASES,
        "work_arrangement" => &WORK_ARRANGEMENTS,
        _ => return Err(invalid(field, format!("{field} is not a coded item"))),
    };
    let code = raw.trim().to_ascii_uppercase();
    if code.is_empty() {
        return Ok(None);
    }
    codes
        .iter()
        .find(|known| **known == code)
        .map(|known| Some((*known).to_owned()))
        .ok_or_else(|| {
            invalid(
                field,
                format!("{field} must be one of {}", codes.join(", ")),
            )
        })
}

/// Qualifications: names, trimmed, blanks dropped and each kept once
/// in the order given; an empty list clears the item.
///
/// # Errors
/// Validation on more than [`MAX_QUALIFICATIONS`] names or a name over 100
/// characters.
pub fn normalize_qualifications(rows: Vec<String>) -> Result<Vec<String>, KernelError> {
    let mut names: Vec<String> = Vec::new();
    for row in rows {
        let Some(name) = collapse(&row) else { continue };
        if name.chars().count() > MAX_QUALIFICATION_CHARS {
            return Err(invalid(
                "qualifications",
                "a qualification name is 100 characters or fewer",
            ));
        }
        if !names.contains(&name) {
            // Refused as soon as the list is over: a long input never costs more than the cap.
            if names.len() == MAX_QUALIFICATIONS {
                return Err(invalid(
                    "qualifications",
                    format!("qualifications holds at most {MAX_QUALIFICATIONS} names"),
                ));
            }
            names.push(name);
        }
    }
    Ok(names)
}

/// First hire date: informational, on or before the hire date in
/// force and not before 1900. It never starts continuous service.
///
/// # Errors
/// Validation when the date is after `hire` or before 1900-01-01.
pub fn validate_first_hire(first: Date, hire: Option<Date>) -> Result<(), KernelError> {
    let floor = Date::from_calendar_date(1900, Month::January, 1)
        .map_err(|_| KernelError::internal("first hire floor"))?;
    if first < floor || hire.is_some_and(|hire| first > hire) {
        return Err(invalid(
            "first_hire_date",
            "first_hire_date must be on or before the hire date (and not before 1900)",
        )
        .with_code("first_hire_date_after_hire"));
    }
    Ok(())
}
