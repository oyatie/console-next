// SPDX-License-Identifier: LicenseRef-Proprietary
//! The standardized form, written by the server, filled in the way a person
//! would, and read back by the importer's own reader and parser. People and
//! registration numbers are synthetic (generated with their check digit).
#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::BTreeMap;
use std::io::Cursor;

use console_hr_adapter_postgres::import::caps::default_caps;
use console_hr_adapter_postgres::import::form_book::{
    EmployeeImportForm, form_for, general_form, write_form, write_form_with_reason,
};
use console_hr_adapter_postgres::import::parsed::ParsedEmployeeImportWorkbook;
use console_hr_adapter_postgres::import::sheet::SheetContext;
use console_hr_adapter_postgres::import::workbook::parse_workbook;
use console_hr_domain::import::detect::WorkbookMappingRequest;
use console_hr_domain::import::facts::{FactCatalogs, read_fact};
use console_hr_domain::import::form::{LISTS_SHEET, MARKER_SHEET, form_spec};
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
        "leave_settlement_basis" | "work_arrangement" => {
            read_fact(key, text, &FactCatalogs::default())
        }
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
    text("company", 2, "Synthetic Entity A");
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

#[test]
fn a_filled_form_maps_every_column_by_key_and_imports_with_no_question() {
    for ko in [false, true] {
        let form = form_for(
            ko,
            vec!["Team Synthetic".into()],
            vec!["Synthetic Entity A".into()],
            vec!["Synthetic Site".into()],
            2000,
        );
        let (bytes, people) = filled(&form);
        let sheets = read_workbook(&bytes, &default_caps().unwrap()).unwrap();
        assert_eq!(sheets.len(), 5, "the reader sees the hidden sheets too");
        let ctx = SheetContext {
            filename: "form.xlsx",
            org: Uuid::nil(),
            vault: Some(&Plain),
        };
        let none = WorkbookMappingRequest::default();
        let parsed = parse_workbook(&ctx, &sheets, &BTreeMap::new(), &none).unwrap();
        // Only the roster is a sheet to import; it maps every column exactly, and asks nothing.
        assert_eq!(parsed.shown.len(), 1);
        let report = &parsed.shown[0];
        assert_eq!(report["status"], "mapped");
        assert!(report.get("needs_confirmation").is_none(), "{report}");
        let columns = report["columns"].as_array().unwrap();
        assert_eq!(columns.len(), form.columns.len());
        for (got, want) in columns.iter().zip(&form.columns) {
            let got = (got["target"].as_str(), got["source"].as_str());
            assert_eq!(got, (Some(want.key), Some("form")));
        }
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
                    "leave_settlement_basis" | "work_arrangement" => fields.facts.get(key).cloned(),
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
        assert_eq!(parsed.rows[0].company, "Synthetic Entity A");
        let last = parsed.rows[people - 1].canonical.as_ref().unwrap();
        let last = (last.hire_date.as_deref(), last.inferred_id_type.as_deref());
        assert_eq!(last, (None, Some("ARC")));
    }
}

