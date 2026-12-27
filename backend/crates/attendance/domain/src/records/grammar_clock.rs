// SPDX-License-Identifier: LicenseRef-Proprietary
//! Clock times, AM/PM, a break typed after the times, and ranges into spans.

use super::super::words::words;
use super::{ParseRefusal, digits};
use crate::schedule::Window;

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
pub(super) fn clock(raw: &str, late: bool) -> Option<u16> {
    clock_as(raw, late, None)
}

/// `clock`, reading an hour written without AM/PM in the half-day `carry` names.
pub(super) fn clock_as(raw: &str, late: bool, carry: Option<bool>) -> Option<u16> {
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

/// The break written after the break word: a length, or its own clock times.
pub(super) enum Break<'a> {
    Length(u16),
    Clock(&'a str),
}

/// 9-18 then the Korean break word and 1 ("hyu1"): the break word at the end — under
/// 10 counts hours, else minutes, or h:mm, or the break by the clock (15:00-15:30) — split
/// off, the next-day `+` kept on the body.
pub(super) fn break_suffix(body: &str) -> Result<(String, Option<Break<'_>>), ParseRefusal> {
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
        _ if tail.contains('-') => None,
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
    let taken = match minutes {
        Some(m) => Break::Length(m),
        None if tail.contains('-') => Break::Clock(tail),
        None => return Err(ParseRefusal::Unreadable),
    };
    Ok((format!("{}{plus}", head.trim_end_matches(' ')), Some(taken)))
}

/// The pieces of a value with several ranges. 9-12 13-18: a space separates them only when
/// every piece is a whole range.
fn pieces(body: &str) -> Vec<&str> {
    let whole = |p: &str| p.split('-').count() == 2 && p.split('-').all(|s| !s.is_empty());
    if !body.contains(',') && body.contains(' ') && body.split(' ').all(whole) {
        body.split(' ').collect()
    } else {
        body.split(',').collect()
    }
}

/// A piece without the `+` that ends it on the next day.
fn next_day_mark(piece: &str) -> (&str, bool) {
    let piece = piece.trim_matches(' ');
    piece
        .strip_suffix('+')
        .map_or((piece, false), |p| (p, true))
}

/// A `+` that ends no piece: overtime typed on clock times.
pub(super) fn plus_within(body: &str) -> bool {
    pieces(body)
        .iter()
        .any(|p| next_day_mark(p).0.contains('+'))
}

/// The ranges of a value. `next_day`: they run into the next day, so a piece that starts or
/// ends earlier than what comes before it is there. `overnight`: the plan does, so a range
/// alone may.
pub(super) fn spans(
    body: &str,
    next_day: bool,
    overnight: bool,
) -> Result<Vec<Window>, ParseRefusal> {
    let parts = pieces(body);
    let wrap = next_day || (overnight && parts.len() == 1);
    let mut spans = Vec::new();
    let mut shift = 0u16;
    for part in parts {
        let (part, plus) = next_day_mark(part);
        let (a, b) = part.split_once('-').ok_or(ParseRefusal::Unreadable)?;
        let start = clock(a, false).ok_or(ParseRefusal::Unreadable)?;
        let end = clock(b, !plus).ok_or(ParseRefusal::Unreadable)?;
        // An hour without AM/PM takes the one written on the other end when that keeps the
        // range in order: PM7-9 and 7-9pm read 19:00-21:00, 9-5pm stays 09:00-17:00. A range
        // marked for the next day (+) is read as written.
        let half = |s: &str| meridiem(s.trim_matches(' ')).0;
        let (start, end) = match (half(a), half(b)) {
            (None, Some(pm)) if !plus => (
                clock_as(a, false, Some(pm))
                    .filter(|s| *s < end)
                    .unwrap_or(start),
                end,
            ),
            (Some(pm), None) if !plus => (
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
        if plus && end < 1440 {
            // 7:52-8:12+ is a day and twenty minutes, not twenty minutes.
            end += 1440;
        } else if end <= start {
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

/// The times around breaks written by the clock: 9-18 with 15:00-15:30 is 9-15 and 15:30-18.
pub(super) fn around(spans: Vec<Window>, breaks: &[Window]) -> Result<Vec<Window>, ParseRefusal> {
    let first = spans.first().map_or(0, |w| w.start);
    breaks.iter().try_fold(spans, |mut spans, b| {
        // Before the start of the day's work, it is the next day's.
        let shift = if b.start < first { 1440 } else { 0 };
        let (start, end) = (b.start + shift, b.end + shift);
        let within = |w: &&mut Window| w.start < start && end < w.end;
        let worked = spans.iter_mut().find(within);
        let worked = worked.ok_or(ParseRefusal::BreakOutsideTimes)?;
        let after = Window {
            start: end,
            end: std::mem::replace(&mut worked.end, start),
        };
        spans.push(after);
        spans.sort_by_key(|w| w.start);
        Ok(spans)
    })
}
