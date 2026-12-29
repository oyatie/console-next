// SPDX-License-Identifier: LicenseRef-Proprietary
//! Nobody changes their own record through a file they upload or apply.

use super::detect::known_target;
use super::facts::STAGED_FACTS;
use super::plan::{Deferred, OnFile, PlannedRow};
use super::plan_identity::candidate;
use super::plan_people::refused;

/// The route of a difference on the record of whoever uploads, plans or applies the run.
pub const OWN_RECORD: &str = "own_record";
/// The same, as anybody else reads it.
pub const MAKERS_RECORD: &str = "makers_record";

impl PlannedRow {
    /// A new person's line that would register `person`, whose own line this is, a second time.
    pub fn names_again(&mut self, person: &OnFile) {
        let line = PlannedRow {
            new_person: None,
            staged_facts: Vec::new(),
            candidates: vec![candidate(person, "name_birth_date")],
            ..self.clone()
        };
        *self = refused(line, "same_person_on_file", "birth_date");
    }

    /// Leaves every difference of this row to somebody else: each is named, none is written.
    /// `rrn`: the file brings a registration number the record does not hold yet.
    pub fn leave_to_another(&mut self, rrn: bool) {
        let named = |field: &str| {
            known_target(field).or_else(|| STAGED_FACTS.into_iter().find(|known| *known == field))
        };
        let held = |field, from, to| Deferred {
            field,
            from,
            to,
            route: OWN_RECORD,
        };
        let mut left: Vec<Deferred> = (self.deferred.drain(..))
            .map(|other| Deferred {
                route: OWN_RECORD,
                ..other
            })
            .collect();
        left.extend(
            (self.diff.drain(..)).map(|change| held(change.field, change.from, Some(change.to))),
        );
        left.extend(
            (self.facts.drain(..))
                .filter_map(|fact| Some(held(named(&fact.field)?, fact.from, Some(fact.to)))),
        );
        for field in self.staged_facts.drain(..) {
            match field.as_str() {
                // Named by `rrn`.
                "rrn" => {}
                // The review says that the number stays off the record.
                "phone" => self.staged_kept.push(field),
                _ => left.extend(named(&field).map(|field| held(field, None, None))),
            }
        }
        // Its legal entity, workplace and department are among the differences just named.
        self.first_place = None;
        left.extend(rrn.then(|| held("rrn", None, None)));
        self.deferred = left;
        if self.outcome == "update" {
            self.outcome = "unchanged";
        }
    }
}
