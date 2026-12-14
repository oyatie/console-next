//! Excel platform adapter.
//!
//! Provides byte-fidelity template filling for the Korean daily-status
//! Excel form using umya-spreadsheet.
//!
//! This crate exists primarily as the result of the T0.10 viability spike (ADR-0008).
//! T4.1 promotes the spike into a small descriptor-driven template-fill engine.

use std::fmt;

pub mod guard;
mod reader;
pub use reader::{WorkbookCaps, WorkbookReadError, WorkbookRow, read_first_sheet_bounded};

/// Re-export the underlying spreadsheet engine so callers need not add it as a
/// direct dependency.
#[cfg(feature = "writer")]
pub use umya_spreadsheet;
#[cfg(feature = "writer")]
mod writer;
#[cfg(feature = "writer")]
pub use writer::{ExcelTemplateError, Result, fill_template_bytes, roundtrip_workbook_bytes};

/// Stable identifier for a fillable template section.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct SectionKey(&'static str);

impl SectionKey {
    /// Create a section key for a descriptor.
    #[must_use]
    pub const fn new(value: &'static str) -> Self {
        Self(value)
    }

    /// Return the stable string form.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        self.0
    }
}

impl fmt::Display for SectionKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

/// Sections in the real daily-status workbook (the Korean-titled 0605 .xlsx file).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DailyStatusSection {
    /// The section titled "1. Daily work in progress (results)".
    Results,
    /// The section titled "2. Daily work in progress (plan)".
    Plans,
    /// The section titled "3. Pending work status (cumulative)".
    PendingBacklog,
    /// The section titled "4. Periodic inspection".
    PeriodicInspection,
}

impl DailyStatusSection {
    /// Stable descriptor key for the section.
    #[must_use]
    pub const fn key(self) -> SectionKey {
        match self {
            Self::Results => SectionKey::new("daily-status.results"),
            Self::Plans => SectionKey::new("daily-status.plans"),
            Self::PendingBacklog => SectionKey::new("daily-status.pending-backlog"),
            Self::PeriodicInspection => SectionKey::new("daily-status.periodic-inspection"),
        }
    }
}

impl From<DailyStatusSection> for SectionKey {
    fn from(value: DailyStatusSection) -> Self {
        value.key()
    }
}

/// Workbook template descriptor.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TemplateDescriptor {
    sheet_name: &'static str,
    sections: &'static [SectionDescriptor],
}

impl TemplateDescriptor {
    /// Create a template descriptor.
    #[must_use]
    pub const fn new(sheet_name: &'static str, sections: &'static [SectionDescriptor]) -> Self {
        Self {
            sheet_name,
            sections,
        }
    }

    /// Worksheet name containing the fillable sections.
    #[must_use]
    pub const fn sheet_name(&self) -> &'static str {
        self.sheet_name
    }

    /// Section descriptors in template order.
    #[must_use]
    pub const fn sections(&self) -> &'static [SectionDescriptor] {
        self.sections
    }

    /// Find a section descriptor by key.
    #[must_use]
    pub fn section<S>(&self, section: S) -> Option<&'static SectionDescriptor>
    where
        S: Into<SectionKey>,
    {
        let key = section.into();
        self.sections.iter().find(|candidate| candidate.key == key)
    }
}

/// Descriptor for a fillable section within a template sheet.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SectionDescriptor {
    key: SectionKey,
    title: &'static str,
    title_row: u32,
    header_row: u32,
    first_data_row: u32,
    last_data_row: u32,
    first_column: u32,
    last_column: u32,
}

impl SectionDescriptor {
    /// Create a section descriptor.
    #[allow(clippy::too_many_arguments)]
    #[must_use]
    pub const fn new(
        key: SectionKey,
        title: &'static str,
        title_row: u32,
        header_row: u32,
        first_data_row: u32,
        last_data_row: u32,
        first_column: u32,
        last_column: u32,
    ) -> Self {
        Self {
            key,
            title,
            title_row,
            header_row,
            first_data_row,
            last_data_row,
            first_column,
            last_column,
        }
    }

    /// Stable section key.
    #[must_use]
    pub const fn key(&self) -> SectionKey {
        self.key
    }

