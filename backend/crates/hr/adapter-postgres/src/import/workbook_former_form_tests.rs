// SPDX-License-Identifier: LicenseRef-Proprietary
//! Every earlier version of the form, as a client may still be filling it in: its roster is read by
//! key, its guide asks nothing, and what someone typed below that guide is named. The fixture holds
//! what each version wrote, in both languages, taken from the release that wrote it.
#![allow(clippy::unwrap_used)]
use super::own_sheet_tests::{listed, read, sheet};
use serde_json::json;

use super::*;
use console_hr_domain::import::form::{FORM_ID, LISTS_SHEET, MARKER_SHEET};

#[derive(serde::Deserialize)]
struct Former {
    version: u32,
    korean: bool,
    roster: String,
    instructions: String,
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
            words(&["roster", &self.roster]),
            words(&["sheets", &self.instructions, LISTS_SHEET, MARKER_SHEET]),
        ];
        marker.extend((self.columns.iter()).map(|(key, header)| words(&["column", key, header])));
        vec![
            sheet(
                &self.roster,
                &[header.collect(), self.columns.iter().map(cell).collect()],
            ),
            sheet(&self.instructions, &guide),
            sheet(LISTS_SHEET, &[words(&["ACTIVE"])]),
            sheet(MARKER_SHEET, &marker),
        ]
    }
}

fn formers() -> Vec<Former> {
    let forms = include_str!("../../tests/fixtures/former_import_forms.json");
    serde_json::from_str(forms).unwrap()
}

#[test]
fn a_form_of_any_earlier_version_is_read_with_no_question() {
    let forms = formers();
    for version in 1..=4 {
        for korean in [true, false] {
            let written = |form: &Former| (form.version, form.korean) == (version, korean);
            assert!(forms.iter().any(written), "{version} {korean}");
        }
    }
    for form in forms {
        let what = (form.version, form.korean);
        let parsed = read(&form.filled_in(&[]), json!({}));
        assert_eq!(
            listed(&parsed),
            [(form.roster.as_str(), "mapped", None, 1)],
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
            let asked = json!({ "sheets": { &form.instructions: { "skip": false } } });
            let parsed = read(sheets, asked);
            let guide = &parsed.shown[1];
            assert_eq!(guide["status"], "needs_mapping", "{what:?}");
            assert_eq!(guide["header_candidates"][0]["row"], first, "{what:?}");
        }
    }
}
