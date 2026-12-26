// SPDX-License-Identifier: LicenseRef-Proprietary
//! What the preview says of one sheet.

use console_hr_domain::import::detect::SheetDetection;
use console_hr_domain::import::grid::{GridSheet, column_letter};
use console_hr_domain::import::samples::{SAMPLE_ROWS, SampleColumn};
use serde_json::{Value, json};

use crate::import::sheet_canonical::{YEAR_READ, read_date};

/// The report of one sheet. `shown`: the response only — the header
/// candidates of an unmapped sheet and the masked samples of a mapped one are
/// never stored with the run.
pub fn sheet_report(
    sheet: &GridSheet,
    detection: &SheetDetection,
    rows: usize,
    shown: bool,
    two_digit_year_base: Option<time::Date>,
) -> Value {
    let status = match detection {
        SheetDetection::Empty => "empty",
        SheetDetection::Skipped => "skipped",
        SheetDetection::Mapped { .. } => "mapped",
        SheetDetection::NeedsMapping { .. } => "needs_mapping",
    };
    let mut report = json!({ "name": sheet.name, "status": status, "rows": rows });
    match detection {
        SheetDetection::Mapped {
            header_row,
            columns,
        } => {
            report["header_row"] = json!(header_row + 1);
            let samples: Vec<_> = sheet
                .rows
                .iter()
                .filter(|r| r.index > *header_row && !r.is_blank())
                .take(SAMPLE_ROWS)
                .collect();
            if shown {
                report["sample_rows"] =
                    json!(samples.iter().map(|r| r.index + 1).collect::<Vec<_>>());
            }
            report["columns"] =
                json!(
                columns
                    .iter()
                    .map(|c| {
                        let mut report = json!({
                            "column": column_letter(c.column),
                            "label": c.label,
                            "target": c.target,
                            "source": c.source,
                            // A count of the cells under the header that hold a value, never a value.
                            "filled": sheet.rows.iter().filter(|r| {
                                r.index > *header_row
                                    && !crate::import::sheet::cell_json(r.get(c.column)).is_null()
                            }).count(),
                        });
                        if sheet.hidden_columns.binary_search(&c.column).is_ok() {
                            report["hidden"] = true.into();
                        }
                        if shown {
                            let column = SampleColumn::new(&c.label, c.target);
                            // A date column shows the day that was read.
                            let dated = c.target.is_some_and(|t| YEAR_READ.contains(&t));
                            report["samples"] = json!(samples
                                .iter()
                                .map(|r| {
                                    let text = r.text(c.column);
                                    column.sample(&if dated {
                                        read_date(text, two_digit_year_base)
                                    } else {
                                        text
                                    })
                                })
                                .collect::<Vec<_>>());
                        }
                        report
                    })
                    .collect::<Vec<_>>()
            );
        }
        SheetDetection::NeedsMapping { candidates } if shown => {
            // A candidate row may be data, so its cells are shown as samples are.
            let (mut candidates, column) = (candidates.clone(), SampleColumn::new("", None));
            for cell in candidates.iter_mut().flat_map(|c| c.cells.iter_mut()) {
                cell.label = column.sample(&cell.label).unwrap_or_default();
            }
            report["header_candidates"] = json!(candidates);
        }
        _ => {}
    }
    report
}
