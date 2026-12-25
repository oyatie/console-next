// SPDX-License-Identifier: LicenseRef-Proprietary
//! An exit date in one column of a sheet while another exit column is blank. A date such as the end
//! of an insurance or a contract is there for people who stay as well, so alone it makes nobody a
//! former employee: the row is held until a person says what the date means, once for every row
//! whose date stands under the same heading, or for the one row.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::cells::parse_import_date_checked;
use super::exit_day::{EXIT_DATE, ExitColumn, ExitColumns, ExitDay};
use super::plan::{Decisions, Deferred, ImportRow, PlannedRow};

/// One such date.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct LoneExit {
    /// The heading of its column.
    pub label: String,
    /// The date as the file wrote it.
    pub date: String,
    /// Which day the column holds, where the mapping says.
    pub day: Option<ExitDay>,
    /// The answer is that the person did not leave by it.
    #[serde(skip)]
    pub stays: bool,
}

/// Reads a row's lone dates by the answers: the last working day, or that the person stays. An
/// answer for the row goes before its heading's; a date without one leaves the row held.
pub fn settle(row: &mut ImportRow, decisions: &Decisions) {
    let own = decisions.exit_rows.get(&row.source_key);
    let answers: Option<Vec<Option<ExitDay>>> = (row.exit_alone.iter())
        .map(|lone| own.or_else(|| decisions.exit_map.get(&lone.label)).copied())
        .collect();
    let Some(answers) = answers.filter(|answers| !answers.is_empty()) else {
        return;
    };
    let mut dates = BTreeMap::new();
    let mut left = ExitColumns::default();
    for (column, (lone, answer)) in (0..).zip(row.exit_alone.iter_mut().zip(answers)) {
        lone.stays = answer.is_none();
        if let Some(day) = answer {
            dates.insert(column, lone.date.clone());
            left.0.push(ExitColumn {
                column,
                label: lone.label.clone(),
                day: Some(day),
            });
        }
    }
    row.exit_date = left.read(|column| dates.get(&column).cloned()).date;
}

/// Whether the row waits for an answer about its lone dates.
pub(super) fn held(row: &ImportRow) -> bool {
    row.exit_date.is_none() && !row.exit_alone.iter().all(|lone| lone.stays)
}

/// Names each date that was answered to be no exit among what the import did not take over, with
/// its heading, as no field of ours holds it.
pub(super) fn name_unused(row: &ImportRow, planned: &mut PlannedRow) {
    if !matches!(planned.outcome, "insert" | "update" | "unchanged") {
        return;
    }
    let unused = row.exit_alone.iter().filter(|lone| lone.stays);
    (planned.deferred).extend(unused.map(|lone| Deferred {
        field: EXIT_DATE,
        from: Some(lone.label.clone()),
        to: Some(written_day(&lone.date)),
        route: "not_exit",
    }));
}

/// The date a cell means, as the plan writes dates.
pub(super) fn written_day(text: &str) -> String {
    parse_import_date_checked(text).map_or_else(|_| text.to_owned(), |day| day.to_string())
}
