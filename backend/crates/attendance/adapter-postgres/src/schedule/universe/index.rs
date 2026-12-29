// SPDX-License-Identifier: LicenseRef-Proprietary
use super::{HashMap, LayerRef, Level, OrgModel, Person, StoredLayer, Uuid};

/// Keep the original order for calendar and hierarchy reads. A person-day
/// needs only the rules attached to its effective placement and ancestors.
#[derive(Default)]
pub(crate) struct LayerIndex {
    rows: Vec<StoredLayer>,
    by_scope: HashMap<(Level, Uuid), Vec<usize>>,
}

impl From<Vec<StoredLayer>> for LayerIndex {
    fn from(rows: Vec<StoredLayer>) -> Self {
        let mut by_scope = HashMap::<_, Vec<usize>>::new();
        for (index, layer) in rows.iter().enumerate() {
            by_scope
                .entry((layer.level, layer.scope_id))
                .or_default()
                .push(index);
        }
        Self { rows, by_scope }
    }
}

impl LayerIndex {
    pub(crate) fn iter(&self) -> std::slice::Iter<'_, StoredLayer> {
        self.rows.iter()
    }

    pub(crate) fn for_person(&self, org: &OrgModel, person: &Person) -> Vec<LayerRef> {
        if self.rows.is_empty() {
            return Vec::new();
        }
        let mut matches = Vec::new();
        let mut include = |level, id, depth| {
            if let Some(indices) = self.by_scope.get(&(level, id)) {
                matches.extend(indices.iter().map(|&index| (index, depth)));
            }
        };
        include(Level::Person, person.id, 0);
        if let Some(crew) = person.crew {
            include(Level::Crew, crew, 0);
        }
        if let Some(unit) = person.unit {
            for (department, depth) in org.chain(unit) {
                include(Level::Department, department, depth);
            }
        }
        if let Some(workplace) = person.workplace_id {
            include(Level::Workplace, workplace, 0);
        }
        if let Some(entity) = person.legal_entity_id {
            include(Level::LegalEntity, entity, 0);
        }
        // The old scan resolved exact ties in input order and used the first
        // (nearest) occurrence if the bounded department walk repeated a node.
        matches.sort_unstable();
        matches.dedup_by_key(|(index, _)| *index);
        matches
            .into_iter()
            .map(|(index, depth)| {
                let layer = &self.rows[index];
                LayerRef {
                    id: layer.id,
                    level: layer.level,
                    depth,
                    pattern_id: layer.pattern_id,
                    effective_from: layer.from,
                    effective_to: layer.to,
                    version: layer.version,
                    rotation_start: layer.rotation_start,
                    start_choice: layer.start_choice,
                    temporary: layer.temporary,
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests;
