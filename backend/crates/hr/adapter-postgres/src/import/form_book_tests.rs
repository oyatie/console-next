// SPDX-License-Identifier: LicenseRef-Proprietary
//! The written form read back with the spreadsheet library: what a person opening
//! it in Excel gets. Unit and workplace names are synthetic.
#![allow(clippy::unwrap_used)]

use std::io::Cursor;

use console_hr_domain::import::form::{LISTS_SHEET, MARKER_SHEET, form_columns};
use console_platform_excel::umya_spreadsheet::{
    DataValidationValues, PaneStateValues, SheetStateValues, Workbook, reader,
};

use super::*;

fn read(form: &EmployeeImportForm) -> Workbook {
    reader::xlsx::read_reader(Cursor::new(write_form(form).unwrap()), true).unwrap()
}

fn column_of(form: &EmployeeImportForm, key: &str) -> String {
    let at = form.columns.iter().position(|c| c.key == key).unwrap();
    column_letter(u32::try_from(at).unwrap())
}

#[test]
fn the_form_has_a_roster_a_guide_an_example_and_two_hidden_sheets() {
    for ko in [false, true] {
        let form = form_for(
            ko,
            vec!["Team Synthetic".into()],
            vec!["Synthetic Entity".into()],
            vec!["Synthetic Site".into()],
            2000,
        );
        let book = read(&form);
        let names: Vec<_> = book
            .sheet_collection()
            .iter()
            .map(|s| s.name().to_owned())
            .collect();
        let spec = form_spec();
        assert_eq!(
            names,
            [
                spec.sheets.roster.get(ko),
                spec.sheets.instructions.get(ko),
                spec.sheets.example.get(ko),
                LISTS_SHEET,
                MARKER_SHEET
            ]
        );
        for hidden in [LISTS_SHEET, MARKER_SHEET] {
            let state = book.sheet_by_name(hidden).unwrap().state();
            assert!(matches!(state, SheetStateValues::VeryHidden));
        }
        let roster = book.sheet(0).unwrap();
        let header: Vec<_> = (1..=form.columns.len())
            .map(|x| roster.value((u32::try_from(x).unwrap(), 1)))
            .collect();
        let written: Vec<_> = form_columns(ko).into_iter().map(|c| c.header).collect();
        assert_eq!(header, written);
        let required = roster.style((1, 1));
        assert!(required.font().unwrap().bold());
        assert_eq!(required.font().unwrap().color().argb_str(), "FFC00000");
        assert_eq!(roster.value((1, 2)), "", "the example has its own sheet");
    }
}

#[test]
fn identity_phone_and_number_columns_are_text_and_dates_are_dates_with_help() {
    let form = general_form(true);
    let book = read(&form);
    let roster = book.sheet(0).unwrap();
    let format = |key: &str| {
        let column = roster.column_dimension(&column_of(&form, key)).unwrap();
        column
            .style()
            .number_format()
            .map(|f| f.format_code().to_owned())
    };
    for key in ["rrn", "phone", "employee_number"] {
        assert_eq!(format(key).as_deref(), Some("@"), "{key}");
    }
    assert_eq!(format("hire_date").as_deref(), Some("yyyy-mm-dd"));
    let validations = roster.data_validations().unwrap().data_validation_list();
    let hire = column_of(&form, "hire_date");
    let help = validations
        .iter()
        .find(|v| {
            v.sequence_of_references()
                .get_sqref()
                .starts_with(&format!("{hire}2:"))
        })
        .unwrap();
    assert!(help.show_input_message() && help.prompt().contains("YYYY-MM-DD"));
    // The registration number column says that an alien registration number goes there too.
    let rrn = column_of(&form, "rrn");
    let help = validations
        .iter()
        .find(|v| {
            v.sequence_of_references()
                .get_sqref()
                .starts_with(&format!("{rrn}2:"))
        })
        .unwrap();
    let spec = form_spec().columns.iter().find(|c| c.key == "rrn").unwrap();
    assert!(
        help.prompt()
            .ends_with(spec.prompt.as_ref().unwrap().get(true))
    );
}

