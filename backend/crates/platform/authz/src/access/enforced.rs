// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a granted line really opens: for every domain × level, the scope kinds at which the server
//! decides on it. The role editor and the grant form offer exactly this list. [`Domain::offered`]
//! stays wider: it is the vocabulary stored roles keep.
//!
//! A door that starts to decide on a line, or stops, changes its row here. `rights_that_work` in
//! the app crate opens the doors of every row through the served router, and
//! `scripts/enforced-rights.test.ts` compares the rows with the code that asks for them.

use super::catalog::{Domain, Level};
use super::model::NodeKind;

const NONE: &[NodeKind] = &[];
const COMPANY: &[NodeKind] = &[NodeKind::Tenant];
const ENTITIES: &[NodeKind] = &[NodeKind::Tenant, NodeKind::LegalEntity];
/// A door keyed on branches: a department grant projects none.
const PLACES: &[NodeKind] = &[NodeKind::Tenant, NodeKind::LegalEntity, NodeKind::Workplace];
/// A door that decides per person or unit.
const EVERY: &[NodeKind] = &[
    NodeKind::Tenant,
    NodeKind::LegalEntity,
    NodeKind::Workplace,
    NodeKind::Department,
];

/// The lines whose work is about people the holder must be able to find: they bring the name, the
/// number and the place of the people at their own scope, and nothing else of the record. `true`
/// where the work goes on after the person has left (the exit itself, and the account the last pay
/// goes to). An edit line carries its view, so naming the view covers the whole domain.
pub(super) const NAMES: [(Domain, Level, bool); 3] = [
    (Domain::Exit, Level::View, true),
    (Domain::Bank, Level::View, true),
    (Domain::Appointment, Level::Edit, false),
];

/// The scope kinds at which a line of `domain` × `level` opens something by itself; empty when no
/// door asks for it, or the web has no screen for the one that does.
#[must_use]
pub const fn enforced_at(domain: Domain, level: Level) -> &'static [NodeKind] {
    use Domain as D;
    let [view, edit, approve, export] = match domain {
        D::Org => [PLACES, PLACES, PLACES, NONE],
        D::HrBasic => [EVERY, EVERY, NONE, EVERY],
        // Reading appointments is part of reading the person.
        D::Appointment => [NONE, EVERY, NONE, NONE],
        D::Exit => [EVERY, EVERY, EVERY, NONE],
        // View reads the overtime rule confirmations at a department, the records at a workplace.
        // Deciding for a department belongs in the approve cell, in the door that comes to allow it.
        D::Attendance => [EVERY, PLACES, PLACES, NONE],
        D::Leave => [NONE, NONE, EVERY, NONE],
        // Approve only lets an approval step name its deciders, who also need edit.
        D::Pay => [EVERY, ENTITIES, NONE, COMPANY],
        // Export reveals one account at the person; the transfer file needs the whole company.
        D::Bank => [EVERY, EVERY, NONE, EVERY],
        // Reviewing needs no line: the enrollment names the reviewer.
        D::Evaluation => [COMPANY, COMPANY, NONE, NONE],
        // Opens the marked pay groups of a pay line's holder.
        D::Sensitive => [ENTITIES, ENTITIES, NONE, NONE],
        // Rights are read and given over any place; a login is managed from a workplace upwards.
        // Roles, reviews and older policies need the whole company, which the caveats say.
        D::Access => [EVERY, EVERY, NONE, NONE],
        D::Audit => [PLACES, NONE, COMPANY, COMPANY],
        D::Integrity => [PLACES, NONE, PLACES, NONE],
        D::Settings => [PLACES, PLACES, NONE, NONE],
        D::Exceptions => [NONE, PLACES, NONE, NONE],
        D::Tenant | D::SupportAccess => [NONE, NONE, COMPANY, NONE],
        // Consulting records have no branch.
        D::Consulting => [COMPANY, NONE, NONE, NONE],
        D::ConsultingActions | D::EquipmentImport => [NONE, COMPANY, NONE, NONE],
        D::OrderRead | D::RentalObservation => [PLACES, NONE, NONE, NONE],
        D::EquipmentRegister | D::EquipmentLedger => [PLACES, PLACES, NONE, NONE],
        D::InspectionScheduling
        | D::InspectionRounds
        | D::OrderIntake
        | D::OrderAssignment
        | D::OrderWork
        | D::OrderTarget
        | D::PlanRequest
        | D::EquipmentQuotes
        | D::RentalRegistration
        | D::RentalQuoting
        | D::RentalDelivery
        | D::RentalInspection
        | D::RentalAssessment
        | D::RentalDisposition => [NONE, PLACES, NONE, NONE],
        D::OrderReview | D::PlanReview | D::RentalApproval => [NONE, NONE, PLACES, NONE],
        // Nothing asks for these.
        D::Discipline | D::Documents | D::Retention => [NONE; 4],
        // The server decides on these; the web has no screen for them.
        D::Notice | D::TodoRequest => [NONE; 4],
    };
    match level {
        Level::View => view,
        Level::Edit => edit,
        Level::Approve => approve,
        Level::Export => export,
    }
}

/// The levels of `domain` that open something, each with its scope kinds, in display order.
pub fn enforced(domain: Domain) -> impl Iterator<Item = (Level, &'static [NodeKind])> {
    Level::ALL
        .into_iter()
        .map(move |level| (level, enforced_at(domain, level)))
        .filter(|(_, kinds)| !kinds.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_that_opens_something_can_be_stored_in_a_role() {
        for domain in Domain::ALL {
            for (level, kinds) in enforced(domain) {
                assert!(
                    domain.offered().contains(&level),
                    "{domain:?}::{level:?} opens doors at {kinds:?} and no role can carry it"
                );
            }
        }
    }
}
