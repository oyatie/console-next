// SPDX-License-Identifier: LicenseRef-Proprietary
//! Byte-fidelity template filling using `umya-spreadsheet`.

use std::collections::BTreeSet;
use std::{fmt, io::Cursor};

use umya_spreadsheet::{Workbook, Worksheet};

use crate::{
    CellValue, CellWrite, SectionDescriptor, SectionFill, SectionKey, TemplateDescriptor,
    TemplateRow,
};

/// Result alias for Excel template operations.
pub type Result<T> = std::result::Result<T, ExcelTemplateError>;

/// Errors produced by template-fill operations.
#[derive(Debug)]
pub enum ExcelTemplateError {
    /// The input workbook could not be loaded.
    ReadWorkbook(umya_spreadsheet::XlsxError),
    /// The output workbook could not be written.
    WriteWorkbook(umya_spreadsheet::XlsxError),
    /// The descriptor sheet was not present in the workbook.
    MissingSheet { sheet_name: String },
    /// A fill request referenced a section absent from the descriptor.
    UnknownSection { section: SectionKey },
    /// Multiple fill requests targeted the same section.
    DuplicateSection { section: SectionKey },
    /// The descriptor itself is internally inconsistent.
    InvalidDescriptor { message: String },
    /// A row attempted to write outside the section's declared columns.
    CellOutOfRange {
        section: SectionKey,
        column: u32,
        first_column: u32,
        last_column: u32,
    },
}

impl fmt::Display for ExcelTemplateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ReadWorkbook(error) => write!(f, "failed to read workbook: {error}"),
            Self::WriteWorkbook(error) => write!(f, "failed to write workbook: {error}"),
            Self::MissingSheet { sheet_name } => {
                write!(f, "template sheet '{sheet_name}' was not found")
            }
            Self::UnknownSection { section } => {
                write!(f, "template section '{section}' is not in the descriptor")
            }
            Self::DuplicateSection { section } => {
                write!(f, "template section '{section}' was filled more than once")
            }
            Self::InvalidDescriptor { message } => {
                write!(f, "invalid template descriptor: {message}")
            }
            Self::CellOutOfRange {
                section,
                column,
                first_column,
                last_column,
            } => write!(
                f,
                "column {column} is outside section '{section}' writable range {first_column}..={last_column}"
            ),
        }
    }
}

impl std::error::Error for ExcelTemplateError {}

/// Load a workbook from bytes, fill descriptor sections, and return XLSX bytes.
pub fn fill_template_bytes(
    template_bytes: &[u8],
    descriptor: &TemplateDescriptor,
    fills: &[SectionFill],
) -> Result<Vec<u8>> {
    validate_descriptor(descriptor)?;

    let mut workbook = read_workbook_bytes(template_bytes)?;
    let ordered_fills = ordered_fills(descriptor, fills)?;
    let worksheet = workbook
        .sheet_by_name_mut(descriptor.sheet_name())
        .map_err(|_| ExcelTemplateError::MissingSheet {
            sheet_name: descriptor.sheet_name().to_owned(),
        })?;

    let mut row_shift = 0u32;
    for (section, fill) in ordered_fills {
        let first_row = section.first_data_row() + row_shift;
        let mut last_row = section.last_data_row() + row_shift;
        let capacity = section.capacity();
        let row_count = u32::try_from(fill.rows().len()).map_err(|_| {
            ExcelTemplateError::InvalidDescriptor {
                message: format!("section '{}' has more than u32::MAX rows", section.key()),
            }
        })?;

        if row_count > capacity {
            let extra_rows = row_count - capacity;
            let insert_at = last_row + 1;
            worksheet.insert_new_row(insert_at, extra_rows);
            copy_inserted_row_layout(
                worksheet,
                last_row,
                insert_at,
                extra_rows,
                section.first_column(),
                section.last_column(),
            );
            last_row += extra_rows;
            row_shift += extra_rows;
        }

        clear_section_values(
            worksheet,
            first_row,
            last_row,
            section.first_column(),
            section.last_column(),
        );
        write_section_rows(worksheet, *section, first_row, fill.rows())?;
    }

    write_workbook_bytes(&workbook)
}

/// Load and emit a workbook without edits, used as a structural round-trip guard.
pub fn roundtrip_workbook_bytes(template_bytes: &[u8]) -> Result<Vec<u8>> {
    let workbook = read_workbook_bytes(template_bytes)?;
    write_workbook_bytes(&workbook)
}

fn read_workbook_bytes(template_bytes: &[u8]) -> Result<Workbook> {
    umya_spreadsheet::reader::xlsx::read_reader(Cursor::new(template_bytes), true)
        .map_err(ExcelTemplateError::ReadWorkbook)
}

