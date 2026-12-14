//! The entry grammar (spec A3, input patterns §2.1): one table for typing,
//! paste and import. The console parses it for drafts; the server re-parses
//! every value it saves. Both run every case in
//! `scripts/fixtures/attendance-grammar-cases.json`.
//!   9-18 · 0900-1800 · 09:00~18:00 · 9:30-18:15 · 6:50-16 (H:MM-H) · 09.30-18
//!   9-18 with the Korean hour suffix ("si") · 9-6 with the Korean AM/PM words ("ojeon",
//!     "ohu") · AM9-PM6 · full-width digits and any dash (9–18)
//!   22-6+ or 22-30 (ends the next day; 22-7 alone when the plan crosses midnight)
//!   9-18/90 or 9-18 then the Korean break word ("hyu") with 1 · 60 · 1:30 (time away
//!     in the middle)
//!   7-9pm · PM7-9 (an hour without AM/PM takes the other end's when the range stays in order)
//!   9-12,13:30-18 or 9-12 13:30-18 (stepping out between spans) · 7:52- (clock-in only) · -18
//!   (clock-out only)
//!   = or the Korean word for contractual hours ("sojeong") (the work schedule's shift) · x
//!     or the Korean words for absence ("gyeolgeun", "gyeol") · o or the Korean words for
//!     field work ("oegeun", "oe") · the Korean word for business trip ("chuljang")
//!   the Korean day-off words ("hyu", "hyumu") or OFF (day off) · D E N, the Korean shift
//!     syllables ("ju", "ya", "bi", "dang") or S1 (shift codes) · the Korean words for
//!     annual leave, half-day and sick leave ("yeoncha", "ban", "byeongga") … (leave):
//!   read here, resolved against the day's plan by `resolve_value`.
//!   Hours with no clock times: 8 · 8.5 · 8:30 (no dash) · 8h · 8h30m · 8 with the Korean
//!     hours and minutes words ("sigan", "bun"); overtime 8+2 · 8h+2h · 8h then the Korean
//!     overtime word ("yeonjang") and 2h · +2 alone (the schedule plus 2h); the Korean
//!     holiday words ("hyuil", "hyuil geunmu"); the Korean night word ("yagan") and 2h, a
//!     share of the hours already typed.
//! Refused: 9-18+2 (overtime on clock times: record the times), the Korean late-arrival
//! and early-leave words ("jigak", "jotoe") (derived), 9 with the Korean hour suffix or
//! 0900 alone (a clock time with no end), more than 24 hours, a night share above the
//! hours, 0.375 (an Excel fraction), the Korean syllable "chul" (clock-in or business
//! trip?), unconfirmed policy-long spans, 22-6 without + off a night plan.

use super::words::{is, words};
use crate::schedule::Window;
use clock::{break_suffix, clock, spans};
use hours::hours;
use unicode_normalization::UnicodeNormalization;

#[path = "grammar_clock.rs"]
mod clock;
#[path = "grammar_hours.rs"]
mod hours;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    Times(Vec<Window>),
    ClockInOnly(u16),
    /// `-18`: clock-out only, clock-in missing.
    ClockOutOnly(u16),
    AsScheduled,
    Absent,
    OutsideWork,
    BusinessTrip,
    /// The Korean day-off words ("hyu", "hyumu") · `OFF`: a day off, which only the work
    /// schedule makes.
    DayOff,
    /// `D` · the Korean night-shift syllable ("ya") · `S1`: a shift code, read against the
    /// day's planned slot.
    Shift(String),
    /// The Korean words for annual leave, half-day and sick leave ("yeoncha", "ban",
    /// "byeongga") …: a leave word as typed; the tenant's leave types resolve it.
    Leave(String),
    /// `8h` · `8+2` · `+2` · `8h` with the Korean holiday word: hours worked, no clock times.
    Hours(Hours),
}

