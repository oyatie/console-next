// SPDX-License-Identifier: LicenseRef-Proprietary
//! Every reason the parse writes is one the review says.

use super::KNOWN;

/// The files that write a parse note.
const WRITERS: [&str; 5] = [
    include_str!("sheet.rs"),
    include_str!("sheet_place.rs"),
    include_str!("sheet_identity.rs"),
    include_str!("workbook.rs"),
    include_str!("period.rs"),
];

/// The reasons `mark` writes: the first text in its brackets, or the text right after it.
fn reasons<'a>(source: &'a str, mark: &'a str) -> impl Iterator<Item = &'a str> {
    source.split(mark).skip(1).filter_map(move |rest| {
        let (before, text) = rest.split_once('"')?;
        let named = match mark {
            "take(" => !before.contains(')'),
            _ => before.trim().is_empty(),
        };
        text.split('"').next().filter(|_| named)
    })
}

#[test]
fn every_reason_the_parse_writes_is_said() {
    let mut written: Vec<&str> = WRITERS
        .iter()
        .flat_map(|source| {
            ["note(", "take(", "reason: "]
                .into_iter()
                .flat_map(|mark| reasons(source, mark))
        })
        .collect();
    written.sort_unstable();
    written.dedup();
    assert_eq!(written.len(), KNOWN.len() + 1, "{written:?}");
    // A wrong check digit always refuses its row, and the refusal says it.
    let lost: Vec<_> = (written.iter())
        .filter(|reason| **reason != "rrn_mod11_invalid" && !KNOWN.contains(reason))
        .collect();
    assert!(lost.is_empty(), "stored and never shown: {lost:?}");
}
