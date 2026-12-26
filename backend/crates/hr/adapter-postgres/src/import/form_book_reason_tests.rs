// SPDX-License-Identifier: LicenseRef-Proprietary
//! The form for the rows an import left out.

use super::*;

#[test]
fn a_form_for_skipped_rows_opens_with_the_reason_and_keeps_every_list_on_its_column() {
    let form = general_form(true);
    let bytes = write_form_with_reason(&form).unwrap();
    let book = reader::xlsx::read_reader(Cursor::new(bytes), true).unwrap();
    let (plain, with) = (read(&form), book.sheet(0).unwrap());
    let plain = plain.sheet(0).unwrap();
    assert_eq!(with.value((1, 1)), form_spec().reason.get(true));
    let lists = |sheet: &Worksheet, first: usize| -> Vec<(String, String)> {
        let all = sheet.data_validations().unwrap().data_validation_list();
        let mut found: Vec<_> = (form.columns.iter().enumerate())
            .filter_map(|(at, column)| {
                let letter = column_letter(u32::try_from(at + first).unwrap());
                let below = format!("{letter}2:{letter}{}", FORM_ROWS + 1);
                (all.iter())
                    .find(|v| v.sequence_of_references().get_sqref() == below)
                    .map(|v| (column.key.to_owned(), v.formula1().to_owned()))
            })
            .collect();
        found.sort();
        found
    };
    assert!(!lists(plain, 0).is_empty());
    assert_eq!(lists(with, 1), lists(plain, 0));
    let pane = with.sheets_views().sheet_view_list()[0].pane().unwrap();
    assert!(
        (pane.horizontal_split() - 2.0).abs() < f64::EPSILON,
        "the name stays in view too"
    );
}
