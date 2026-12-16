//! Personal details extras HR holds on an employee (MR-34, lane EMP-FACTS):
//! name in Chinese characters · English name, nationality, personal email,
//! emergency contacts, photo and group hire date (the service start date an
//! import's group hire date column maps to).
//!
//! None of them is a worker register item (Labor Standards Act Enforcement
//! Decree §20); they are optional company fields, so NULL stays not entered
//! and nothing is defaulted (Personal Information Protection Act §16
//! minimisation). An emergency contact is a third person's data: at most
//! [`MAX_EMERGENCY_CONTACTS`], never imported by default.
//!
//! Pure: values in, typed values or a coded `KernelError` out.

use console_kernel_core::KernelError;
use serde::{Deserialize, Serialize};
use time::{Date, Month};

/// The correction fields this module owns (`employee_corrections.field`).
pub const PERSONAL_FIELDS: [&str; 15] = [
    "name_hanja",
    "name_en",
    "nationality",
    "personal_email",
    "emergency_contacts",
    "photo",
    "group_service_start_date",
    "bank_account_registered",
    "residence_status",
    "first_hire_date",
    "leave_base_date",
    "leave_settlement_basis",
    "work_arrangement",
    "qualifications",
    "severance_interim_date",
];

/// The dated items that are plain days with no rule beyond the 1900 floor
/// (the first hire date also stays on or before the hire date).
pub const PERSONAL_DATE_FIELDS: [&str; 3] = [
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

/// Most emergency contacts one employee holds (third-party data, kept small).
pub const MAX_EMERGENCY_CONTACTS: usize = 3;

/// The photo types a browser renders as an image. No SVG: it is a document
/// that can carry script.
pub const PHOTO_CONTENT_TYPES: [&str; 3] = ["image/jpeg", "image/png", "image/webp"];

/// The largest photo accepted, in bytes (5 MiB).
pub const PHOTO_MAX_BYTES: i64 = 5 * 1024 * 1024;

fn invalid(field: &str, message: impl Into<String>) -> KernelError {
    KernelError::validation(message.into()).with_field(field)
}

/// Trimmed, inner whitespace collapsed to one space; `None` when blank.
fn collapse(raw: &str) -> Option<String> {
    let text = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    (!text.is_empty()).then_some(text)
}

const fn is_hanja(c: char) -> bool {
    matches!(c,
        '\u{3400}'..='\u{4DBF}'      // CJK Unified Ideographs Extension A
        | '\u{4E00}'..='\u{9FFF}'    // CJK Unified Ideographs
        | '\u{F900}'..='\u{FAFF}'    // CJK Compatibility Ideographs (Korean readings)
        | '\u{20000}'..='\u{2FA1F}') // Extensions B.. and the compatibility supplement
}

/// Name in Chinese characters: CJK ideographs (spaces allowed between parts),
/// at most 30.
///
/// # Errors
/// Validation when a character is not a Chinese character or the name is too
/// long.
pub fn normalize_name_hanja(raw: &str) -> Result<Option<String>, KernelError> {
    let Some(name) = collapse(raw) else {
        return Ok(None);
    };
    if name.chars().count() > 30 || !name.chars().all(|c| c == ' ' || is_hanja(c)) {
        return Err(invalid(
            "name_hanja",
            "name_hanja must be 한자 (CJK ideographs), 30 characters or fewer",
        ));
    }
    Ok(Some(name))
}

fn is_latin_letter(c: char) -> bool {
    c.is_ascii_alphabetic()
        || (('\u{C0}'..='\u{24F}').contains(&c) && c.is_alphabetic() && c != '×' && c != '÷')
}

/// English name as written (passport style or not): Latin letters, spaces and
/// `- ' . ,`, at most 100; the case is kept as typed.
///
/// # Errors
/// Validation on any other character, no letter at all, or too long.
pub fn normalize_name_en(raw: &str) -> Result<Option<String>, KernelError> {
    let Some(name) = collapse(raw) else {
        return Ok(None);
    };
    let allowed = |c: char| is_latin_letter(c) || matches!(c, ' ' | '-' | '\'' | '.' | ',');
    if name.chars().count() > 100
        || !name.chars().all(allowed)
        || !name.chars().any(is_latin_letter)
    {
        return Err(invalid(
            "name_en",
            "name_en must be Latin letters with spaces, - ' . or , (100 characters or fewer)",
        ));
    }
    Ok(Some(name))
}

/// Nationality: an ISO 3166-1 alpha-2 code, upper case. NULL is not entered
/// (never KR by default).
/// This pure normalizer checks shape; the correction transaction checks
/// membership against the dated database catalog.
///
/// # Errors
/// Validation when the value is not two letters.
pub fn normalize_nationality(raw: &str) -> Result<Option<String>, KernelError> {
    let code = raw.trim().to_ascii_uppercase();
    if code.is_empty() {
        return Ok(None);
    }
    if code.len() != 2 || !code.bytes().all(|b| b.is_ascii_uppercase()) {
        return Err(invalid(
            "nationality",
            "nationality must be an ISO 3166-1 alpha-2 code such as KR",
        ));
    }
    Ok(Some(code))
}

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
            names.push(name);
        }
    }
    if names.len() > MAX_QUALIFICATIONS {
        return Err(invalid(
            "qualifications",
            format!("qualifications holds at most {MAX_QUALIFICATIONS} names"),
        ));
    }
    Ok(names)
}

