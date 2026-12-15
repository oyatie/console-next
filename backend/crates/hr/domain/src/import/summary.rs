//! W02 / W03: what the dry run counts so the apply button can name it — the
//! labels the catalog mapped without asking, the new people who come in with
//! no employment type, and the unplaced people by reason.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::normalize::employment_type_code;
use super::plan::{Decisions, ImportRow, PlannedRow};

/// A label mapped by the catalog, shown so the operator can override it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AutoMapped {
    pub field: &'static str,
    pub value: String,
    pub code: &'static str,
    pub rows: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unplaced {
    pub rows: usize,
    pub by_reason: BTreeMap<String, usize>,
}

/// Every employment type label of an imported row the catalog mapped (not a
/// code, not the operator's answer), with its row count.
#[must_use]
pub fn auto_mapped(
    rows: &[ImportRow],
    plans: &[PlannedRow],
    decisions: &Decisions,
) -> Vec<AutoMapped> {
    let mut found = BTreeMap::<(&str, &'static str), usize>::new();
    for (row, plan) in rows.iter().zip(plans) {
        let Some(text) = row.employment_type.as_deref() else {
            continue;
        };
        if !matches!(plan.outcome, "insert" | "update" | "unchanged")
            || decisions.employment_type_map.contains_key(text)
        {
            continue;
        }
        // A code or the form's own word is exact; only another label is listed.
        if let Some(code) = employment_type_code(text)
            && super::form::form_option_code("employment_type", text).is_none()
        {
            *found.entry((text, code)).or_default() += 1;
        }
    }
    found
        .into_iter()
        .map(|((value, code), rows)| AutoMapped {
            field: "employment_type",
            value: value.to_owned(),
            code,
            rows,
        })
        .collect()
}

/// New people who come in with no employment type (an empty cell or the
/// operator's `null`): the count the apply button names.
#[must_use]
pub fn employment_type_empty_rows(plans: &[PlannedRow]) -> usize {
    plans
        .iter()
        .filter_map(|p| p.new_person.as_ref().filter(|_| p.outcome == "insert"))
        .filter(|person| person.employment_type.is_none())
        .count()
}

/// W12: rows whose mobile phone is not stored. A new person's phone is kept
/// (on the employment profile, or as their phone fact without a type); a
/// person on file is never changed by an import (their phone is changed on the
/// personnel card).
#[must_use]
pub fn phone_unstored_rows(rows: &[ImportRow], plans: &[PlannedRow]) -> usize {
    rows.iter()
        .zip(plans)
        .filter(|(row, plan)| row.has_phone && matches!(plan.outcome, "update" | "unchanged"))
        .count()
}

/// The plans of the rows whose department is not offered for creation: a department one
/// click creates places its people, so they are not counted unplaced.
pub fn not_offered<'a>(
    rows: &'a [ImportRow],
    plans: &'a [PlannedRow],
    review: &'a super::review::ReviewQueue,
) -> impl Iterator<Item = &'a PlannedRow> {
    let offered: std::collections::BTreeSet<&str> = (review.items.iter())
        .filter(|item| item.reason == "unit_to_create")
        .filter_map(|item| item.resolution.as_ref().map(|r| r.key.as_str()))
        .collect();
    let named = move |(row, plan): &(&ImportRow, &PlannedRow)| {
        let key = |name: &String| super::names::answer_key(row, name, true);
        plan.unit_name
            .as_ref()
            .is_some_and(|name| offered.contains(key(name).as_str()))
    };
    rows.iter()
        .zip(plans)
        .filter(move |pair| !named(pair))
        .map(|(_, plan)| plan)
}

/// New people who come in unplaced, by reason: with no workplace, or with a department
/// text that bound no department, as the unplaced list shows them.
#[must_use]
pub fn unplaced<'a>(plans: impl IntoIterator<Item = &'a PlannedRow>) -> Unplaced {
    let mut out = Unplaced::default();
    for reason in plans
        .into_iter()
        .filter(|p| p.outcome == "insert")
        .filter_map(|p| p.new_person.as_ref())
        .filter_map(|person| person.unplaced_reason)
    {
        out.rows += 1;
        *out.by_reason.entry(reason.to_owned()).or_default() += 1;
    }
    out
}
