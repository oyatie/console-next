// SPDX-License-Identifier: LicenseRef-Proprietary
//! The standardized import form as the server serves it: the one description in
//! the requester's language with the tenant's units, legal entities and workplaces,
//! and the workbook written from it. Every cell is a typed string (no formula), and the
//! lists live on a hidden sheet, so a unit named `=x` or `a,b` stays a name.

use std::sync::OnceLock;

use console_hr_domain::import::form::{
    FormColumn, LISTS_SHEET, MARKER_SHEET, cell_help, example_rows, form_columns, form_spec,
    marker_rows, marker_rows_with_reason,
};
use console_hr_domain::import::grid::column_letter;
use console_platform_authz::{Feature, Principal};
use console_platform_db::with_org_conn;
use console_platform_excel::umya_spreadsheet::{
    self, Border, Coordinate, DataValidation, DataValidationValues, DataValidations, Pane,
    PaneStateValues, PaneValues, SheetStateValues, SheetView, VerticalAlignmentValues, Workbook,
    Worksheet,
};
use console_settings_domain::{SettingKey, SettingValue};
use serde::Serialize;

use crate::authz::authorize_hr_org_wide;
use crate::import::apply::active_org_units_by_name;
use crate::import::apply_job::current_people_limit;
use crate::{HrError, HrService};

/// Rows below the header that carry the lists and the input help; the formats have no end.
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
    /// Current employees one run applies (`import.apply.max_rows`), as the guide states it.
    #[serde(skip)]
    pub people_limit: i64,
}

#[must_use]
pub fn form_filename(ko: bool) -> &'static str {
    form_spec().filename.get(ko)
}

/// The form for `ko` (else English) with these units, legal entities and workplaces.
#[must_use]
pub fn form_for(
    ko: bool,
    units: Vec<String>,
    companies: Vec<String>,
    workplaces: Vec<String>,
    people_limit: i64,
) -> EmployeeImportForm {
    EmployeeImportForm {
        version: form_spec().version,
        locale: if ko { "ko" } else { "en" },
        filename: form_filename(ko).to_owned(),
        columns: form_columns(ko),
        units,
        companies,
        workplaces,
        people_limit,
    }
}

/// The form as anyone may have it: no company's names, and the limit a tenant starts with.
#[must_use]
pub fn general_form(ko: bool) -> EmployeeImportForm {
    let limit = SettingKey::ImportApplyMaxRows.def().default;
    let limit = limit.and_then(SettingValue::as_int).unwrap_or_default();
    form_for(ko, vec![], vec![], vec![], limit)
}

/// [`general_form`] as a workbook, written once per language and process: it is served without a
/// sign-in, so a request never pays for the writing.
///
/// # Errors
/// Internal when the workbook cannot be written.
pub fn general_form_workbook(ko: bool) -> Result<&'static [u8], HrError> {
    static WRITTEN: [OnceLock<Vec<u8>>; 2] = [const { OnceLock::new() }; 2];
    let written = &WRITTEN[usize::from(ko)];
    if let Some(bytes) = written.get() {
        return Ok(bytes);
    }
    let bytes = write_form(&general_form(ko))?;
    Ok(written.get_or_init(|| bytes))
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
        let (units, companies, workplaces, limit) =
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
                    let limit = current_people_limit(tx, org_uuid).await?;
                    Ok((units, companies, workplaces.into_iter().collect(), limit))
                })
            })
            .await?;
        Ok(form_for(ko, units, companies, workplaces, limit))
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

/// The header row at `row`, with each column's width and cell format, and the header and the
/// name column kept in view. The form's columns start at `first`.
fn columns_at(sheet: &mut Worksheet, form: &EmployeeImportForm, ko: bool, row: u32, first: u32) {
    let examples = example_rows(ko);
    for (at, (x, column)) in (first..).zip(&form.columns).enumerate() {
        typed(sheet, x, row, &column.header);
        let head = sheet.style_mut((x + 1, row));
        head.font_mut().set_bold(true);
        head.set_background_color(guide::tier_fill(column.tier));
        if column.required {
            head.font_mut().color_mut().set_argb_str("FFC00000");
        }
        // Wide enough for the header and for what a person writes below it, as the example does.
        let written = (examples.iter()).filter_map(|person| person.get(at));
        let wide = std::iter::once(&column.header)
            .chain(written)
            .map(|text| text.chars().map(|c| if c.is_ascii() { 1 } else { 2 }).sum())
            .fold(0, u32::max);
        let dimension = sheet.column_dimension_mut(&column_letter(x));
        dimension.set_width(f64::from((wide + 3).clamp(12, 40)));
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
    }
    let mut below = Coordinate::default();
    below.set_coordinate(format!("{}{}", column_letter(first + 1), row + 1));
    let mut pane = Pane::default();
    pane.set_horizontal_split(f64::from(first + 1))
        .set_vertical_split(f64::from(row))
        .set_top_left_cell(below)
        .set_active_pane(PaneValues::BottomRight)
        .set_state(PaneStateValues::Frozen);
    let views = sheet.sheet_views_mut().sheet_view_list_mut();
    // Only the workbook's first sheet comes with a view.
    if views.is_empty() {
        views.push(SheetView::default());
    }
    views[0].set_pane(pane);
}

