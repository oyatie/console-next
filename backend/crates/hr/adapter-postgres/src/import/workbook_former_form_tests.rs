// SPDX-License-Identifier: LicenseRef-Proprietary
//! Every earlier version of the form, as a client may still be filling it in: its roster is read by
//! key, its guide asks nothing, and what someone typed below that guide is named.
#![allow(clippy::unwrap_used)]
use super::own_sheet_tests::{listed, read, sheet};
use serde_json::json;

use super::*;
use console_hr_domain::import::form::{
    FORM_ID, LISTS_SHEET, MARKER_SHEET, form_columns, form_spec,
};

/// Each earlier version: how many of today's columns it had, and the length of every line below its
/// guide's title, in Korean and in English. The lines were whole sentences, one to a row.
const VERSIONS: [(u32, usize, [&[usize]; 2]); 4] = [
    (
        1,
        19,
        [
            &[59, 96, 66, 76, 35, 59, 39, 60],
            &[135, 170, 127, 133, 43, 124, 105, 107],
        ],
    ),
    (
        2,
        19,
        [
            &[63, 96, 66, 74, 35, 40, 105, 60],
            &[143, 170, 127, 148, 43, 82, 272, 107],
        ],
    ),
    (
        3,
        19,
        [
            &[53, 53, 68, 109, 96, 66, 74, 70, 35, 40, 107, 115, 103, 60],
            &[
                93, 123, 170, 256, 170, 127, 148, 151, 43, 82, 272, 259, 261, 107,
            ],
        ],
    ),
    (
        4,
        30,
        [
            &[53, 53, 68, 177, 96, 66, 74, 70, 35, 52, 107, 115, 103, 60],
            &[
                93, 123, 170, 435, 170, 127, 148, 151, 43, 114, 272, 259, 261, 107,
            ],
        ],
    ),
];

/// The title they all opened their guide with, in English and in Korean, as those files hold it.
const TITLES: [&str; 2] = ["How to fill in this form", "작성 방법"];

struct Former {
    version: u32,
    korean: bool,
    roster: &'static str,
    instructions: &'static str,
    /// `(field key, header)`.
    columns: Vec<(String, String)>,
    guide: Vec<String>,
}

impl Former {
    /// The workbook with one person on its roster and `typed` below its guide.
    fn filled_in(&self, typed: &[&[&str]]) -> Vec<GridSheet> {
        let words = |row: &[&str]| {
            row.iter()
                .map(|cell| (*cell).to_owned())
                .collect::<Vec<_>>()
        };
        let cell = |(key, _): &(String, String)| match key.as_str() {
            "name" => "Kim One".to_owned(),
            "hire_date" => "2024-03-04".to_owned(),
            _ => String::new(),
        };
        let header = self.columns.iter().map(|(_, header)| header.clone());
        let mut guide: Vec<_> = self.guide.iter().map(|line| words(&[line])).collect();
        guide.extend(typed.iter().map(|row| words(row)));
        let mut marker = vec![
            words(&[FORM_ID, &self.version.to_string()]),
            words(&["roster", self.roster]),
            words(&["sheets", self.instructions, LISTS_SHEET, MARKER_SHEET]),
        ];
        marker.extend((self.columns.iter()).map(|(key, header)| words(&["column", key, header])));
        vec![
            sheet(
                self.roster,
                &[header.collect(), self.columns.iter().map(cell).collect()],
            ),
            sheet(self.instructions, &guide),
            sheet(LISTS_SHEET, &[words(&["ACTIVE"])]),
            sheet(MARKER_SHEET, &marker),
        ]
    }
}

fn formers() -> impl Iterator<Item = Former> {
    let spec = form_spec();
    VERSIONS.iter().flat_map(move |&(version, columns, lines)| {
        [true, false]
            .into_iter()
            .zip(lines)
            .map(move |(korean, lines)| {
                let title = TITLES[usize::from(korean)].to_owned();
                let lines = lines
                    .iter()
                    .map(|chars| format!("{}.", "x".repeat(chars - 1)));
                let columns = form_columns(korean).into_iter().take(columns);
                Former {
                    version,
                    korean,
                    roster: spec.sheets.roster.get(korean),
                    instructions: spec.sheets.instructions.get(korean),
                    // Only the first version had no company.
                    columns: (columns.filter(|c| version > 1 || c.key != "company"))
                        .map(|c| (c.key.to_owned(), c.header))
                        .collect(),
                    guide: std::iter::once(title).chain(lines).collect(),
                }
            })
    })
}

#[test]
fn a_form_of_any_earlier_version_is_read_with_no_question() {
    for form in formers() {
        let what = (form.version, form.korean);
        let parsed = read(&form.filled_in(&[]), json!({}));
        assert_eq!(
            listed(&parsed),
            [(form.roster, "mapped", None, 1)],
            "{what:?}"
        );
        assert!(parsed.notes.is_empty(), "{what:?}");
        let columns = parsed.shown[0]["columns"].as_array().unwrap();
        let read_as: Vec<_> = (columns.iter())
            .map(|c| (c["target"].as_str().unwrap(), c["source"].as_str().unwrap()))
            .collect();
        let keys: Vec<_> = (form.columns.iter())
            .map(|(key, _)| (key.as_str(), "form"))
            .collect();
        assert_eq!(read_as, keys, "{what:?}");
    }
}

#[test]
fn whoever_was_typed_below_an_earlier_guide_is_named_and_can_be_read() {
    let typed: [&[&str]; 5] = [
        &["Wer", "Seit"],
        &["Kim One", "2024-03-04"],
        // A list of names alone, and a number.
        &["Lee Two"],
        &["Lee Two Jr."],
        &["900101-1234567"],
    ];
    for form in formers() {
        let what = (form.version, form.korean);
        let sheets = form.filled_in(&typed);
        // With the marker, and saved by a program that left it out.
        for sheets in [&sheets[..], &sheets[..2]] {
            let parsed = read(sheets, json!({}));
            let guide = parsed.notes.iter().find(|n| n.sheet == form.instructions);
            let first = i32::try_from(form.guide.len() + 1).unwrap();
            assert_eq!(
                guide.map(|n| (n.reason, n.blocking, n.row, n.rows)),
                Some(("form_rows_unread", false, Some(first), typed.len())),
                "{what:?}"
            );
            let asked = json!({ "sheets": { form.instructions: { "skip": false } } });
            let parsed = read(sheets, asked);
            let guide = &parsed.shown[1];
            assert_eq!(guide["status"], "needs_mapping", "{what:?}");
            assert_eq!(guide["header_candidates"][0]["row"], first, "{what:?}");
        }
    }
}

/// The guide's old title says nothing the form owns: a client's own sheet that opens with it is read.
#[test]
fn a_roster_that_opens_with_the_old_title_is_read_under_any_other_sheet_name() {
    for title in TITLES {
        let words = |row: &[&str]| row.iter().map(|cell| (*cell).to_owned()).collect();
        let rows = [
            words(&[title]),
            words(&["name", "hire_date"]),
            words(&["Kim One", "2024-03-04"]),
        ];
        let parsed = read(&[sheet("Staff 2026", &rows)], json!({}));
        assert_eq!(
            listed(&parsed),
            [("Staff 2026", "needs_mapping", None, 1)],
            "{title}"
        );
    }
}
