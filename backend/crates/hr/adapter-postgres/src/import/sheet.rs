//! IMPORT-2 (decisions #25): one detected sheet → staged rows. Only mapped
//! sheets yield rows; a sheet that needs mapping yields its report and no
//! cell. Every target is read from the column the mapping names (never from
//! a same-named header elsewhere); restricted and resident registration
//! number cells are dropped before the raw row exists, and an RRN column is
//! sealed through the vault into a staged identity (no vault: dropped, the
//! sheet says so, and the dry run refuses the run).

use std::collections::{BTreeMap, BTreeSet};

use console_hr_domain::import::cells::read_two_digit_year;
use console_hr_domain::import::classification::{
    employee_import_column_classification, is_dropped_employee_import_header,
    normalize_header_label,
};
use console_hr_domain::import::detect::ColumnPlan;
use console_hr_domain::import::grid::{Cell, GridRow, GridSheet, cell_ref, column_letter};
use console_hr_domain::import::normalize::employee_number;
use console_hr_domain::import::review::Note;
use console_hr_domain::import::roster_cells::{import_phone, is_summary_row};
use console_hr_domain::import::rrn::is_rrn_value;
use console_hr_domain::import::rrn_value::{RrnVault, SealedRrn};
use console_hr_domain::import::sex::sex_of_text;

use crate::import::sheet_identity::{ExtractedIdentity, extract_row_identity};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::import::canonical::normalized_decimal_text;
use crate::import::header::allowed_column_target;
use crate::import::parsed::{EmployeeCanonicalFields, ImportRowStatus, ParsedEmployeeImportRow};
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

struct Targets<'a>(&'a [ColumnPlan]);

impl Targets<'_> {
    fn column(&self, target: &str) -> Option<u32> {
        self.0
            .iter()
            .find(|c| c.target == Some(target))
            .map(|c| c.column)
    }

    fn text(&self, row: &GridRow, target: &str) -> Option<String> {
        let text = row.text(self.column(target)?);
        (!text.is_empty() && !is_rrn_value(&text)).then_some(text)
    }
}

/// The targets read as decimals (leave balances; days and hours of the period).
const DECIMAL_TARGETS: [&str; 8] = [
    "leave_accrued",
    "leave_used",
    "leave_remaining",
    "work_days",
    "regular_hours",
    "overtime_hours",
    "night_hours",
    "holiday_hours",
];

fn canonical(
    row: &GridRow,
    t: &Targets<'_>,
    id: ExtractedIdentity,
    two_digit_year_base: Option<time::Date>,
) -> EmployeeCanonicalFields {
    let text = |target: &str| t.text(row, target);
    let decimal = |target: &str| text(target).and_then(|v| normalized_decimal_text(&v));
    // A two-digit year reads only against the base date the operator approved; else it stays a question.
    let date = |target: &str| {
        text(target).map(|v| {
            two_digit_year_base
                .and_then(|base| read_two_digit_year(&v, base))
                .map_or(v, |day| day.to_string())
        })
    };
    let exit_date = date("exit_date");
    EmployeeCanonicalFields {
        place_targets_split: true,
        company_brn: text("company_brn"),
        employee_number: text("employee_number").and_then(|v| employee_number(&v)),
        org_unit: text("org_unit"),
        job: text("job"),
        position: text("position"),
        workplace: text("workplace"),
        worksite_name: text("worksite_name"),
        worksite_address: text("worksite_address"),
        hire_date: date("hire_date"),
        employment_status: if exit_date.is_some() {
            "EXITED"
        } else {
            "ACTIVE"
        }
        .to_owned(),
        exit_date,
        birth_date: text("birth_date"),
        // Intentional policy: derive sex from the 7th digit (odd = MALE, even = FEMALE) when omitted.
        sex: text("sex")
            .as_deref()
            .and_then(sex_of_text)
            .or(id.rrn_sex.as_deref())
            .map(str::to_owned),
        contract_end_date: text("contract_end_date"),
        probation_end_date: text("probation_end_date"),
        employment_type: text("employment_type"),
        leave_accrued: decimal("leave_accrued"),
        leave_used: decimal("leave_used"),
        leave_remaining: decimal("leave_remaining"),
        work_days: decimal("work_days"),
        regular_hours: decimal("regular_hours"),
        overtime_hours: decimal("overtime_hours"),
        night_hours: decimal("night_hours"),
        holiday_hours: decimal("holiday_hours"),
        status: text("employment_status"),
        leave_start_date: text("leave_start_date"),
        leave_type: text("leave_type"),
        leave_return_date: text("leave_return_date"),
        id_type: id.id_type_stored,
        inferred_id_type: id.inferred_id_type,
        rrn_validation_error: id.rrn_validation_error,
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
        let mut cells: BTreeMap<&str, String> = plans
            .iter()
            .filter_map(|p| Some((p.target?, p.column)))
            .filter(|(_, c)| row.get(*c).is_some())
            .map(|(t, c)| (t, cell_ref(c, row.index)))
            .collect();
        place.cells(&mut cells);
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
                "place_source": place.any().then_some("file"),
                "company_column": targets.0.iter().find(|c| c.target == Some("company")).map(|c| c.label.as_str()),
                "dropped_restricted_columns": dropped,
                "cells": cells,
            }),
        });
    }
    out
}

#[cfg(test)]
#[path = "sheet_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "sheet_w12_tests.rs"]
mod w12_tests;