    /// Human-readable section title as it appears in the workbook.
    #[must_use]
    pub const fn title(&self) -> &'static str {
        self.title
    }

    /// Row containing the section title.
    #[must_use]
    pub const fn title_row(&self) -> u32 {
        self.title_row
    }

    /// Row containing the section column labels.
    #[must_use]
    pub const fn header_row(&self) -> u32 {
        self.header_row
    }

    /// First row in the section's data range.
    #[must_use]
    pub const fn first_data_row(&self) -> u32 {
        self.first_data_row
    }

    /// Last row in the section's template data range.
    #[must_use]
    pub const fn last_data_row(&self) -> u32 {
        self.last_data_row
    }

    /// First writable column for this section.
    #[must_use]
    pub const fn first_column(&self) -> u32 {
        self.first_column
    }

    /// Last writable column for this section.
    #[must_use]
    pub const fn last_column(&self) -> u32 {
        self.last_column
    }

    #[cfg(feature = "writer")]
    pub(crate) fn capacity(self) -> u32 {
        self.last_data_row - self.first_data_row + 1
    }
}

#[cfg(feature = "writer")]
mod templates;
#[cfg(feature = "writer")]
pub use templates::{DAILY_STATUS_TEMPLATE, DAILY_STATUS_TEMPLATE_XLSX, WORK_DIARY_TEMPLATE_XLSX};

/// A value to write into a template cell.
#[derive(Clone, Debug, PartialEq)]
pub enum CellValue {
    /// String cell value.
    Text(String),
    /// Numeric cell value.
    Number(f64),
    /// Boolean cell value.
    Bool(bool),
    /// Empty cell value.
    Blank,
}

/// One cell write within a row.
#[derive(Clone, Debug, PartialEq)]
pub struct CellWrite {
    column: u32,
    value: CellValue,
}

impl CellWrite {
    /// Create a string cell write.
    #[must_use]
    pub fn text<S>(column: u32, value: S) -> Self
    where
        S: Into<String>,
    {
        Self {
            column,
            value: CellValue::Text(value.into()),
        }
    }

    /// Create a numeric cell write.
    #[must_use]
    pub fn number(column: u32, value: f64) -> Self {
        Self {
            column,
            value: CellValue::Number(value),
        }
    }

    /// Create a boolean cell write.
    #[must_use]
    pub fn boolean(column: u32, value: bool) -> Self {
        Self {
            column,
            value: CellValue::Bool(value),
        }
    }

    /// Create an empty cell write.
    #[must_use]
    pub fn blank(column: u32) -> Self {
        Self {
            column,
            value: CellValue::Blank,
        }
    }

    /// Target column, 1-based.
    #[must_use]
    pub const fn column(&self) -> u32 {
        self.column
    }

    /// Cell value to write.
    #[must_use]
    pub const fn value(&self) -> &CellValue {
        &self.value
    }
}

/// One logical row to write into a section.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TemplateRow {
    cells: Vec<CellWrite>,
}

impl TemplateRow {
    /// Create a row from cell writes.
    #[must_use]
    pub fn new<I>(cells: I) -> Self
    where
        I: IntoIterator<Item = CellWrite>,
    {
        Self {
            cells: cells.into_iter().collect(),
        }
    }

    /// Cell writes in this row.
    #[must_use]
    pub fn cells(&self) -> &[CellWrite] {
        &self.cells
    }
}

/// Rows to write into one descriptor section.
#[derive(Clone, Debug, PartialEq)]
pub struct SectionFill {
    section: SectionKey,
    rows: Vec<TemplateRow>,
}

impl SectionFill {
    /// Create a section fill request.
    #[must_use]
    pub fn new<S>(section: S, rows: Vec<TemplateRow>) -> Self
    where
        S: Into<SectionKey>,
    {
        Self {
            section: section.into(),
            rows,
        }
    }

    /// Target section key.
    #[must_use]
    pub const fn section(&self) -> SectionKey {
        self.section
    }

    /// Rows to write.
    #[must_use]
    pub fn rows(&self) -> &[TemplateRow] {
        &self.rows
    }
}