/// Hours typed without clock times, in minutes. Night is a share of the hours, not more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hours {
    /// `None`: as scheduled (`+2` alone), which only the day's plan can fill in.
    pub work: Option<u16>,
    pub overtime: u16,
    pub holiday: bool,
    pub night: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParseRefusal {
    /// `9-18+2`: overtime on clock times; record the clock times instead.
    OvertimeTyped,
    /// Not a time or a code; the console boxes the wrong character.
    Unreadable,
    /// Ends before it starts without the next-day `+`.
    OvernightWithoutMarker,
    /// Longer than the effective confirmation threshold without acknowledgement.
    SpanTooLong,
    /// Spans overlap or run backwards.
    SpansOverlap,
    /// The Korean words for late arrival and early leave ("jigak", "jotoe"): derived from
    /// the times and the schedule, never typed.
    StatusIsDerived,
    /// Hours where clock times are required: what a value typed as hours answers while
    /// hours entry is not released.
    HoursWithoutTimes,
    /// `0900` · 9 with the Korean hour suffix ("si") alone: a clock time with no end.
    ClockWithoutEnd,
    /// More than 24 hours in one day.
    HoursOverDay,
    /// A night share larger than the hours it belongs to, or with no hours.
    NightExceedsHours,
    /// `0.375`: an Excel time fraction from a General-format cell.
    ExcelFraction,
    /// The Korean syllable "chul": clock-in or business trip.
    CodeAmbiguous,
    /// The Korean words for remote work and training ("jaetaek", "gyoyuk"): the store
    /// cannot preserve the activity attribute yet.
    ActivityNotStored,
}

impl ParseRefusal {
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::OvertimeTyped => "overtime_typed",
            Self::Unreadable => "entry_unreadable",
            Self::OvernightWithoutMarker => "overnight_without_marker",
            Self::SpanTooLong => "span_too_long",
            Self::SpansOverlap => "spans_overlap",
            Self::StatusIsDerived => "status_is_derived",
            Self::HoursWithoutTimes => "hours_without_times",
            Self::ClockWithoutEnd => "clock_without_end",
            Self::HoursOverDay => "hours_over_day",
            Self::NightExceedsHours => "night_exceeds_hours",
            Self::ExcelFraction => "excel_fraction",
            Self::CodeAmbiguous => "code_ambiguous",
            Self::ActivityNotStored => "activity_not_stored",
        }
    }
}

fn digits(s: &str, len: std::ops::RangeInclusive<usize>) -> bool {
    len.contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit())
}