fn roster_sheet(
    sheet: &mut Worksheet,
    form: &EmployeeImportForm,
    ko: bool,
    reason: bool,
) -> Result<Vec<Vec<String>>, HrError> {
    let mut validations = DataValidations::default();
    let mut lists: Vec<Vec<String>> = Vec::new();
    let first = u32::from(reason);
    if reason {
        typed(sheet, 0, 1, form_spec().reason.get(ko));
        sheet.style_mut((1, 1)).font_mut().set_bold(true);
        sheet.column_dimension_mut("A").set_width(40.0);
    }
    columns_at(sheet, form, ko, 1, first);
    for (x, column) in (first..).zip(&form.columns) {
        let letter = column_letter(x);
        // One validation per range (Excel repairs overlapping ones): the header's help,
        // then the cells' help with the column's list.
        let mut head_help = validation(format!("{letter}1"));
        let mut pick = validation(format!("{letter}2:{letter}{}", FORM_ROWS + 1));
        let own = cell_help(column, ko);
        let of_the_header = guide::header_help(column, ko);
        for (help, text) in [(&mut head_help, &of_the_header), (&mut pick, &own)] {
            help.set_show_input_message(!text.is_empty());
            // Excel refuses a title over 32 characters; the header cell names the column anyway.
            if !text.is_empty() && column.label.chars().count() <= 32 {
                help.set_prompt_title(column.label.clone());
            }
            help.set_prompt(text.clone());
        }
        if !of_the_header.is_empty() {
            validations.add_data_validation_list(head_help);
        }
        let list = list_of(form, column);
        if list.is_empty() && own.is_empty() {
            continue;
        }
        if !list.is_empty() {
            let list_column = column_letter(
                u32::try_from(lists.len()).map_err(|_| HrError::internal("too many lists"))?,
            );
            pick.set_type(DataValidationValues::List);
            // Departments, entities and workplaces may be named before they exist (the review queue takes them).
            pick.set_show_error_message(column.kind == "choice");
            pick.set_formula1(format!(
                "{LISTS_SHEET}!${list_column}$1:${list_column}${}",
                list.len()
            ));
            lists.push(list.into_iter().map(ToOwned::to_owned).collect());
        }
        validations.add_data_validation_list(pick);
    }
    sheet.set_data_validations(validations);
    Ok(lists)
}

/// The made-up people under the same header, below the title the importer knows the sheet by.
fn example_sheet(sheet: &mut Worksheet, form: &EmployeeImportForm, ko: bool) {
    typed(sheet, 0, 1, form_spec().example.title.get(ko));
    sheet.style_mut((1, 1)).font_mut().set_bold(true);
    columns_at(sheet, form, ko, 2, 0);
    for (y, person) in (3..).zip(example_rows(ko)) {
        for (x, text) in (0..).zip(&person).filter(|(_, text)| !text.is_empty()) {
            typed(sheet, x, y, text);
        }
    }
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
    write(form, false)
}

/// The form with a column before its own that says why a row was left out: the rows an apply left
/// out go back in below it, and an upload ignores that column.
///
/// # Errors
/// Internal when the workbook cannot be written.
pub fn write_form_with_reason(form: &EmployeeImportForm) -> Result<Vec<u8>, HrError> {
    write(form, true)
}

fn write(form: &EmployeeImportForm, reason: bool) -> Result<Vec<u8>, HrError> {
    let ko = form.locale == "ko";
    let spec = form_spec();
    let mut book = umya_spreadsheet::new_file();
    let roster = book
        .sheet_mut(0)
        .map_err(|_| HrError::internal("workbook has no sheet"))?;
    roster.set_name(spec.sheets.roster.get(ko));
    let lists = roster_sheet(roster, form, ko, reason)?;
    let guide = book
        .new_sheet(spec.sheets.instructions.get(ko))
        .map_err(|_| HrError::internal("instructions sheet could not be added"))?;
    guide::write_guide(guide, form, ko);
    let example = book
        .new_sheet(spec.sheets.example.get(ko))
        .map_err(|_| HrError::internal("example sheet could not be added"))?;
    example_sheet(example, form, ko);
    hidden(&mut book, LISTS_SHEET, &lists)?;
    let marker = if reason {
        marker_rows_with_reason(ko)
    } else {
        marker_rows(ko)
    };
    hidden(&mut book, MARKER_SHEET, &transpose(&marker))?;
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

#[path = "form_guide.rs"]
mod guide;

#[cfg(test)]
#[path = "form_book_tests.rs"]
mod tests;
