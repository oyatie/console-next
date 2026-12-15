// SPDX-License-Identifier: LicenseRef-Proprietary
//! The department paths a run's cells give, each with the ACTIVE departments it leads to.

use std::collections::{BTreeMap, BTreeSet};

use console_hr_domain::import::plan::ImportRow;
use console_hr_domain::import::unit_path::path_key;
use sqlx::Postgres;
use uuid::Uuid;

use crate::HrError;

/// How far up a department's parents are read: deeper than any org tree the console draws.
const DEPTH: usize = 32;

/// Each path the rows' department cells give (as [`path_key`] reads it) that a chain of
/// two or more ACTIVE departments, outermost first, spells out: the departments at its end.
///
/// # Errors
/// A database fault.
pub async fn unit_paths_named(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    rows: &[ImportRow],
) -> Result<BTreeMap<String, Vec<Uuid>>, HrError> {
    let wanted: BTreeSet<String> = (rows.iter())
        .filter_map(|row| row.org_unit.as_deref().and_then(path_key))
        .collect();
    if wanted.is_empty() {
        return Ok(BTreeMap::new());
    }
    let units: Vec<(Uuid, String, Option<Uuid>)> = sqlx::query_as(
        "SELECT u.id, latest.attributes->>'name', \
                NULLIF(latest.attributes->>'parent_id', '')::uuid FROM org_units u \
         JOIN LATERAL ( \
             SELECT attributes FROM org_unit_revisions r \
             WHERE r.org_id = u.org_id AND r.org_unit_id = u.id \
             ORDER BY r.version DESC LIMIT 1 \
         ) latest ON true \
         WHERE latest.attributes->>'kind' IN ('site', 'department', 'team') \
           AND COALESCE(latest.attributes->>'status', 'active') <> 'dissolved' \
           AND latest.attributes->>'name' IS NOT NULL",
    )
    .fetch_all(tx.as_mut())
    .await?;
    let by_id: BTreeMap<Uuid, (&str, Option<Uuid>)> = (units.iter())
        .map(|(id, name, parent)| (*id, (name.as_str(), *parent)))
        .collect();
    Ok(paths(&by_id, &wanted))
}

fn paths(
    by_id: &BTreeMap<Uuid, (&str, Option<Uuid>)>,
    wanted: &BTreeSet<String>,
) -> BTreeMap<String, Vec<Uuid>> {
    let mut found = BTreeMap::<String, Vec<Uuid>>::new();
    for (id, (name, parent)) in by_id {
        let mut chain = vec![*name];
        let mut up = *parent;
        while let Some((above, next)) = up.and_then(|p| by_id.get(&p)).copied() {
            if chain.len() > DEPTH {
                break;
            }
            chain.insert(0, above);
            let key = chain.join(" > ");
            if wanted.contains(&key) {
                found.entry(key).or_default().push(*id);
            }
            up = next;
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_chain_of_departments_ending_at_a_unit_is_a_path_to_it() {
        let (division, team, other) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let site = Uuid::new_v4();
        let by_id = BTreeMap::from([
            (site, ("Head Office", None)),
            (division, ("Sales Division", Some(site))),
            (team, ("Sales 1", Some(division))),
            (other, ("Sales 1", None)),
        ]);
        let wanted = [
            "Sales Division > Sales 1",
            "Head Office > Sales Division > Sales 1",
            "Sales 1",
        ]
        .map(str::to_owned)
        .into();
        let found = paths(&by_id, &wanted);
        assert_eq!(found["Sales Division > Sales 1"], [team]);
        assert_eq!(found["Head Office > Sales Division > Sales 1"], [team]);
        assert!(!found.contains_key("Sales 1"), "a plain name is no path");
    }
}
