//! IMPORT-2 (decisions #25): one detected sheet → staged rows. Only mapped
//! sheets yield rows; a sheet that needs mapping yields its report and no
//! cell. Every target is read from the column the mapping names (never from
//! a same-named header elsewhere); restricted and resident registration
//! number cells are dropped before the raw row exists, and an RRN column is
//! sealed through the vault into a staged identity (no vault: dropped, the
//! sheet says so, and the dry run refuses the run).

use std::collections::{BTreeMap, BTreeSet};

use console_hr_domain::import::classification::{
    employee_import_column_classification, is_dropped_employee_import_header,
    normalize_header_label,
};
use console_hr_domain::import::detect::ColumnPlan;
use console_hr_domain::import::facts::{STAGED_FACTS, read_staged};
use console_hr_domain::import::grid::{Cell, GridRow, GridSheet, cell_ref, column_letter};
use console_hr_domain::import::review::Note;
use console_hr_domain::import::roster_cells::{import_phone, is_summary_row};
use console_hr_domain::import::rrn::is_rrn_value;
use console_hr_domain::import::rrn_value::{RrnVault, SealedRrn};

use crate::import::sheet_canonical::{DECIMAL_TARGETS, Targets, canonical};
use crate::import::sheet_identity::extract_row_identity;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::import::canonical::normalized_decimal_text;
use crate::import::header::allowed_column_target;
use crate::import::parsed::{ImportRowStatus, ParsedEmployeeImportRow};
use crate::import::persist::persistable_import_row;
use crate::import::types::EmployeeImportColumn;

/// A sealed resident registration number waiting in `data_import_row_identities`.
#[derive(Debug, Clone)]
pub struct StagedIdentity {
    pub source_key: String,
    pub sealed: SealedRrn,
    pub id_type: Option<String>,
}

/// What one mapped sheet yields.
#[derive(Debug, Default)]
pub struct SheetRows {
    pub rows: Vec<ParsedEmployeeImportRow>,
    pub columns: Vec<EmployeeImportColumn>,
    pub identities: Vec<StagedIdentity>,
    pub notes: Vec<Note>,
    /// W12: `(source_key, E.164)` of the rows with a mobile phone.
    pub phones: Vec<(String, String)>,
    /// The rows' home address, personal email and note, staged apart like the phone.
    pub staged_facts: Vec<crate::import::staged_facts::StagedFact>,
    /// The legal entity and workplace the sheet names above its header, null without either.
    pub place: Value,
}

/// Where the cells of one row come from.
pub struct SheetContext<'a> {
    pub filename: &'a str,
    pub org: Uuid,
    pub vault: Option<&'a dyn RrnVault>,
}

pub fn cell_json(cell: Option<&Cell>) -> Value {
    match cell {
        None => Value::Null,
        Some(Cell::Text(text)) if text.trim().is_empty() => Value::Null,
        Some(Cell::Text(text)) => json!(text.trim()),
        Some(Cell::Int(v)) => json!(v),
        Some(Cell::Float(v)) if v.fract() == 0.0 && v.abs() < 9.0e15 => json!(*v as i64),
        Some(Cell::Float(v)) => json!(v),
        Some(Cell::Bool(v)) => json!(v),
    }
}

/// The raw-row key of each column: its normalised label, made unique.
fn keys(columns: &[ColumnPlan]) -> Vec<String> {
    let mut seen = BTreeSet::new();
    columns
        .iter()
        .map(|c| {
            let label = normalize_header_label(&c.label);
            let key = if label.is_empty() || seen.contains(&label) {
                format!("{label}@{}", column_letter(c.column))
            } else {
                label
            };
            seen.insert(key.clone());
            key
        })
        .collect()
}

fn column(plan: &ColumnPlan, key: &str, sheet: &GridSheet) -> EmployeeImportColumn {
    let classification = employee_import_column_classification(key, plan.target);
    EmployeeImportColumn {
        source_header: plan.label.trim().to_owned(),
        normalized_header: key.to_owned(),
        column: Some(column_letter(plan.column)),
        hidden: sheet.hidden_columns.binary_search(&plan.column).is_ok(),
        target: plan.target.map(ToOwned::to_owned),
        preview_allowed: classification == "canonical" || classification == "retained",
        classification: classification.to_owned(),
        notice: None,
    }
}

