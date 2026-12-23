// SPDX-License-Identifier: LicenseRef-Proprietary
//! The work pattern people follow on a day, for a caller that changes their placement.

use std::collections::BTreeMap;

use console_attendance_domain::schedule::winner;
use sqlx::{Postgres, Transaction};
use time::Date;
use uuid::Uuid;

use super::ScheduleStoreError;
use super::org::{load_org, load_roster};
use super::universe::load_layers;

/// The pattern that decides each of `people`'s day `on`, as the schedule resolves it from what
/// this transaction sees; `None` where nothing sets one. Someone not placed that day is left out.
///
/// # Errors
/// Database faults, or a stored row that cannot be read.
pub async fn deciding_patterns_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    people: &[Uuid],
    on: Date,
) -> Result<BTreeMap<Uuid, Option<Uuid>>, ScheduleStoreError> {
    let org = load_org(tx).await?;
    let layers = load_layers(tx).await?;
    let mut out = BTreeMap::new();
    for person in load_roster(tx, on, None).await? {
        if people.contains(&person.id) {
            let refs = layers.for_person(&org, &person);
            out.insert(person.id, winner(&refs, on).map(|layer| layer.pattern_id));
        }
    }
    Ok(out)
}
