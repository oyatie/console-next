// SPDX-License-Identifier: LicenseRef-Proprietary
//! Which sheets are read at once, which wait for a person's mapping, and which cells are never
//! staged. Every registration number here is synthetic: a made-up birth date and serial with the
//! check digit its seventh digit calls for.
#![allow(clippy::unwrap_used, clippy::panic)]
use super::*;
use console_hr_domain::import::grid::{Cell, GridRow};
use console_hr_domain::import::rrn_value::{Rrn, RrnVault, SealedRrn, VaultError};
use uuid::Uuid;

/// A sheet that waits for a person never reaches it.
struct NoVault;
impl RrnVault for NoVault {
    fn seal(&self, _: Uuid, _: &Rrn) -> Result<SealedRrn, VaultError> {
        panic!("a waiting sheet must never reach the vault")
    }
    fn blind_index(&self, _: Uuid, _: &Rrn) -> Vec<u8> {
        panic!("a waiting sheet must never reach the vault")
    }
    fn open(&self, _: Uuid, _: &SealedRrn) -> Result<Rrn, VaultError> {
        panic!("a waiting sheet must never reach the vault")
    }
}

/// `valid: false` gives the same number with a wrong check digit.
fn synthetic(birth: &str, seventh: u32, serial: u32, valid: bool) -> String {
    let body = format!("{birth}{seventh}{serial:05}");
    let sum: u32 = (body.bytes())
        .zip([2, 3, 4, 5, 6, 7, 8, 9, 2, 3, 4, 5])
        .map(|(b, w)| u32::from(b - b'0') * w)
        .sum();
    let base = (11 - sum % 11) % 10;
    let check = if seventh >= 5 { (base + 2) % 10 } else { base };
    format!(
        "{}-{}{}",
        &body[..6],
        &body[6..],
        if valid { check } else { (check + 3) % 10 }
    )
}

fn sheet(name: &str, rows: &[&[&str]]) -> GridSheet {
    GridSheet {
        hidden_columns: Vec::new(),
        name: name.into(),
        rows: (rows.iter().enumerate())
            .map(|(r, cells)| GridRow {
                index: r as u32,
                cells: (cells.iter().enumerate())
                    .filter(|(_, text)| !text.is_empty())
                    .map(|(c, text)| (c as u32, Cell::Text((*text).into())))
                    .collect(),
            })
            .collect(),
    }
}

fn read(
    sheets: &[GridSheet],
    memory: &BTreeMap<String, Option<String>>,
    mapping: serde_json::Value,
    vault: Option<&dyn RrnVault>,
) -> ParsedEmployeeImportWorkbook {
    let ctx = SheetContext {
        filename: "synthetic.xlsx",
        org: Uuid::nil(),
        vault,
    };
    let mapping: WorkbookMappingRequest = serde_json::from_value(mapping).unwrap();
    parse_workbook(&ctx, sheets, memory, &mapping).unwrap()
}

/// Everything a staged row keeps, as one text.
fn staged(parsed: &ParsedEmployeeImportWorkbook) -> String {
    (parsed.rows.iter())
        .map(|row| {
            format!(
                "{} {} {} {:?}",
                row.raw_row, row.source_metadata, row.company, row.canonical
            )
        })
        .collect()
}

#[test]
fn an_id_beside_a_label_above_the_header_is_never_the_rows_place() {
    let id = synthetic("850315", 6, 12345, true).replace('-', ".");
    for label in ["company", "workplace"] {
        let roster = sheet(
            "Synthetic",
            &[
                &[label, &id],
                &["name", "position"],
                &["Synthetic person", "Synthetic title"],
            ],
        );
        let mapping = json!({"sheets": {"Synthetic": {"header_row": 2,
            "columns": {"A": "name", "B": "position"}}}});
        let parsed = read(&[roster], &BTreeMap::new(), mapping, Some(&NoVault));
        assert_eq!(parsed.rows.len(), 1, "{label}");
        let kept = staged(&parsed);
        assert!(!kept.contains(&id[7..]), "{label}: {kept}");
        // Read as a label with nothing beside it: the sheet says so.
        assert!(
            (parsed.notes.iter()).any(|n| n.reason == format!("file_{label}_missing")),
            "{label}"
        );
    }
}

