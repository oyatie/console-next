// SPDX-License-Identifier: LicenseRef-Proprietary
//! The form's own guide and example: which sheets they are, what is named on them, and what the
//! guide says.

use super::*;

#[test]
fn the_example_and_the_guide_are_skipped_whatever_their_sheet_is_called() {
    for ko in [false, true] {
        assert_eq!(
            own_sheet(None, &example(ko, "Sheet3")),
            Some(Unread::default())
        );
        let title = vec![form_spec().guide.title.get(ko).to_owned()];
        assert_eq!(
            own_sheet(None, &sheet("Sheet2", &[title])),
            Some(Unread::default())
        );
        // Empty rows and cells left above the title change nothing.
        let mut moved = example(ko, "Sheet3");
        moved.rows.insert(0, row(0, &[" ".into()]));
        assert_eq!(own_sheet(None, &moved), Some(Unread::default()));
        // The same people without the title are a sheet like any other: it is asked about.
        let mut untitled = example(ko, "Sheet3");
        untitled.rows.remove(0);
        assert_eq!(own_sheet(None, &untitled), None);
    }
    assert_eq!(own_sheet(None, &sheet("Sheet1", &[])), None);
    assert_eq!(
        own_sheet(None, &sheet(LISTS_SHEET, &[])),
        Some(Unread::default())
    );
}

/// A person typed over or below the example people: everything after the name is empty.
fn typed(name: &str) -> Vec<String> {
    vec![name.to_owned(), "x".into()]
}

#[test]
fn the_roster_sheet_is_read_whatever_title_was_pasted_into_it() {
    for ko in [false, true] {
        let roster = form_spec().sheets.roster.get(ko);
        assert_eq!(own_sheet(None, &example(ko, roster)), None);
        let guide = vec![form_spec().guide.title.get(ko).to_owned()];
        assert_eq!(own_sheet(None, &sheet(roster, &[guide])), None);
        let marker = [sheet(MARKER_SHEET, &marker_rows(ko))];
        let marker = read_marker(&marker).unwrap();
        assert_eq!(own_sheet(Some(&marker), &example(ko, roster)), None);
    }
}

#[test]
fn people_typed_on_the_example_sheet_are_counted_and_the_example_people_are_not() {
    for ko in [false, true] {
        let marker = [sheet(MARKER_SHEET, &marker_rows(ko))];
        let marker = read_marker(&marker).unwrap();
        let name = form_spec().sheets.example.get(ko);
        let mut used = example(ko, name);
        let last = used.rows.last().unwrap().index;
        used.rows.push(row(last + 1, &typed("Kim One")));
        used.rows.push(row(last + 2, &["".into()]));
        used.rows.push(row(last + 3, &typed("Lee Two")));
        let typed_on = Some(Unread {
            rows: 2,
            first: Some(last + 2),
        });
        assert_eq!(own_sheet(Some(&marker), &used), typed_on);
        // The title deleted: the marker still knows the sheet by its name.
        used.rows.remove(0);
        assert_eq!(own_sheet(Some(&marker), &used), typed_on);
        // Read after all, the example people stay out of it.
        let left = without_own_lines(&used);
        let names: Vec<_> = left.rows.iter().map(|r| r.text(0)).collect();
        assert_eq!(
            names[1..],
            ["Kim One".to_owned(), String::new(), "Lee Two".into()]
        );
    }
}

/// Under headings the form does not know, people pasted over the guide are asked about.
#[test]
fn people_pasted_over_the_guide_are_a_sheet_like_any_other() {
    for ko in [false, true] {
        let marker = [sheet(MARKER_SHEET, &marker_rows(ko))];
        let marker = read_marker(&marker).unwrap();
        let name = form_spec().sheets.instructions.get(ko);
        let mut rows = vec![vec!["Who".to_owned(), "Since".into()], typed("Kim One")];
        assert_eq!(own_sheet(Some(&marker), &sheet(name, &rows)), None);
        // The title still stands: the sheet is the guide, and both rows are named.
        rows.insert(0, vec![form_spec().guide.title.get(ko).to_owned()]);
        let unread = Unread {
            rows: 2,
            first: Some(2),
        };
        assert_eq!(own_sheet(Some(&marker), &sheet(name, &rows)), Some(unread));
    }
}

