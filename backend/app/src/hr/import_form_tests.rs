// SPDX-License-Identifier: LicenseRef-Proprietary
//! The standardized form, written by the server, filled in the way a person
//! would, and read back by the importer's own reader and parser. People and
//! registration numbers are synthetic (generated with their check digit).
#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::BTreeMap;
use std::io::Cursor;

use console_hr_adapter_postgres::import::caps::default_caps;
use console_hr_adapter_postgres::import::form_book::{EmployeeImportForm, form_for, write_form};
use console_hr_adapter_postgres::import::sheet::SheetContext;
use console_hr_adapter_postgres::import::workbook::parse_workbook;
use console_hr_domain::import::detect::{SheetMappingRequest, WorkbookMappingRequest};
use console_hr_domain::import::form::form_spec;
use console_hr_domain::import::grid::column_letter;
use console_hr_domain::import::normalize::{employment_type_code, leave_type_code, status_code};
use console_hr_domain::import::rrn_value::{Rrn, RrnVault, SealedRrn, VaultError};
use console_hr_domain::profile::identity::parse_id_type_import;
use uuid::Uuid;

use super::read_workbook;

/// Test-only: "seals" by keeping the masked form. Not cryptography.
struct Plain;
impl RrnVault for Plain {
    fn seal(&self, org: Uuid, rrn: &Rrn) -> Result<SealedRrn, VaultError> {
        Ok(SealedRrn {
            hmac: self.blind_index_v1(rrn),
            hmac_key_version: 1,
            hmac_v2: Some(self.blind_index(org, rrn)),
            blind_index_version: Some(2),
            ciphertext: vec![1; 16],
            nonce: vec![0; 24],
            dek_wrapped: vec![0; 16],
            dek_nonce: vec![0; 24],
            key_version: 1,
            masked: rrn.masked(),
            alg_id: None,
            kek_id: None,
            msg_id: None,
            commitment_tag: None,
        })
    }
    fn blind_index(&self, _org: Uuid, rrn: &Rrn) -> Vec<u8> {
        rrn.digits().bytes().rev().collect()
    }
    fn blind_index_v1(&self, rrn: &Rrn) -> Vec<u8> {
        rrn.digits().bytes().collect()
    }
    fn open(&self, _org: Uuid, _sealed: &SealedRrn) -> Result<Rrn, VaultError> {
        Err(VaultError)
    }
}

/// A made-up number with the check digit the importer verifies.
fn registration(birth: &str, seventh: u32, serial: u32) -> String {
    let body = format!("{birth}{seventh}{serial:05}");
    const WEIGHTS: [u32; 12] = [2, 3, 4, 5, 6, 7, 8, 9, 2, 3, 4, 5];
    let sum: u32 = body
        .bytes()
        .zip(WEIGHTS)
        .map(|(b, w)| u32::from(b - b'0') * w)
        .sum();
    let base = (11 - sum % 11) % 10;
    let check = if seventh >= 5 { (base + 2) % 10 } else { base };
    format!("{}-{}{check}", &body[..6], &body[6..])
}

fn column(form: &EmployeeImportForm, key: &str) -> u32 {
    u32::try_from(form.columns.iter().position(|c| c.key == key).unwrap()).unwrap() + 1
}

/// Each list column with its values and the code the importer must read each as.
fn lists(form: &EmployeeImportForm) -> Vec<(&'static str, Vec<(String, String)>)> {
    form.columns
        .iter()
        .filter(|c| !c.options.is_empty())
        .map(|c| {
            let spec = form_spec().columns.iter().find(|s| s.key == c.key).unwrap();
            let codes = &spec.options.as_ref().unwrap().values;
            let values = c.options.iter().zip(codes);
            (
                c.key,
                values
                    .map(|(o, s)| (o.value.clone(), s.code.clone()))
                    .collect(),
            )
        })
        .collect()
}

