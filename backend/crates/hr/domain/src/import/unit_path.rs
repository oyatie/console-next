// SPDX-License-Identifier: LicenseRef-Proprietary
//! A department cell may state where the department sits, outermost first:
//! `영업본부 > 영업1팀`, as the console's own organisation sheet writes a path, or with
//! `›`, as the console shows one.

use std::collections::BTreeMap;

/// The departments a cell names, outermost first; one for a plain name, or for the
/// name of a department that holds the separator itself.
#[must_use]
pub fn unit_path<V>(text: &str, units: &BTreeMap<String, V>) -> Vec<String> {
    if units.contains_key(text) {
        return vec![text.to_owned()];
    }
    text.split(is_separator)
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(str::to_owned)
        .collect()
}

/// The department name a cell places a person in: the cell itself when a department
/// bears it, else the last department of its path.
#[must_use]
pub fn unit_name<'a, V>(text: &'a str, units: &BTreeMap<String, V>) -> &'a str {
    if units.contains_key(text) {
        return text;
    }
    text.rsplit(is_separator)
        .map(str::trim)
        .find(|part| !part.is_empty())
        .unwrap_or(text)
}

fn is_separator(c: char) -> bool {
    c == '>' || c == '›'
}
