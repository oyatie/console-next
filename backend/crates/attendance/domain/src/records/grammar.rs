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
use unicode_normalization::UnicodeNormalization;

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

/// The Korean AM/PM words ("ojeon", "ohu") · `AM` · `PM` before a clock, or `am` · `pm`
/// after it (9pm): whether it is the afternoon.
fn meridiem(raw: &str) -> (Option<bool>, &str) {
    let w = words();
    for (pm, list) in [(false, &w.am), (true, &w.pm)] {
        if let Some(rest) = list.iter().find_map(|word| raw.strip_prefix(word.as_str())) {
            return (Some(pm), rest.trim_start_matches(' '));
        }
    }
    let ascii = |w: &str| {
        if w.eq_ignore_ascii_case("am") {
            Some(false)
        } else if w.eq_ignore_ascii_case("pm") {
            Some(true)
        } else {
            None
        }
    };
    if let Some(pm) = raw.get(..2).and_then(ascii) {
        return (Some(pm), raw[2..].trim_start_matches(' '));
    }
    let cut = raw.len().saturating_sub(2);
    match raw.get(cut..).and_then(ascii) {
        Some(pm) => (Some(pm), raw[..cut].trim_end_matches(' ')),
        None => (None, raw),
    }
}

/// `9`, `09`, `9:30`, `09.30`, `0930`, 9 with the Korean hour suffix ("si"), with an
/// optional Korean AM/PM word ("ojeon"/"ohu") → minutes; 24:00 only as 1440. A `late`
/// end (no Korean AM/PM word) may run to 47:59,
/// the next day in shift-sheet notation.
fn clock(raw: &str, late: bool) -> Option<u16> {
    clock_as(raw, late, None)
}

/// `clock`, reading an hour written without AM/PM in the half-day `carry` names.
fn clock_as(raw: &str, late: bool, carry: Option<bool>) -> Option<u16> {
    let (half, raw) = meridiem(raw.trim_matches(' '));
    let half = half.or(carry);
    let (raw, whole) = words()
        .hour_mark
        .iter()
        .find_map(|mark| raw.strip_suffix(mark.as_str()))
        .map_or((raw, false), |r| (r.trim_end_matches(' '), true));
    let (h, m) = match raw.split_once([':', '.']) {
        Some((h, m)) if !whole && digits(h, 1..=2) && digits(m, 2..=2) => (h, m),
        None if !whole && digits(raw, 4..=4) => raw.split_at(2),
        None if digits(raw, 1..=2) => (raw, "0"),
        _ => return None,
    };
    let (mut h, m): (u16, u16) = (h.parse().ok()?, m.parse().ok()?);
    if let Some(pm) = half {
        if !(1..=12).contains(&h) {
            return None;
        }
        h = h % 12 + if pm { 12 } else { 0 };
    }
    let t = h * 60 + m;
    (m < 60 && (t <= 1440 || (late && half.is_none() && t < 2880))).then_some(t)
}

/// 9-18 then the Korean break word and 1 ("hyu1"): the break word at the end — under
/// 10 counts hours, else
/// minutes, or h:mm — split off, the next-day `+` kept on the body.
fn break_suffix(body: &str) -> Result<(String, Option<u16>), ParseRefusal> {
    let Some((head, tail)) = words()
        .break_mark
        .iter()
        .find_map(|mark| body.rsplit_once(mark.as_str()))
    else {
        return Ok((body.to_owned(), None));
    };
    let tail = tail.trim_matches(' ');
    let (tail, plus) = tail
        .strip_suffix('+')
        .map_or((tail, ""), |t| (t.trim_end_matches(' '), "+"));
    let minutes = match tail.split_once(':') {
        Some((h, m)) if digits(h, 1..=2) && digits(m, 2..=2) => h
            .parse::<u16>()
            .ok()
            .zip(m.parse::<u16>().ok())
            .filter(|(_, m)| *m < 60)
            .map(|(h, m)| h * 60 + m),
        None if digits(tail, 1..=2) => tail
            .parse::<u16>()
            .ok()
            .map(|n| if n < 10 { n * 60 } else { n }),
        _ => None,
    };
    let minutes = minutes.ok_or(ParseRefusal::Unreadable)?;
    Ok((
        format!("{}{plus}", head.trim_end_matches(' ')),
        Some(minutes),
    ))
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

/// The hour units, the Korean words (longest first) before `h`.
fn hour_units() -> impl Iterator<Item = &'static str> {
    words().hours.iter().map(String::as_str).chain(["h", "H"])
}

