//! IMPORT-2 (decisions #25): the "needs review" queue — every item of a run
//! that needs a person, counted, with its reason, the source sheet and cell,
//! and the one decision that resolves it (the FE sends that entry in the
//! next dry run). A projection of the plan, never stored on its own.
//! `blocking` items keep apply closed; the rest come in as the plan says
//! (unplaced, no employee number assigned) and stay listed.

use std::collections::BTreeMap;

use serde::Serialize;

use super::detect::known_target;
use super::facts::STAGED_FACTS;
use super::names::{NameCandidate, answer_key};
use super::normalize::employment_type_choices;
use super::plan::{ImportRow, PlannedRow};
use super::plan_group::{ReviewGroup, review_groups};
pub use super::review_note::Note;
use super::review_values::{EMPLOYMENT_TYPE, LEAVE, STATUS, UNIT, ValueMap, WORKPLACE};

/// What resolves an item: set `decisions[decision][key]` to one of
/// `choices` (an empty list: a value the operator types or picks).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Resolution {
    pub decision: &'static str,
    pub key: String,
    pub choices: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReviewItem {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_column: Option<String>,
    pub id: String,
    pub reason: &'static str,
    pub blocking: bool,
    pub sheet: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row: Option<i32>,
    /// `B14`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cell: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<&'static str>,
    /// The text to map (a unit, workplace, employment type, employment status or
    /// leave type text).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// Rows the item covers (a value map covers every row with that text).
    pub rows: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolution: Option<Resolution>,
    /// W03: the records a unit / workplace text may mean (`names`), best first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub candidates: Vec<NameCandidate>,
    /// Expected format hint for inline cell repair (for example `"YYYY-MM-DD"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_format: Option<&'static str>,
    /// `unit_to_create`: the workplace the department would be created in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workplace_id: Option<uuid::Uuid>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ReviewQueue {
    pub count: usize,
    pub blocking: usize,
    pub items: Vec<ReviewItem>,
    /// W05: one answer (`group_exclusions`) for each row-level reason that
    /// covers two or more rows.
    pub groups: Vec<ReviewGroup>,
}

fn resolution(decision: &'static str, key: &str, choices: Vec<String>) -> Option<Resolution> {
    Some(Resolution {
        decision,
        key: key.to_owned(),
        choices,
    })
}

struct Builder<'a> {
    items: Vec<ReviewItem>,
    grouped: BTreeMap<(&'static str, String), usize>,
    cell: &'a dyn Fn(&str, &str) -> Option<String>,
}

impl Builder<'_> {
    fn row(
        &mut self,
        plan: &PlannedRow,
        reason: &'static str,
        blocking: bool,
        field: Option<&'static str>,
        res: Option<Resolution>,
    ) {
        self.items.push(ReviewItem {
            source_column: None,
            id: match field {
                Some(field) => format!("{}#{reason}:{field}", plan.source_key),
                None => format!("{}#{reason}", plan.source_key),
            },
            reason,
            blocking,
            sheet: plan.sheet.clone(),
            row: Some(plan.row),
            cell: field.and_then(|f| (self.cell)(&plan.source_key, f)),
            field,
            value: None,
            rows: 1,
            resolution: res,
            candidates: Vec::new(),
            expected_format: None,
            workplace_id: None,
        });
    }

    /// One item per answer `key` (the text, or the text within its legal entity and
    /// workplace), covering every row with it.
    fn value(&mut self, plan: &PlannedRow, map: &ValueMap, text: &str, key: &str) {
        let ValueMap {
            reason,
            blocking,
            decision,
            field,
            choices,
        } = *map;
        let group = (decision, key.to_owned());
        if let Some(at) = self.grouped.get(&group) {
            self.items[*at].rows += 1;
            return;
        }
        self.grouped.insert(group, self.items.len());
        self.items.push(ReviewItem {
            source_column: None,
            id: format!("{decision}#{key}"),
            reason,
            blocking,
            sheet: plan.sheet.clone(),
            row: Some(plan.row),
            cell: (self.cell)(&plan.source_key, field),
            field: Some(field),
            value: Some(text.to_owned()),
            rows: 1,
            resolution: resolution(
                decision,
                key,
                if decision == EMPLOYMENT_TYPE.decision {
                    employment_type_choices(text)
                } else {
                    choices.to_vec()
                }
                .into_iter()
                .map(ToOwned::to_owned)
                .collect(),
            ),
            candidates: Vec::new(),
            expected_format: None,
            workplace_id: None,
        });
    }
}

