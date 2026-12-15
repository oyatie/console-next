// SPDX-License-Identifier: LicenseRef-Proprietary
//! A department cell may state where the department sits, outermost first:
//! `영업본부 > 영업1팀`, as the console's own organisation sheet writes a path, or with
//! `›`, as the console shows one.

/// The departments a cell names, outermost first; one for a plain name.
#[must_use]
pub fn unit_path(text: &str) -> Vec<String> {
    text.split(is_separator)
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(str::to_owned)
        .collect()
}

/// The department a cell places a person in: the last of its path.
#[must_use]
pub fn unit_leaf(text: &str) -> &str {
    text.rsplit(is_separator)
        .map(str::trim)
        .find(|part| !part.is_empty())
        .unwrap_or(text)
}

fn is_separator(c: char) -> bool {
    c == '>' || c == '›'
}