#[test]
fn every_fixed_value_column_and_the_tenants_places_get_a_list() {
    let units: Vec<String> = (0..300).map(|n| format!("Team {n}")).collect();
    let tricky = vec![
        "=HYPERLINK(\"x\")".to_owned(),
        "North, South \"Site\"".to_owned(),
    ];
    let entities = vec![
        "Synthetic Entity A".to_owned(),
        "Synthetic Entity B".to_owned(),
    ];
    let form = form_for(true, units, entities.clone(), tricky.clone(), 2000);
    let book = read(&form);
    let roster = book.sheet(0).unwrap();
    let lists: Vec<_> = roster
        .data_validations()
        .unwrap()
        .data_validation_list()
        .iter()
        .filter(|v| matches!(v.get_type(), DataValidationValues::List))
        .map(|v| {
            (
                v.sequence_of_references().get_sqref(),
                v.formula1().to_owned(),
            )
        })
        .collect();
    let listed: Vec<_> = form
        .columns
        .iter()
        .filter(|c| !c.options.is_empty() || matches!(c.kind, "unit" | "company" | "workplace"))
        .map(|c| c.key)
        .collect();
    assert_eq!(
        listed,
        [
            "id_type",
            "company",
            "workplace",
            "org_unit",
            "employment_status",
            "employment_type",
            "leave_type",
            "leave_settlement_basis",
            "work_arrangement"
        ]
    );
    assert_eq!(lists.len(), listed.len());
    // A list of fixed values refuses other text; department, entity and workplace lists only suggest.
    let strict: Vec<_> = roster
        .data_validations()
        .unwrap()
        .data_validation_list()
        .iter()
        .filter(|v| matches!(v.get_type(), DataValidationValues::List))
        .map(|v| v.show_error_message())
        .collect();
    assert_eq!(
        strict,
        [true, false, false, false, true, true, true, true, true]
    );
    let unit = column_of(&form, "org_unit");
    let (_, range) = lists
        .iter()
        .find(|(sqref, _)| sqref.starts_with(&unit))
        .unwrap();
    assert!(
        range.starts_with(LISTS_SHEET) && range.ends_with("$300"),
        "{range}"
    );
    // Names that look like formulas or carry separators stay plain text in the list sheet.
    let sheet = book.sheet_by_name(LISTS_SHEET).unwrap();
    for (key, names) in [("company", &entities), ("workplace", &tricky)] {
        let column = u32::try_from(listed.iter().position(|k| *k == key).unwrap()).unwrap() + 1;
        for (y, name) in names.iter().enumerate() {
            let cell = sheet.cell((column, u32::try_from(y).unwrap() + 1)).unwrap();
            assert_eq!(
                (cell.value().as_ref(), cell.is_formula()),
                (name.as_str(), false)
            );
        }
    }
}

#[test]
fn the_header_and_the_name_stay_in_view_on_the_roster_and_on_the_example() {
    let mut book = read(&general_form(true));
    for (at, header) in [(0, 1.0), (2, 2.0)] {
        let views = book.sheet_mut(at).unwrap().sheet_views_mut();
        let pane = views.sheet_view_list_mut()[0].pane().cloned().unwrap();
        assert_eq!(
            (pane.horizontal_split(), pane.vertical_split()),
            (1.0, header)
        );
        let first = format!("B{}", header + 1.0);
        assert_eq!(pane.top_left_cell().to_string(), first);
        assert!(matches!(pane.active_pane(), PaneValues::BottomRight));
        assert!(matches!(pane.state(), PaneStateValues::Frozen));
    }
}

#[test]
fn the_example_shows_its_people_under_the_rosters_header() {
    for ko in [false, true] {
        let form = general_form(ko);
        let book = read(&form);
        let sheet = book.sheet(2).unwrap();
        assert_eq!(sheet.value((1, 1)), form_spec().example.title.get(ko));
        let row = |y: u32| -> Vec<String> {
            (1..=form.columns.len())
                .map(|x| sheet.value((u32::try_from(x).unwrap(), y)))
                .collect()
        };
        let headers: Vec<_> = form.columns.iter().map(|c| c.header.clone()).collect();
        assert_eq!(row(2), headers);
        let people = example_rows(ko);
        for (y, person) in (3..).zip(&people) {
            assert_eq!(&row(y), person);
        }
        let below = 3 + u32::try_from(people.len()).unwrap();
        assert!(row(below).iter().all(String::is_empty));
    }
}

#[test]
fn the_general_form_names_no_company_and_is_written_once() {
    for ko in [false, true] {
        let form = general_form(ko);
        assert!(form.units.is_empty() && form.companies.is_empty() && form.workplaces.is_empty());
        assert_eq!(form.people_limit, 2000, "the limit a tenant starts with");
        let first = general_form_workbook(ko).unwrap();
        assert!(std::ptr::eq(first, general_form_workbook(ko).unwrap()));
        let book = reader::xlsx::read_reader(Cursor::new(first), true).unwrap();
        assert_eq!(
            book.sheet(0).unwrap().name(),
            form_spec().sheets.roster.get(ko)
        );
    }
}

#[test]
fn a_tenant_without_units_or_workplaces_types_them_freely() {
    let form = general_form(false);
    let book = read(&form);
    let lists = book
        .sheet(0)
        .unwrap()
        .data_validations()
        .unwrap()
        .data_validation_list()
        .iter()
        .filter(|v| matches!(v.get_type(), DataValidationValues::List))
        .count();
    assert_eq!(
        lists, 6,
        "id type, status, employment type, leave type, leave settlement and work pattern only"
    );
}

#[tokio::test]
async fn the_form_needs_org_wide_directory_management() {
    use console_kernel_core::{BranchScope, OrgId, UserId};
    use console_platform_authz::Role;
    // Refused before any read: the pool is never connected.
    let hr = HrService::new(sqlx::PgPool::connect_lazy("postgres://localhost/unused").unwrap());
    let member = Principal::new(
        UserId::new(),
        OrgId::new(),
        std::collections::BTreeSet::from([Role::Member]),
        BranchScope::All,
    );
    let refused = hr.employee_import_form(&member, true).await.unwrap_err();
    assert_eq!(refused.status, http::StatusCode::FORBIDDEN);
}

#[test]
fn a_name_shared_by_two_places_is_left_out_of_the_list() {
    let names = ["Team B", "Team A", "Team B", "Team C"].map(String::from);
    assert_eq!(unique(names.into_iter()), ["Team A", "Team C"]);
}

#[path = "form_book_tier_tests.rs"]
mod tier;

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