/// The code a list cell is read as, by the importer's own readers.
fn read_as(key: &str, text: &str) -> Option<String> {
    match key {
        "id_type" => parse_id_type_import(text).map(|t| t.as_str().to_owned()),
        "employment_status" => status_code(text).map(str::to_owned),
        "employment_type" => employment_type_code(text).map(str::to_owned),
        "leave_type" => leave_type_code(text).map(str::to_owned),
        other => panic!("no list reader for {other}"),
    }
}

/// One person per list value (every value of every list appears), the first with
/// every common column and a real date cell, and a last one with a name and an
/// alien registration number only.
fn filled(form: &EmployeeImportForm) -> (Vec<u8>, usize) {
    let mut book =
        umya_spreadsheet::reader::xlsx::read_reader(Cursor::new(write_form(form).unwrap()), true)
            .unwrap();
    let sheet = book.sheet_mut(0).unwrap();
    let lists = lists(form);
    let people = lists.iter().map(|(_, v)| v.len()).max().unwrap();
    let mut text = |key: &str, row: u32, value: &str| {
        sheet
            .cell_mut((column(form, key), row))
            .set_value_string(value);
    };
    for person in 0..people {
        let row = u32::try_from(person).unwrap() + 2;
        let mut foreign = false;
        for (key, values) in &lists {
            let (value, code) = &values[person % values.len()];
            foreign |= *key == "id_type" && code != "RRN";
            text(key, row, value);
        }
        text("name", row, &format!("Synthetic {person}"));
        let serial = 1000 + u32::try_from(person).unwrap();
        text(
            "rrn",
            row,
            &registration("900101", if foreign { 5 } else { 1 }, serial),
        );
    }
    text("employee_number", 2, "0012");
    text("org_unit", 2, "Team Synthetic");
    text("workplace", 2, "Synthetic Site");
    text("phone", 2, "010-1234-5678");
    let last = u32::try_from(people).unwrap() + 2;
    text("name", last, "Synthetic Last");
    text("rrn", last, &registration("850315", 5, 2345));
    // A real date cell, as Excel stores one typed into the date column.
    let hire = sheet.cell_mut((column(form, "hire_date"), 2));
    hire.set_value_number(46083.0);
    sheet
        .style_mut((column(form, "hire_date"), 2))
        .number_format_mut()
        .set_format_code("yyyy-mm-dd");
    let mut out = Vec::new();
    umya_spreadsheet::writer::xlsx::write_writer(&book, &mut out).unwrap();
    (out, people + 1)
}

/// The person's mapping as shown, accepted as it stands.
fn accept(report: &serde_json::Value, form: &EmployeeImportForm) -> WorkbookMappingRequest {
    let columns = form.columns.iter().enumerate();
    WorkbookMappingRequest {
        sheets: BTreeMap::from([(
            report["name"].as_str().unwrap().to_owned(),
            SheetMappingRequest {
                two_digit_year_base: None,
                header_row: Some(1),
                columns: columns
                    .map(|(at, c)| {
                        let letter = column_letter(u32::try_from(at).unwrap());
                        (letter, Some(c.key.to_owned()))
                    })
                    .collect(),
                skip: None,
            },
        )]),
    }
}

