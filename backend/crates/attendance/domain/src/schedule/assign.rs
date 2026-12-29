//! Whether a layer may be assigned or cancelled. The caller loads the facts
//! (today in KST, the pattern's state, closed months) and passes them in.

use serde::{Deserialize, Serialize};
use time::{Date, Duration};

use super::ScheduleRefusal;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LayerReason {
    Standard,
    /// Reduced hours or changed start/end times on a document (childcare-period
    /// reduction, pregnancy-period reduction, …).
    Reduction,
    /// Substitute work: one day, one person.
    Substitute,
    Temporary,
}

impl LayerReason {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Standard => "STANDARD",
            Self::Reduction => "REDUCTION",
            Self::Substitute => "SUBSTITUTE",
            Self::Temporary => "TEMPORARY",
        }
    }

    /// The person's own week goes on under it.
    #[must_use]
    pub const fn is_temporary(self) -> bool {
        matches!(self, Self::Substitute | Self::Temporary)
    }

    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        [
            Self::Standard,
            Self::Reduction,
            Self::Substitute,
            Self::Temporary,
        ]
        .into_iter()
        .find(|r| r.as_str() == raw)
    }
}

/// `(year, month)` of a date.
#[must_use]
pub fn month_of(date: Date) -> (i32, u8) {
    (date.year(), u8::from(date.month()))
}

#[derive(Debug, Clone)]
pub struct AssignRules<'a> {
    pub effective_from: Date,
    pub effective_to: Option<Date>,
    pub reason: LayerReason,
    pub evidence_ref: Option<&'a str>,
    pub person_scope: bool,
    pub pattern_active: bool,
    /// `Some(choices)` when the pattern uses staggered start times.
    pub start_choices: Option<&'a [u16]>,
    pub start_choice: Option<u16>,
    /// Closed attendance months that reach the target's people.
    pub closed_months: &'a [(i32, u8)],
}

/// # Errors
/// The first rule the assignment breaks.
pub fn check_assign(r: &AssignRules<'_>) -> Result<(), ScheduleRefusal> {
    if r.effective_to.is_some_and(|end| end <= r.effective_from) {
        return Err(ScheduleRefusal::EffectiveRangeInvalid);
    }
    if !r.pattern_active {
        return Err(ScheduleRefusal::PatternRetired);
    }
    match r.reason {
        LayerReason::Reduction if r.evidence_ref.is_none_or(|e| e.trim().is_empty()) => {
            return Err(ScheduleRefusal::EvidenceRequired);
        }
        LayerReason::Substitute
            if !r.person_scope || r.effective_to != Some(r.effective_from + Duration::days(1)) =>
        {
            return Err(ScheduleRefusal::SubstituteNeedsEnd);
        }
        _ => {}
    }
    match (r.start_choice, r.start_choices) {
        (Some(c), Some(choices)) if r.person_scope && choices.contains(&c) => {}
        (Some(_), _) => return Err(ScheduleRefusal::StartChoiceInvalid),
        (None, _) => {}
    }
    if reaches_closed(r.effective_from, r.effective_to, r.closed_months) {
        return Err(ScheduleRefusal::MonthClosed);
    }
    Ok(())
}

/// Does a schedule from `from` to the day before `to` plan a day in one of the closed months?
#[must_use]
pub fn reaches_closed(from: Date, to: Option<Date>, closed: &[(i32, u8)]) -> bool {
    let first = month_of(from);
    let last = to.map(|end| month_of(end - Duration::days(1)));
    closed
        .iter()
        .any(|m| *m >= first && last.is_none_or(|l| *m <= l))
}

/// A layer may be cancelled only before its first day (KST).
///
/// # Errors
/// `LayerInEffect` from its first day on.
pub fn check_cancel(today: Date, effective_from: Date) -> Result<(), ScheduleRefusal> {
    if effective_from > today {
        Ok(())
    } else {
        Err(ScheduleRefusal::LayerInEffect)
    }
}

#[cfg(test)]
#[path = "assign_tests.rs"]
mod tests;
