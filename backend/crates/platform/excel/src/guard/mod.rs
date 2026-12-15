// SPDX-License-Identifier: LicenseRef-Proprietary
//! Hardened preflight guards for untrusted XLSX workbooks: ZIP container walk,
//! constant-memory DEFLATE output counting, XML dimension validation, and cell
//! budgets enforced before and during streaming cell reads.

pub mod dimension;
pub mod inflate;
pub mod zip;

/// Stable refusal codes emitted when an uploaded workbook violates structural
/// or resource caps.
pub mod codes {
    pub const FILE_TOO_LARGE: &str = "import_file_too_large";
    pub const PROTECTED: &str = "workbook_protected";
    pub const NOT_XLSX: &str = "workbook_not_xlsx";
    pub const TOO_MANY_ENTRIES: &str = "workbook_too_many_entries";
    pub const EXPANDS_TOO_FAR: &str = "workbook_expands_too_far";
    pub const COMPRESSION_RATIO: &str = "workbook_compression_ratio";
    pub const GRID_TOO_LARGE: &str = "sheet_grid_too_large";
    pub const TOO_MANY_CELLS: &str = "workbook_too_many_cells";
    pub const CORRUPT: &str = "workbook_corrupt";
}

/// Resource caps enforced on an untrusted uploaded workbook.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkbookCaps {
    pub max_upload_bytes: usize,
    pub max_entries: usize,
    pub max_expanded_bytes: u64,
    pub max_ratio: u64,
    pub max_rows: usize,
    pub max_cols: usize,
    pub max_grid_cells: u64,
    pub max_cells: u64,
}

/// Verify magic bytes before invoking ZIP or spreadsheet parsers.
///
/// Password-protected workbooks and DRM wrappers use OLE2 compound headers;
/// refusing them early returns a clear refusal code rather than a generic
/// corrupt-archive error.
///
/// # Errors
/// Returns [`codes::PROTECTED`] for OLE2 compound files or [`codes::NOT_XLSX`]
/// for any non-ZIP payload.
pub fn check_workbook_signature(bytes: &[u8]) -> Result<(), &'static str> {
    const ZIP: [u8; 4] = [0x50, 0x4B, 0x03, 0x04];
    const OLE2: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
    if bytes.starts_with(&ZIP) {
        Ok(())
    } else if bytes.starts_with(&OLE2) {
        Err(codes::PROTECTED)
    } else {
        Err(codes::NOT_XLSX)
    }
}

/// Tracks bounding box and populated-cell counts while a worksheet streams.
#[derive(Debug)]
pub struct CellBudget {
    caps: WorkbookCaps,
    cells: u64,
}

impl CellBudget {
    #[must_use]
    pub const fn new(caps: WorkbookCaps) -> Self {
        Self { caps, cells: 0 }
    }

    /// Check a worksheet's row and column extent against row, column, and area caps.
    ///
    /// # Errors
    /// Returns [`codes::GRID_TOO_LARGE`] when rows, columns, or `rows * columns`
    /// exceeds the configured limits.
    pub fn check_box(&self, rows: u64, columns: u64) -> Result<(), &'static str> {
        if rows > self.caps.max_rows as u64
            || columns > self.caps.max_cols as u64
            || rows.saturating_mul(columns) > self.caps.max_grid_cells
        {
            Err(codes::GRID_TOO_LARGE)
        } else {
            Ok(())
        }
    }

    /// Account for one populated cell.
    ///
    /// # Errors
    /// Returns [`codes::TOO_MANY_CELLS`] when the populated cell count exceeds `max_cells`.
    pub fn count(&mut self) -> Result<(), &'static str> {
        self.cells += 1;
        if self.cells > self.caps.max_cells {
            Err(codes::TOO_MANY_CELLS)
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
#[path = "guard_tests.rs"]
mod tests;

#[cfg(test)]
mod dimension_tests;

#[cfg(test)]
mod hidden_columns_tests;
