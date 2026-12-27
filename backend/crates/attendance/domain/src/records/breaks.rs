// SPDX-License-Identifier: LicenseRef-Proprietary
//! The break of a day as it was taken. Times that say nothing of a break lose the planned
//! one. A length typed after the times is the whole break of that day, and a gap between two
//! spans that touches a planned break is that break as taken: the planned one no longer comes
//! off. A gap elsewhere is time away, and the planned break still comes off.

use super::recognise::{Minutes, scheduled};
use crate::schedule::{DayKind, Shift, Window};

/// A recorded day in minutes: what was recorded, what the contract asks for, and the breaks
/// that come off the record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct AsTaken {
    pub recorded: Minutes,
    pub scheduled: Minutes,
    pub breaks: Minutes,
}

/// `gap`: the minutes the entry itself leaves out (a length typed after one span, or the gaps
/// between several), or nothing when its times say nothing of a break.
pub(super) fn as_taken(
    spans: &[Window],
    gap: Option<u16>,
    shift: Option<&Shift>,
    day: DayKind,
) -> AsTaken {
    let planned = shift.map_or(&[][..], |s| &s.breaks);
    let day = AsTaken {
        recorded: Minutes::of(spans),
        scheduled: shift
            .filter(|_| day == DayKind::Work)
            .map(scheduled)
            .unwrap_or_default(),
        breaks: Minutes::of(planned),
    };
    match (gap, spans) {
        (None, _) | (_, []) => day,
        (Some(minutes), [one]) => AsTaken {
            recorded: day.recorded.minus(typed_break(*one, minutes, planned)),
            breaks: Minutes::default(),
            ..day
        },
        (Some(_), _) => gaps_as_breaks(day, spans, planned),
    }
}

/// Where a typed length of break lies: in the planned breaks, the longest first, and what is
/// left of it right after the longest one. With none planned within the span, in its middle.
fn typed_break(span: Window, minutes: u16, planned: &[Window]) -> Minutes {
    let mut within: Vec<Window> = planned
        .iter()
        .map(|b| Window {
            start: b.start.max(span.start),
            end: b.end.min(span.end),
        })
        .filter(|b| b.start < b.end)
        .collect();
    within.sort_by_key(|b| std::cmp::Reverse(b.end - b.start));
    let middle = span.start + (span.end - span.start).saturating_sub(minutes) / 2;
    let main = within.first().copied().unwrap_or(Window {
        start: middle,
        end: middle,
    });
    let places = within
        .iter()
        .flat_map(|b| b.start..b.end)
        .chain(main.end..span.end)
        .chain((span.start..main.start).rev());
    let mut taken = Minutes::default();
    for minute in places {
        if taken.count() >= u32::from(minutes) {
            break;
        }
        taken = taken.or(Minutes::window(Window {
            start: minute,
            end: minute + 1,
        }));
    }
    taken
}

fn gaps_as_breaks(day: AsTaken, spans: &[Window], planned: &[Window]) -> AsTaken {
    let touch = |a: &Window, b: &Window| a.start <= b.end && b.start <= a.end;
    let gaps: Vec<Window> = spans
        .windows(2)
        .map(|pair| Window {
            start: pair[0].end,
            end: pair[1].start,
        })
        .filter(|gap| gap.start < gap.end && planned.iter().any(|b| touch(gap, b)))
        .collect();
    let (replaced, kept): (Vec<Window>, Vec<Window>) = planned
        .iter()
        .partition(|b| gaps.iter().any(|gap| touch(gap, b)));
    // A break taken at another time only moves the work it displaced: the work done in the
    // planned break stands for the work missed in the gap, minute for minute.
    let worked = Minutes::of(&replaced).and(day.recorded);
    let missed = Minutes::of(&gaps).and(day.scheduled);
    let moved = worked.count().min(missed.count());
    AsTaken {
        scheduled: day
            .scheduled
            .minus(missed.first(moved))
            .or(worked.first(moved)),
        breaks: Minutes::of(&kept),
        ..day
    }
}

/// Clock times with a break of `minutes` taken in the middle of their longest span, for a day
/// that plans no break. Unchanged when no span is long enough.
#[must_use]
pub fn with_break(segments: &[Window], minutes: u16) -> Vec<Window> {
    let longest = segments
        .iter()
        .enumerate()
        .max_by_key(|(i, w)| (w.end - w.start, std::cmp::Reverse(*i)));
    match longest {
        Some((i, w)) if minutes > 0 && w.end - w.start > minutes => {
            let mid = w.start + (w.end - w.start - minutes) / 2;
            let mut out = segments.to_vec();
            out.splice(
                i..=i,
                [
                    Window {
                        start: w.start,
                        end: mid,
                    },
                    Window {
                        start: mid + minutes,
                        end: w.end,
                    },
                ],
            );
            out
        }
        _ => segments.to_vec(),
    }
}

#[cfg(test)]
#[path = "breaks_tests.rs"]
mod tests;