#[test]
fn a_form_whose_header_was_edited_is_read_like_any_other_sheet() {
    let form = general_form(false);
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

#[test]
fn a_file_of_skipped_rows_is_read_as_the_form_without_its_reason_column() {
    let form = general_form(true);
    let bytes = write_form_with_reason(&form).unwrap();
    let mut book = umya_spreadsheet::reader::xlsx::read_reader(Cursor::new(bytes), true).unwrap();
    let sheet = book.sheet_mut(0).unwrap();
    sheet.cell_mut((1, 2)).set_value_string("Synthetic reason");
    for (key, value) in [
        ("name", "Synthetic Person"),
        ("rrn", &registration("900101", 1, 1000)),
        ("hire_date", "2026-03-02"),
    ] {
        let cell = sheet.cell_mut((column(&form, key) + 1, 2));
        cell.set_value_string(value);
    }
    let parsed = upload(&book, &WorkbookMappingRequest::default());
    let report = &parsed.shown[0];
    assert_eq!(
        (&report["status"], parsed.shown.len()),
        (&"mapped".into(), 1)
    );
    assert!(parsed.notes.is_empty(), "{:?}", parsed.notes);
    assert_eq!((parsed.rows.len(), parsed.identities.len()), (1, 1));
    assert_eq!(parsed.rows[0].name.as_deref(), Some("Synthetic Person"));
    let row = &parsed.rows[0];
    let kept = serde_json::json!([row.raw_row, row.source_metadata, parsed.sheets]).to_string();
    assert!(!kept.contains("Synthetic reason"), "{kept}");
}

fn upload(
    book: &umya_spreadsheet::Workbook,
    mapping: &WorkbookMappingRequest,
) -> ParsedEmployeeImportWorkbook {
    let mut bytes = Vec::new();
    umya_spreadsheet::writer::xlsx::write_writer(book, &mut bytes).unwrap();
    let sheets = read_workbook(&bytes, &default_caps().unwrap()).unwrap();
    let ctx = SheetContext {
        filename: "form.xlsx",
        org: Uuid::nil(),
        vault: Some(&Plain),
    };
    parse_workbook(&ctx, &sheets, &BTreeMap::new(), mapping).unwrap()
}

/// The upload of `book`, once every column suggested for its sheets is confirmed as suggested.
fn uploaded(book: &umya_spreadsheet::Workbook) -> ParsedEmployeeImportWorkbook {
    let mut confirmed = serde_json::Map::new();
    for sheet in upload(book, &WorkbookMappingRequest::default()).shown {
        let columns = sheet["columns"].as_array().unwrap().iter();
        let columns = columns.map(|c| {
            let letter = c["column"].as_str().unwrap().to_owned();
            (letter, c["target"].clone())
        });
        let columns: serde_json::Map<_, _> = columns.collect();
        let mapping = serde_json::json!({"header_row": sheet["header_row"], "columns": columns});
        confirmed.insert(sheet["name"].as_str().unwrap().to_owned(), mapping);
    }
    let mapping = serde_json::json!({ "sheets": confirmed });
    upload(book, &serde_json::from_value(mapping).unwrap())
}

#[test]
fn the_example_people_are_never_read_as_people() {
    for ko in [false, true] {
        let form = general_form(ko);
        let written = write_form(&form).unwrap();
        let open =
            || umya_spreadsheet::reader::xlsx::read_reader(Cursor::new(&written), true).unwrap();
        // The form as downloaded: an empty roster and nothing else.
        assert_eq!(uploaded(&open()).rows.len(), 0);
        // Every sheet renamed, and saved by a program that dropped the hidden ones: the only
        // sheet left to read is the roster, whatever it is called.
        let mut renamed = open();
        for (at, name) in ["Sheet1", "Sheet2", "Staff"].iter().enumerate() {
            renamed.sheet_mut(at).unwrap().set_name(*name);
        }
        let roster = renamed.sheet_mut(0).unwrap();
        for (key, value) in [
            ("name", "Synthetic Person"),
            ("rrn", &registration("900101", 1, 1000)),
            ("hire_date", "2026-03-02"),
        ] {
            let cell = roster.cell_mut((column(&form, key), 2));
            cell.set_value_string(value);
        }
        for hidden in [MARKER_SHEET, LISTS_SHEET] {
            renamed.remove_sheet_by_name(hidden).unwrap();
        }
        let parsed = uploaded(&renamed);
        assert_eq!(parsed.shown.len(), 1, "{:?}", parsed.shown);
        assert_eq!(parsed.shown[0]["name"], "Sheet1");
        assert_eq!((parsed.rows.len(), parsed.identities.len()), (1, 1));
        // Without its title the example is a sheet like any other, but no person on it has a
        // number the importer takes.
        renamed.sheet_mut(2).unwrap().remove_row(1, 1);
        let parsed = uploaded(&renamed);
        let staff = parsed.rows.iter().filter(|r| r.source_sheet == "Staff");
        assert_eq!(staff.count(), form_spec().example.people.len());
        assert_eq!(
            parsed.identities.len(),
            1,
            "no example number is ever stored"
        );
    }
}

#[tokio::test]
async fn anyone_downloads_the_general_form_and_it_names_no_company() {
    use crate::state::{AppState, DatabaseDependency};
    use tower::ServiceExt;
    let config = crate::config::AppConfig::from_pairs([("CONSOLE_HTTP_ADDR", "127.0.0.1:0")]);
    // No database and no account: the form is written from the release alone.
    let state = AppState::new(config.unwrap(), DatabaseDependency::NotConfigured).unwrap();
    let app = crate::routes::build_router(state);
    for (language, ko) in [("ko-KR,ko;q=0.9", true), ("en", false)] {
        let request = http::Request::get(console_hr_rest::import_form::IMPORT_FORM_GENERAL_PATH)
            .header("accept-language", language)
            .body(axum::body::Body::empty());
        let response = app.clone().oneshot(request.unwrap()).await.unwrap();
        assert_eq!(response.status(), http::StatusCode::OK);
        let cache = response.headers()["cache-control"].to_str().unwrap();
        assert!(cache.contains("no-store"), "{cache}");
        let named = response.headers()["content-disposition"].to_str().unwrap();
        assert_eq!(named.contains("%EC"), ko, "{named}");
        let bytes = axum::body::to_bytes(response.into_body(), 1 << 20).await;
        let sheets = read_workbook(&bytes.unwrap(), &default_caps().unwrap()).unwrap();
        assert_eq!(sheets[0].name, form_spec().sheets.roster.get(ko));
        let lists = sheets.iter().find(|s| s.name == LISTS_SHEET).unwrap();
        // Only the form's own fixed values: no department, legal entity or workplace.
        let width = lists
            .rows
            .iter()
            .flat_map(|r| &r.cells)
            .map(|(x, _)| x)
            .max();
        assert_eq!(width, Some(&5));
    }
}