#[test]
fn a_filled_form_maps_every_column_by_key_and_imports_on_one_confirmation() {
    for ko in [false, true] {
        let form = form_for(
            ko,
            vec!["Team Synthetic".into()],
            vec!["Synthetic Site".into()],
        );
        let (bytes, people) = filled(&form);
        let sheets = read_workbook(&bytes, &default_caps().unwrap()).unwrap();
        assert_eq!(sheets.len(), 4, "the reader sees the hidden sheets too");
        let ctx = SheetContext {
            filename: "form.xlsx",
            org: Uuid::nil(),
            vault: Some(&Plain),
        };
        let none = WorkbookMappingRequest::default();
        let unconfirmed = parse_workbook(&ctx, &sheets, &BTreeMap::new(), &none).unwrap();
        // Only the roster is a sheet to import; it maps every column exactly, and waits for a person.
        assert_eq!(unconfirmed.shown.len(), 1);
        let report = &unconfirmed.shown[0];
        assert_eq!(report["needs_confirmation"], true);
        let columns = report["columns"].as_array().unwrap();
        assert_eq!(columns.len(), form.columns.len());
        for (got, want) in columns.iter().zip(&form.columns) {
            let got = (got["target"].as_str(), got["source"].as_str());
            assert_eq!(got, (Some(want.key), Some("form")));
        }
        assert!(unconfirmed.rows.is_empty() && unconfirmed.identities.is_empty());
        // The one confirmation: the person accepts the columns as shown.
        let parsed = parse_workbook(&ctx, &sheets, &BTreeMap::new(), &accept(report, &form));
        let parsed = parsed.unwrap();
        assert!(parsed.notes.is_empty(), "{:?}", parsed.notes);
        let counts = (
            parsed.rows.len(),
            parsed.identities.len(),
            parsed.phones.len(),
        );
        assert_eq!(counts, (people, people, 1));
        // Every list value comes through as its code.
        for (person, row) in parsed.rows.iter().take(people - 1).enumerate() {
            let fields = row.canonical.as_ref().unwrap();
            for (key, values) in lists(&form) {
                let cell = match key {
                    "id_type" => fields.id_type.clone(),
                    // The status cell is kept as written; the dry run types it.
                    "employment_status" => fields.status.clone(),
                    "employment_type" => fields.employment_type.clone(),
                    _ => fields.leave_type.clone(),
                };
                let code = &values[person % values.len()].1;
                assert_eq!(read_as(key, &cell.unwrap()).as_ref(), Some(code), "{key}");
            }
        }
        let first = parsed.rows[0].canonical.as_ref().unwrap();
        assert_eq!(first.hire_date.as_deref(), Some("2026-03-02"));
        assert_eq!(first.employee_number.as_deref(), Some("0012"));
        let places = (first.org_unit.as_deref(), first.workplace.as_deref());
        assert_eq!(places, (Some("Team Synthetic"), Some("Synthetic Site")));
        let last = parsed.rows[people - 1].canonical.as_ref().unwrap();
        let last = (last.hire_date.as_deref(), last.inferred_id_type.as_deref());
        assert_eq!(last, (None, Some("ARC")));
    }
}

#[test]
fn a_form_whose_header_was_edited_is_read_like_any_other_sheet() {
    let form = form_for(false, vec![], vec![]);
    let mut book =
        umya_spreadsheet::reader::xlsx::read_reader(Cursor::new(write_form(&form).unwrap()), true)
            .unwrap();
    let sheet = book.sheet_mut(0).unwrap();
    sheet
        .cell_mut((column(&form, "job"), 1))
        .set_value_string("Role we use");
    sheet.cell_mut((1, 2)).set_value_string("Synthetic Person");
    let mut bytes = Vec::new();
    umya_spreadsheet::writer::xlsx::write_writer(&book, &mut bytes).unwrap();
    let sheets = read_workbook(&bytes, &default_caps().unwrap()).unwrap();
    let ctx = SheetContext {
        filename: "form.xlsx",
        org: Uuid::nil(),
        vault: Some(&Plain),
    };
    let parsed = parse_workbook(
        &ctx,
        &sheets,
        &BTreeMap::new(),
        &WorkbookMappingRequest::default(),
    )
    .unwrap();
    assert_eq!(
        parsed.shown.len(),
        1,
        "the form's own sheets are still left out"
    );
    let columns = parsed.shown[0]["columns"].as_array().unwrap();
    assert!(columns.iter().all(|c| c["source"] != "form"));
    // Its own labels are still suggested (to be confirmed); the renamed one is not guessed.
    let job = columns
        .iter()
        .find(|c| c["label"] == "Role we use")
        .unwrap();
    assert!(job["target"].is_null());
    assert!(
        columns
            .iter()
            .filter(|c| c["label"] != "Role we use")
            .all(|c| !c["target"].is_null())
    );
}
