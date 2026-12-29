// SPDX-License-Identifier: LicenseRef-Proprietary
//! Rank the canonical assessment before hydrating the bounded visible page.
use super::filing_query::{query_rows, task_prefix};
use super::{FilingPage, FilingQuery, FilingTask, filing_read};
use crate::HrError;
use console_compliance_domain::statutory::StatutoryRegister;
use console_hr_application::statutory::FilingAssessment;
use console_hr_domain::text::parse_yyyy_mm_dd;
use console_platform_authz::Principal;
use futures::future::BoxFuture;
use sqlx::{PgConnection, Postgres, Row, Transaction, postgres::PgRow};
use std::{collections::HashMap, sync::Arc};
use time::{
    OffsetDateTime, PrimitiveDateTime,
    macros::{offset, time},
};
use uuid::Uuid;

type Cursor = (Option<OffsetDateTime>, OffsetDateTime, String);

/// Where a filing stands in the queue, by its fields in turn: due, recorded, then its text id. Of that id only the
/// part up to the event is written out for every filing, and events compare as their text does.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Position {
    due: i128,
    created: i128,
    task: Arc<str>,
    event: Uuid,
}

/// Every filing of the company is compared: as a number that is one step. Without a date it comes last.
fn instant(at: Option<OffsetDateTime>) -> i128 {
    at.map_or(i128::MAX, OffsetDateTime::unix_timestamp_nanos)
}

impl Position {
    fn id(&self) -> String {
        format!("{}{}", self.task, self.event)
    }

    fn follows(&self, (due, created, id): &Cursor) -> bool {
        (self.due, self.created)
            .cmp(&(instant(*due), instant(Some(*created))))
            .then_with(|| self.id().cmp(id))
            .is_gt()
    }
}

/// Assess the rank before hydrating; admission and auditing live at the canonical entry.
pub(super) async fn load(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    query: &FilingQuery,
    register: impl for<'c> FnOnce(
        &'c mut PgConnection,
    ) -> BoxFuture<'c, Result<StatutoryRegister, HrError>>
    + Send,
    after: Option<Cursor>,
) -> Result<(FilingPage, bool), HrError> {
    sqlx::query("SET LOCAL jit = off")
        .execute(tx.as_mut())
        .await?;
    let limit = query.page_limit();
    let bounds = super::filing_boundary::load(tx, *principal.org_id.as_uuid(), false).await?;
    let mut candidates = if query.kind.as_deref() == Some("AGE60") {
        Vec::new()
    } else {
        query_rows(tx, principal, query, None, true, None, Some(bounds.clone())).await?
    };
    // Asked for here and not earlier: another reader of the same request loads it while the filings are ranked.
    let register = &register(tx.as_mut()).await?;
    // Only a reader of sensitive facts lists birthday-derived losses; nobody else counts them.
    if query.kind.as_deref().is_none_or(|kind| kind == "AGE60")
        && super::filings::reads_sensitive(principal)
    {
        let years = register
            .filing_rules()
            .iter()
            .filter(|rule| rule.insurer == "NPS" && rule.filing_kind == "AGE60")
            .filter_map(|rule| rule.age_trigger_years)
            .min();
        let has_birth = if let Some(years) = years {
            sqlx::query_scalar::<_, bool>(include_str!("filing_birthday_exists.sql"))
                .bind(principal.org_id.as_uuid())
                .bind(query.inbox_as_of)
                .bind(i32::from(years))
                .fetch_one(tx.as_mut())
                .await?
        } else {
            false
        };
        if has_birth {
            let age_query = FilingQuery {
                kind: Some("AGE60".into()),
                ..query.clone()
            };
            candidates.extend(
                query_rows(
                    tx,
                    principal,
                    &age_query,
                    Some(register),
                    true,
                    None,
                    Some(bounds.clone()),
                )
                .await?,
            );
        }
    }
    let mut positions = Vec::new();
    for row in candidates {
        let events: Vec<Uuid> = row.try_get("event_ids")?;
        let created: Vec<OffsetDateTime> = row.try_get("inbox_created")?;
        let created: Vec<_> = created.into_iter().map(|at| instant(Some(at))).collect();
        for insurer in row.try_get::<Vec<String>, _>("insurers")? {
            let Some(assessment) = pending(&row, &insurer, register)? else {
                continue;
            };
            let due = instant(due(assessment
                .dates
                .as_ref()
                .and_then(|dates| dates.due_on.as_deref()))?);
            let task: Arc<str> = task_prefix(row.try_get("kind")?, &insurer).into();
            positions.extend(
                events
                    .iter()
                    .zip(&created)
                    .map(|(event, created)| Position {
                        due,
                        created: *created,
                        task: task.clone(),
                        event: *event,
                    }),
            );
        }
    }
    let total = i64::try_from(positions.len()).unwrap_or(i64::MAX);
    if let Some(after) = &after {
        positions.retain(|position| position.follows(after));
    }
    let mut items = Vec::new();
    let mut exact = true;
    let mut scanned = 0;
    for batch in ranked_batches(&mut positions, limit.saturating_add(1)) {
        scanned += batch.len();
        let ids: Vec<_> = batch.iter().map(Position::id).collect();
        let rows = query_rows(
            tx,
            principal,
            query,
            Some(register),
            false,
            Some(ids.clone()),
            Some(bounds.clone()),
        )
        .await?;
        let mut hydrated: HashMap<_, _> = hydrate(tx, principal, query, register, rows)
            .await?
            .into_iter()
            .map(|task| (task.inbox_id(), task))
            .collect();
        for id in &ids {
            if let Some(task) = hydrated.remove(id) {
                items.push(task);
            } else {
                exact = false;
            }
        }
        if items.len() > limit {
            break;
        }
    }
    let total = if !exact && after.is_none() && scanned == positions.len() {
        exact = true;
        i64::try_from(items.len()).unwrap_or(i64::MAX)
    } else if exact {
        total
    } else {
        i64::try_from(items.len()).unwrap_or(i64::MAX)
    };
    let more = items.len() > limit;
    items.truncate(limit);
    Ok((
        FilingPage {
            items,
            total,
            pending: total,
            next: more.then(|| "more".into()),
        },
        exact,
    ))
}

