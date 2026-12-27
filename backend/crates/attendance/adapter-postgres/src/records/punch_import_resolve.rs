// SPDX-License-Identifier: LicenseRef-Proprietary
//! Cell assembly, source-row tracking, and long-span
//! outcome accounting for device punch batch imports.

use std::collections::{BTreeMap, HashMap, HashSet};

use console_attendance_application::CallerScope;
use console_attendance_application::punch_import::{
    GroupedPunch, ParsedPunchRow, PunchImportDeclaredKept, PunchImportLongSpan, PunchImportPerson,
    PunchImportRowError, build_cell_value,
};
use console_attendance_application::records::CellInput;
use console_attendance_application::records_read::EntryRead;
use console_attendance_domain::records::EntryKind;
use sqlx::{Postgres, Transaction};
use time::Date;
use uuid::Uuid;

use super::people::People;
use crate::records::cells::{Judged, Judging, Outcome, judge};
use crate::records::day::typed_break;
use crate::records::entries;
use crate::schedule::{ScheduleStoreError, codes};

pub(super) struct BuiltCell {
    pub cell: CellInput,
    pub employee_number: Option<String>,
    pub employee_name: String,
    pub source_rows: Vec<usize>,
    pub span_minutes: Option<u32>,
}

/// Rows held because their details belong to different people, each as the cell of the person its
/// id or number found.
pub(super) type HeldRows = Vec<(CellInput, PunchImportRowError)>;

fn err_rows(r: usize, rows: Vec<usize>, code: &str, msg: String) -> PunchImportRowError {
    PunchImportRowError {
        row_number: r,
        source_rows: rows,
        code: code.to_owned(),
        message: msg,
        ..PunchImportRowError::default()
    }
}

pub(super) async fn load_current_for_rows(
    tx: &mut Transaction<'_, Postgres>,
    rows: &[ParsedPunchRow],
    people: &People,
) -> Result<HashMap<(Uuid, Date), EntryRead>, ScheduleStoreError> {
    let (Some(first), Some(last)) = (
        rows.iter().map(|r| r.work_date).min(),
        rows.iter().map(|r| r.work_date).max(),
    ) else {
        return Ok(HashMap::new());
    };
    if people.on_file.is_empty() {
        return Ok(HashMap::new());
    }
    let ids: Vec<Uuid> = people.on_file.keys().copied().collect();
    entries::current(tx, first, last, Some(&ids)).await
}

fn cell(employee_id: Uuid, work_date: Date, value: String) -> CellInput {
    CellInput {
        employee_id,
        work_date,
        value,
        base_entry_id: None,
        long_span_confirmed: false,
        hours: None,
        approves_minutes: 0,
    }
}

/// The cells the punches make, the row errors and the held rows.
pub(super) fn build_cells(
    rows: &[ParsedPunchRow],
    people: &People,
    current: &HashMap<(Uuid, Date), EntryRead>,
    confirmed_long_spans: &HashSet<(Uuid, Date)>,
) -> (Vec<BuiltCell>, Vec<PunchImportRowError>, HeldRows) {
    let (mut errors, mut held) = (Vec::new(), Vec::new());
    let mut grouped: BTreeMap<(Uuid, Date), Vec<GroupedPunch>> = BTreeMap::new();
    for (row, person) in rows.iter().zip(&people.rows) {
        let r = row.row_number;
        match person {
            Ok((id, Some((code, msg)))) => {
                let found = people.on_file.get(id).cloned();
                let error = PunchImportRowError {
                    person: found.map(|(name, employee_number)| PunchImportPerson {
                        name,
                        employee_number,
                    }),
                    ..err_rows(r, vec![r], code, (*msg).to_owned())
                };
                held.push((cell(*id, row.work_date, String::new()), error));
            }
            Ok((id, None)) => {
                let punches = grouped.entry((*id, row.work_date)).or_default();
                punches.push(GroupedPunch {
                    row_number: r,
                    clock_in_minutes: row.clock_in_minutes,
                    clock_out_minutes: row.clock_out_minutes,
                });
            }
            Err((code, msg)) => errors.push(err_rows(r, vec![r], code, (*msg).to_owned())),
        }
    }

    let mut built = Vec::with_capacity(grouped.len());
    for ((employee_id, work_date), punches) in grouped {
        let on_file = people.on_file.get(&employee_id).cloned();
        let (employee_name, employee_number) = on_file.unwrap_or_default();
        let mut source_rows: Vec<usize> = punches.iter().map(|p| p.row_number).collect();
        source_rows.sort_unstable();
        source_rows.dedup();
        match build_cell_value(work_date, &punches) {
            Ok((value, span_minutes)) => built.push(BuiltCell {
                cell: CellInput {
                    base_entry_id: current.get(&(employee_id, work_date)).map(|e| e.id),
                    long_span_confirmed: confirmed_long_spans.contains(&(employee_id, work_date)),
                    ..cell(employee_id, work_date, value)
                },
                employee_number,
                employee_name,
                source_rows,
                span_minutes,
            }),
            Err(errs) => errors.extend(errs),
        }
    }
    (built, errors, held)
}

