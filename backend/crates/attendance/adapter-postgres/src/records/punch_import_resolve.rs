// SPDX-License-Identifier: LicenseRef-Proprietary
//! Employee resolution and cell construction for device punch batch imports.

use std::collections::{BTreeMap, HashMap, HashSet};

use console_attendance_application::punch_import::{ParsedPunchRow, PunchImportRowError};
use console_attendance_application::records::CellInput;
use console_attendance_application::records_read::EntryRead;
use sqlx::{Postgres, Row, Transaction};
use time::Date;
use uuid::Uuid;

use crate::records::cells::{Judged, Outcome};
use crate::records::entries;
use crate::schedule::ScheduleStoreError;

fn fmt_minute(min: u16) -> String {
    if min >= 1440 {
        let m = min - 1440;
        format!("{:02}:{:02}+", m / 60, m % 60)
    } else {
        format!("{:02}:{:02}", min / 60, min % 60)
    }
}

pub(super) fn format_segments_grammar(pairs: &[(u16, Option<u16>)]) -> String {
    let mut closed: Vec<(u16, u16)> = pairs
        .iter()
        .filter_map(|(s, e)| e.map(|end| (*s, end)))
        .collect();
    closed.sort_unstable();
    if !closed.is_empty() {
        return closed
            .into_iter()
            .map(|(s, e)| {
                let end_str = if e >= 1440 {
                    fmt_minute(e)
                } else {
                    format!("{:02}:{:02}", e / 60, e % 60)
                };
                format!("{:02}:{:02}-{end_str}", s / 60, s % 60)
            })
            .collect::<Vec<_>>()
            .join(",");
    }
    let first_in = pairs.iter().map(|(s, _)| *s).min().unwrap_or(0);
    format!("{:02}:{:02}-", first_in / 60, first_in % 60)
}

pub(super) async fn resolve_employee_numbers(
    tx: &mut Transaction<'_, Postgres>,
    rows: &[ParsedPunchRow],
) -> Result<(HashMap<String, Option<Uuid>>, HashSet<Uuid>), ScheduleStoreError> {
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
        let found = sqlx::query(
            "SELECT id, employee_number FROM employees \
             WHERE voided_at IS NULL AND employee_number = ANY($1)",
        )
        .bind(&numbers)
        .fetch_all(tx.as_mut())
        .await?;
        for row in found {
            let id: Uuid = row.try_get("id")?;
            let num: String = row.try_get("employee_number")?;
            by_number
                .entry(num)
                .and_modify(|slot| *slot = None)
                .or_insert(Some(id));
        }
    }

    let mut known_ids = HashSet::new();
    if !explicit_ids.is_empty() {
        let found: Vec<Uuid> =
            sqlx::query_scalar("SELECT id FROM employees WHERE voided_at IS NULL AND id = ANY($1)")
                .bind(&explicit_ids)
                .fetch_all(tx.as_mut())
                .await?;
        known_ids.extend(found);
    }
    Ok((by_number, known_ids))
}

pub(super) async fn load_current_for_rows(
    tx: &mut Transaction<'_, Postgres>,
    rows: &[ParsedPunchRow],
    by_number: &HashMap<String, Option<Uuid>>,
    known_ids: &HashSet<Uuid>,
) -> Result<HashMap<(Uuid, Date), EntryRead>, ScheduleStoreError> {
    let (Some(first), Some(last)) = (
        rows.iter().map(|r| r.work_date).min(),
        rows.iter().map(|r| r.work_date).max(),
    ) else {
        return Ok(HashMap::new());
    };
    let mut ids: HashSet<Uuid> = known_ids.iter().copied().collect();
    ids.extend(by_number.values().flatten().copied());
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let id_vec: Vec<Uuid> = ids.into_iter().collect();
    entries::current(tx, first, last, Some(&id_vec)).await
}

type PunchSlot = (u16, Option<u16>);
type PunchGroupMap = BTreeMap<(Uuid, Date), Vec<PunchSlot>>;

pub(super) fn build_cells(
    rows: &[ParsedPunchRow],
    by_number: &HashMap<String, Option<Uuid>>,
    known_ids: &HashSet<Uuid>,
    current: &HashMap<(Uuid, Date), EntryRead>,
) -> (Vec<CellInput>, Vec<PunchImportRowError>) {
    let mut errors = Vec::new();
    let mut grouped: PunchGroupMap = BTreeMap::new();

    for row in rows {
        let resolved_id = match (row.employee_id, row.employee_number.as_deref()) {
            (Some(id), _) if known_ids.contains(&id) => Some(id),
            (Some(_), _) => {
                errors.push(PunchImportRowError {
                    row_number: row.row_number,
                    code: "employee_not_found".into(),
                    message: "employee_id does not match an active employee".into(),
                });
                None
            }
            (None, Some(num)) => match by_number.get(num.trim()) {
                Some(Some(id)) => Some(*id),
                Some(None) => {
                    errors.push(PunchImportRowError {
                        row_number: row.row_number,
                        code: "employee_ambiguous".into(),
                        message: "employee_number matches multiple employees".into(),
                    });
                    None
                }
                None => {
                    errors.push(PunchImportRowError {
                        row_number: row.row_number,
                        code: "employee_not_found".into(),
                        message: "employee_number was not found".into(),
                    });
                    None
                }
            },
            (None, None) => {
                errors.push(PunchImportRowError {
                    row_number: row.row_number,
                    code: "employee_missing".into(),
                    message: "row must include employee_id or employee_number".into(),
                });
                None
            }
        };
        if let Some(employee_id) = resolved_id {
            grouped
                .entry((employee_id, row.work_date))
                .or_default()
                .push((row.clock_in_minutes, row.clock_out_minutes));
        }
    }

    let cells = grouped
        .into_iter()
        .map(|((employee_id, work_date), pairs)| CellInput {
            employee_id,
            work_date,
            value: format_segments_grammar(&pairs),
            base_entry_id: current.get(&(employee_id, work_date)).map(|e| e.id),
            long_span_confirmed: true,
        })
        .collect();
    (cells, errors)
}

pub(super) fn collect_judged_errors(judged: &[Judged]) -> Vec<PunchImportRowError> {
    judged
        .iter()
        .enumerate()
        .filter_map(|(idx, item)| match item.outcome {
            Outcome::Refused(code) => Some(PunchImportRowError {
                row_number: idx + 1,
                code: code.to_owned(),
                message: format!("cell refused on {}: {code}", item.cell.work_date),
            }),
            Outcome::Conflict(_) => Some(PunchImportRowError {
                row_number: idx + 1,
                code: "entry_conflict".into(),
                message: format!("concurrent update conflict on {}", item.cell.work_date),
            }),
            Outcome::Write(..) | Outcome::Unchanged => None,
        })
        .collect()
}
