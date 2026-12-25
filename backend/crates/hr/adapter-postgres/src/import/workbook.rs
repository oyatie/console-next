//! IMPORT-2 (decisions #25): a whole workbook of any layout → the staged
//! run. Every sheet is detected on its own (operator mapping, remembered
//! labels, catalog); mapped sheets give rows, the others give a report and a
//! blocking "needs review" item, never an error and never a guess.

use std::collections::BTreeMap;

use console_hr_domain::import::detect::{
    MappingSource, SheetDetection, WorkbookMappingRequest, detect, memory_key,
};
use console_hr_domain::import::exit_day::{self, ExitColumns, ExitDay};
use console_hr_domain::import::form::{Unread, own_sheet, read_marker, without_own_lines};
use console_hr_domain::import::grid::GridSheet;
use console_hr_domain::import::review::Note;
use console_hr_domain::import::roster_cells::{SHEET_CONFIRMED, sheet_memory_key};

use serde_json::Value;

use crate::HrError;
use crate::import::exit_question::{ExitQuestion, exit_columns};
use crate::import::header::{allowed_column_target, reject_rrn_label};
use crate::import::parsed::ParsedEmployeeImportWorkbook;
use crate::import::sheet::{SheetContext, sheet_rows};

fn unprocessable(code: &'static str, message: String) -> HrError {
    HrError {
        errors: None,
        status: http::StatusCode::UNPROCESSABLE_ENTITY,
        code,
        message,
        refusals: None,
    }
}

/// The operator's `mapping` field of the upload (absent: detect everything).
///
/// # Errors
/// 422 `mapping_invalid` for JSON that is not a workbook mapping.
pub fn mapping_request(text: Option<&str>) -> Result<WorkbookMappingRequest, HrError> {
    match text.map(str::trim).filter(|t| !t.is_empty()) {
        None => Ok(WorkbookMappingRequest::default()),
        Some(text) => serde_json::from_str(text).map_err(|_| {
            unprocessable(
                "mapping_invalid",
                "the mapping is not a workbook mapping".into(),
            )
        }),
    }
}

