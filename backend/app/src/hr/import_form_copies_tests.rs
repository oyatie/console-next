// SPDX-License-Identifier: LicenseRef-Proprietary
//! Copies of the form as they come back or go out: a file of skipped rows, one saved by another
//! program, and the general form anyone downloads.

use super::*;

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
