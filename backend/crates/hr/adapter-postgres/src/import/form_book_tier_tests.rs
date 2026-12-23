// SPDX-License-Identifier: LicenseRef-Proprietary
//! Each column's tier on the written form: a header colour, the input prompt of the
//! header and its cells, and the guide's list of columns by tier.

use console_hr_domain::import::tier::TIERS;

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
        form_for(false, vec![], vec![], vec![]),
        form_for(
            true,
            names("Team Synthetic"),
            names("Synthetic Entity"),
            names("Synthetic Site"),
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
fn every_header_and_its_cells_name_the_columns_tier_when_selected() {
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
        assert_eq!(sqrefs.len(), form.columns.len() * 2);
        for column in &form.columns {
            let letter = column_of(&form, column.key);
            let tier = form_spec().tiers.get(column.tier).name.get(ko);
            for range in [
                format!("{letter}1"),
                format!("{letter}2:{letter}{}", FORM_ROWS + 1),
            ] {
                let help = validations
                    .iter()
                    .find(|v| v.sequence_of_references().get_sqref() == range)
                    .unwrap();
                assert!(help.show_input_message());
                assert!(help.prompt().starts_with(tier), "{}", help.prompt());
                // Excel's limits on an input message: a longer label goes without a title.
                let fits = column.label.chars().count() <= 32;
                assert_eq!(
                    help.prompt_title(),
                    if fits { column.label.as_str() } else { "" }
                );
                assert!(help.prompt().chars().count() <= 255);
            }
        }
    }
}

#[test]
fn the_guide_lists_every_column_under_its_tier_in_that_tiers_colour() {
    for form in forms() {
        let ko = form.locale == "ko";
        let book = read(&form);
        let sheet = book
            .sheet_by_name(form_spec().sheets.instructions.get(ko))
            .unwrap();
        let lines = guide(&form);
        let spec = form_spec();
        let legend = (if ko {
            &spec.instructions.ko
        } else {
            &spec.instructions.en
        })
        .iter()
        .find_map(|line| match line {
            SpecLine::Tiers { tiers } => Some(tiers),
            _ => None,
        })
        .unwrap();
        let legend = lines.iter().position(|line| line == legend).unwrap();
        for (at, tier) in (legend + 1..).zip(TIERS) {
            let words = form_spec().tiers.get(tier);
            let labels: Vec<_> = form
                .columns
                .iter()
                .filter(|c| c.tier == tier)
                .map(|c| c.label.as_str())
                .collect();
            let line = &lines[at];
            assert!(line.starts_with(words.name.get(ko)), "{line}");
            assert!(line.contains(&labels.join(", ")), "{line}");
            assert!(line.ends_with(words.note.get(ko)), "{line}");
            let y = u32::try_from(at).unwrap() + 1;
            assert_eq!(fill(sheet, 1, y), tier_fill(tier));
        }
        let listed = form
            .columns
            .iter()
            .filter(|c| lines.iter().any(|l| l.contains(&c.label)));
        assert_eq!(listed.count(), form.columns.len());
    }
}
