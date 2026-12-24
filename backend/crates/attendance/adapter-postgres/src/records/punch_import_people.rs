// SPDX-License-Identifier: LicenseRef-Proprietary
//! Which person a punch row means: found by id or number, checked against every detail it gives.

use std::collections::{HashMap, HashSet};

use console_attendance_application::punch_import::ParsedPunchRow;
use console_platform_db::named_row::{Mismatch, NamedRow, mismatches};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::schedule::ScheduleStoreError;

pub(super) type Reason = (&'static str, &'static str);

/// The people a file means.
#[derive(Default)]
pub(super) struct People {
    pub numbers: HashMap<Uuid, Option<String>>,
    /// Row by row, the person its id or number found, or why there is none. A row whose details
    /// belong to different people keeps the one found, beside what does not agree.
    pub rows: Vec<Result<(Uuid, Option<Mismatch>), Reason>>,
}

pub(super) async fn load_people(
    tx: &mut Transaction<'_, Postgres>,
    rows: &[ParsedPunchRow],
) -> Result<People, ScheduleStoreError> {
    let numbers: HashSet<&str> = rows.iter().filter_map(number).collect();
    let numbers: Vec<&str> = numbers.into_iter().collect();
    let explicit_ids: Vec<Uuid> = rows
        .iter()
        .filter_map(|r| r.employee_id)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let found: Vec<(Uuid, Option<String>)> = sqlx::query_as(
        "SELECT id, employee_number FROM person_employees_current
          WHERE voided_at IS NULL AND (id = ANY($1) OR employee_number = ANY($2))",
    )
    .bind(&explicit_ids)
    .bind(&numbers)
    .fetch_all(tx.as_mut())
    .await?;
    // Who holds each number; nobody when several do.
    let mut holders: HashMap<&str, Option<Uuid>> = HashMap::new();
    for (id, number) in &found {
        if let Some(number) = number.as_deref() {
            let holder = holders.entry(number);
            holder.and_modify(|slot| *slot = None).or_insert(Some(*id));
        }
    }
    let known: HashSet<Uuid> = found.iter().map(|(id, _)| *id).collect();
    let meant: Vec<_> = rows.iter().map(|r| find(r, &holders, &known)).collect();

    let named: Vec<NamedRow<'_>> = rows
        .iter()
        .zip(&meant)
        .filter_map(|(row, person)| {
            Some(NamedRow {
                person: *person.as_ref().ok()?,
                number: number(row),
                name: row.employee_name.as_deref(),
            })
        })
        .collect();
    let mut held = mismatches(tx.as_mut(), &named).await?.into_iter();
    let rows = meant
        .into_iter()
        .map(|person| person.map(|id| (id, held.next().flatten())))
        .collect();
    Ok(People {
        numbers: found.into_iter().collect(),
        rows,
    })
}

fn number(row: &ParsedPunchRow) -> Option<&str> {
    let number = row.employee_number.as_deref().map(str::trim);
    number.filter(|s| !s.is_empty())
}

fn find(
    row: &ParsedPunchRow,
    holders: &HashMap<&str, Option<Uuid>>,
    known: &HashSet<Uuid>,
) -> Result<Uuid, Reason> {
    match (row.employee_id, number(row)) {
        (Some(id), _) if known.contains(&id) => Ok(id),
        (Some(_), _) => Err((
            "employee_not_found",
            "employee_id does not match an active employee",
        )),
        (None, Some(number)) => match holders.get(number) {
            Some(Some(id)) => Ok(*id),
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
