// SPDX-License-Identifier: LicenseRef-Proprietary
//! Employee resolution, cell assembly, source-row tracking, and long-span
//! outcome accounting for device punch batch imports.

use std::collections::{BTreeMap, HashMap, HashSet};

use console_attendance_application::punch_import::{
    GroupedPunch, ParsedPunchRow, PunchImportDeclaredKept, PunchImportLongSpan,
    PunchImportRowError, build_cell_value,
};
use console_attendance_application::records::CellInput;
use console_attendance_application::records_read::EntryRead;
use console_attendance_domain::records::EntryKind;
use sqlx::{Postgres, Row, Transaction};
use time::Date;
use uuid::Uuid;

use crate::records::cells::{Judged, Outcome};
use crate::records::entries;
use crate::schedule::ScheduleStoreError;

#[derive(Default)]
struct PunchGroup {
    employee_number: Option<String>,
    punches: Vec<GroupedPunch>,
}

pub(super) struct BuiltCell {
    pub cell: CellInput,
    pub employee_number: Option<String>,
    pub source_rows: Vec<usize>,
    pub span_minutes: Option<u32>,
}

fn err_rows(r: usize, rows: Vec<usize>, code: &str, msg: String) -> PunchImportRowError {
    PunchImportRowError {
        row_number: r,
        source_rows: rows,
        code: code.to_owned(),
        message: msg,
    }
}

pub(super) async fn resolve_employee_numbers(
    tx: &mut Transaction<'_, Postgres>,
    rows: &[ParsedPunchRow],
) -> Result<(HashMap<String, Option<Uuid>>, HashMap<Uuid, Option<String>>), ScheduleStoreError> {
    let numbers: Vec<String> = rows
        .iter()
        .filter_map(|r| r.employee_number.as_ref().map(|s| s.trim().to_owned()))
        .filter(|s| !s.is_empty())
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let explicit_ids: Vec<Uuid> = rows
        .iter()
        .filter_map(|r| r.employee_id)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();

    let mut by_number: HashMap<String, Option<Uuid>> = HashMap::new();
    if !numbers.is_empty() {
        let q = "SELECT id, employee_number FROM employees \
                 WHERE voided_at IS NULL AND employee_number = ANY($1)";
        for row in sqlx::query(q).bind(&numbers).fetch_all(tx.as_mut()).await? {
            let (id, num): (Uuid, String) = (row.try_get("id")?, row.try_get("employee_number")?);
            by_number
                .entry(num)
                .and_modify(|slot| *slot = None)
                .or_insert(Some(id));
        }
    }
    let mut known_ids: HashMap<Uuid, Option<String>> = HashMap::new();
    if !explicit_ids.is_empty() {
        let q = "SELECT id, employee_number FROM employees \
                 WHERE voided_at IS NULL AND id = ANY($1)";
        for row in sqlx::query(q)
            .bind(&explicit_ids)
            .fetch_all(tx.as_mut())
            .await?
        {
            known_ids.insert(row.try_get("id")?, row.try_get("employee_number")?);
        }
    }
    Ok((by_number, known_ids))
}

pub(super) async fn load_current_for_rows(
    tx: &mut Transaction<'_, Postgres>,
    rows: &[ParsedPunchRow],
    by_number: &HashMap<String, Option<Uuid>>,
    known_ids: &HashMap<Uuid, Option<String>>,
) -> Result<HashMap<(Uuid, Date), EntryRead>, ScheduleStoreError> {
    let (Some(first), Some(last)) = (
        rows.iter().map(|r| r.work_date).min(),
        rows.iter().map(|r| r.work_date).max(),
    ) else {
        return Ok(HashMap::new());
    };
    let mut ids: HashSet<Uuid> = known_ids.keys().copied().collect();
    ids.extend(by_number.values().flatten().copied());
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let id_vec: Vec<Uuid> = ids.into_iter().collect();
    entries::current(tx, first, last, Some(&id_vec)).await
}

fn resolve_row(
    row: &ParsedPunchRow,
    by_number: &HashMap<String, Option<Uuid>>,
    known_ids: &HashMap<Uuid, Option<String>>,
) -> Result<(Uuid, Option<String>), (&'static str, &'static str)> {
    match (row.employee_id, row.employee_number.as_deref()) {
        (Some(id), opt_num) if known_ids.contains_key(&id) => {
            let num = opt_num
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .or_else(|| known_ids.get(&id).and_then(Clone::clone));
            Ok((id, num))
        }
        (Some(_), _) => Err((
            "employee_not_found",
            "employee_id does not match an active employee",
        )),
        (None, Some(num)) => match by_number.get(num.trim()) {
            Some(Some(id)) => Ok((*id, Some(num.trim().to_owned()))),
            Some(None) => Err((
                "employee_ambiguous",
                "employee_number matches multiple employees",
            )),
            None => Err(("employee_not_found", "employee_number was not found")),
        },
        (None, None) => Err((
            "employee_missing",
            "row must include employee_id or employee_number",
        )),
    }
}