/// Whether an answer may say something about the day's person to this caller.
fn seen(caller: &CallerScope, day: &Judged) -> bool {
    caller.org_wide || !matches!(day.outcome, Outcome::Refused(codes::NOT_ON_ROSTER))
}

/// The people an answer about these days may say something about.
pub(super) fn subjects(caller: &CallerScope, days: &[Judged]) -> Vec<Uuid> {
    let seen = days.iter().filter(|day| seen(caller, day));
    seen.map(|day| day.cell.employee_id).collect()
}

/// The held rows' errors, and the people they name. Whether a number or a name is someone's is
/// told only to a caller who may record that person's day: the others are answered as for any row
/// of that person.
pub(super) async fn held_errors(
    tx: &mut Transaction<'_, Postgres>,
    caller: &CallerScope,
    held: HeldRows,
) -> Result<(Vec<PunchImportRowError>, Vec<Uuid>), ScheduleStoreError> {
    let (cells, errors): (Vec<_>, Vec<_>) = held.into_iter().unzip();
    let judged = judge(tx, caller, cells, Judging::Preview, false).await?;
    let named = subjects(caller, &judged);
    let told = judged.into_iter().zip(errors).map(|(j, error)| {
        if !seen(caller, &j) {
            let msg = format!("cell refused on {}", j.cell.work_date);
            return err_rows(
                error.row_number,
                error.source_rows,
                codes::NOT_ON_ROSTER,
                msg,
            );
        }
        error
    });
    Ok((told.collect(), named))
}

/// Takes out of the import the days that hold typed hours, whatever the punches would have
/// made of them: a punch never replaces hours someone typed. A day whose times it repeats
/// keeps the break typed with them, of which a device file says nothing. Runs after `judge`,
/// so a day outside the caller's scope has already been refused as any other row is and is
/// never listed here.
pub(super) fn keep_typed(
    judged: &mut Vec<Judged>,
    built: &[BuiltCell],
    current: &HashMap<(Uuid, Date), EntryRead>,
) -> Vec<PunchImportDeclaredKept> {
    let mut kept = Vec::new();
    judged.retain_mut(|j| {
        let key = (j.cell.employee_id, j.cell.work_date);
        let Some(held) = current.get(&key) else {
            return true;
        };
        if held.kind != EntryKind::Declared {
            let repeats = matches!(&j.outcome, Outcome::Write(w) if w.repeats(held));
            if repeats && typed_break(held).is_some() {
                j.outcome = Outcome::Unchanged;
                j.after = j.before;
                (j.preview.status, j.preview.after) = ("UNCHANGED", None);
            }
            return true;
        }
        if let Some(b) = built
            .iter()
            .find(|b| (b.cell.employee_id, b.cell.work_date) == key)
        {
            kept.push(PunchImportDeclaredKept {
                employee_id: key.0,
                employee_number: b.employee_number.clone(),
                employee_name: b.employee_name.clone(),
                work_date: key.1,
                value: b.cell.value.clone(),
                source_rows: b.source_rows.clone(),
            });
        }
        false
    });
    kept
}

