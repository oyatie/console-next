// SPDX-License-Identifier: LicenseRef-Proprietary
//! Contracts and pure day-cell grouping rules for device/CSV/XLSX punch batch
//! import (`POST /api/v1/attendance/batches/import`).

use console_attendance_domain::records::{Entry, parse as parse_grammar};
use console_attendance_domain::schedule::Window;
use serde::{Deserialize, Serialize};
use time::Date;
use uuid::Uuid;

use crate::records_read::MarkCounts;

time::serde::format_description!(iso_date, Date, "[year]-[month]-[day]");

const MAX_GRAMMAR_CHARS: usize = 40;

/// One parsed punch row resolved to KST integer minutes (`0..=2880`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParsedPunchRow {
    pub row_number: usize,
    pub employee_id: Option<Uuid>,
    pub employee_number: Option<String>,
    /// Never finds the person: it only checks the one the id or number found.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub employee_name: Option<String>,
    #[serde(with = "iso_date")]
    pub work_date: Date,
    pub clock_in_minutes: u16,
    pub clock_out_minutes: Option<u16>,
}

/// One resolved punch belonging to an `(employee_id, work_date)` group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GroupedPunch {
    pub row_number: usize,
    pub clock_in_minutes: u16,
    pub clock_out_minutes: Option<u16>,
}

/// Explicit per-employee, per-day operator confirmation for a shift exceeding
/// the effective long-span threshold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LongSpanConfirmationKey {
    pub employee_id: Uuid,
    #[serde(with = "iso_date")]
    pub work_date: Date,
}

/// Summary of an unusual long shift detected during punch batch preview/commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PunchImportLongSpan {
    pub employee_id: Uuid,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub employee_number: Option<String>,
    pub employee_name: String,
    #[serde(with = "iso_date")]
    pub work_date: Date,
    pub value: String,
    pub span_minutes: u32,
    pub threshold_minutes: u32,
    pub source_rows: Vec<usize>,
    pub confirmed: bool,
}

/// A day recorded as hours without clock times that the import leaves as it is: punches
/// never replace hours someone typed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PunchImportDeclaredKept {
    pub employee_id: Uuid,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub employee_number: Option<String>,
    pub employee_name: String,
    #[serde(with = "iso_date")]
    pub work_date: Date,
    /// The punches as the cell would have read them.
    pub value: String,
    pub source_rows: Vec<usize>,
}

/// Row-level parse or resolution error reported cleanly without partial writes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PunchImportRowError {
    pub row_number: usize,
    #[serde(default)]
    pub source_rows: Vec<usize>,
    pub code: String,
    pub message: String,
    /// The number and the name as the file writes them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub employee_number: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub employee_name: Option<String>,
    /// Who was found, when the row's number or name is somebody else's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub person: Option<PunchImportPerson>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PunchImportPerson {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub employee_number: Option<String>,
}

/// Result of previewing (`dry_run: true`) or persisting a punch device import batch.
#[derive(Debug, Clone, Serialize)]
pub struct PunchBatchImportReceipt {
    pub dry_run: bool,
    pub committed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub batch_id: Option<Uuid>,
    pub filename: String,
    pub source: &'static str,
    pub evidence_kind: &'static str,
    /// The file's rows below its headings, those that could not be read among them.
    pub parsed_rows: usize,
    pub imported_cells: i64,
    pub unchanged_cells: i64,
    pub error_count: usize,
    pub errors: Vec<PunchImportRowError>,
    pub long_spans: Vec<PunchImportLongSpan>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub declared_kept: Vec<PunchImportDeclaredKept>,
    /// The file's headings the import does not read.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unread_columns: Vec<String>,
    /// Rows found by a number alone: without a name nothing can check it.
    pub unnamed_rows: usize,
    /// Everybody the answer may say something about, for the access log.
    #[serde(skip)]
    pub subjects: Vec<Uuid>,
    pub closes: MarkCounts,
    pub opens: MarkCounts,
}

fn err_rows(r: usize, rows: Vec<usize>, code: &str, msg: String) -> PunchImportRowError {
    PunchImportRowError {
        row_number: r,
        source_rows: rows,
        code: code.to_owned(),
        message: msg,
        ..PunchImportRowError::default()
    }
}

fn err_row(r: usize, code: &str, msg: String) -> PunchImportRowError {
    err_rows(r, vec![r], code, msg)
}

fn fmt_hhmm(min: u16) -> String {
    format!("{:02}:{:02}", min / 60, min % 60)
}

fn fmt_end_modulo(end: u16) -> String {
    if end == 1440 || end == 2880 {
        "24:00".to_owned()
    } else {
        fmt_hhmm(end % 1440)
    }
}

