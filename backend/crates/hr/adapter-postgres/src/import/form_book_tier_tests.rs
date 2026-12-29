// SPDX-License-Identifier: LicenseRef-Proprietary
//! Each column's tier on the written form (a header colour, the header's help) and what the
//! guide's table and a selected cell say about the column.

use console_hr_domain::import::tier::{TIERS, Tier};

use super::super::guide::tier_fill;

use super::*;

fn fill(sheet: &console_platform_excel::umya_spreadsheet::Worksheet, x: u32, y: u32) -> String {
    let style = sheet.cell((x, y)).unwrap().style();
    style
        .background_color()
        .map(|c| c.argb_str())
        .unwrap_or_default()
}

fn forms() -> [EmployeeImportForm; 2] {
    let names = |name: &str| vec![name.to_owned()];
    [
        general_form(false),
        form_for(
            true,
            names("Team Synthetic"),
            names("Synthetic Entity"),
            names("Synthetic Site"),
            750,
        ),
    ]
}

#[test]
fn each_header_keeps_its_text_and_is_coloured_by_its_tier() {
    let colours: std::collections::BTreeSet<_> = TIERS.into_iter().map(tier_fill).collect();
    assert_eq!(colours.len(), TIERS.len());
    for form in forms() {
        let book = read(&form);
        let roster = book.sheet(0).unwrap();
        for (x, column) in (1..).zip(&form.columns) {
            assert_eq!(
                roster.value((x, 1)),
                column.header,
                "the header detection reads"
            );
            assert_eq!(fill(roster, x, 1), tier_fill(column.tier), "{}", column.key);
        }
    }
}

#[test]
fn a_header_names_the_tier_a_row_is_held_for_and_a_cell_says_only_what_it_needs() {
    for form in forms() {
        let ko = form.locale == "ko";
        let book = read(&form);
        let validations = book.sheet(0).unwrap().data_validations().unwrap();
        let validations = validations.data_validation_list();
        let sqrefs: Vec<_> = validations
            .iter()
            .map(|v| v.sequence_of_references().get_sqref())
            .collect();
        // One validation per range: Excel repairs a workbook whose validations overlap.
        let distinct: std::collections::BTreeSet<_> = sqrefs.iter().collect();
        assert_eq!(distinct.len(), sqrefs.len(), "{sqrefs:?}");
        let help = |range: String| {
            let v = validations
                .iter()
                .find(|v| v.sequence_of_references().get_sqref() == range);
            v.filter(|v| v.show_input_message()).map(|v| {
                // Excel's limits on an input message.
                let (text, title) = (v.prompt().chars().count(), v.prompt_title().chars().count());
                assert!(text <= 255 && title <= 32, "{text} {title}: {}", v.prompt());
                assert!(!v.prompt().is_empty());
                v.prompt().to_owned()
            })
        };
        for column in &form.columns {
            let letter = column_of(&form, column.key);
            let header = help(format!("{letter}1"));
            let cell = help(format!("{letter}2:{letter}{}", FORM_ROWS + 1));
            let words = form_spec().tiers.get(column.tier);
            let (name, note) = (words.name.get(ko), words.note.get(ko));
            let tiered = column.tier != Tier::Optional;
            let starts =
                (header.as_ref()).is_some_and(|h| h.starts_with(&format!("{name}: {note}")));
            assert_eq!(starts, tiered, "{}: {header:?}", column.key);
            if !tiered {
                assert_eq!(header, cell, "{}", column.key);
            }
            assert!(!cell.is_some_and(|c| c.contains(note)), "{}", column.key);
        }
        // A column its name and list already explain says nothing.
        for quiet in ["name", "job", "employment_type", "personal_email"] {
            let letter = column_of(&form, quiet);
            assert_eq!(
                help(format!("{letter}2:{letter}{}", FORM_ROWS + 1)),
                None,
                "{quiet}"
            );
        }
    }
}

#[test]
fn the_guide_is_a_short_list_of_rules_and_a_table_with_one_row_per_column() {
    for form in forms() {
        let ko = form.locale == "ko";
        let spec = form_spec();
        let book = read(&form);
        let sheet = book
            .sheet_by_name(spec.sheets.instructions.get(ko))
            .unwrap();
        let row = |y: u32| [1, 2, 3, 4, 5, 6].map(|x| sheet.value((x, y)));
        assert_eq!(row(1), [spec.guide.title.get(ko), "", "", "", "", ""]);
        let head = (1..100)
            .find(|y| sheet.value((1, *y)) == spec.guide.head.column.get(ko))
            .unwrap();
        let above: Vec<String> = (2..head).map(|y| sheet.value((1, y))).collect();
        // The limits that apply: the tenant's own number of people, and the last row with lists.
        let people = if ko { "750" } else { "2,000" };
        for stated in [people, "5,001"] {
            assert!(
                above.iter().any(|l| l.contains(stated)),
                "{stated}: {above:?}"
            );
        }
        assert!(!above.iter().any(|l| l.contains('{')), "{above:?}");
        for tier in TIERS {
            let words = spec.tiers.get(tier);
            let line = format!("{}: {}", words.name.get(ko), words.note.get(ko));
            let at = 2 + above.iter().position(|l| *l == line).unwrap();
            assert_eq!(fill(sheet, 1, u32::try_from(at).unwrap()), tier_fill(tier));
        }
        for (y, column) in (head + 1..).zip(&form.columns) {
            let [label, when, format, example, values, again] = row(y);
            assert_eq!(label, column.label);
            assert!(
                !when.is_empty() && !format.is_empty() && !example.is_empty(),
                "{label}"
            );
            assert_eq!(fill(sheet, 2, y), tier_fill(column.tier));
            if column.tier != Tier::Optional {
                assert_eq!(when, spec.tiers.get(column.tier).name.get(ko));
            }
            for option in &column.options {
                assert!(values.contains(&option.value), "{label}: {values}");
            }
            // The tenant's own names are named as such, and only where the form lists them.
            let named = matches!(column.kind, "unit" | "company" | "workplace");
            assert_eq!(values == spec.guide.listed.get(ko), ko && named, "{label}");
            let described = spec.columns.iter().find(|c| c.key == column.key).unwrap();
            assert_eq!(again, spec.guide.again.says(described.again).get(ko));
        }
        let end = head + 1 + u32::try_from(form.columns.len()).unwrap();
        assert_eq!(row(end), [""; 6]);
        // What only matters once people are recorded comes after the table.
        let later = &spec.guide.again;
        let below = std::iter::once(&later.title).chain(&later.rules);
        for (y, line) in (end + 1..).zip(below) {
            assert_eq!(row(y), [line.get(ko), "", "", "", "", ""]);
            assert!(!above.contains(&line.get(ko).to_owned()));
        }
    }
}
