// SPDX-License-Identifier: LicenseRef-Proprietary
//! Pure validation and temporal predicates for dated org unit and workplace head appointments.

use serde::{Deserialize, Serialize};
use time::Date;
use uuid::Uuid;

use crate::{Issues, Refusal};

const NOTE_MAX_LEN: usize = 500;

/// Scope kind of a leadership appointment target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum HeadTargetKind {
    OrgUnit,
    Workplace,
}

impl HeadTargetKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::OrgUnit => "ORG_UNIT",
            Self::Workplace => "WORKPLACE",
        }
    }

    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "ORG_UNIT" => Some(Self::OrgUnit),
            "WORKPLACE" => Some(Self::Workplace),
            _ => None,
        }
    }
}

/// Leadership role of a head appointment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum HeadRole {
    Primary,
    CoHead,
    Acting,
}

impl HeadRole {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Primary => "PRIMARY",
            Self::CoHead => "CO_HEAD",
            Self::Acting => "ACTING",
        }
    }

    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "PRIMARY" => Some(Self::Primary),
            "CO_HEAD" => Some(Self::CoHead),
            "ACTING" => Some(Self::Acting),
            _ => None,
        }
    }

    /// Role ordering priority for display: primary first, then co-head, then acting.
    #[must_use]
    pub const fn priority(self) -> u8 {
        match self {
            Self::Primary => 0,
            Self::CoHead => 1,
            Self::Acting => 2,
        }
    }
}

/// Validated appointment window and normalized note ready for persistence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedAppointment {
    pub head_role: HeadRole,
    pub valid_from: Date,
    pub valid_to: Option<Date>,
    pub acting_for_appointment_id: Option<Uuid>,
    pub note: Option<String>,
}

/// Validate an appointment request against KST calendar `today`.
///
/// # Errors
/// Returns field-level `Refusal` on invalid ISO dates, missing `valid_to` for acting heads,
/// reversed date windows, non-acting `acting_for_appointment_id`, or oversized notes.
pub fn validate_appointment(
    head_role: HeadRole,
    raw_valid_from: Option<&str>,
    raw_valid_to: Option<&str>,
    acting_for_appointment_id: Option<Uuid>,
    raw_note: Option<&str>,
    today: Date,
) -> Result<ValidatedAppointment, Refusal> {
    let mut is = Issues::default();
    let valid_from = match raw_valid_from.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => is.date("valid_from", Some(raw), true, None),
        None => Some(today),
    };
    let valid_to = match raw_valid_to.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => is.date("valid_to", Some(raw), false, None),
        None => None,
    };
    if head_role == HeadRole::Acting
        && valid_to.is_none()
        && raw_valid_to.is_none_or(|s| s.trim().is_empty())
    {
        is.push("valid_to", "acting_head_requires_end_date");
    }
    if let (Some(from), Some(to)) = (valid_from, valid_to)
        && to < from
    {
        is.push("valid_to", "valid_to_before_valid_from");
    }
    if acting_for_appointment_id.is_some() && head_role != HeadRole::Acting {
        is.push("acting_for_appointment_id", "only_for_acting_head");
    }
    let note = is.text("note", raw_note, NOTE_MAX_LEN, false);
    is.finish_opt(|| {
        Some(ValidatedAppointment {
            head_role,
            valid_from: valid_from?,
            valid_to,
            acting_for_appointment_id,
            note,
        })
    })
}

/// Parse an optional ISO `YYYY-MM-DD` date field for query/end inputs.
///
/// # Errors
/// Returns a field validation `Refusal` when the string is present but not a valid ISO date.
pub fn parse_optional_date(field: &str, raw: Option<&str>) -> Result<Option<Date>, Refusal> {
    let Some(trimmed) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let mut is = Issues::default();
    let parsed = is.date(field, Some(trimmed), false, None);
    is.finish(|| parsed)
}

/// Validate ending an appointment that started on `valid_from` at `end_date`.
///
/// # Errors
/// Returns `valid_to: valid_to_before_valid_from` when `end_date < valid_from`.
pub fn validate_end_date(valid_from: Date, end_date: Date) -> Result<(), Refusal> {
    if end_date < valid_from {
        return Err(Refusal::field("valid_to", "valid_to_before_valid_from"));
    }
    Ok(())
}