/// The cells the punches make and the row errors.
pub(super) fn build_cells(
    rows: &[ParsedPunchRow],
    by_number: &HashMap<String, Option<Uuid>>,
    known_ids: &HashMap<Uuid, Option<String>>,
    current: &HashMap<(Uuid, Date), EntryRead>,
    confirmed_long_spans: &HashSet<(Uuid, Date)>,
) -> (Vec<BuiltCell>, Vec<PunchImportRowError>) {
    let mut errors = Vec::new();
    let mut grouped: BTreeMap<(Uuid, Date), PunchGroup> = BTreeMap::new();
    for row in rows {
        match resolve_row(row, by_number, known_ids) {
            Ok((employee_id, emp_num)) => {
                let group = grouped.entry((employee_id, row.work_date)).or_default();
                if group.employee_number.is_none() {
                    group.employee_number = emp_num;
                }
                group.punches.push(GroupedPunch {
                    row_number: row.row_number,
                    clock_in_minutes: row.clock_in_minutes,
                    clock_out_minutes: row.clock_out_minutes,
                });
            }
            Err((code, msg)) => {
                errors.push(err_rows(
                    row.row_number,
                    vec![row.row_number],
                    code,
                    msg.to_owned(),
                ));
            }
        }
    }

    let mut built = Vec::with_capacity(grouped.len());
    for ((employee_id, work_date), group) in grouped {
        let mut source_rows: Vec<usize> = group.punches.iter().map(|p| p.row_number).collect();
        source_rows.sort_unstable();
        source_rows.dedup();
        match build_cell_value(work_date, &group.punches) {
            Ok((value, span_minutes)) => built.push(BuiltCell {
                cell: CellInput {
                    employee_id,
                    work_date,
                    value,
                    base_entry_id: current.get(&(employee_id, work_date)).map(|e| e.id),
                    long_span_confirmed: confirmed_long_spans.contains(&(employee_id, work_date)),
                    hours: None,
                    approves_minutes: 0,
                    clocked_at: None,
                },
                employee_number: group.employee_number,
                source_rows,
                span_minutes,
            }),
            Err(errs) => errors.extend(errs),
        }
    }
    (built, errors)
}

/// Takes out of the import the days that hold typed hours, whatever the punches would have
/// made of them: a punch never replaces hours someone typed. Runs after `judge`, so a day
/// outside the caller's scope has already been refused as any other row is and is never
/// listed here.
pub(super) fn keep_declared(
    judged: &mut Vec<Judged>,
    built: &[BuiltCell],
    current: &HashMap<(Uuid, Date), EntryRead>,
) -> Vec<PunchImportDeclaredKept> {
    let mut kept = Vec::new();
    judged.retain(|j| {
        let key = (j.cell.employee_id, j.cell.work_date);
        let typed = current
            .get(&key)
            .is_some_and(|e| e.kind == EntryKind::Declared);
        if !typed {
            return true;
        }
        if let Some(b) = built
            .iter()
            .find(|b| (b.cell.employee_id, b.cell.work_date) == key)
        {
            kept.push(PunchImportDeclaredKept {
                employee_id: key.0,
                employee_number: b.employee_number.clone(),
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
                work_date: DAY,
                clock_in_minutes: 540,
                clock_out_minutes: Some(1080),
            },
            ParsedPunchRow {
                row_number: 12,
                employee_id: Some(emp_long),
                employee_number: Some("E-2".into()),
                work_date: DAY,
                clock_in_minutes: 300,
                clock_out_minutes: Some(1380),
            },
        ];
        let known = HashMap::from([
            (emp_normal, Some("E-1".into())),
            (emp_long, Some("E-2".into())),
        ]);
        let confirmed = HashSet::from([(emp_normal, DAY)]);
        let (built, errs) =
            build_cells(&rows, &HashMap::new(), &known, &HashMap::new(), &confirmed);
        assert!(errs.is_empty());

        let mut judged: Vec<Judged> = built
            .iter()
            .map(|b| {
                let is_long = b.cell.employee_id == emp_long;
                Judged {
                    cell: b.cell.clone(),
                    outcome: if is_long {
                        Outcome::Refused("span_too_long")
                    } else {
                        Outcome::Write(crate::records::cells::Write {
                            kind: EntryKind::Times,
                            segments: vec![Window {
                                start: 540,
                                end: 1080,
                            }],
                            declared: None,
                            break_minutes: None,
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