/// The queue of a planned run. `cell(source_key, field)` names a row's cell.
#[must_use]
pub fn review_queue(
    rows: &[ImportRow],
    plans: &[PlannedRow],
    notes: &[Note],
    cell: &dyn Fn(&str, &str) -> Option<String>,
) -> ReviewQueue {
    let mut b = Builder {
        items: Vec::new(),
        grouped: BTreeMap::new(),
        cell,
    };
    // A note that repeats its row's own refusal (an unreadable number on a new person's row) is
    // left to the refusal: one item per fault.
    let key = |p: &PlannedRow| (p.sheet.clone(), Some(p.row), p.refusal_code);
    let refusals: Vec<_> = plans.iter().map(key).collect();
    let fresh = |n: &&Note| !refusals.contains(&(n.sheet.clone(), n.row, Some(n.reason)));
    for note in notes.iter().filter(fresh) {
        // Two cells of one row are two items.
        let cell = note.cell.as_ref().map(|cell| format!(":{cell}"));
        let id = format!(
            "sheet:{}#{}{}",
            note.sheet,
            note.reason,
            cell.unwrap_or_default()
        );
        let res = (note.reason == "sheet_needs_mapping").then(|| Resolution {
            decision: "mapping",
            key: note.sheet.clone(),
            choices: Vec::new(),
        });
        b.items.push(ReviewItem {
            source_column: None,
            id: note.row.map_or(id.clone(), |r| format!("{id}@{r}")),
            reason: note.reason,
            blocking: note.blocking,
            sheet: note.sheet.clone(),
            row: note.row,
            cell: note.cell.clone(),
            field: None,
            value: None,
            rows: note.rows,
            resolution: res,
            candidates: Vec::new(),
            expected_format: None,
            workplace_id: None,
        });
    }
    for (row, plan) in rows.iter().zip(plans) {
        let ids = || {
            plan.candidates
                .iter()
                .map(|c| c.employee_id.to_string())
                .collect::<Vec<_>>()
        };
        match (plan.outcome, plan.refusal_code) {
            ("unresolved_identity", _) => {
                let mut choices = ids();
                choices.push("new".into());
                b.row(
                    plan,
                    "unresolved_identity",
                    true,
                    Some("name"),
                    resolution("identity", &plan.source_key, choices),
                );
            }
            ("refused", Some("status_unmapped")) => {
                let text = row.status.clone().unwrap_or_default();
                b.value(plan, &STATUS, &text, &text);
            }
            ("refused", Some("leave_type_unmapped")) => {
                let text = row.leave_type.clone().unwrap_or_default();
                b.value(plan, &LEAVE, &text, &text);
            }
            // A conflict is settled by picking who the row is. A mismatch is not: picking the
            // person it names plans the same mismatch, so it is excluded (falls to the arm below).
            ("refused", Some("identity_conflict")) => {
                b.row(
                    plan,
                    "identity_conflict",
                    true,
                    plan.refusal_field,
                    resolution("identity", &plan.source_key, ids()),
                );
            }
            ("refused", Some("two_digit_year")) => {
                b.row(
                    plan,
                    "two_digit_year",
                    true,
                    plan.refusal_field,
                    resolution("cells", &plan.source_key, Vec::new()),
                );
                if let Some(last) = b.items.last_mut() {
                    last.expected_format = Some("YYYY-MM-DD");
                }
            }
            ("refused", Some(code)) => {
                b.row(
                    plan,
                    code,
                    true,
                    plan.refusal_field,
                    resolution("exclusions", &plan.source_key, Vec::new()),
                );
            }
            _ => {}
        }
        if let Some(text) = &plan.unit_name {
            b.value(plan, &UNIT, text, &answer_key(row, text, true));
        }
        if let Some(text) = &plan.workplace_name {
            b.value(plan, &WORKPLACE, text, &answer_key(row, text, false));
        }
        for deferred in &plan.deferred {
            match (deferred.route, &deferred.to) {
                ("value_map", Some(text)) => {
                    b.value(plan, &EMPLOYMENT_TYPE, text, text);
                }
                _ => b.row(plan, "deferred_change", false, Some(deferred.field), None),
            }
        }
        if plan
            .new_person
            .as_ref()
            .is_some_and(|p| p.employee_number.is_none())
        {
            b.row(
                plan,
                "employee_number_missing",
                false,
                Some("employee_number"),
                resolution("employee_numbers", &plan.source_key, Vec::new()),
            );
        }
        // A new person's phone is kept, typed or not; a person on file keeps theirs
        // (changed on their card). Said per person, never blocking.
        if row.has_phone && matches!(plan.outcome, "update" | "unchanged") {
            b.row(plan, "phone_unstored", false, Some("phone"), None);
        }
        // A value the record holds and the uploader cannot read is kept: said per field, no value.
        for field in STAGED_FACTS
            .into_iter()
            .filter(|f| plan.staged_kept.iter().any(|k| k == f))
        {
            b.row(plan, "staged_fact_kept", false, Some(field), None);
        }
        // A roster fact whose cell did not read stays empty on the person.
        if matches!(plan.outcome, "insert" | "update" | "unchanged") {
            for field in plan.facts_unread.iter().filter_map(|f| known_target(f)) {
                b.row(plan, "fact_invalid", false, Some(field), None);
            }
        }
        // Never blocking: the person comes in, and the date can be filled in here or later.
        if plan
            .new_person
            .as_ref()
            .is_some_and(|p| p.data_health_flags.contains(&"missing_hire_date"))
        {
            b.row(
                plan,
                "missing_hire_date",
                false,
                Some("hire_date"),
                resolution("cells", &plan.source_key, Vec::new()),
            );
            if let Some(last) = b.items.last_mut() {
                last.expected_format = Some("YYYY-MM-DD");
            }
        }
        // Before go-live a leave comes in without its start or type: flagged here for backfill.
        for (flag, field) in [
            ("leave_start_missing", "leave_start_date"),
            ("leave_type_missing", "leave_type"),
        ] {
            if (plan.new_person.as_ref()).is_some_and(|p| p.data_health_flags.contains(&flag)) {
                b.row(plan, flag, false, Some(field), None);
            }
        }
    }
    let mut items = b.items;
    items.sort_by_key(|item| !item.blocking);
    ReviewQueue {
        count: items.len(),
        blocking: items.iter().filter(|i| i.blocking).count(),
        groups: review_groups(&items),
        items,
    }
}

#[cfg(test)]
#[path = "review_tests.rs"]
mod tests;