fn format_closed_candidates(closed: &[(u16, u16, usize)]) -> Option<String> {
    let expected: Vec<Window> = closed
        .iter()
        .map(|&(start, end, _)| Window { start, end })
        .collect();
    let check = |s: String| {
        (s.chars().count() <= MAX_GRAMMAR_CHARS
            && parse_grammar(&s, u32::MAX, true) == Ok(Entry::Times(expected.clone(), None)))
        .then_some(s)
    };
    let mut modulo = closed
        .iter()
        .map(|&(s, e, _)| format!("{}-{}", fmt_hhmm(s % 1440), fmt_end_modulo(e)))
        .collect::<Vec<_>>()
        .join(",");
    if closed.iter().any(|&(_, e, _)| e > 1440) {
        modulo.push('+');
    }
    if let Some(ok) = check(modulo) {
        return Some(ok);
    }
    if closed.iter().all(|&(s, e, _)| s < 1440 && e < 2880) {
        let ext = closed
            .iter()
            .map(|&(s, e, _)| format!("{}-{}", fmt_hhmm(s), fmt_hhmm(e)))
            .collect::<Vec<_>>()
            .join(",");
        return check(ext);
    }
    None
}

/// Fallibly combine all punches for one `(employee_id, work_date)` into a canonical
/// entry grammar string and optional total span in minutes, preserving exact 1-based
/// source rows and refusing conflicting/incomplete combinations without silent loss.
///
/// # Errors
/// Returns row-level [`PunchImportRowError`] items when open and closed punches are
/// mixed on the same day, multiple open punches conflict, segments overlap or exceed
/// the 40-character grammar limit, or times fall outside valid bounds.
pub fn build_cell_value(
    work_date: Date,
    punches: &[GroupedPunch],
) -> Result<(String, Option<u32>), Vec<PunchImportRowError>> {
    let (mut closed, mut open) = (Vec::new(), Vec::new());
    for p in punches {
        match p.clock_out_minutes {
            Some(end) => closed.push((p.clock_in_minutes, end, p.row_number)),
            None => open.push((p.clock_in_minutes, p.row_number)),
        }
    }
    if !closed.is_empty() && !open.is_empty() {
        open.sort_unstable_by_key(|&(_, r)| r);
        let msg = format!(
            "incomplete clock-in on {work_date} cannot be merged with closed punch segments"
        );
        return Err(open
            .into_iter()
            .map(|(_, r)| err_row(r, "incomplete_punch_with_closed_segments", msg.clone()))
            .collect());
    }
    if closed.is_empty() {
        open.sort_unstable_by_key(|&(_, r)| r);
        if open.len() > 1 {
            let msg = format!("multiple incomplete clock-ins on {work_date}");
            return Err(open
                .into_iter()
                .map(|(_, r)| err_row(r, "multiple_open_punches", msg.clone()))
                .collect());
        }
        let Some(&(start, r)) = open.first() else {
            return Err(Vec::new());
        };
        return if start < 1440 {
            Ok((format!("{}-", fmt_hhmm(start)), None))
        } else {
            let msg = format!("open clock-in on {work_date} must be within 00:00..23:59");
            Err(vec![err_row(r, "invalid_open_punch", msg)])
        };
    }

    closed.sort_unstable();
    let mut errors = Vec::new();
    for &(start, end, r) in &closed {
        if end <= start || start >= 2880 || end > 2880 {
            let msg = format!("clock_out must be after clock_in on {work_date}");
            errors.push(err_row(r, "invalid_clock_out", msg));
        }
    }
    if closed[0].0 >= 1440 {
        let msg = format!("first punch on {work_date} must start before midnight");
        errors.push(err_row(closed[0].2, "invalid_clock_in", msg));
    }
    for pair in closed.windows(2) {
        if pair[1].0 < pair[0].1 {
            let mut rows = vec![pair[0].2, pair[1].2];
            rows.sort_unstable();
            rows.dedup();
            let msg = format!("punch segment overlaps an earlier segment on {work_date}");
            errors.push(err_rows(pair[1].2, rows, "spans_overlap", msg));
        }
    }
    if !errors.is_empty() {
        return Err(errors);
    }

    let mut source_rows: Vec<usize> = closed.iter().map(|&(_, _, r)| r).collect();
    source_rows.sort_unstable();
    source_rows.dedup();
    let first_row = source_rows.first().copied().unwrap_or(1);
    let Some(formatted) = format_closed_candidates(&closed) else {
        let msg = format!(
            "punches on {work_date} exceed the {MAX_GRAMMAR_CHARS}-character day entry limit"
        );
        return Err(vec![err_rows(
            first_row,
            source_rows,
            "too_many_segments_per_day",
            msg,
        )]);
    };
    let span = u32::from(closed[closed.len() - 1].1.saturating_sub(closed[0].0));
    Ok((formatted, Some(span)))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
    use super::*;
    use time::macros::date;

    const DAY: Date = date!(2026 - 10 - 15);

    #[test]
    fn mixed_closed_and_open_punches_refuse_open_row_without_partial_cell() {
        let punches = [
            GroupedPunch {
                row_number: 4,
                clock_in_minutes: 540,
                clock_out_minutes: Some(720),
            },
            GroupedPunch {
                row_number: 9,
                clock_in_minutes: 780,
                clock_out_minutes: None,
            },
        ];
        let errs = build_cell_value(DAY, &punches).unwrap_err();
        assert_eq!(errs.len(), 1);
        assert_eq!(errs[0].row_number, 9);
        assert_eq!(errs[0].source_rows, vec![9]);
        assert_eq!(errs[0].code, "incomplete_punch_with_closed_segments");
    }

    #[test]
    fn multiple_open_punches_emit_error_for_every_conflicting_row() {
        let punches = [
            GroupedPunch {
                row_number: 3,
                clock_in_minutes: 540,
                clock_out_minutes: None,
            },
            GroupedPunch {
                row_number: 7,
                clock_in_minutes: 600,
                clock_out_minutes: None,
            },
        ];
        let errs = build_cell_value(DAY, &punches).unwrap_err();
        assert_eq!(errs.len(), 2);
        assert_eq!(errs[0].row_number, 3);
        assert_eq!(errs[0].code, "multiple_open_punches");
        assert_eq!(errs[1].row_number, 7);
        assert_eq!(errs[1].code, "multiple_open_punches");
    }

    #[test]
    fn single_open_punch_formats_clock_in_only_and_rejects_post_midnight_start() {
        let ok = build_cell_value(
            DAY,
            &[GroupedPunch {
                row_number: 2,
                clock_in_minutes: 530,
                clock_out_minutes: None,
            }],
        )
        .unwrap();
        assert_eq!(ok, ("08:50-".to_owned(), None));
        assert_eq!(
            parse_grammar(&ok.0, 960, false),
            Ok(Entry::ClockInOnly(530))
        );

        let err = build_cell_value(
            DAY,
            &[GroupedPunch {
                row_number: 6,
                clock_in_minutes: 1500,
                clock_out_minutes: None,
            }],
        )
        .unwrap_err();
        assert_eq!(err[0].row_number, 6);
        assert_eq!(err[0].code, "invalid_open_punch");
    }

    #[test]
    fn closed_segments_detect_overlap_encode_overnight_and_cap_grammar_length() {
        let overlap = build_cell_value(
            DAY,
            &[
                GroupedPunch {
                    row_number: 2,
                    clock_in_minutes: 540,
                    clock_out_minutes: Some(800),
                },
                GroupedPunch {
                    row_number: 5,
                    clock_in_minutes: 750,
                    clock_out_minutes: Some(1080),
                },
            ],
        )
        .unwrap_err();
        assert_eq!(overlap[0].row_number, 5);
        assert_eq!(overlap[0].source_rows, vec![2, 5]);
        assert_eq!(overlap[0].code, "spans_overlap");

        let (overnight, span) = build_cell_value(
            DAY,
            &[
                GroupedPunch {
                    row_number: 2,
                    clock_in_minutes: 1320,
                    clock_out_minutes: Some(1500),
                },
                GroupedPunch {
                    row_number: 3,
                    clock_in_minutes: 1560,
                    clock_out_minutes: Some(1800),
                },
            ],
        )
        .unwrap();
        assert_eq!(overnight, "22:00-01:00,02:00-06:00+");
        assert_eq!(span, Some(480));
        assert_eq!(
            parse_grammar(&overnight, 960, false),
            Ok(Entry::Times(
                vec![
                    Window {
                        start: 1320,
                        end: 1500
                    },
                    Window {
                        start: 1560,
                        end: 1800
                    },
                ],
                None
            ))
        );

        let too_many = build_cell_value(
            DAY,
            &[
                GroupedPunch {
                    row_number: 10,
                    clock_in_minutes: 60,
                    clock_out_minutes: Some(120),
                },
                GroupedPunch {
                    row_number: 11,
                    clock_in_minutes: 180,
                    clock_out_minutes: Some(240),
                },
                GroupedPunch {
                    row_number: 12,
                    clock_in_minutes: 300,
                    clock_out_minutes: Some(360),
                },
                GroupedPunch {
                    row_number: 13,
                    clock_in_minutes: 420,
                    clock_out_minutes: Some(480),
                },
            ],
        )
        .unwrap_err();
        assert_eq!(too_many[0].row_number, 10);
        assert_eq!(too_many[0].source_rows, vec![10, 11, 12, 13]);
        assert_eq!(too_many[0].code, "too_many_segments_per_day");
    }
}