/// The rows of a mapped sheet (`header_row` 0-based).
pub fn sheet_rows(
    ctx: &SheetContext<'_>,
    sheet: &GridSheet,
    header_row: u32,
    plans: &[ColumnPlan],
    source: &str,
    two_digit_year_base: Option<time::Date>,
) -> SheetRows {
    let plans: Vec<ColumnPlan> = plans
        .iter()
        .map(|plan| ColumnPlan {
            target: plan
                .target
                .filter(|target| allowed_column_target(&plan.label, target)),
            ..plan.clone()
        })
        .collect();
    let keys = keys(&plans);
    let columns: Vec<EmployeeImportColumn> = plans
        .iter()
        .zip(&keys)
        .map(|(p, k)| column(p, k, sheet))
        .collect();
    let restricted: BTreeSet<&str> = columns
        .iter()
        .filter(|c| {
            c.classification == "restricted"
                || is_dropped_employee_import_header(&c.normalized_header)
        })
        .map(|c| c.normalized_header.as_str())
        .collect();
    let targets = Targets(&plans);
    let mut out = SheetRows {
        columns: columns.clone(),
        ..SheetRows::default()
    };
    let note = |reason: &'static str, row: Option<i32>, cell: Option<String>| Note {
        reason,
        blocking: false,
        sheet: sheet.name.clone(),
        row,
        cell,
        rows: 1,
    };
    let place = crate::import::sheet_place::SheetPlace::read(
        sheet,
        header_row,
        (
            targets.column("company").is_some(),
            targets.column("workplace").is_some(),
        ),
        &mut out.notes,
    );
    let (company, workplace) = (&place.company, &place.workplace);
    if company.is_some() || workplace.is_some() {
        let text = |value: &Option<(String, String)>| value.as_ref().map(|(text, _)| text.clone());
        out.place = json!({ "company": text(company), "workplace": text(workplace) });
    }
    let mut unavailable = false;
    for row in sheet
        .rows
        .iter()
        .filter(|r| r.index > header_row && !r.is_blank())
    {
        let source_row = i32::try_from(row.index + 1).unwrap_or(i32::MAX);
        let (raw_row, dropped) = persistable_import_row(
            &keys,
            |i| cell_json(plans.get(i).and_then(|p| row.get(p.column))),
            |key| restricted.contains(key),
        );
        // W12: a totals / footer row ("Total | 300 people" in Korean) is kept, never a person.
        let summary = is_summary_row(row, targets.column("name"), targets.column("hire_date"));
        if summary {
            out.notes
                .push(note("summary_row_skipped", Some(source_row), None));
        }
        let name = targets.text(row, "name").filter(|_| !summary);
        let source_key = format!(
            "filename:{}|sheet:{}|row:{source_row}",
            ctx.filename, sheet.name
        );
        if let (Some(_), Some(column)) = (&name, targets.column("phone"))
            && let Some(text) = targets.text(row, "phone")
        {
            match import_phone(&text) {
                Some(phone) => out.phones.push((source_key.clone(), phone)),
                None => {
                    let at = cell_ref(column, row.index);
                    out.notes
                        .push(note("phone_invalid", Some(source_row), Some(at)));
                }
            }
        }
        // A registration number typed in another field is never read as that field: said, not shown.
        let misplaced = (plans.iter())
            .filter(|p| name.is_some() && p.target.is_some_and(|t| !matches!(t, "rrn" | "name")))
            .filter(|p| is_rrn_value(&row.text(p.column)));
        for plan in misplaced {
            let at = cell_ref(plan.column, row.index);
            out.notes
                .push(note("fact_invalid", Some(source_row), Some(at)));
        }
        if name.is_some() {
            for target in STAGED_FACTS {
                let cell = match (targets.column(target), targets.text(row, target)) {
                    (Some(column), Some(text)) => Some((column, text)),
                    _ if target == "emergency_contacts" => contact_columns(&targets, row),
                    _ => None,
                };
                let Some((column, text)) = cell else {
                    continue;
                };
                match staged_value(target, &text) {
                    Some(value) => {
                        out.staged_facts
                            .push((source_key.clone(), target.to_owned(), value))
                    }
                    // A cell that does not read is left out and named by its place, never its text.
                    None => out.notes.push(note(
                        "fact_invalid",
                        Some(source_row),
                        Some(cell_ref(column, row.index)),
                    )),
                }
            }
        }
        let mut cells: BTreeMap<&str, String> = plans
            .iter()
            .filter_map(|p| Some((p.target?, p.column)))
            .filter(|(_, c)| row.get(*c).is_some())
            .map(|(t, c)| (t, cell_ref(c, row.index)))
            .collect();
        place.cells(&mut cells);
        let formal = crate::import::sheet_company::formal(row, &plans, targets.column("company"));
        let extracted = extract_row_identity(
            ctx,
            &sheet.name,
            row.index,
            source_row,
            &source_key,
            name.is_some(),
            targets.text(row, "id_type"),
            targets
                .column("rrn")
                .and_then(|c| row.get(c).map(|cell| (c, cell))),
            &mut unavailable,
            &mut out,
        );
        // A number column's cell that is not a number is left out and said so,
        // never read as zero and never a reason to refuse the person.
        for target in DECIMAL_TARGETS {
            if targets
                .text(row, target)
                .is_some_and(|text| normalized_decimal_text(&text).is_none())
            {
                let at = cells.get(target).cloned();
                out.notes.push(note("number_invalid", Some(source_row), at));
            }
        }
        // r3:hire-01: the legal entity text is the file's own legal entity
        // column or nothing; never the sheet's name. The apply derives the
        // person's legal entity from the workplace the plan places them at
        // (`company`), else "legal entity undetermined".
        // A sheet that labels its legal entity above the header gives it to every row.
        let (company, company_source) = match (targets.text(row, "company"), &place.company) {
            (Some(text), _) => (text, "mapped_column"),
            (None, Some((text, _))) => (text.clone(), "file_label"),
            (None, None) => (String::new(), "none"),
        };
        out.rows.push(ParsedEmployeeImportRow {
            company,
            canonical: name.as_ref().map(|_| {
                let mut fields = canonical(row, &targets, extracted, two_digit_year_base);
                if let Some((text, _)) = &place.workplace {
                    fields.workplace = Some(text.clone());
                }
                fields
            }),
            row_status: if name.is_some() { ImportRowStatus::Candidate } else { ImportRowStatus::Preserved },
            name,
            source_filename: ctx.filename.to_owned(),
            source_sheet: sheet.name.clone(),
            source_row,
            source_key,
            raw_row,
            source_metadata: json!({
                "filename": ctx.filename,
                "sheet": sheet.name,
                "row": source_row,
                "source_key_kind": "filename_sheet_row",
                "header_row": header_row + 1,
                "header_normalization": "trim_remove_whitespace_for_storage_schema_catalog_for_matching",
                "mapping_source": source,
                "company_source": company_source,
                // The sheet is one place only when a label names its workplace.
                "place_source": place.workplace.is_some().then_some("file"),
                "company_column": targets.0.iter().find(|c| c.target == Some("company")).map(|c| c.label.as_str()),
                // A registered name beside the mapped short one: setup creates under it.
                "company_formal": formal.map(|f| json!({
                    "text": f.text,
                    "column": f.label,
                    "cell": cell_ref(f.column, row.index),
                    "short": f.alias,
                })),
                "dropped_restricted_columns": dropped,
                "cells": cells,
            }),
        });
    }
    out
}