#[test]
fn an_id_typed_with_any_separator_never_reaches_a_staged_row_of_another_field() {
    let id = synthetic("850315", 6, 12345, true).replace('-', "");
    let (birth, rest) = id.split_at(6);
    let wide: String = (id.chars())
        .map(|c| char::from_u32(0xFF10 + c.to_digit(10).unwrap()).unwrap())
        .collect();
    // The Hangul letter used as a dash, from its code point: this file holds no Korean text.
    let letter = char::from_u32(0x3161).unwrap().to_string();
    for cell in [".", "/", "_", letter.as_str(), " . "]
        .map(|separator| format!("{birth}{separator}{rest}"))
        .into_iter()
        .chain([wide.clone()])
    {
        // A person mapped the column to an ordinary field, and a second company column the
        // catalogue reads holds the number too: the sheet is staged.
        let roster = sheet(
            "Synthetic",
            &[
                &["name", "position", "company", "company"],
                &["Synthetic person", &cell, &cell, &wide],
            ],
        );
        let mapping = json!({"sheets": {"Synthetic": {"header_row": 1,
            "columns": {"A": "name", "B": "position", "C": "company", "D": null}}}});
        let parsed = read(&[roster], &BTreeMap::new(), mapping, Some(&NoVault));
        assert_eq!(parsed.rows.len(), 1, "{cell}");
        let kept = staged(&parsed);
        for digits in [rest, &wide[wide.char_indices().nth(6).unwrap().0..]] {
            assert!(!kept.contains(digits), "{cell:?} was staged: {kept}");
        }
    }
}

/// What this tenant remembers: label → target, and the sheets a person confirmed.
fn memory(labels: &[(&str, &str)], confirmed: &[&str]) -> BTreeMap<String, Option<String>> {
    (labels.iter())
        .map(|(label, target)| (memory_key(label), Some((*target).to_owned())))
        .chain(
            (confirmed.iter())
                .map(|name| (sheet_memory_key(name), Some(SHEET_CONFIRMED.to_owned()))),
        )
        .collect()
}

fn waits(parsed: &ParsedEmployeeImportWorkbook, at: usize) -> bool {
    parsed.shown[at]["status"] == "needs_mapping" && parsed.shown[at]["needs_confirmation"] == true
}

#[test]
fn a_registration_number_header_holding_personal_numbers_is_not_read_as_the_business_one() {
    let (citizen, alien) = (
        synthetic("900101", 1, 2345, true),
        synthetic("850315", 6, 1234, true),
    );
    for alias in console_hr_domain::import::classification::target_header_aliases("company_brn") {
        let roster = sheet(
            "Synthetic",
            &[&["name", alias], &["One", &citizen], &["Two", &alien]],
        );
        // This tenant read the label as the business number before, on this very sheet.
        let remembered = memory(&[(alias, "company_brn")], &["Synthetic"]);
        let parsed = read(
            std::slice::from_ref(&roster),
            &remembered,
            json!({}),
            Some(&NoVault),
        );
        let column = &parsed.shown[0]["columns"][1];
        assert_eq!(
            (&column["target"], &column["source"]),
            (&json!("rrn"), &json!("values")),
            "{alias}"
        );
        assert!(waits(&parsed, 0), "{alias}");
        assert!(
            parsed.rows.is_empty() && parsed.identities.is_empty(),
            "{alias}"
        );
        // A person who maps it to the business number anyway keeps none of the numbers.
        let mapping = json!({"sheets": {"Synthetic": {"header_row": 1, "columns": {"A": "name", "B": "company_brn"}}}});
        let parsed = read(&[roster], &BTreeMap::new(), mapping, Some(&NoVault));
        assert_eq!(parsed.rows.len(), 2);
        // Each row says a value of the column was dropped, never what it was.
        for row in &parsed.rows {
            assert_eq!(
                row.source_metadata["dropped_restricted_columns"]
                    .as_array()
                    .map(Vec::len),
                Some(1)
            );
        }
        let kept = staged(&parsed);
        assert!(
            !kept.contains(&citizen[7..]) && !kept.contains(&alien[7..]),
            "{alias}: {kept}"
        );
    }
}

#[test]
fn a_sheet_a_person_mapped_is_remembered_as_confirmed_and_a_waiting_one_is_not() {
    let roster = sheet(
        "Synthetic",
        &[
            &["name", "position"],
            &["Synthetic person", "Synthetic title"],
        ],
    );
    let mapping = json!({"sheets": {"Synthetic": {"header_row": 1, "columns": {"A": "name", "B": "position"}}}});
    let parsed = read(
        std::slice::from_ref(&roster),
        &BTreeMap::new(),
        mapping,
        Some(&NoVault),
    );
    assert_eq!(parsed.rows.len(), 1);
    assert_eq!(
        parsed.remembered.first(),
        Some(&(
            sheet_memory_key("Synthetic"),
            Some(SHEET_CONFIRMED.to_owned())
        ))
    );
    let waiting = read(&[roster], &BTreeMap::new(), json!({}), Some(&NoVault));
    assert!(waits(&waiting, 0));
    assert!(
        waiting
            .remembered
            .iter()
            .all(|(key, _)| *key != sheet_memory_key("Synthetic"))
    );
}

