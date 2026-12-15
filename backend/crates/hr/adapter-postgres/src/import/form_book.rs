// SPDX-License-Identifier: LicenseRef-Proprietary
//! The standardized import form as the server serves it: the one description in
//! the requester's language with the tenant's units, legal entities and workplaces,
//! and the workbook written from it. Every cell is a typed string (no formula), and the
//! lists live on a hidden sheet, so a unit named `=x` or `a,b` stays a name.

use console_hr_domain::import::form::{
    FormColumn, LISTS_SHEET, MARKER_SHEET, SpecLine, form_columns, form_spec, marker_rows,
};
use console_hr_domain::import::grid::column_letter;
use console_platform_authz::{Feature, Principal};
use console_platform_db::with_org_conn;
use console_platform_excel::umya_spreadsheet::{
    self, Coordinate, DataValidation, DataValidationValues, DataValidations, Pane, PaneStateValues,
    PaneValues, SheetStateValues, Workbook, Worksheet,
};
use serde::Serialize;

use crate::authz::authorize_hr_org_wide;
use crate::import::apply::active_org_units_by_name;
use crate::{HrError, HrService};

/// Rows below the header that carry the lists, formats and input help.
pub const FORM_ROWS: u32 = 5000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EmployeeImportForm {
    pub version: u32,
    pub locale: &'static str,
    pub filename: String,
    pub columns: Vec<FormColumn>,
    pub units: Vec<String>,
    pub companies: Vec<String>,
    pub workplaces: Vec<String>,
}

/// The form for `ko` (else English) with these units, legal entities and workplaces.
#[must_use]
pub fn form_for(
    ko: bool,
    units: Vec<String>,
    companies: Vec<String>,
    workplaces: Vec<String>,
) -> EmployeeImportForm {
    EmployeeImportForm {
        version: form_spec().version,
        locale: if ko { "ko" } else { "en" },
        filename: form_spec().filename.get(ko).to_owned(),
        columns: form_columns(ko),
        units,
        companies,
        workplaces,
    }
}

impl HrService {
    /// The form with the tenant's current departments, the legal entities the importer
    /// can confirm and the open workplaces, under the import's own org-wide grant.
    ///
    /// # Errors
    /// Forbidden without org-wide employee directory management; a database fault.
    pub async fn employee_import_form(
        &self,
        principal: &Principal,
        ko: bool,
    ) -> Result<EmployeeImportForm, HrError> {
        authorize_hr_org_wide(principal, Feature::EmployeeDirectoryManage)?;
        let org = principal.org_id;
        let org_uuid = *org.as_uuid();
        let (units, companies, workplaces) =
            with_org_conn::<_, _, HrError>(&self.pool, org, move |tx| {
                Box::pin(async move {
                    let units = unique(
                        active_org_units_by_name(tx)
                            .await?
                            .into_iter()
                            .flat_map(|(name, ids)| ids.into_iter().map(move |_| name.clone())),
                    );
                    let companies = unique(
                        console_entity_adapter_postgres::name_evidence::company_candidates(
                            tx, org_uuid,
                        )
                        .await
                        .map_err(|_| HrError::internal("legal entities could not be read"))?
                        .into_iter()
                        .map(|c| c.name),
                    );
                    // Every name: the importer reads a workplace within the row's legal entity first.
                    let workplaces: std::collections::BTreeSet<String> =
                        console_entity_adapter_postgres::employment_hire::open_workplaces(
                            tx.as_mut(),
                            org_uuid,
                        )
                        .await
                        .map_err(|_| HrError::internal("workplaces could not be read"))?
                        .into_iter()
                        .map(|(name, _)| name)
                        .collect();
                    Ok((units, companies, workplaces.into_iter().collect()))
                })
            })
            .await?;
        Ok(form_for(ko, units, companies, workplaces))
    }
}

/// The names that name exactly one place, sorted: a list never offers a name the
/// importer would have to ask about.
fn unique(names: impl Iterator<Item = String>) -> Vec<String> {
    let mut seen = std::collections::BTreeMap::<String, usize>::new();
    for name in names {
        *seen.entry(name).or_default() += 1;
    }
    seen.into_iter()
        .filter(|(_, n)| *n == 1)
        .map(|(name, _)| name)
        .collect()
}

fn typed(sheet: &mut Worksheet, column: u32, row: u32, text: &str) {
    sheet.cell_mut((column + 1, row)).set_value_string(text);
}

fn validation(sqref: String) -> DataValidation {
    let mut v = DataValidation::default();
    v.sequence_of_references_mut().set_sqref(sqref);
    v.set_allow_blank(true);
    v
}

/// The list a column draws from: its options, else the tenant's units, legal entities or workplaces.
fn list_of<'a>(form: &'a EmployeeImportForm, column: &'a FormColumn) -> Vec<&'a str> {
    match column.kind {
        "unit" => form.units.iter().map(String::as_str).collect(),
        "company" => form.companies.iter().map(String::as_str).collect(),
        "workplace" => form.workplaces.iter().map(String::as_str).collect(),
        _ => column.options.iter().map(|o| o.value.as_str()).collect(),
    }
}