#[cfg(test)]
#[path = "sheet_mapped_tests.rs"]
mod mapped_tests;
#[cfg(test)]
#[path = "sheet_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "sheet_w12_tests.rs"]
mod w12_tests;

/// A staged fact cell in the form the record keeps: an address through the register's
/// own address check.
fn staged_value(target: &str, text: &str) -> Option<String> {
    let value = read_staged(target, text)?;
    let value = if target == "address" {
        let checked =
            crate::register_facts::normalize("address", &serde_json::Value::String(value))
                .ok()??;
        crate::import::fact_catalogs::canonical_address(&checked)?
    } else {
        value
    };
    // The stage's own bound (data_import_row_facts.value).
    (value.chars().count() <= 2000).then_some(value)
}

/// An emergency contact in three columns (name, relation, phone), read as its one cell.
fn contact_columns(targets: &Targets<'_>, row: &GridRow) -> Option<(u32, String)> {
    let (name, phone) = (
        targets.text(row, "emergency_contact_name"),
        targets.text(row, "emergency_contact_phone"),
    );
    let column = (targets.column("emergency_contact_name"))
        .or_else(|| targets.column("emergency_contact_phone"))?;
    (name.is_some() || phone.is_some()).then(|| {
        let relation = targets
            .text(row, "emergency_contact_relation")
            .unwrap_or_default();
        (
            column,
            format!(
                "{}/{relation}/{}",
                name.unwrap_or_default(),
                phone.unwrap_or_default()
            ),
        )
    })
}
