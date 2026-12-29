// SPDX-License-Identifier: LicenseRef-Proprietary
//! What the month of attendance is asked for.

use console_attendance_application::records_read::ClockDifferenceFilter;
use uuid::Uuid;

use super::late_clocks::LateDays;
use crate::schedule::org::Person;
use crate::schedule::universe::Universe;

#[derive(Debug, Clone, Default)]
pub struct GridQuery {
    pub month: String,
    pub legal_entity_id: Option<Uuid>,
    pub workplace_id: Option<Uuid>,
    pub unit_id: Option<Uuid>,
    /// Only people with such a day clocked after a close.
    pub clock_difference: Option<ClockDifferenceFilter>,
    pub cursor: Option<Uuid>,
    pub limit: usize,
}

impl GridQuery {
    /// A person belongs to the month when placed in scope on some day of it.
    pub(super) fn takes(&self, u: &Universe, p: &Person) -> bool {
        let within = |unit: Uuid| {
            let placed = p.unit.map(|own| u.org.chain(own));
            placed.is_some_and(|chain| chain.iter().any(|(id, _)| *id == unit))
        };
        self.legal_entity_id
            .is_none_or(|e| p.legal_entity_id == Some(e))
            && self.workplace_id.is_none_or(|w| p.workplace_id == Some(w))
            && self.unit_id.is_none_or(within)
    }

    pub(super) fn asks(&self, late: Option<&LateDays>) -> bool {
        self.clock_difference.is_none_or(|filter| {
            let mut days = late.into_iter().flat_map(LateDays::values);
            days.any(|day| day.waiting().is_some_and(|late| filter.takes(late)))
        })
    }
}
