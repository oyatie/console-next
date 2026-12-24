// SPDX-License-Identifier: LicenseRef-Proprietary
//! Which day a roster's exit column holds. The console records the last working day; a column
//! headed "exit date" holds that day in one company's files and the day after it in another's, so
//! the file is asked once, by one person's date, unless its heading says the last working day.

use serde::{Deserialize, Serialize};
use time::Date;

use super::cells::parse_import_date_checked;
use super::detect::{ColumnPlan, known_target, memory_key};
use super::form::form_spec;
use super::pii::normalize_header_label;

/// The field the exit column fills.
pub const EXIT_DATE: &str = "exit_date";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ExitDay {
    /// The last working day itself.
    LastDay,
    /// The day after it.
    DayAfter,
}

impl ExitDay {
    /// The answer as mapping memory keeps it.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::LastDay => "last_day",
            Self::DayAfter => "day_after",
        }
    }

    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        ([Self::LastDay, Self::DayAfter].into_iter()).find(|day| day.code() == code)
    }

    /// The last working day a cell means; text that is no date stays, for the dry run to refuse.
    #[must_use]
    pub fn last_day(self, written: String) -> String {
        let day = (self == Self::DayAfter)
            .then(|| parse_import_date_checked(&written).ok()?.previous_day())
            .flatten();
        day.map_or(written, |day: Date| day.to_string())
    }
}

/// Whether the heading says the last working day: the form's own words, or the field's own key,
/// which the directory's export heads the same day with.
#[must_use]
pub fn says_last_day(label: &str) -> bool {
    let mut form = form_spec().columns.iter().filter(|c| c.key == EXIT_DATE);
    known_target(&normalize_header_label(label)) == Some(EXIT_DATE)
        || form.any(|c| {
            [&c.label.en, &c.label.ko]
                .iter()
                .any(|own| memory_key(own) == memory_key(label))
        })
}

/// The exit column of a mapped sheet whose heading leaves the day open.
#[must_use]
pub fn open_column(columns: &[ColumnPlan]) -> Option<&ColumnPlan> {
    (columns.iter()).find(|c| c.target == Some(EXIT_DATE) && !says_last_day(&c.label))
}

/// The mapping-memory key of the answer for an exit column of this heading. Header keys never
/// hold `:`, so the two never collide; the memory keeps 100 characters of a key.
#[must_use]
pub fn exit_day_memory_key(label: &str) -> String {
    let key = format!("exit_day:{}", memory_key(label));
    key.chars().take(100).collect()
}

#[cfg(test)]
#[path = "exit_day_tests.rs"]
mod tests;
