// SPDX-License-Identifier: LicenseRef-Proprietary
//! The words of the form beside its columns: how a cell is written, the guide and the example.
use std::collections::BTreeMap;

use serde::Deserialize;

use super::{Again, Text};

/// How a cell is written, by the kind of its column.
#[derive(Debug, Deserialize)]
pub struct SpecFormats {
    pub text: Text,
    pub date: Text,
    pub list: Text,
}

/// The guide sheet: its title, the rules of the whole file (`{people}` and `{rows}` are the limits
/// the writer fills in), the head of the table that says one thing per column, and below it what
/// only matters once people are recorded.
#[derive(Debug, Deserialize)]
pub struct SpecGuide {
    pub title: Text,
    /// The titles versions 1 to 4 opened their guide with, and how each line below it began.
    pub formerly: Vec<String>,
    pub former_lines: Vec<String>,
    pub rules: Vec<Text>,
    pub head: SpecGuideHead,
    /// The values of a column whose list holds the tenant's own names.
    pub listed: Text,
    pub again: SpecAgain,
}

/// A later upload: its rules, and the table's words for [`Again`].
#[derive(Debug, Deserialize)]
pub struct SpecAgain {
    pub title: Text,
    pub rules: Vec<Text>,
    pub changes: Text,
    pub changes_then_once: Text,
    pub changes_then_stays: Text,
    pub once: Text,
    pub while_unplaced: Text,
    pub stays: Text,
    pub matches: Text,
}

impl SpecAgain {
    #[must_use]
    pub const fn says(&self, again: Again) -> &Text {
        match again {
            Again::Changes => &self.changes,
            Again::ChangesThenOnce => &self.changes_then_once,
            Again::ChangesThenStays => &self.changes_then_stays,
            Again::Once => &self.once,
            Again::WhileUnplaced => &self.while_unplaced,
            Again::Stays => &self.stays,
            Again::Matches => &self.matches,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct SpecGuideHead {
    pub column: Text,
    pub when: Text,
    pub format: Text,
    pub example: Text,
    pub values: Text,
    pub again: Text,
}

/// The example sheet: its title and made-up people, whose registration numbers no import takes.
#[derive(Debug, Deserialize)]
pub struct SpecExample {
    pub title: Text,
    /// Cells by field key; a list column gives its code.
    pub people: Vec<BTreeMap<String, SpecValue>>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum SpecValue {
    Same(String),
    Worded(Text),
}
