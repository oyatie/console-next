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
fn the_form_has_a_roster_instructions_and_two_hidden_sheets() {
    for ko in [false, true] {
        let form = form_for(
            ko,
            vec!["Team Synthetic".into()],
            vec!["Synthetic Entity".into()],
            vec!["Synthetic Site".into()],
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
        assert_eq!(roster.value((1, 2)), "", "no example people");
    }
}

#[test]
fn identity_phone_and_number_columns_are_text_and_dates_are_dates_with_help() {
    let form = form_for(true, vec![], vec![], vec![]);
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
    let form = form_for(true, units, entities.clone(), tricky.clone());
    let mut book = read(&form);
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
    // The header stays in view while scrolling.
    let pane = book
        .sheet_mut(0)
        .unwrap()
        .sheet_views_mut()
        .sheet_view_list_mut()[0]
        .pane()
        .cloned()
        .unwrap();
    assert!(pane.vertical_split() == 1.0 && matches!(pane.state(), PaneStateValues::Frozen));
}

#[test]
fn a_tenant_without_units_or_workplaces_types_them_freely() {
    let form = form_for(false, vec![], vec![], vec![]);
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

/// The instructions sheet's lines, top to bottom.
fn guide(form: &EmployeeImportForm) -> Vec<String> {
    let book = read(form);
    let name = form_spec().sheets.instructions.get(form.locale == "ko");
    let sheet = book.sheet_by_name(name).unwrap();
    (1..)
        .map(|y| sheet.value((1, y)))
        .take_while(|line| !line.is_empty())
        .collect()
}

#[test]
fn with_the_consoles_names_listed_the_guide_says_to_pick_them_from_the_lists() {
    let form = form_for(
        false,
        vec!["Team Synthetic".into()],
        vec!["Synthetic Entity".into()],
        vec!["Synthetic Site".into()],
    );
    let lines = guide(&form);
    let listed = "Departments, legal entities and workplaces in the lists are the ones set up";
    assert!(lines.iter().any(|l| l.starts_with(listed)), "{lines:?}");
    assert!(
        !lines.iter().any(|l| l.contains("type the name")),
        "{lines:?}"
    );
}

#[test]
fn with_a_name_list_empty_the_guide_says_to_type_each_name_as_the_console_registers_it() {
    // A fresh tenant, and one with departments but no legal entity or workplace yet.
    for units in [vec![], vec!["Team Synthetic".to_owned()]] {
        let lines = guide(&form_for(false, units, vec![], vec![]));
        let typed = "type the name exactly as it is registered in the console";
        assert!(lines.iter().any(|l| l.contains(typed)), "{lines:?}");
        assert!(
            !lines.iter().any(|l| l.contains("in the lists are")),
            "{lines:?}"
        );
        assert!(
            !lines
                .iter()
                .any(|l| l.contains("department, legal entity, workplace, leave"))
        );
    }
    // The Korean guide makes the same choice, line for line.
    let ko = guide(&form_for(true, vec![], vec![], vec![]));
    let names = |n: &str| vec![n.to_owned()];
    let listed = guide(&form_for(true, names("a"), names("b"), names("c")));
    assert_eq!(
        ko.len(),
        guide(&form_for(false, vec![], vec![], vec![])).len()
    );
    let differ = ko.iter().zip(&listed).filter(|(a, b)| a != b).count();
    assert_eq!(differ, 2, "{ko:?}");
}

#[path = "form_book_tier_tests.rs"]
mod tier;
