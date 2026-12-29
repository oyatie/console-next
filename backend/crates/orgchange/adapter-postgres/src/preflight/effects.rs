// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a change alters besides its own ops, compared around its rehearsal: the same reads
//! inside the savepoint, where the change has been applied, and after it is rolled back.
use crate::*;
use std::collections::BTreeSet;

/// One side of the comparison.
pub(crate) struct Side {
    units: BTreeMap<Uuid, Uuid>,
    reach: Reach,
    facts: PlacedFacts,
}

pub(crate) async fn read_side(
    tx: Tx<'_, '_>,
    org: OrgId,
    people: &BTreeSet<Uuid>,
    request: &RequestRow,
    port: Option<&dyn PlacedFactsPort>,
) -> Result<Side, PgOrgChangeError> {
    let ids: Vec<Uuid> = people.iter().copied().collect();
    let units: BTreeMap<Uuid, Uuid> = sqlx::query_as::<_, (Uuid, Uuid)>(
        "SELECT id, org_unit_id FROM employees WHERE id = ANY($1) AND org_unit_id IS NOT NULL",
    )
    .bind(&ids)
    .fetch_all(tx.as_mut())
    .await?
    .into_iter()
    .collect();
    let reached = units
        .values()
        .copied()
        .chain(moved_units(&request.proposal))
        .collect();
    let reach = reach_of(tx, org, &reached).await?;
    let facts = match port {
        Some(port) if !ids.is_empty() => port.placed_facts(tx, ids, request.effective_date).await?,
        _ => PlacedFacts::new(),
    };
    Ok(Side {
        units,
        reach,
        facts,
    })
}

fn moved_units(proposal: &[OrgProposalOp]) -> impl Iterator<Item = Uuid> {
    proposal.iter().filter_map(|op| match op {
        OrgProposalOp::MoveOrgUnit { org_unit_id, .. } => Some(*org_unit_id),
        _ => None,
    })
}

pub(crate) async fn effects(
    tx: Tx<'_, '_>,
    request: &RequestRow,
    (before, after): (&Side, &Side),
) -> Result<Vec<PreflightEffect>, PgOrgChangeError> {
    let moves: BTreeSet<(Uuid, Uuid)> = before
        .units
        .iter()
        .filter_map(|(person, from)| after.units.get(person).map(|to| (*from, *to)))
        .chain(moved_units(&request.proposal).map(|unit| (unit, unit)))
        .collect();
    let dissolved = dissolved(&request.proposal);
    let mut out = Vec::new();
    if !moves.is_empty() || !dissolved.is_empty() {
        let reach = (&before.reach, &after.reach);
        out.push(access_scope(tx, reach, &moves, &dissolved, request.effective_date).await?);
    }
    out.extend(placed_effects(&before.facts, &after.facts));
    Ok(out)
}

/// How many people each fact changes for. An effect nothing records is left out, and so is one
/// some person's records cannot settle: a count that may be short is not stated.
fn placed_effects(before: &PlacedFacts, after: &PlacedFacts) -> Vec<PreflightEffect> {
    let mut changed: BTreeMap<&'static str, BTreeSet<Uuid>> = BTreeMap::new();
    let mut unsettled: BTreeMap<&'static str, BTreeSet<Uuid>> = BTreeMap::new();
    let nothing = BTreeMap::new();
    for person in before.keys().chain(after.keys()) {
        let was = before.get(person).unwrap_or(&nothing);
        let is = after.get(person).unwrap_or(&nothing);
        for (effect, part) in was.keys().chain(is.keys()) {
            let key = (*effect, part.clone());
            let sides = (was.get(&key), is.get(&key));
            if let (Some(PlacedFact::Recorded(Some(_))), _)
            | (_, Some(PlacedFact::Recorded(Some(_)))) = sides
            {
                changed.entry(effect).or_default();
            }
            match sides {
                (a, b) if a == b => {}
                (Some(PlacedFact::Recorded(_)), Some(PlacedFact::Recorded(_))) => {
                    changed.entry(effect).or_default().insert(*person);
                }
                _ => {
                    unsettled.entry(effect).or_default().insert(*person);
                }
            }
        }
    }
    changed
        .into_iter()
        .filter(|(effect, people)| {
            unsettled
                .get(effect)
                .is_none_or(|unknown| unknown.is_subset(people))
        })
        .map(|(effect, people)| PreflightEffect {
            code: effect.to_owned(),
            count: i64::try_from(people.len()).unwrap_or(i64::MAX),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const INSURED: &str = "INSURANCE_WORKPLACE";

    fn facts(rows: &[(Uuid, &str, PlacedFact)]) -> PlacedFacts {
        let mut out = PlacedFacts::new();
        for (person, part, fact) in rows {
            out.entry(*person)
                .or_default()
                .insert((INSURED, (*part).to_owned()), fact.clone());
        }
        out
    }

    #[test]
    fn a_count_is_stated_only_when_every_person_is_settled() {
        use PlacedFact::{Recorded, Unrecorded};
        let (kim, lee, here, there) = (
            Uuid::from_u128(1),
            Uuid::from_u128(2),
            Uuid::from_u128(3),
            Uuid::from_u128(4),
        );
        let effect = |count| {
            vec![PreflightEffect {
                code: INSURED.to_owned(),
                count,
            }]
        };
        let before = facts(&[
            (kim, "NPS", Recorded(Some(here))),
            (kim, "EI", Unrecorded(here)),
            (lee, "NPS", Unrecorded(here)),
        ]);
        // Nobody leaves, recorded or not.
        assert_eq!(placed_effects(&before, &before), effect(0));
        // One insurer settles it for Kim although the other has no record.
        let kim_leaves = facts(&[
            (kim, "NPS", Recorded(Some(there))),
            (kim, "EI", Unrecorded(there)),
            (lee, "NPS", Unrecorded(here)),
        ]);
        assert_eq!(placed_effects(&before, &kim_leaves), effect(1));
        // Lee leaves and nothing says where Lee was covered: no count is stated.
        let both_leave = facts(&[
            (kim, "NPS", Recorded(Some(there))),
            (lee, "NPS", Recorded(Some(there))),
        ]);
        assert_eq!(placed_effects(&before, &both_leave), vec![]);
        let nothing = facts(&[(kim, "NPS", Recorded(None)), (lee, "NPS", Unrecorded(here))]);
        assert_eq!(placed_effects(&nothing, &nothing), vec![]);
    }
}