/// Whether an appointment is active on calendar date `as_of`.
///
/// `superseded_on` is the `valid_from` date of the superseding appointment (when superseded).
#[must_use]
pub fn is_active_on(
    valid_from: Date,
    valid_to: Option<Date>,
    superseded_on: Option<Date>,
    as_of: Date,
) -> bool {
    valid_from <= as_of
        && valid_to.is_none_or(|to| to >= as_of)
        && superseded_on.is_none_or(|s_from| as_of < s_from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::Month;

    fn d(y: i32, m: u8, day: u8) -> Date {
        Date::from_calendar_date(y, Month::try_from(m).unwrap(), day).unwrap()
    }

    #[test]
    fn acting_head_without_valid_to_is_rejected() {
        let err = validate_appointment(
            HeadRole::Acting,
            Some("2026-05-01"),
            None,
            None,
            None,
            d(2026, 5, 1),
        )
        .unwrap_err();
        assert!(
            err.fields
                .iter()
                .any(|f| f.field == "valid_to" && f.code == "acting_head_requires_end_date")
        );
    }

    #[test]
    fn acting_head_with_valid_to_is_accepted() {
        let ok = validate_appointment(
            HeadRole::Acting,
            Some("2026-05-01"),
            Some("2026-05-31"),
            Some(Uuid::from_u128(1)),
            Some("Parental leave cover"),
            d(2026, 5, 1),
        )
        .unwrap();
        assert_eq!(ok.valid_from, d(2026, 5, 1));
        assert_eq!(ok.valid_to, Some(d(2026, 5, 31)));
        assert_eq!(ok.note.as_deref(), Some("Parental leave cover"));
    }

    #[test]
    fn valid_to_before_valid_from_is_rejected() {
        let err = validate_appointment(
            HeadRole::CoHead,
            Some("2026-06-10"),
            Some("2026-06-09"),
            None,
            None,
            d(2026, 6, 1),
        )
        .unwrap_err();
        assert!(
            err.fields
                .iter()
                .any(|f| f.field == "valid_to" && f.code == "valid_to_before_valid_from")
        );
    }

    #[test]
    fn acting_for_is_rejected_for_non_acting_roles() {
        let err = validate_appointment(
            HeadRole::CoHead,
            Some("2026-06-01"),
            None,
            Some(Uuid::from_u128(2)),
            None,
            d(2026, 6, 1),
        )
        .unwrap_err();
        assert!(
            err.fields
                .iter()
                .any(|f| f.field == "acting_for_appointment_id" && f.code == "only_for_acting_head")
        );
    }

    #[test]
    fn active_on_filters_primary_co_head_acting_and_superseded_windows() {
        // Open-ended primary active on/after start.
        assert!(!is_active_on(d(2026, 1, 10), None, None, d(2026, 1, 9)));
        assert!(is_active_on(d(2026, 1, 10), None, None, d(2026, 1, 10)));
        // Bounded acting window.
        assert!(!is_active_on(
            d(2026, 3, 1),
            Some(d(2026, 3, 15)),
            None,
            d(2026, 2, 28)
        ));
        assert!(is_active_on(
            d(2026, 3, 1),
            Some(d(2026, 3, 15)),
            None,
            d(2026, 3, 15)
        ));
        assert!(!is_active_on(
            d(2026, 3, 1),
            Some(d(2026, 3, 15)),
            None,
            d(2026, 3, 16)
        ));
        // Prior primary superseded on 2026-06-01 remains active historically on 2026-05-31.
        assert!(is_active_on(
            d(2026, 1, 1),
            Some(d(2026, 5, 31)),
            Some(d(2026, 6, 1)),
            d(2026, 5, 31)
        ));
        assert!(!is_active_on(
            d(2026, 1, 1),
            Some(d(2026, 5, 31)),
            Some(d(2026, 6, 1)),
            d(2026, 6, 1)
        ));
        // Same-day replacement is inactive on the replacement day.
        assert!(!is_active_on(
            d(2026, 6, 1),
            Some(d(2026, 6, 1)),
            Some(d(2026, 6, 1)),
            d(2026, 6, 1)
        ));
    }

    #[test]
    fn validate_end_date_rejects_date_before_start() {
        assert!(validate_end_date(d(2026, 4, 1), d(2026, 4, 1)).is_ok());
        let err = validate_end_date(d(2026, 4, 2), d(2026, 4, 1)).unwrap_err();
        assert_eq!(err.fields[0].code, "valid_to_before_valid_from");
    }
}
