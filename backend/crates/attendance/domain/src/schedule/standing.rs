// SPDX-License-Identifier: LicenseRef-Proprietary
//! Whether a plan is itself the approval of the work it plans.

use time::OffsetDateTime;
use uuid::Uuid;

/// Who put a shift down for somebody, and when.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Planned {
    /// When this shift was last changed, not when its schedule was first made.
    pub at: OffsetDateTime,
    /// The employee behind the account that did it; none where the account names nobody.
    pub by: Option<Uuid>,
    /// Nobody else could have done it for them.
    pub alone: bool,
}

/// What a plan says about the work it plans.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    /// The work still needs a decision.
    Open,
    Approved,
    /// Approved by the person themself, as the only one who can: always shown as such.
    ApprovedAlone,
}

/// A shift stands as approved when somebody else put it down for `person` before it `began`.
/// Which minutes that covers is the caller's to say: never more than the shift itself.
#[must_use]
pub fn standing(planned: Planned, person: Uuid, began: OffsetDateTime) -> Standing {
    match planned.by {
        _ if planned.at >= began => Standing::Open,
        Some(by) if by != person => Standing::Approved,
        Some(_) if planned.alone => Standing::ApprovedAlone,
        _ => Standing::Open,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::datetime;

    #[test]
    fn a_plan_stands_when_somebody_else_made_it_before_the_shift_began() {
        let (person, planner) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let began = datetime!(2026-12-25 07:00 +9);
        let (before, same_moment) = (
            datetime!(2026-12-25 06:59 +9),
            datetime!(2026-12-24 22:00 UTC),
        );
        let after = datetime!(2026-12-31 18:00 +9);
        for (at, by, alone, expected) in [
            (before, Some(planner), false, Standing::Approved),
            (before, Some(planner), true, Standing::Approved),
            (same_moment, Some(planner), false, Standing::Open),
            (after, Some(planner), false, Standing::Open),
            (before, Some(person), false, Standing::Open),
            (before, Some(person), true, Standing::ApprovedAlone),
            (after, Some(person), true, Standing::Open),
            (before, None, false, Standing::Open),
            (before, None, true, Standing::Open),
        ] {
            let planned = Planned { at, by, alone };
            assert_eq!(standing(planned, person, began), expected, "{planned:?}");
        }
    }
}