fn roster_sheet(
    sheet: &mut Worksheet,
    form: &EmployeeImportForm,
    ko: bool,
) -> Result<Vec<Vec<String>>, HrError> {
    let spec = form_spec();
    let mut validations = DataValidations::default();
    let mut lists: Vec<Vec<String>> = Vec::new();
    for (at, column) in form.columns.iter().enumerate() {
        let x = u32::try_from(at).map_err(|_| HrError::internal("form has too many columns"))?;
        let letter = column_letter(x);
        typed(sheet, x, 1, &column.header);
        let head = sheet.style_mut((x + 1, 1));
        head.font_mut().set_bold(true);
        if column.required {
            head.font_mut().color_mut().set_argb_str("FFC00000");
        }
        let wide = column.label.chars().count() * if ko { 2 } else { 1 } + 6;
        let dimension = sheet.column_dimension_mut(&letter);
        dimension.set_width(f64::from(u32::try_from(wide.clamp(12, 40)).unwrap_or(12)));
        let cells = format!("{letter}2:{letter}{}", FORM_ROWS + 1);
        let format = match column.kind {
            // Leading zeros and hyphens survive only as text.
            "identity" | "phone" => Some("@"),
            "date" => Some("yyyy-mm-dd"),
            _ if column.key == "employee_number" => Some("@"),
            _ => None,
        };
        if let Some(code) = format {
            dimension
                .style_mut()
                .number_format_mut()
                .set_format_code(code);
        }
        let prompt = if column.kind == "date" {
            Some(&spec.date_prompt)
        } else {
            spec.columns
                .iter()
                .find(|c| c.key == column.key)
                .and_then(|c| c.prompt.as_ref())
        };
        if let Some(prompt) = prompt {
            let mut help = validation(cells.clone());
            help.set_show_input_message(true);
            help.set_prompt_title(column.label.clone());
            help.set_prompt(prompt.get(ko));
            validations.add_data_validation_list(help);
        }
        let list = list_of(form, column);
        if list.is_empty() {
            continue;
        }
        let list_column = column_letter(
            u32::try_from(lists.len()).map_err(|_| HrError::internal("too many lists"))?,
        );
        let mut pick = validation(cells);
        pick.set_type(DataValidationValues::List);
        // Departments, entities and workplaces may be named before they exist (the review queue takes them).
        pick.set_show_error_message(column.kind == "choice");
        pick.set_formula1(format!(
            "{LISTS_SHEET}!${list_column}$1:${list_column}${}",
            list.len()
        ));
        validations.add_data_validation_list(pick);
        lists.push(list.into_iter().map(ToOwned::to_owned).collect());
    }
    sheet.set_data_validations(validations);
    let mut below = Coordinate::default();
    below.set_coordinate("A2");
    let mut pane = Pane::default();
    pane.set_vertical_split(1.0)
        .set_top_left_cell(below)
        .set_active_pane(PaneValues::BottomLeft)
        .set_state(PaneStateValues::Frozen);
    if let Some(view) = sheet.sheet_views_mut().sheet_view_list_mut().first_mut() {
        view.set_pane(pane);
    }
    Ok(lists)
}

fn hidden(book: &mut Workbook, name: &str, columns: &[Vec<String>]) -> Result<(), HrError> {
    let sheet = book
        .new_sheet(name)
        .map_err(|_| HrError::internal("form sheet could not be added"))?;
    for (x, values) in columns.iter().enumerate() {
        let x = u32::try_from(x).map_err(|_| HrError::internal("form list too wide"))?;
        for (y, value) in values.iter().enumerate() {
            let y = u32::try_from(y).map_err(|_| HrError::internal("form list too long"))?;
            if !value.is_empty() {
                typed(sheet, x, y + 1, value);
            }
        }
    }
    sheet.set_state(SheetStateValues::VeryHidden);
    Ok(())
}

/// The form as an .xlsx workbook.
///
/// # Errors
/// Internal when the workbook cannot be written.
pub fn write_form(form: &EmployeeImportForm) -> Result<Vec<u8>, HrError> {
    let ko = form.locale == "ko";
    let spec = form_spec();
    let mut book = umya_spreadsheet::new_file();
    let roster = book
        .sheet_mut(0)
        .map_err(|_| HrError::internal("workbook has no sheet"))?;
    roster.set_name(spec.sheets.roster.get(ko));
    let lists = roster_sheet(roster, form, ko)?;
    let guide = book
        .new_sheet(spec.sheets.instructions.get(ko))
        .map_err(|_| HrError::internal("instructions sheet could not be added"))?;
    let lines = if ko {
        &spec.instructions.ko
    } else {
        &spec.instructions.en
    };
    // With a name list empty, the guide asks for each name as the console registers it.
    let listed = [&form.units, &form.companies, &form.workplaces]
        .iter()
        .all(|names| !names.is_empty());
    for (y, line) in lines.iter().enumerate() {
        let y = u32::try_from(y).map_err(|_| HrError::internal("too many instructions"))? + 1;
        let line = match line {
            SpecLine::Plain(line) => line,
            SpecLine::Lists { listed: line, .. } if listed => line,
            SpecLine::Lists { unlisted, .. } => unlisted,
        };
        typed(guide, 0, y, line);
        guide.style_mut((1, y)).alignment_mut().set_wrap_text(true);
    }
    guide.style_mut((1, 1)).font_mut().set_bold(true);
    guide.column_dimension_mut("A").set_width(110.0);
    hidden(&mut book, LISTS_SHEET, &lists)?;
    let marker: Vec<Vec<String>> = transpose(&marker_rows(ko));
    hidden(&mut book, MARKER_SHEET, &marker)?;
    let mut bytes = Vec::new();
    umya_spreadsheet::writer::xlsx::write_writer(&book, &mut bytes)
        .map_err(|_| HrError::internal("form workbook could not be written"))?;
    Ok(bytes)
}

/// Rows as columns, so [`hidden`] (which writes column by column) lays the marker out row by row.
fn transpose(rows: &[Vec<String>]) -> Vec<Vec<String>> {
    let width = rows.iter().map(Vec::len).max().unwrap_or(0);
    (0..width)
        .map(|x| {
            rows.iter()
                .map(|r| r.get(x).cloned().unwrap_or_default())
                .collect()
        })
        .collect()
}

#[cfg(test)]
#[path = "form_book_tests.rs"]
mod tests;