/// The run's rows, columns, identities, notes and sheet reports.
///
/// # Errors
/// 422 for a sheet name carrying an RRN, a mapping that names no sheet of
/// the workbook, or a sheet mapping that cannot apply (`mapping_*`).
pub fn parse_workbook(
    ctx: &SheetContext<'_>,
    sheets: &[GridSheet],
    memory: &BTreeMap<String, Option<String>>,
    mapping: &WorkbookMappingRequest,
) -> Result<ParsedEmployeeImportWorkbook, HrError> {
    if let Some(name) = mapping
        .sheets
        .keys()
        .find(|name| !sheets.iter().any(|s| &s.name == *name))
    {
        return Err(unprocessable(
            "mapping_unknown_sheet",
            format!("the mapping names no sheet of the workbook: {name}"),
        ));
    }
    let mut parsed = ParsedEmployeeImportWorkbook::default();
    let mut columns = BTreeMap::new();
    let form = read_marker(sheets);
    for sheet in sheets {
        reject_rrn_label(
            &sheet.name,
            "workbook sheet names must not contain a resident registration number",
        )?;
        // The sheets our form adds around its roster are never rosters. What else stands on one is
        // named, and read once the operator asks for the sheet.
        let own = own_sheet(form.as_ref(), sheet);
        let asked = (mapping.sheets.get(&sheet.name))
            .is_some_and(|m| m.skip == Some(false) || m.header_row.is_some());
        let without_ours;
        let sheet = match own {
            Some(Unread { rows: 0, .. }) => continue,
            Some(Unread { rows, first }) if !asked => {
                parsed.notes.push(Note {
                    reason: "form_rows_unread",
                    blocking: false,
                    sheet: sheet.name.clone(),
                    row: first.and_then(|row| i32::try_from(row).ok()),
                    cell: None,
                    rows,
                });
                let mut report = sheet_report(sheet, &SheetDetection::Skipped, rows, false, None);
                report["source"] = "form".into();
                parsed.sheets.push(report.clone());
                parsed.shown.push(report);
                continue;
            }
            Some(_) => {
                without_ours = without_own_lines(sheet);
                &without_ours
            }
            None => sheet,
        };
        // W12: a sheet skipped once is skipped again (by name) until the
        // operator sends `skip: false` or maps it (header row or columns):
        // a remembered skip never hides a sheet someone is mapping. An
        // explicit choice, or an import that lifts a remembered skip, is
        // remembered.
        let operator = mapping.sheets.get(&sheet.name);
        let two_digit_year_base = operator
            .and_then(|m| m.two_digit_year_base.as_deref())
            .map(|text| {
                console_hr_domain::text::parse_yyyy_mm_dd(text)
                    .ok()
                    .filter(|base| *base <= crate::clock::today_kst())
                    .ok_or_else(|| {
                        unprocessable(
                            "mapping_invalid",
                            format!(
                                "sheet {}: the two-digit-year base date is a YYYY-MM-DD day no later than today",
                                sheet.name
                            ),
                        )
                    })
            })
            .transpose()?
            // Without one, two-digit years read against the upload day; a near coming day stays a question.
            .or_else(|| Some(crate::clock::today_kst()));
        let memo = sheet_memory_key(&sheet.name);
        let was_skipped = memory.get(&memo).and_then(Option::as_deref) == Some("skip");
        let mapped = operator.is_some_and(|m| m.header_row.is_some() || !m.columns.is_empty());
        let chosen = operator.and_then(|m| m.skip).or(mapped.then_some(false));
        // The sheet's own answer goes before its labels, once its reading is known.
        let answer_at = parsed.remembered.len();
        let remembered_skip = chosen.is_none() && was_skipped;
        let by_form = form
            .as_ref()
            .filter(|_| !mapped)
            .and_then(|f| f.detect(sheet));
        let detection = if remembered_skip {
            SheetDetection::Skipped
        } else if let Some(found) = by_form {
            found
        } else {
            detect(sheet, memory, operator).map_err(|error| {
                unprocessable(error.code(), format!("sheet {}: {error:?}", sheet.name))
            })?
        };
        let mut rows = 0;
        let mut place = Value::Null;
        let mut unconfirmed = false;
        let (mut exits, mut asked) = (ExitColumns::default(), None);
        match &detection {
            SheetDetection::Mapped {
                header_row,
                columns: plans,
            } => {
                // Require a person's mapping before staging any cells or calling the vault; our own
                // form, its header exactly as the marker wrote it, is mapped by its keys already.
                unconfirmed = plans.iter().any(|c| {
                    c.target.is_some()
                        && !matches!(c.source, MappingSource::Operator | MappingSource::Form)
                });
                // Which day an exit column holds is asked once, and remembered under its heading.
                let given = operator.map(|m| m.exit_day.clone()).unwrap_or_default();
                exits = ExitColumns::of(plans, &given, |label| {
                    let key = exit_day::exit_day_memory_key(label);
                    let above = parsed
                        .remembered
                        .iter()
                        .rev()
                        .find(|(kept, _)| *kept == key);
                    let kept = above
                        .map(|(_, answer)| answer)
                        .or_else(|| memory.get(&key))?;
                    ExitDay::from_code(kept.as_deref()?)
                });
                asked = ExitQuestion::of(sheet, *header_row, plans, &exits, two_digit_year_base);
                unconfirmed |= asked.as_ref().is_some_and(|q| q.answer.is_none());
                if unconfirmed {
                    rows = sheet
                        .rows
                        .iter()
                        .filter(|row| row.index > *header_row && !row.is_blank())
                        .count();
                    parsed.notes.push(Note {
                        reason: "sheet_needs_mapping",
                        blocking: true,
                        sheet: sheet.name.clone(),
                        row: None,
                        cell: None,
                        rows: 1,
                    });
                } else {
                    let source = if plans.iter().any(|c| c.source == MappingSource::Operator) {
                        "operator"
                    } else if plans.iter().any(|c| c.source == MappingSource::Form) {
                        "form"
                    } else if plans.iter().any(|c| c.source == MappingSource::Remembered) {
                        "remembered"
                    } else {
                        "catalog"
                    };
                    let dates = (two_digit_year_base, &exits);
                    let out = sheet_rows(ctx, sheet, *header_row, plans, source, dates);
                    (parsed.remembered).extend(exit_day::answers(plans, &given));
                    rows = out.rows.len();
                    place = out.place;
                    for column in out.columns {
                        columns
                            .entry(column.normalized_header.clone())
                            .or_insert(column);
                    }
                    parsed.rows.extend(out.rows);
                    parsed.identities.extend(out.identities);
                    parsed.phones.extend(out.phones);
                    parsed.staged_facts.extend(out.staged_facts);
                    parsed.notes.extend(out.notes);
                    parsed.remembered.extend(
                        plans
                            .iter()
                            .filter(|c| {
                                c.source == MappingSource::Operator
                                    && !c.label.trim().is_empty()
                                    && c.target.is_none_or(|target| {
                                        allowed_column_target(&c.label, target)
                                    })
                            })
                            .map(|c| (memory_key(&c.label), c.target.map(ToOwned::to_owned))),
                    );
                }
            }
            SheetDetection::NeedsMapping { .. } => parsed.notes.push(Note {
                reason: "sheet_needs_mapping",
                blocking: true,
                sheet: sheet.name.clone(),
                row: None,
                cell: None,
                rows: 1,
            }),
            SheetDetection::Empty | SheetDetection::Skipped => {}
        }
        let answer = match chosen {
            Some(true) => Some("skip"),
            Some(false) if mapped && !unconfirmed => Some(SHEET_CONFIRMED),
            Some(false) if was_skipped || operator.and_then(|m| m.skip).is_some() => Some("import"),
            _ => None,
        };
        if let Some(answer) = answer {
            (parsed.remembered).insert(answer_at, (memo.clone(), Some(answer.into())));
        }
        let mut stored = sheet_report(sheet, &detection, rows, false, two_digit_year_base);
        let mut shown = sheet_report(sheet, &detection, rows, true, two_digit_year_base);
        if !place.is_null() {
            shown["place"] = place;
        }
        if unconfirmed {
            stored["status"] = "needs_mapping".into();
            stored["needs_confirmation"] = true.into();
            shown["status"] = "needs_mapping".into();
            shown["needs_confirmation"] = true.into();
        }
        if !exits.0.is_empty() {
            stored["exit_columns"] = exit_columns(&exits);
            shown["exit_columns"] = exit_columns(&exits);
        }
        if let Some(question) = asked {
            shown["exit_day"] = question.report();
        }
        if remembered_skip {
            stored["source"] = "remembered".into();
            shown["source"] = "remembered".into();
        }
        parsed.sheets.push(stored);
        parsed.shown.push(shown);
    }
    parsed.columns = columns.into_values().collect();
    parsed
        .remembered
        .retain(|(key, _)| (1..=100).contains(&key.chars().count()));
    Ok(parsed)
}

#[cfg(test)]
#[path = "workbook_confirmation_tests.rs"]
mod confirmation_tests;

#[cfg(test)]
#[path = "workbook_place_tests.rs"]
mod place_tests;

#[cfg(test)]
#[path = "workbook_candidate_tests.rs"]
mod candidate_tests;

#[cfg(test)]
#[path = "workbook_year_tests.rs"]
mod year_tests;

#[cfg(test)]
#[path = "workbook_ready_tests.rs"]
mod ready_tests;

#[cfg(test)]
#[path = "workbook_own_sheet_tests.rs"]
mod own_sheet_tests;

#[cfg(test)]
#[path = "workbook_former_form_tests.rs"]
mod former_form_tests;

#[cfg(test)]
#[path = "workbook_exit_day_tests.rs"]
mod exit_day_tests;

#[path = "workbook_report.rs"]
mod report;
pub use report::sheet_report;
