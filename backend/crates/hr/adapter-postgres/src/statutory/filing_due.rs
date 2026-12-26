// SPDX-License-Identifier: LicenseRef-Proprietary
//! The day each person's open acquisition report is due, read from the filings themselves so no
//! other screen counts the days again.
use super::{FilingQuery, filing_boundary, filing_deadline::pending, filing_query::query_rows};
use crate::HrError;
use console_hr_domain::text::parse_yyyy_mm_dd;
use console_platform_authz::Principal;
use console_platform_db::statutory_read::load_statutory_register;
use sqlx::{Postgres, Row, Transaction};
use std::collections::HashMap;
use time::Date;
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct AcquisitionDue {
    pub on: Date,
    pub insurer: String,
}

/// The first of each person's open acquisition reports, for everyone whose filings the reader lists.
/// Who files at all, and from which day, is the filing list's own rule: a hire day nobody recorded,
/// a freelancer and a report from before go-live are not in it.
pub(crate) async fn acquisitions_due(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
) -> Result<HashMap<Uuid, AcquisitionDue>, HrError> {
    sqlx::query("SET LOCAL jit = off")
        .execute(tx.as_mut())
        .await?;
    let org = *principal.org_id.as_uuid();
    let register = load_statutory_register(tx.as_mut()).await?;
    let bounds = filing_boundary::load(tx, org, false).await?;
    let query = FilingQuery {
        kind: Some("ACQUIRE".into()),
        ..FilingQuery::default()
    };
    let rows = query_rows(tx, principal, &query, &register, true, None, Some(bounds)).await?;
    let mut by_event = HashMap::<Uuid, AcquisitionDue>::new();
    for row in rows {
        let Some(due_on) = pending(&row, &register)?
            .and_then(|filing| filing.dates)
            .and_then(|dates| dates.due_on)
        else {
            continue;
        };
        let due = AcquisitionDue {
            on: parse_yyyy_mm_dd(&due_on)?,
            insurer: row.try_get("insurer")?,
        };
        for id in row.try_get::<Vec<String>, _>("inbox_ids")? {
            let event = id
                .rsplit(':')
                .next()
                .and_then(|id| Uuid::parse_str(id).ok())
                .ok_or_else(|| HrError::internal("filing task without its event"))?;
            keep_first(&mut by_event, event, due.clone());
        }
    }
    let events: Vec<Uuid> = by_event.keys().copied().collect();
    let people: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT id, employee_id FROM employee_lifecycle_events WHERE org_id = $1 AND id = ANY($2)",
    )
    .bind(org)
    .bind(events)
    .fetch_all(tx.as_mut())
    .await?;
    let mut due = HashMap::new();
    for (event, employee) in people {
        if let Some(first) = by_event.remove(&event) {
            keep_first(&mut due, employee, first);
        }
    }
    Ok(due)
}

fn keep_first(map: &mut HashMap<Uuid, AcquisitionDue>, key: Uuid, due: AcquisitionDue) {
    map.entry(key)
        .and_modify(|first| *first = due.clone().min(first.clone()))
        .or_insert(due);
}