/// How an emergency contact relates to the employee.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ContactRelation {
    Spouse,
    Parent,
    Child,
    Sibling,
    Relative,
    Other,
}

impl ContactRelation {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Spouse => "SPOUSE",
            Self::Parent => "PARENT",
            Self::Child => "CHILD",
            Self::Sibling => "SIBLING",
            Self::Relative => "RELATIVE",
            Self::Other => "OTHER",
        }
    }
}

/// One emergency contact as the client sends it.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EmergencyContactInput {
    pub name: String,
    pub relation: ContactRelation,
    pub phone: String,
    /// Employee confirmation that the contact was told about registration.
    #[serde(default)]
    pub contact_notified: Option<bool>,
}

/// A checked emergency contact; the phone is normalized to E.164 by the adapter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmergencyContact {
    pub name: String,
    pub relation: ContactRelation,
    pub phone: String,
    pub contact_notified: bool,
}

/// Checks the whole emergency contact list (an empty list clears it).
///
/// # Errors
/// Validation on too many rows, a blank or long name, or a blank phone.
pub fn normalize_emergency_contacts(
    rows: Vec<EmergencyContactInput>,
) -> Result<Vec<EmergencyContact>, KernelError> {
    if rows.len() > MAX_EMERGENCY_CONTACTS {
        return Err(invalid(
            "emergency_contacts",
            format!("emergency_contacts holds at most {MAX_EMERGENCY_CONTACTS} people"),
        ));
    }
    rows.into_iter()
        .enumerate()
        .map(|(index, row)| {
            let at = |name: &str| format!("emergency_contacts[{index}].{name}");
            let name = collapse(&row.name)
                .filter(|name| name.chars().count() <= 50)
                .ok_or_else(|| invalid(&at("name"), "name is required, 50 characters or fewer"))?;
            let phone = row.phone.trim().to_owned();
            if phone.is_empty() {
                return Err(invalid(&at("phone"), "phone is required"));
            }
            Ok(EmergencyContact {
                name,
                relation: row.relation,
                phone,
                contact_notified: row.contact_notified.unwrap_or(false),
            })
        })
        .collect()
}

/// New or changed contacts need notice confirmation; stored rows can be kept or restored.
///
/// # Errors
/// Typed validation when an unconfirmed contact has no matching stored evidence.
pub fn validate_emergency_contacts(
    rows: &[EmergencyContact],
    recorded: &[EmergencyContact],
) -> Result<(), KernelError> {
    let mut available = recorded.to_vec();
    for row in rows {
        let existing = available.iter().position(|old| old == row);
        if let Some(index) = existing {
            available.swap_remove(index);
        } else if !row.contact_notified {
            return Err(KernelError::validation(
                "emergency contact cannot be saved without the employee's confirmation that the contact was told (검토 전; conservative basis pending counsel, not consent)",
            ).with_code("emergency_contact_notice_unconfirmed"));
        }
    }
    Ok(())
}

/// A photo upload's declared type and size; returns the canonical type.
///
/// # Errors
/// Validation for a type outside [`PHOTO_CONTENT_TYPES`] or a size outside
/// `1..=PHOTO_MAX_BYTES`.
pub fn check_photo(content_type: &str, byte_size: i64) -> Result<&'static str, KernelError> {
    let lowered = content_type.trim().to_ascii_lowercase();
    let canonical = PHOTO_CONTENT_TYPES
        .into_iter()
        .find(|known| *known == lowered)
        .ok_or_else(|| invalid("content_type", "a photo must be JPEG, PNG or WebP"))?;
    if !(1..=PHOTO_MAX_BYTES).contains(&byte_size) {
        return Err(invalid(
            "byte_size",
            format!("a photo must be 1 to {PHOTO_MAX_BYTES} bytes"),
        ));
    }
    Ok(canonical)
}

/// Group hire date (service start date): the day continuous service in the
/// group began. It counts toward the period of continuous service (Labor
/// Standards Act §60 annual leave, Employee Retirement Benefit Security Act
/// §8), so it is never after the hire date here and not before 1900.
///
/// # Errors
/// Validation when the date is after `hire` or before 1900-01-01.
pub fn validate_group_service_start(start: Date, hire: Option<Date>) -> Result<(), KernelError> {
    let floor = Date::from_calendar_date(1900, Month::January, 1)
        .map_err(|_| KernelError::internal("group service start floor"))?;
    if start < floor || hire.is_some_and(|hire| start > hire) {
        return Err(invalid(
            "group_service_start_date",
            "group_service_start_date must be on or before the hire date (and not before 1900)",
        ));
    }
    Ok(())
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

#[cfg(test)]
mod tests;
