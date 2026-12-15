// SPDX-License-Identifier: LicenseRef-Proprietary
//! Whose people a row's are: the legal entity it names once confirmed, else the one its
//! workplace belongs to, else the tenant's one legal entity.

use uuid::Uuid;

use super::names::answer_key;
use super::plan::{Decisions, ImportRow, PlanFacts};

/// The workplaces of the row's legal entity once it is confirmed; for a row naming no legal
/// entity, of the one its workplace (answered, or the one of that name) belongs to, else
/// of the tenant's one legal entity.
pub(super) fn entity_places<'a>(
    row: &ImportRow,
    facts: &PlanFacts<'a>,
    decisions: &Decisions,
) -> Option<&'a Vec<Uuid>> {
    use super::company_review::{company_key, workplace_entity_key};
    if !row.company.is_empty() || row.company_brn.is_some() {
        let key = company_key(row);
        decisions.company_map.get(&key).copied().flatten()?;
        return facts.company_workplaces.get(&key);
    }
    let at = row.workplace.as_ref().and_then(|text| {
        match decisions.workplace_map.get(&answer_key(row, text, false)) {
            Some(answer) => *answer,
            None => super::names::bound_name(text, facts.workplaces),
        }
    });
    (at.and_then(|at| facts.company_workplaces.get(&workplace_entity_key(at)))).or_else(|| {
        facts
            .company_workplaces
            .get(super::company_review::SOLE_ENTITY_KEY)
    })
}

/// The row's employer as its primary workplace, and that legal entity's workplaces: the
/// confirmed one the row names, else the tenant's one legal entity for a row naming none.
pub(super) fn employer<'a>(
    row: &ImportRow,
    facts: &PlanFacts<'a>,
    decisions: &Decisions,
) -> (Option<Uuid>, Option<&'a Vec<Uuid>>) {
    use super::company_review::{SOLE_ENTITY_KEY, company_key};
    if !row.company.is_empty() || row.company_brn.is_some() {
        let key = company_key(row);
        let company = decisions.company_map.get(&key).copied().flatten();
        return (company, facts.company_workplaces.get(&key));
    }
    let sole = facts.company_workplaces.get(SOLE_ENTITY_KEY);
    (sole.and_then(|places| places.first().copied()), sole)
}
