// SPDX-License-Identifier: LicenseRef-Proprietary
//! The items of a review queue as they are collected: one for a row, or one for an answer.

use std::collections::BTreeMap;

use super::{Resolution, ReviewItem};
use crate::import::normalize::employment_type_choices;
use crate::import::plan::PlannedRow;
use crate::import::review_values::{EMPLOYMENT_TYPE, ValueMap};

pub(super) fn resolution(
    decision: &'static str,
    key: &str,
    choices: Vec<String>,
) -> Option<Resolution> {
    Some(Resolution {
        decision,
        key: key.to_owned(),
        choices,
    })
}

pub(super) struct Builder<'a> {
    pub(super) items: Vec<ReviewItem>,
    pub(super) grouped: BTreeMap<(&'static str, String), usize>,
    pub(super) cell: &'a dyn Fn(&str, &str) -> Option<String>,
}

impl Builder<'_> {
    pub(super) fn row(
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
    pub(super) fn value(&mut self, plan: &PlannedRow, map: &ValueMap, text: &str, key: &str) {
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