pub(super) fn collect_judged_outcomes(
    judged: &mut [Judged],
    built: &[BuiltCell],
) -> (Vec<PunchImportRowError>, Vec<PunchImportLongSpan>) {
    let by_key: HashMap<_, _> = built
        .iter()
        .map(|b| ((b.cell.employee_id, b.cell.work_date), b))
        .collect();
    let (mut errors, mut long_spans) = (Vec::new(), Vec::new());

    for item in judged.iter_mut() {
        let found = by_key
            .get(&(item.cell.employee_id, item.cell.work_date))
            .copied();
        let source_rows = found.map_or_else(Vec::new, |b| b.source_rows.clone());
        let row_number = source_rows.first().copied().unwrap_or(1);

        let mut exceeds = false;
        let span_pair = item
            .preview
            .long_span_minutes
            .zip(found.and_then(|b| b.span_minutes))
            .filter(|&(threshold, span)| span > threshold);
        if let Some((threshold_minutes, span_minutes)) = span_pair {
            let confirmed = match item.outcome {
                Outcome::Refused("span_too_long") => Some(false),
                Outcome::Write(..) | Outcome::Unchanged => Some(true),
                Outcome::Refused(_) | Outcome::Conflict(_) => None,
            };
            if let Some(confirmed) = confirmed {
                exceeds = true;
                long_spans.push(PunchImportLongSpan {
                    employee_id: item.cell.employee_id,
                    employee_number: found.and_then(|b| b.employee_number.clone()),
                    employee_name: found.map_or_else(String::new, |b| b.employee_name.clone()),
                    work_date: item.cell.work_date,
                    value: item.cell.value.clone(),
                    span_minutes,
                    threshold_minutes,
                    source_rows: source_rows.clone(),
                    confirmed,
                });
            }
        }
        if !exceeds {
            item.cell.long_span_confirmed = false;
        }
        match item.outcome {
            Outcome::Refused(code) => errors.push(err_rows(
                row_number,
                source_rows,
                code,
                format!("cell refused on {}: {code}", item.cell.work_date),
            )),
            Outcome::Conflict(_) => errors.push(err_rows(
                row_number,
                source_rows,
                "entry_conflict",
                format!("concurrent update conflict on {}", item.cell.work_date),
            )),
            Outcome::Write(..) | Outcome::Unchanged => {}
        }
    }
    long_spans.sort_by(|a, b| {
        a.source_rows
            .first()
            .cmp(&b.source_rows.first())
            .then_with(|| (a.work_date, a.employee_id).cmp(&(b.work_date, b.employee_id)))
    });
    (errors, long_spans)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
    use super::*;
    use console_attendance_application::records_read::{CellPreview, MarkCounts};
    use console_attendance_domain::records::EntryKind;
    use console_attendance_domain::schedule::Window;
    use time::macros::date;

    const DAY: Date = date!(2026 - 10 - 15);

    #[test]
    fn judged_outcomes_preserve_exact_source_rows_and_clear_unneeded_confirmation() {
        let emp_normal = Uuid::new_v4();
        let emp_long = Uuid::new_v4();
        let rows = vec![
            ParsedPunchRow {
                row_number: 5,
                employee_id: Some(emp_normal),
                employee_number: Some("E-1".into()),
                employee_name: None,
                work_date: DAY,
                clock_in_minutes: 540,
                clock_out_minutes: Some(1080),
            },
            ParsedPunchRow {
                row_number: 12,
                employee_id: Some(emp_long),
                employee_number: Some("E-2".into()),
                employee_name: None,
                work_date: DAY,
                clock_in_minutes: 300,
                clock_out_minutes: Some(1380),
            },
        ];
        let people = People {
            on_file: HashMap::new(),
            rows: vec![Ok((emp_normal, None)), Ok((emp_long, None))],
        };
        let confirmed = HashSet::from([(emp_normal, DAY)]);
        let (built, errs, held) = build_cells(&rows, &people, &HashMap::new(), &confirmed);
        assert!(errs.is_empty() && held.is_empty());

        let mut judged: Vec<Judged> = built
            .iter()
            .map(|b| {
                let is_long = b.cell.employee_id == emp_long;
                Judged {
                    cell: b.cell.clone(),
                    outcome: if is_long {
                        Outcome::Refused("span_too_long")
                    } else {
                        Outcome::Write(crate::records::write::Write {
                            kind: EntryKind::Times,
                            segments: vec![Window {
                                start: 540,
                                end: 1080,
                            }],
                            declared: None,
                            break_minutes: None,
                            gap_minutes: None,
                        })
                    },
                    preview: CellPreview {
                        employee_id: b.cell.employee_id,
                        work_date: DAY,
                        long_span_minutes: Some(960),
                        status: if is_long { "REFUSED" } else { "OK" },
                        code: is_long.then_some("span_too_long"),
                        after: None,
                        approves_minutes: 0,
                    },
                    before: MarkCounts::default(),
                    after: MarkCounts::default(),
                    adjusted: Vec::new(),
                }
            })
            .collect();

        let (judged_errs, long_spans) = collect_judged_outcomes(&mut judged, &built);
        assert_eq!(judged_errs.len(), 1);
        assert_eq!(judged_errs[0].row_number, 12);
        assert_eq!(judged_errs[0].source_rows, vec![12]);
        assert_eq!(judged_errs[0].code, "span_too_long");
        assert_eq!(long_spans.len(), 1);
        assert_eq!(long_spans[0].employee_id, emp_long);
        assert_eq!(long_spans[0].source_rows, vec![12]);
        assert!(!long_spans[0].confirmed);
        let normal_item = judged
            .iter()
            .find(|j| j.cell.employee_id == emp_normal)
            .unwrap();
        assert!(!normal_item.cell.long_span_confirmed);
    }
}