fn write_workbook_bytes(workbook: &Workbook) -> Result<Vec<u8>> {
    let mut output = Vec::new();
    umya_spreadsheet::writer::xlsx::write_writer(workbook, &mut output)
        .map_err(ExcelTemplateError::WriteWorkbook)?;
    Ok(output)
}

fn ordered_fills<'a>(
    descriptor: &'a TemplateDescriptor,
    fills: &'a [SectionFill],
) -> Result<Vec<(&'static SectionDescriptor, &'a SectionFill)>> {
    let mut seen = BTreeSet::new();
    let mut ordered = Vec::with_capacity(fills.len());

    for fill in fills {
        let section_key = fill.section();
        if !seen.insert(section_key) {
            return Err(ExcelTemplateError::DuplicateSection {
                section: section_key,
            });
        }
        let section =
            descriptor
                .section(section_key)
                .ok_or(ExcelTemplateError::UnknownSection {
                    section: section_key,
                })?;
        ordered.push((section, fill));
    }

    ordered.sort_by_key(|(section, _)| section.first_data_row());
    Ok(ordered)
}

fn validate_descriptor(descriptor: &TemplateDescriptor) -> Result<()> {
    if descriptor.sheet_name().is_empty() {
        return Err(ExcelTemplateError::InvalidDescriptor {
            message: "sheet name is empty".to_owned(),
        });
    }

    let mut previous_last_row = 0u32;
    let mut seen = BTreeSet::new();
    for section in descriptor.sections() {
        if !seen.insert(section.key()) {
            return Err(ExcelTemplateError::DuplicateSection {
                section: section.key(),
            });
        }
        if section.first_data_row() > section.last_data_row() {
            return Err(ExcelTemplateError::InvalidDescriptor {
                message: format!("section '{}' data range is inverted", section.key()),
            });
        }
        if section.first_column() > section.last_column() {
            return Err(ExcelTemplateError::InvalidDescriptor {
                message: format!("section '{}' column range is inverted", section.key()),
            });
        }
        if section.title_row() >= section.header_row()
            || section.header_row() >= section.first_data_row()
        {
            return Err(ExcelTemplateError::InvalidDescriptor {
                message: format!(
                    "section '{}' rows must be title < header < data",
                    section.key()
                ),
            });
        }
        if section.title_row() <= previous_last_row {
            return Err(ExcelTemplateError::InvalidDescriptor {
                message: format!("section '{}' overlaps a prior section", section.key()),
            });
        }
        previous_last_row = section.last_data_row();
    }

    Ok(())
}

fn copy_inserted_row_layout(
    worksheet: &mut Worksheet,
    source_row: u32,
    insert_at: u32,
    num_rows: u32,
    first_column: u32,
    last_column: u32,
) {
    let source_row_dimension = worksheet.row_dimension(source_row).cloned();

    for row in insert_at..insert_at + num_rows {
        if let Some(source) = source_row_dimension.as_ref() {
            let target = worksheet.row_dimension_mut(row);
            target.set_height(source.height());
            target.set_custom_height(source.custom_height());
            target.set_hidden(source.hidden());
            target.set_thick_bot(source.thick_bot());
            target.set_style(source.style().clone());
        }
        worksheet.copy_row_styling(source_row, row, Some(first_column), Some(last_column));
    }
}

fn clear_section_values(
    worksheet: &mut Worksheet,
    first_row: u32,
    last_row: u32,
    first_column: u32,
    last_column: u32,
) {
    for row in first_row..=last_row {
        for column in first_column..=last_column {
            worksheet.cell_mut((column, row)).set_value("");
        }
    }
}

fn write_section_rows(
    worksheet: &mut Worksheet,
    section: SectionDescriptor,
    first_row: u32,
    rows: &[TemplateRow],
) -> Result<()> {
    for (offset, row) in rows.iter().enumerate() {
        let target_row = first_row
            + u32::try_from(offset).map_err(|_| ExcelTemplateError::InvalidDescriptor {
                message: format!("section '{}' row offset overflowed", section.key()),
            })?;
        for cell in row.cells() {
            if cell.column() < section.first_column() || cell.column() > section.last_column() {
                return Err(ExcelTemplateError::CellOutOfRange {
                    section: section.key(),
                    column: cell.column(),
                    first_column: section.first_column(),
                    last_column: section.last_column(),
                });
            }
            write_cell(worksheet, cell, target_row);
        }
    }
    Ok(())
}

fn write_cell(worksheet: &mut Worksheet, cell: &CellWrite, target_row: u32) {
    let target = worksheet.cell_mut((cell.column(), target_row));
    match cell.value() {
        CellValue::Text(value) => {
            target.set_value(value);
        }
        CellValue::Number(value) => {
            target.set_value_number(*value);
        }
        CellValue::Bool(value) => {
            target.set_value_bool(*value);
        }
        CellValue::Blank => _ = target.set_value(""),
    }
}
