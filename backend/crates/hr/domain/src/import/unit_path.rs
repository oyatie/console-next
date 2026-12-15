// SPDX-License-Identifier: LicenseRef-Proprietary
//! A department cell may state where the department sits, outermost first:
//! `Sales Division > Sales 1`, as the console's own organisation sheet writes a path, with
//! `›` as the console shows one, or with a full-width `＞`. A slash is not read as a
//! separator: department names carry slashes. Read within the row's legal entity (and,
//! among several, its workplace), a path binds the one department it leads to; one that
//! leads to several or to none binds nothing, and the plan carries it.

use std::collections::BTreeMap;

use uuid::Uuid;

use super::plan::PlanFacts;

/// The departments a cell names, outermost first; one for a plain name, or for the
/// name of a department that holds the separator itself.
#[must_use]
pub fn unit_path<V>(text: &str, units: &BTreeMap<String, V>) -> Vec<String> {
    if units.contains_key(text) {
        return vec![text.to_owned()];
    }
    segments(text).into_iter().map(str::to_owned).collect()
}

/// The key a department path is looked up by: its departments joined with ` > `; none
/// for a plain name.
#[must_use]
pub fn path_key(text: &str) -> Option<String> {
    let parts = segments(text);
    (parts.len() > 1).then(|| parts.join(" > "))
}

/// The name a department bound by a cell is recorded under: the cell itself when a
/// department bears it, else the last department of its path.
#[must_use]
pub fn unit_name<'a, V>(text: &'a str, units: &BTreeMap<String, V>) -> &'a str {
    if units.contains_key(text) {
        return text;
    }
    segments(text).pop().unwrap_or(text)
}

/// The departments a cell may mean, in every legal entity: those bearing its whole text,
/// else those its full path leads to, else, during setup, those it names with other spacing
/// or width (as workplace names compare), so the setup import creates no second one. After
/// go-live such a near miss is offered, never bound unasked. The planner narrows them to the
/// row's entity.
pub(super) fn unit_ids(text: &str, facts: &PlanFacts<'_>) -> Vec<Uuid> {
    let exact = (facts.units.get(text)).or_else(|| facts.unit_paths.get(&path_key(text)?));
    if let Some(ids) = exact {
        return ids.clone();
    }
    if !facts.setup {
        return Vec::new();
    }
    let key = unit_key(text);
    let mut ids: Vec<Uuid> = (facts.units.iter().chain(facts.unit_paths))
        .filter(|(name, _)| unit_key(name) == key)
        .flat_map(|(_, ids)| ids.iter().copied())
        .collect();
    ids.sort_unstable();
    ids.dedup();
    ids
}

/// The key a department name or path is compared by: each department's name as org names
/// compare (inner spacing and width set aside), outermost first.
#[must_use]
pub fn unit_key(text: &str) -> String {
    (segments(text).into_iter())
        .map(super::names::org_name_key)
        .collect::<Vec<_>>()
        .join(" > ")
}

fn segments(text: &str) -> Vec<&str> {
    text.split(['>', '›', '＞'])
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect()
}