#[test]
fn a_sheet_a_person_confirmed_before_is_read_without_a_click() {
    let roster = sheet(
        "Synthetic",
        &[
            &["name", "position", "hire_date"],
            &["Synthetic person", "Synthetic title", "2024-03-04"],
        ],
    );
    let parsed = read(
        std::slice::from_ref(&roster),
        &memory(&[], &["Synthetic"]),
        json!({}),
        Some(&NoVault),
    );
    assert!(!waits(&parsed, 0), "{}", parsed.shown[0]);
    assert_eq!(parsed.rows.len(), 1);
    assert!(
        parsed
            .notes
            .iter()
            .all(|n| n.reason != "sheet_needs_mapping")
    );
    // The same layout under a name no person confirmed is asked once.
    let parsed = read(
        &[roster],
        &memory(&[], &["Another"]),
        json!({}),
        Some(&NoVault),
    );
    assert!(waits(&parsed, 0));
    assert!(parsed.rows.is_empty());
}

#[test]
fn a_registration_number_is_read_without_a_click_only_where_a_person_mapped_it_and_every_value_seals()
 {
    let (citizen, alien) = (
        synthetic("900101", 1, 2345, true),
        synthetic("850315", 6, 1234, true),
    );
    let wrong = synthetic("850315", 6, 1234, false);
    for label in ["rrn", "Foreigner registration number"] {
        let roster = |second: &str| {
            sheet(
                "Synthetic",
                &[&["name", label], &["One", &citizen], &["Two", second]],
            )
        };
        // Only the catalogue named it, on a sheet a person confirmed: it waits, whatever the values.
        let parsed = read(
            &[roster(&alien)],
            &memory(&[], &["Synthetic"]),
            json!({}),
            Some(&NoVault),
        );
        assert!(waits(&parsed, 0), "{label}");
        assert!(parsed.rows.is_empty() && parsed.identities.is_empty());
        // Remembered for the label there, but one value the import would not seal: it waits.
        let both = memory(&[(label, "rrn")], &["Synthetic"]);
        let parsed = read(&[roster(&wrong)], &both, json!({}), Some(&NoVault));
        assert!(waits(&parsed, 0), "{label}");
        assert!(parsed.rows.is_empty() && parsed.identities.is_empty());
        // Remembered on a sheet nobody confirmed: it waits.
        let parsed = read(
            &[roster(&alien)],
            &memory(&[(label, "rrn")], &[]),
            json!({}),
            Some(&NoVault),
        );
        assert!(waits(&parsed, 0), "{label}");
        // Remembered there, every value sealable: read at once, each number sealed.
        let parsed = read(
            &[roster(&alien)],
            &both,
            json!({}),
            Some(&crate::import::sheet::tests::Mirror),
        );
        assert!(!waits(&parsed, 0), "{label}: {}", parsed.shown[0]);
        assert_eq!(
            (parsed.rows.len(), parsed.identities.len()),
            (2, 2),
            "{label}"
        );
    }
}

#[test]
fn a_remembered_mapping_never_reads_another_sheet_nobody_opened() {
    let alien = synthetic("850315", 6, 1234, true);
    let layout = |name: &str| {
        sheet(
            name,
            &[
                &["Who", "Ref", "Role"],
                &["Synthetic person", &alien, "Synthetic title"],
            ],
        )
    };
    let labels = [("Who", "name"), ("Ref", "rrn"), ("Role", "position")];
    let sheets = [layout("Synthetic"), layout("Second")];
    for (remembered, mapping) in [
        // The first sheet confirmed on an earlier file.
        (memory(&labels, &["Synthetic"]), json!({})),
        // The first sheet confirmed in this upload.
        (
            memory(&labels, &[]),
            json!({"sheets": {"Synthetic": {"header_row": 1,
            "columns": {"A": "name", "B": "rrn", "C": "position"}}}}),
        ),
    ] {
        let parsed = read(
            &sheets,
            &remembered,
            mapping,
            Some(&crate::import::sheet::tests::Mirror),
        );
        assert!(!waits(&parsed, 0), "{}", parsed.shown[0]);
        assert!(waits(&parsed, 1), "{}", parsed.shown[1]);
        assert_eq!(parsed.shown[1]["columns"][1]["source"], "remembered");
        assert!(
            parsed
                .rows
                .iter()
                .all(|row| row.source_sheet == "Synthetic")
        );
        assert_eq!((parsed.rows.len(), parsed.identities.len()), (1, 1));
        assert!(
            parsed
                .remembered
                .iter()
                .all(|(key, _)| *key != sheet_memory_key("Second"))
        );
    }
}