/// The assessment of a filing still to be made; `None` once it is made or never was one.
pub(super) fn pending(
    row: &PgRow,
    insurer: &str,
    register: &StatutoryRegister,
) -> Result<Option<FilingAssessment>, HrError> {
    if terminal_receipt(row)? {
        return Ok(None);
    }
    Ok(filing_read::assessment(row, insurer, register)?
        .filter(|a| !matches!(a.state, "DONE" | "NOT_APPLICABLE" | "COVERED")))
}

async fn hydrate(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    query: &FilingQuery,
    register: &StatutoryRegister,
    rows: Vec<PgRow>,
) -> Result<Vec<FilingTask>, HrError> {
    let mut pending = Vec::new();
    for row in rows {
        if !terminal_receipt(&row)? {
            pending.push(row);
        }
    }
    Ok(
        super::filings::visible_tasks(tx, principal, query, register, pending)
            .await?
            .into_iter()
            .filter(|task| !task.resolved())
            .collect(),
    )
}

fn terminal_receipt(row: &PgRow) -> Result<bool, HrError> {
    Ok(matches!(
        row.try_get::<Option<String>, _>("action")?.as_deref(),
        Some("COMPLETE" | "NOT_APPLICABLE")
    ))
}

fn due(on: Option<&str>) -> Result<Option<OffsetDateTime>, HrError> {
    on.map(|on| {
        Ok(
            PrimitiveDateTime::new(parse_yyyy_mm_dd(on)?, time!(23:59:59.999999))
                .assume_offset(offset!(+9)),
        )
    })
    .transpose()
}

/// Rank the first hydration batch up front. Sort the rest only if hydration needs another batch.
fn ranked_batches(positions: &mut [Position], size: usize) -> impl Iterator<Item = &[Position]> {
    let split = size.min(positions.len());
    if split < positions.len() {
        positions.select_nth_unstable(split);
    }
    let (first, rest) = positions.split_at_mut(split);
    [first, rest].into_iter().flat_map(move |part| {
        part.sort_unstable();
        part.chunks(size)
    })
}

#[test]
fn hydration_batches_follow_the_full_cursor_order_even_when_the_first_batch_is_insufficient() {
    let early = OffsetDateTime::UNIX_EPOCH;
    let late = early + time::Duration::days(1);
    let at = |due, created, insurer, event| {
        let position = Position {
            due: instant(due),
            created: instant(Some(created)),
            task: task_prefix("ACQUIRE", insurer).into(),
            event: Uuid::from_u128(event),
        };
        let cursor: Cursor = (due, created, position.id());
        (position, cursor)
    };
    let mut expected = vec![
        at(None, early, "EI", 1),
        at(Some(late), early, "EI", 2),
        at(Some(early), late, "EI", 3),
        at(Some(early), early, "NPS", 4),
        at(Some(early), early, "NPS", 1 << 100),
        at(Some(early), early, "NHIS", 5),
    ];
    let positions: Vec<_> = expected.iter().map(|(p, _)| p.clone()).collect();
    // The queue is ordered by the text id, whose parts the ranking compares.
    expected.sort_by_key(|(_, (due, created, id))| (due.is_none(), *due, *created, id.clone()));
    let (expected, cursors): (Vec<_>, Vec<_>) = expected.into_iter().unzip();
    for (i, cursor) in cursors.iter().enumerate() {
        let left: Vec<_> = expected.iter().filter(|p| p.follows(cursor)).collect();
        assert_eq!(left, expected[i + 1..].iter().collect::<Vec<_>>());
    }
    for size in [1, 2, positions.len(), positions.len() + 1] {
        let mut input = positions.clone();
        let actual: Vec<_> = ranked_batches(&mut input, size)
            .flatten()
            .cloned()
            .collect();
        assert_eq!(actual, expected);
    }
    assert!(ranked_batches(&mut [], 2).next().is_none());
}
