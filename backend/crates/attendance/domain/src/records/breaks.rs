// SPDX-License-Identifier: LicenseRef-Proprietary
//! The break of a day as it was taken. Times that say nothing of a break lose the planned
//! one. A length typed after the times is the whole break of that day, and a gap between two
//! spans near a planned break is that break as taken: the planned one no longer comes
//! off. A gap elsewhere is time away, and the planned break still comes off.

use super::HalfLeave;
use super::recognise::{Minutes, scheduled};
use crate::schedule::{DayKind, Shift, Window};
use serde::Serialize;

/// A recorded day in minutes: what was recorded, what the contract asks for, and the breaks
/// that come off the record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct AsTaken {
    pub recorded: Minutes,
    pub scheduled: Minutes,
    pub breaks: Minutes,
}

/// How far a gap may lie from the planned break and still be it. A clocked lunch rarely meets
/// the planned minute. The price: an errand this close to a lunch that was taken as well counts
/// as that lunch (9-10:30,11:30-18 with lunch at 12 is 8 hours). Nothing asks about it; the day
/// names the gap ([`moved_breaks`]).
const NEAR_BREAK_MINUTES: u16 = 30;

/// `gap`: the minutes the entry itself leaves out (a length typed after one span, or the gaps
/// between several), or nothing when its times say nothing of a break. `half`: the half of the
/// day taken as leave.
pub(super) fn as_taken(
    spans: &[Window],
    gap: Option<u16>,
    half: Option<HalfLeave>,
    shift: Option<&Shift>,
    day: DayKind,
) -> AsTaken {
    let planned = shift.map_or(&[][..], |s| &s.breaks);
    let shift = shift.filter(|_| day == DayKind::Work);
    let day = AsTaken {
        recorded: Minutes::of(spans),
        scheduled: shift.map(scheduled).unwrap_or_default(),
        breaks: Minutes::of(planned),
    };
    let taken = match (gap, spans) {
        (None, _) | (_, []) => day,
        (Some(minutes), [one]) => AsTaken {
            recorded: day
                .recorded
                .minus(typed_break(*one, minutes, planned, shift)),
            breaks: Minutes::default(),
            ..day
        },
        (Some(_), _) => gaps_as_breaks(day, spans, planned),
    };
    half.map_or(taken, |half| beside_leave(taken, spans, planned, half))
}

/// Where a typed length of break lies: in the planned breaks, the longest first, then in the
/// overtime after the shift and before it, and what is still left right after the longest one.
/// With none planned within the span, the last part lies in its middle.
fn typed_break(span: Window, minutes: u16, planned: &[Window], shift: Option<&Shift>) -> Minutes {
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
        .chain(shift.map_or(0..0, |s| s.end.max(span.start)..span.end))
        .chain(
            shift
                .map_or(0..0, |s| span.start..s.start.min(span.end))
                .rev(),
        )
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

/// The gaps between `spans` near a planned break, each with the one break it stands for: the
/// nearest, and of two as near the one closer to its length.
fn stand_ins(spans: &[Window], planned: &[Window]) -> Vec<MovedBreak> {
    let apart = |gap: &Window, b: &Window| {
        b.start
            .saturating_sub(gap.end)
            .max(gap.start.saturating_sub(b.end))
    };
    let length = |w: &Window| w.end - w.start;
    spans
        .windows(2)
        .map(|pair| Window {
            start: pair[0].end,
            end: pair[1].start,
        })
        .filter(|gap| gap.start < gap.end)
        .filter_map(|taken| {
            let near = |b: &&Window| {
                (
                    apart(&taken, b),
                    length(&taken).abs_diff(length(b)),
                    b.start,
                )
            };
            let planned = *planned.iter().min_by_key(near)?;
            (apart(&taken, &planned) <= NEAR_BREAK_MINUTES).then_some(MovedBreak { planned, taken })
        })
        .collect()
}

/// A planned break and the gap that stands for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct MovedBreak {
    pub planned: Window,
    pub taken: Window,
}

/// The planned breaks of a day that a gap at another time stands for: one that reaches outside
/// the planned minutes. `gap` as for the reading of the day.
#[must_use]
pub fn moved_breaks(spans: &[Window], gap: Option<u16>, shift: Option<&Shift>) -> Vec<MovedBreak> {
    let (Some(_), Some(shift)) = (gap, shift) else {
        return Vec::new();
    };
    let mut moved = stand_ins(spans, &shift.breaks);
    moved.retain(|m| m.taken.start < m.planned.start || m.taken.end > m.planned.end);
    moved
}

fn gaps_as_breaks(day: AsTaken, spans: &[Window], planned: &[Window]) -> AsTaken {
    let found = stand_ins(spans, planned);
    let gaps: Vec<Window> = found.iter().map(|m| m.taken).collect();
    let (replaced, kept): (Vec<Window>, Vec<Window>) = planned
        .iter()
        .partition(|b| found.iter().any(|m| m.planned == **b));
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

/// On a day with half of it off, work done in a planned break stands for the work the leave
/// leaves open, minute for minute; only the rest of it is work outside the schedule. It never
/// makes up for coming late to the half worked.
fn beside_leave(day: AsTaken, spans: &[Window], planned: &[Window], half: HalfLeave) -> AsTaken {
    let worked = day.recorded.minus(day.breaks);
    let in_break = worked.and(Minutes::of(planned)).minus(day.scheduled);
    let missing = day.scheduled.minus(worked);
    // The leave excuses its own end of the day, so what is made up starts at the other one.
    let late = match half {
        HalfLeave::Am => Minutes::default(),
        HalfLeave::Pm => missing.before(spans.first().map_or(0, |s| s.start)),
    };
    let open = missing.count().saturating_sub(day.scheduled.count() / 2);
    let moved = in_break.count().min(open.saturating_sub(late.count()));
    let made_up = match half {
        HalfLeave::Am => missing.minus(missing.first(missing.count() - moved)),
        HalfLeave::Pm => missing.minus(late).first(moved),
    };
    AsTaken {
        scheduled: day.scheduled.minus(made_up).or(in_break.first(moved)),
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
