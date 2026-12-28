// SPDX-License-Identifier: LicenseRef-Proprietary
//! Nobody changes their own record through a file they upload or apply.

use super::facts::{FACT_TARGETS, STAGED_FACTS};
use super::plan::{Deferred, PlannedRow};

/// The route of a difference on the record of whoever uploads or applies the run.
pub const OWN_RECORD: &str = "own_record";

impl PlannedRow {
    /// Leaves every difference of this row to somebody else: each is named, none is written.
    /// `rrn`: the file brings a registration number the record does not hold yet.
    pub fn leave_to_another(&mut self, rrn: bool) {
        let named = |field: String| {
            (FACT_TARGETS.into_iter().chain(STAGED_FACTS)).find(|known| *known == field)
        };
        let held = |field, from, to| Deferred {
            field,
            from,
            to,
            route: OWN_RECORD,
        };
        let mut left: Vec<Deferred> = (self.diff.drain(..))
            .map(|change| held(change.field, change.from, Some(change.to)))
            .collect();
        left.extend(
            (self.facts.drain(..))
                .filter_map(|fact| Some(held(named(fact.field)?, fact.from, Some(fact.to)))),
        );
        left.extend(
            (self.staged_facts.drain(..)).filter_map(|fact| Some(held(named(fact)?, None, None))),
        );
        left.extend(rrn.then(|| held("rrn", None, None)));
        left.extend((self.deferred.drain(..)).map(|other| Deferred {
            route: OWN_RECORD,
            ..other
        }));
        self.deferred = left;
        if self.outcome == "update" {
            self.outcome = "unchanged";
        }
    }
}