fn minute_units() -> impl Iterator<Item = &'static str> {
    words().minutes.iter().map(String::as_str).chain(["m", "M"])
}

/// The overtime word at the start or end of `s`, stripped.
fn without_overtime_word(s: &str) -> &str {
    words()
        .overtime
        .iter()
        .find_map(|w| {
            s.strip_suffix(w.as_str())
                .or_else(|| s.strip_prefix(w.as_str()))
        })
        .unwrap_or(s)
}

/// `8` · `8.5` · `8:30` · `8h` · `8.5h` · `8h30m` · `90m`, or with the Korean hours and
/// minutes words ("sigan", "bun") → minutes. A unit-less fraction below one hour (`0.5`)
/// is an Excel time, not hours. A fraction must make whole minutes, counted in integers.
fn amount(raw: &str) -> Option<u32> {
    let s = raw.trim_matches(' ');
    let whole = |h: &str, m: u32| {
        let h = h.trim_end_matches(' ');
        (digits(h, 1..=2) && m < 60)
            .then(|| h.parse::<u32>().ok().map(|h| h * 60 + m))
            .flatten()
    };
    let decimal = |n: &str| -> Option<u32> {
        let (h, f) = n.split_once('.')?;
        let scale = match f.len() {
            1 => 10,
            2 => 100,
            _ => return None,
        };
        let share = f.parse::<u32>().ok().filter(|_| digits(f, 1..=2))? * 60;
        (share % scale == 0)
            .then(|| whole(h, 0).map(|m| m + share / scale))
            .flatten()
    };
    if let Some(n) = minute_units().find_map(|u| s.strip_suffix(u)) {
        let n = n.trim_end_matches(' ');
        return match hour_units().find_map(|u| n.split_once(u)) {
            None if digits(n, 1..=3) => n.parse().ok(),
            Some((h, m)) => {
                let m = m.trim_start_matches(' ');
                whole(h, m.parse().ok().filter(|_| digits(m, 1..=2))?)
            }
            None => None,
        };
    }
    if let Some(h) = hour_units().find_map(|u| s.strip_suffix(u)) {
        let h = h.trim_end_matches(' ');
        return if h.contains('.') {
            decimal(h)
        } else {
            whole(h, 0)
        };
    }
    match s.split_once([':', '.']) {
        Some((h, m)) if s.contains(':') => whole(h, m.parse().ok().filter(|_| digits(m, 2..=2))?),
        // A unit-less fraction of an hour below one (`0.375`) is an Excel time.
        Some((h, _)) if h.is_empty() || h == "0" => None,
        Some(_) => decimal(s),
        None => whole(s, 0),
    }
}

