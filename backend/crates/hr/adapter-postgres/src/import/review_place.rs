// SPDX-License-Identifier: LicenseRef-Proprietary
//! The review of a sheet that labels its workplace once above its header.
//! The entity, labelled or the one a column names throughout, is one answer
//! for the whole file, never one per row; the file is held (an item without a row keeps apply closed) while
//! the entity or the workplace is not set up, and the same run continues once
//! they are, or once the importer picks the entity a label means. A department a row's workplace does not have is listed to
//! create there, with the workplace it would go in, whether one label or a column names that workplace.

use std::collections::{BTreeMap, BTreeSet};

use console_entity_adapter_postgres::name_evidence::CompanyCandidate;
use console_hr_domain::import::company_review::company_key;
use console_hr_domain::import::names::{answer_key, bound_name};
use console_hr_domain::import::plan::{Decisions, ImportRow, PlannedRow};
use console_hr_domain::import::review::{Resolution, ReviewItem, ReviewQueue};
use uuid::Uuid;

pub(super) fn place_review(
    queue: &mut ReviewQueue,
    (rows, plans): (&[ImportRow], &[PlannedRow]),
    decisions: &Decisions,
    confirmed: &[CompanyCandidate],
    workplaces: &BTreeMap<String, Vec<Uuid>>,
    cell: &dyn Fn(&str, &str) -> Option<String>,
) {
    let mut sheets: BTreeMap<&str, Vec<(&ImportRow, &PlannedRow)>> = BTreeMap::new();
    for (row, plan) in rows.iter().zip(plans).filter(|(row, _)| row.file_place) {
        sheets.entry(&row.sheet).or_default().push((row, plan));
    }
    for (sheet, people) in sheets {
        let first = people[0].0;
        let held = |reason: &'static str, field: &'static str, value: &str| ReviewItem {
            source_column: None,
            id: format!("sheet:{sheet}#{reason}"),
            reason,
            blocking: true,
            sheet: sheet.to_owned(),
            row: None,
            cell: cell(&first.source_key, field),
            field: Some(field),
            value: Some(value.to_owned()),
            rows: people.len(),
            resolution: None,
            candidates: Vec::new(),
            expected_format: None,
            workplace_id: None,
        };
        // `Some`: the workplaces of the entity the operator confirmed.
        let mut entity = None;
        // A column naming several entities keeps its per-row questions, one answer per entity.
        let one_entity = people
            .iter()
            .all(|(row, _)| company_key(row) == company_key(first));
        if one_entity && !first.company.is_empty() {
            queue.items.retain(|item| {
                item.reason != "company_unconfirmed"
                    || item.sheet != sheet
                    || !people.iter().any(|(row, _)| item.row == Some(row.row))
            });
            let key = company_key(first);
            let candidates = super::company::proposals(first, confirmed);
            match decisions.company_map.get(&key).copied().flatten() {
                Some(answer) => {
                    entity = confirmed
                        .iter()
                        .find(|c| c.workplace_id == answer)
                        .map(|c| c.workplaces.clone());
                }
                // No entity near the label: it is set up, or the importer picks the one it means.
                None if candidates.is_empty() => queue.items.push(ReviewItem {
                    resolution: Some(Resolution {
                        decision: "company_map",
                        key,
                        choices: Vec::new(),
                    }),
                    ..held("file_company_unknown", "company", &first.company)
                }),
                None => queue.items.push(ReviewItem {
                    resolution: Some(Resolution {
                        decision: "company_map",
                        key,
                        choices: Vec::new(),
                    }),
                    candidates,
                    ..held("company_unconfirmed", "company", &first.company)
                }),
            }
        }
        // The workplace is checked once the entity is known (or the sheet names none); a
        // sheet naming several entities is held only for a workplace no entity has.
        if let Some(text) = first.workplace.as_deref()
            && (!one_entity || first.company.is_empty() || entity.is_some())
        {
            let index: BTreeMap<String, Vec<Uuid>> = workplaces
                .iter()
                .map(|(name, ids)| {
                    let ids = ids
                        .iter()
                        .filter(|id| entity.as_ref().is_none_or(|places| places.contains(id)));
                    (name.clone(), ids.copied().collect::<Vec<_>>())
                })
                .filter(|(_, ids)| !ids.is_empty())
                .collect();
            // One question per answer key: each entity's people are answered on their own.
            let mut keys = BTreeMap::<String, usize>::new();
            for (row, _) in &people {
                *keys.entry(answer_key(row, text, false)).or_default() += 1;
            }
            let several = keys.len() > 1;
            let open = keys.into_iter().filter(|(key, _)| {
                !decisions
                    .workplace_map
                    .get(key)
                    .is_some_and(Option::is_some)
            });
            for (key, rows) in open.filter(|_| bound_name(text, &index).is_none()) {
                queue.items.retain(|item| {
                    item.reason != "workplace_unmapped"
                        || item.resolution.as_ref().is_none_or(|r| r.key != key)
                });
                let item = held("file_workplace_unknown", "workplace", text);
                queue.items.push(ReviewItem {
                    id: if several {
                        format!("{}#{key}", item.id)
                    } else {
                        item.id.clone()
                    },
                    rows,
                    resolution: Some(Resolution {
                        decision: "workplace_map",
                        key,
                        choices: Vec::new(),
                    }),
                    ..item
                });
            }
        }
    }
    to_create(queue, rows, plans);
    queue.items.sort_by_key(|item| !item.blocking);
    // A department offered for creation is the answer, one click away: no question.
    queue.count = (queue.items.iter())
        .filter(|item| item.reason != "unit_to_create")
        .count();
    queue.blocking = queue.items.iter().filter(|item| item.blocking).count();
}

/// A department every person who names it (under one answer key: the same legal entity
/// and workplace text) would be placed under at one workplace, were it there: listed to
/// create there.
fn to_create(queue: &mut ReviewQueue, rows: &[ImportRow], plans: &[PlannedRow]) {
    for item in queue
        .items
        .iter_mut()
        .filter(|item| item.reason == "unit_unmapped")
    {
        let Some(key) = item.resolution.as_ref().map(|r| r.key.as_str()) else {
            continue;
        };
        let mut sites = BTreeSet::new();
        let unknown = rows
            .iter()
            .zip(plans)
            .filter(|(row, plan)| {
                plan.unit_name
                    .as_ref()
                    .is_some_and(|name| answer_key(row, name, true) == key)
            })
            .all(|(_, plan)| {
                plan.new_person.as_ref().is_some_and(|person| {
                    sites.insert(person.workplace_id);
                    person.unplaced_reason == Some("unit_unknown")
                })
            });
        if let (true, [Some(site)]) = (unknown, &sites.into_iter().collect::<Vec<_>>()[..]) {
            item.reason = "unit_to_create";
            item.workplace_id = Some(*site);
        }
    }
}