/// NFKC, every dash as `-`, ECMAScript whitespace collapsed to ASCII spaces.
pub(super) fn normalise(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for c in raw.nfkc() {
        let c = match c {
            '~'
            | '\u{2010}'..='\u{2015}'
            | '\u{2053}'
            | '\u{2212}'
            | '\u{223C}'
            | '\u{301C}'
            | '\u{3030}'
            | '\u{FE58}'
            | '\u{FE63}' => '-',
            _ => c,
        };
        out.push(c);
    }
    // ECMAScript includes BOM but excludes NEL, unlike Rust's whitespace.
    out.split(|c: char| c == '\u{feff}' || (c.is_whitespace() && c != '\u{0085}'))
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// A whole-cell code word, or `None` for a time.
fn code(v: &str) -> Option<Result<Entry, ParseRefusal>> {
    let w = words();
    let slot = v.strip_prefix(['S', 's']).is_some_and(|n| digits(n, 1..=2));
    Some(Ok(match v {
        "=" => Entry::AsScheduled,
        "x" | "X" => Entry::Absent,
        "o" | "O" => Entry::OutsideWork,
        "OFF" | "Off" | "off" => Entry::DayOff,
        "D" | "E" | "N" | "d" | "e" | "n" => Entry::Shift(v.to_ascii_uppercase()),
        _ if slot => Entry::Shift(v.to_ascii_uppercase()),
        "v" | "V" => Entry::Leave(v.to_owned()),
        _ if is(&w.as_scheduled, v) => Entry::AsScheduled,
        _ if is(&w.activity, v) => return Some(Err(ParseRefusal::ActivityNotStored)),
        _ if is(&w.absent, v) => Entry::Absent,
        _ if is(&w.outside_work, v) => Entry::OutsideWork,
        _ if is(&w.business_trip, v) => Entry::BusinessTrip,
        _ if is(&w.day_off, v) => Entry::DayOff,
        _ if is(&w.shift, v) => Entry::Shift(v.to_owned()),
        _ if is(&w.leave, v) => Entry::Leave(v.to_owned()),
        _ if is(&w.code_ambiguous, v) => return Some(Err(ParseRefusal::CodeAmbiguous)),
        _ if is(&w.status, v) => return Some(Err(ParseRefusal::StatusIsDerived)),
        _ => return None,
    }))
}

/// A value with no range that is not hours: a fraction of a day or a lone clock time.
fn alone(v: &str) -> Option<ParseRefusal> {
    let any = |s: &str| digits(s, 1..=usize::MAX);
    match v.split_once('.') {
        Some((h, f)) if (h.is_empty() || h == "0") && any(f) => Some(ParseRefusal::ExcelFraction),
        Some((h, f)) if digits(h, 1..=2) && any(f) => Some(ParseRefusal::Unreadable),
        _ if clock(v, false).is_some() => Some(ParseRefusal::ClockWithoutEnd),
        _ => None,
    }
}

/// Parse a value without a day plan.
///
/// # Errors
/// Why the value cannot be read, with a stable code.
pub fn parse(raw: &str, long_span_minutes: u32, confirmed: bool) -> Result<Entry, ParseRefusal> {
    parse_with_overnight(raw, long_span_minutes, confirmed, false)
}

/// `overnight`: the day's planned shift crosses midnight, so a single span
/// may end the next day without the `+`.
pub(super) fn parse_with_overnight(
    raw: &str,
    long_span_minutes: u32,
    confirmed: bool,
    overnight: bool,
) -> Result<Entry, ParseRefusal> {
    if raw.chars().take(41).count() > 40 {
        return Err(ParseRefusal::Unreadable);
    }
    let v = normalise(raw);
    if let Some(read) = code(&v) {
        return read;
    }
    if words()
        .activity_prefix
        .iter()
        .any(|w| v.starts_with(w.as_str()))
    {
        return Err(ParseRefusal::ActivityNotStored);
    }
    if let Some(read) = hours(&v) {
        return read.map(Entry::Hours);
    }
    let (body, break_minutes) = break_suffix(&v)?;
    let (body, next_day) = body
        .strip_suffix('+')
        .map_or((body.as_str(), false), |b| (b.trim_end_matches(' '), true));
    if body.contains('+') {
        return Err(ParseRefusal::OvertimeTyped);
    }
    if let Some(refusal) = alone(body) {
        return Err(refusal);
    }
    if let Some(end) = body.strip_prefix('-') {
        return clock(end, false)
            .filter(|m| *m > 0 && !next_day && break_minutes.is_none())
            .map(Entry::ClockOutOnly)
            .ok_or(ParseRefusal::Unreadable);
    }
    if let Some(start) = body.strip_suffix('-') {
        return clock(start, false)
            .filter(|m| *m < 1440 && break_minutes.is_none())
            .map(Entry::ClockInOnly)
            .ok_or(ParseRefusal::Unreadable);
    }
    let (body, away) = match body.split_once('/') {
        Some(_) if break_minutes.is_some() => return Err(ParseRefusal::Unreadable),
        Some((b, m)) => (
            b,
            Some(
                m.trim_matches(' ')
                    .parse::<u16>()
                    .map_err(|_| ParseRefusal::Unreadable)?,
            ),
        ),
        None => (body, break_minutes),
    };
    let spans = spans(body, next_day, overnight)?;
    let (first, last) = (spans[0].start, spans[spans.len() - 1].end);
    if u32::from(last - first) > long_span_minutes && !confirmed {
        return Err(ParseRefusal::SpanTooLong);
    }
    match (away, spans.as_slice()) {
        (Some(m), [one]) if m > 0 && m < (one.end - one.start).saturating_sub(1) => {
            let mid = one.start + (one.end - one.start - m) / 2;
            Ok(Entry::Times(vec![
                Window {
                    start: one.start,
                    end: mid,
                },
                Window {
                    start: mid + m,
                    end: one.end,
                },
            ]))
        }
        (Some(_), _) => Err(ParseRefusal::Unreadable),
        (None, _) => Ok(Entry::Times(spans)),
    }
}

/// What a value answered before hours entry was released: hours, a lone clock time and a
/// typed overtime are refused because clock times are required.
///
/// # Errors
/// The refusal the value had before hours entry, or the reading's own.
pub fn without_hours(raw: &str, read: Result<Entry, ParseRefusal>) -> Result<Entry, ParseRefusal> {
    match read {
        Ok(Entry::Hours(h)) if h.overtime > 0 => Err(ParseRefusal::OvertimeTyped),
        Ok(Entry::Hours(_))
        | Err(
            ParseRefusal::ClockWithoutEnd
            | ParseRefusal::HoursOverDay
            | ParseRefusal::NightExceedsHours,
        ) => Err(ParseRefusal::HoursWithoutTimes),
        Err(ParseRefusal::Unreadable)
            if words()
                .overtime
                .iter()
                .any(|w| normalise(raw).starts_with(w.as_str())) =>
        {
            Err(ParseRefusal::OvertimeTyped)
        }
        other => other,
    }
}

#[cfg(test)]
#[path = "grammar_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "grammar_property_tests.rs"]
mod properties;