/// Hours with no clock times (`8h`, `8+2`, `8h` then the Korean overtime word and `2h`,
/// the Korean holiday and night words), or `None` when the value is not hours at all.
fn hours(v: &str) -> Option<Result<Hours, ParseRefusal>> {
    if v.contains(['-', ',', '/']) {
        return None;
    }
    // A zero-padded hour with minutes (09:30, 09.30) is a clock time, never hours.
    if v.len() == 5 && v.starts_with('0') && v.contains([':', '.']) && clock(v, false).is_some() {
        return Some(Err(ParseRefusal::ClockWithoutEnd));
    }
    let words = words();
    let holiday = words
        .holiday
        .iter()
        .find_map(|w| v.find(w.as_str()).map(|i| (i, w.len())));
    let v = holiday.map_or_else(
        || v.to_owned(),
        |(i, n)| format!("{} {}", &v[..i], &v[i + n..]),
    );
    let (body, night) = words
        .night
        .iter()
        .find_map(|word| v.rsplit_once(word.as_str()))
        .map_or((v.as_str(), None), |(h, n)| (h, Some(n)));
    let blank = |s: &str| s.trim_matches(' ').is_empty();
    let (work, overtime) = if let Some((w, o)) = body.split_once('+') {
        (w, Some(without_overtime_word(o.trim_matches(' '))))
    } else if let Some((w, o)) = words
        .overtime
        .iter()
        .find_map(|word| body.split_once(word.as_str()))
    {
        if blank(o) {
            ("", Some(w))
        } else {
            (w, Some(o))
        }
    } else {
        (body, None)
    };
    if holiday.is_none()
        && night.is_none()
        && overtime.is_none()
        && (blank(work) || amount(work).is_none())
    {
        return None;
    }
    let positive = |s: &str| amount(s).filter(|m| *m > 0).ok_or(ParseRefusal::Unreadable);
    let read = || {
        let work = if blank(work) {
            None
        } else {
            Some(positive(work)?)
        };
        let overtime = overtime.map(positive).transpose()?.unwrap_or(0);
        let night = night.map(positive).transpose()?.unwrap_or(0);
        if work.is_none() && overtime == 0 {
            return Err(if night > 0 {
                ParseRefusal::NightExceedsHours
            } else {
                ParseRefusal::Unreadable
            });
        }
        let total = work.unwrap_or(0) + overtime;
        if total > 1440 {
            return Err(ParseRefusal::HoursOverDay);
        }
        if work.is_some() && night > total {
            return Err(ParseRefusal::NightExceedsHours);
        }
        let narrow = |m: u32| u16::try_from(m).map_err(|_| ParseRefusal::HoursOverDay);
        Ok(Hours {
            work: work.map(narrow).transpose()?,
            overtime: narrow(overtime)?,
            holiday: holiday.is_some(),
            night: narrow(night)?,
        })
    };
    Some(read())
}

fn spans(body: &str, next_day: bool, overnight: bool) -> Result<Vec<Window>, ParseRefusal> {
    // 9-12 13-18: a space separates spans only when every piece is a whole range.
    let whole = |p: &str| p.split('-').count() == 2 && p.split('-').all(|s| !s.is_empty());
    let parts: Vec<&str> =
        if !body.contains(',') && body.contains(' ') && body.split(' ').all(whole) {
            body.split(' ').collect()
        } else {
            body.split(',').collect()
        };
    let wrap = next_day || (overnight && parts.len() == 1);
    let mut spans = Vec::new();
    let mut shift = 0u16;
    for part in parts {
        let (a, b) = part.split_once('-').ok_or(ParseRefusal::Unreadable)?;
        let start = clock(a, false).ok_or(ParseRefusal::Unreadable)?;
        let end = clock(b, !next_day).ok_or(ParseRefusal::Unreadable)?;
        // An hour without AM/PM takes the one written on the other end when that keeps the
        // range in order: PM7-9 and 7-9pm read 19:00-21:00, 9-5pm stays 09:00-17:00. A range
        // marked for the next day (+) is read as written.
        let half = |s: &str| meridiem(s.trim_matches(' ')).0;
        let (start, end) = match (half(a), half(b)) {
            (None, Some(pm)) if !next_day => (
                clock_as(a, false, Some(pm))
                    .filter(|s| *s < end)
                    .unwrap_or(start),
                end,
            ),
            (Some(pm), None) if !next_day => (
                start,
                clock_as(b, false, Some(pm))
                    .filter(|e| *e > start)
                    .unwrap_or(end),
            ),
            _ => (start, end),
        };
        let (mut start, mut end) = (start + shift, end + shift);
        let prev = spans.last().map(|w: &Window| w.end);
        if prev.is_some_and(|p| start < p) && next_day && shift == 0 {
            shift = 1440;
            start += 1440;
            end += 1440;
        }
        if end <= start {
            if !wrap || end >= 1440 {
                return Err(ParseRefusal::OvernightWithoutMarker);
            }
            end += 1440;
        }
        if start >= end || start >= 2880 || end > 2880 || (spans.is_empty() && start >= 1440) {
            return Err(ParseRefusal::Unreadable);
        }
        if prev.is_some_and(|p| start < p) {
            return Err(ParseRefusal::SpansOverlap);
        }
        spans.push(Window { start, end });
    }
    Ok(spans)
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
