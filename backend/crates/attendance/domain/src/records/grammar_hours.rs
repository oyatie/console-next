// SPDX-License-Identifier: LicenseRef-Proprietary
//! Hours with no clock times: amounts, overtime, the holiday and night words.

use super::super::words::words;
use super::{Hours, ParseRefusal, digits};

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
pub(super) fn amount(raw: &str) -> Option<u32> {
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
pub(super) fn hours(v: &str) -> Option<Result<Hours, ParseRefusal>> {
    if v.contains(['-', ',', '/']) {
        return None;
    }
    // A zero-padded hour with minutes (09:30, 09.30, 09.60) is a clock time, never hours.
    let b = v.as_bytes();
    if b.len() == 5
        && b[0] == b'0'
        && matches!(b[2], b':' | b'.')
        && [b[1], b[3], b[4]].iter().all(u8::is_ascii_digit)
    {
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
        } else if overtime.is_some() && amount(work) == Some(0) {
            // `0+4` is overtime with no other hours; `+4` is the schedule and 4 more.
            Some(0)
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
