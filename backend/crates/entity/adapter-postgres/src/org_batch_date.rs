// SPDX-License-Identifier: LicenseRef-Proprietary
//! The day a setup batch takes effect: never after today, never before the
//! record it stands on.
use console_entity_domain::Refusal;
use serde_json::Value;
use uuid::Uuid;

use crate::org_batch::Run;
use crate::org_tree::Head;
use crate::{PgEntityError, Tx};

/// The batch's day: its own, or today. Setup applies at once, so a change
/// that waits for its day is an org change and is refused here.
pub(crate) fn effective(
    named: Option<time::Date>,
    today: time::Date,
) -> Result<time::Date, PgEntityError> {
    match named {
        Some(date) if date > today => {
            Err(Refusal::field("effective_date", "org_setup_date_future").into())
        }
        Some(date) => Ok(date),
        None => Ok(today),
    }
}

/// A dated write stands on what is already recorded: a change is never
/// before the unit's current record, a unit never before its parent's first. The unit of a
/// workplace starts at the opening date typed since, when that is what the write needs.
pub(crate) async fn stands(
    tx: &mut Tx<'_>,
    run: &Run<'_>,
    current: Option<&Head>,
    attributes: &Value,
) -> Result<(), PgEntityError> {
    let on = run.today.to_string();
    if current
        .and_then(|head| head.attributes["effective_from"].as_str())
        .is_some_and(|recorded| recorded > on.as_str())
    {
        return Err(Refusal::field("effective_date", "org_setup_date_before_current").into());
    }
    let parent = attributes["parent_id"]
        .as_str()
        .and_then(|id| Uuid::parse_str(id).ok());
    if let Some(parent) = parent {
        if first_day(tx, parent)
            .await?
            .is_some_and(|first| first > run.today)
            && !crate::site_unit::start_at_opening(tx, run, parent).await?
        {
            return Err(Refusal::field("effective_date", "org_setup_date_before_parent").into());
        }
    }
    Ok(())
}

/// The day the unit's first record starts.
pub(crate) async fn first_day(
    tx: &mut Tx<'_>,
    unit: Uuid,
) -> Result<Option<time::Date>, PgEntityError> {
    Ok(sqlx::query_scalar(
        "SELECT min(entity_try_iso_date(attributes->>'effective_from')) FROM org_unit_revisions WHERE org_unit_id = $1",
    )
    .bind(unit)
    .fetch_one(tx.as_mut())
    .await?)
}
