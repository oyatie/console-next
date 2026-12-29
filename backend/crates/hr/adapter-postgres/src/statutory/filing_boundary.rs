// SPDX-License-Identifier: LicenseRef-Proprietary
//! Invert the shared register clock once per rule, before scanning event candidates.
use crate::HrError;
use console_compliance_domain::statutory::filing::{
    FilingAnchor, FilingAnchors, FilingRule, dates,
};
use console_hr_domain::text::parse_yyyy_mm_dd;
use serde_json::{Value, json};
use sqlx::{Postgres, Row, Transaction, types::Json};
use time::Date;
use uuid::Uuid;

/// `reported_exits`: an exit case without its event yet is a source too. No list has those, so none may fail with them.
pub(super) async fn load(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    reported_exits: bool,
) -> Result<Value, HrError> {
    let exits: Vec<Option<Date>> = if reported_exits {
        sqlx::query_scalar(
            "SELECT ARRAY[min(effective_exit_date),max(effective_exit_date)] FROM employee_exit_cases \
             WHERE org_id=$1 AND exit_lifecycle_event_id IS NULL",
        )
        .bind(org)
        .fetch_one(tx.as_mut())
        .await?
    } else {
        Vec::new()
    };
    let rows = sqlx::query(include_str!("filing_periods.sql"))
        .bind(org)
        .bind(exits)
        .fetch_all(tx.as_mut())
        .await?;
    let mut bounds = Vec::new();
    for row in rows {
        let go_live: Date = row.try_get("go_live_on")?;
        let Json(rule): Json<FilingRule> = row.try_get("filing_rule")?;
        let cutoff = earliest_event_on(&rule, go_live, row.try_get("first_possible_on")?)?
            .map(|date| date.to_string());
        let Json(periods): Json<Vec<Value>> = row.try_get("periods")?;
        for mut period in periods {
            period["earliest_event_on"] = json!(cutoff);
            bounds.push(period);
        }
    }
    Ok(Value::Array(bounds))
}

fn earliest_event_on(
    rule: &FilingRule,
    go_live: Date,
    from: Date,
) -> Result<Option<Date>, HrError> {
    // Birthdays and requests have independent anchors; only their exact assessment can exclude them.
    if rule.age_trigger_years.is_some() || rule.deadline.anchor == FilingAnchor::RequestDate {
        return Ok(None);
    }
    let due = |on: Date| -> Result<Option<Date>, HrError> {
        // The transfer A-side exit can only precede these event-owned anchors.
        Ok(dates(
            rule,
            &FilingAnchors {
                effective_date: Some(on),
                acquire_date: Some(on),
                exit_date: Some(on),
                loss_date: Some(rule.loss_on(on)?),
                work_month: Some(on),
                request_date: Some(on),
            },
            &[],
        )?
        .due_on
        .as_deref()
        .map(parse_yyyy_mm_dd)
        .transpose()?)
    };
    if due(from)?.is_none() {
        return Ok(None);
    }
    // Register clocks are monotone, including month boundaries and holiday roll.
    // Rules reach back decades and deadlines weeks, so the halving first tries the last weeks.
    let mut back = 32;
    let (mut low, mut high) = (from.to_julian_day(), go_live.max(from).to_julian_day());
    while low < high {
        let middle = (low + (high - low) / 2).max(high - back);
        let on = Date::from_julian_day(middle).map_err(|e| HrError::internal(e.to_string()))?;
        if due(on)?.is_some_and(|d| d < go_live) {
            low = middle + 1;
        } else {
            high = middle;
            back *= 4;
        }
    }
    Ok(Some(
        Date::from_julian_day(low).map_err(|e| HrError::internal(e.to_string()))?,
    ))
}