/// Every line the form writes on its guide is known again, whatever the tenant's limits and lists;
/// any other row is named, and offered as headings once the sheet is asked for.
#[test]
fn a_row_the_form_did_not_write_on_its_guide_is_named() {
    for (ko, listed) in [(false, false), (false, true), (true, false), (true, true)] {
        let lines = guide_lines(ko, (12_500, 5001), &|c| listed && c.options.is_empty());
        let mut rows: Vec<_> = lines.into_iter().map(|line| line.cells).collect();
        let guide = |rows: &[Vec<String>]| own_sheet(None, &sheet("Sheet2", rows));
        assert_eq!(guide(&rows), Some(Unread::default()), "{ko} {listed}");
        let last = u32::try_from(rows.len()).unwrap();
        let unread = |rows| {
            Some(Unread {
                rows,
                first: Some(last + 1),
            })
        };
        let cells = |texts: [&str; 3]| texts.map(str::to_owned).to_vec();
        rows.push(cells(["Who", "Since", "Doing"]));
        rows.push(cells(["Kim One", "2024-03-04", "Sales"]));
        assert_eq!(guide(&rows), unread(2));
        let left = without_own_lines(&sheet("Sheet2", &rows));
        assert_eq!(left.rows.iter().filter(|row| !row.is_blank()).count(), 2);
        let found = detect(&left, &BTreeMap::new(), None).unwrap();
        let SheetDetection::NeedsMapping { candidates } = found else {
            panic!("{found:?}");
        };
        assert_eq!(candidates[0].row, last + 1);
        // Under the form's own headings the first unread row is the first person.
        rows[last as usize] = headers(ko);
        rows.insert(last as usize, Vec::new());
        assert_eq!(
            guide(&rows).map(|u| (u.rows, u.first)),
            Some((1, Some(last + 3)))
        );
    }
}

/// The label of the form's column for `key`.
fn label(key: &str, ko: bool) -> String {
    let column = form_columns(ko).into_iter().find(|c| c.key == key);
    column.unwrap().label
}

/// A row that differs in one of these is another person, or a mistake: the guide names them by
/// the labels they have.
#[test]
fn the_guide_names_the_columns_that_must_match_a_recorded_person() {
    for ko in [false, true] {
        let labels = ["name", "rrn", "hire_date"].map(|key| label(key, ko).to_lowercase());
        let says = |rule: &&Text| {
            let rule = rule.get(ko).to_lowercase();
            labels.iter().all(|label| rule.contains(label.as_str()))
        };
        assert_eq!(form_spec().guide.again.rules.iter().filter(says).count(), 1);
    }
}

/// A column that is saved only beside another one names that one in its own help.
#[test]
fn a_column_that_needs_another_says_which() {
    let on_leave = form_spec()
        .columns
        .iter()
        .find(|c| c.key == "employment_status");
    let on_leave = on_leave.unwrap().options.as_ref().unwrap().values.iter();
    let on_leave = &on_leave
        .clone()
        .find(|v| v.code == "ON_LEAVE")
        .unwrap()
        .label;
    for (key, needs, value) in [
        ("contract_end_date", "employment_type", None),
        ("probation_end_date", "employment_type", None),
        ("leave_start_date", "employment_status", Some(on_leave)),
        ("leave_type", "employment_status", Some(on_leave)),
        ("leave_return_date", "employment_status", Some(on_leave)),
        ("residence_status", "nationality", None),
    ] {
        let column = form_spec().columns.iter().find(|c| c.key == key).unwrap();
        for ko in [false, true] {
            let help = column.prompt.as_ref().map(|p| p.get(ko).to_lowercase());
            let help = help.unwrap_or_default();
            assert!(
                help.contains(&label(needs, ko).to_lowercase()),
                "{key}: {help}"
            );
            if let Some(value) = value {
                assert!(
                    help.contains(&value.get(ko).to_lowercase()),
                    "{key}: {help}"
                );
            }
        }
    }
}
