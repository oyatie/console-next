// SPDX-License-Identifier: LicenseRef-Proprietary
//! The blocking marks a month close counts: every person-day in the close's scope, judged as the grid judges it.

use std::collections::BTreeMap;

use console_attendance_domain::records::{Mark, Tone};
use sqlx::{Postgres, Transaction};
use time::{Date, Duration};
use uuid::Uuid;

use super::day::{Evaluated, evaluate_day};
use super::decisions::DayRecords;
use super::roster::load_members;
use super::thresholds::RecordSettings;
use crate::schedule::ScheduleStoreError;
use crate::schedule::org::load_org;
use crate::schedule::preview::branch_of;
use crate::schedule::universe::{Universe, today_kst};

pub(super) fn count_blocking(counts: &mut BTreeMap<Mark, i64>, day: &Evaluated) {
    for mark in &day.marks {
        if mark.tone_on(day.declared) == Tone::Blocking {
            *counts.entry(*mark).or_insert(0) += 1;
        }
    }
}

/// Blocking marks from `first` through `last`, by mark; `branch` limits them to the people placed there.
pub(crate) async fn blocking_marks(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    first: Date,
    last: Date,
    branch: Option<Uuid>,
) -> Result<BTreeMap<Mark, i64>, ScheduleStoreError> {
    let today = today_kst();
    let model = load_org(tx).await?;
    let u = Universe::load(tx, model, (first.year(), last.year())).await?;
    let members = load_members(tx, first, last, None).await?;
    let settings =
        RecordSettings::load(tx, org, members.iter().flat_map(|m| m.setting_entities())).await?;
    let ids: Vec<Uuid> = members.iter().map(|m| m.id).collect();
    let records = DayRecords::load(tx, org, first, last, &ids).await?;
    let mut counts = BTreeMap::new();
    for member in &members {
        let mut day = first;
        while day <= last {
            if let Some(person) = member.on(day)
                && branch.is_none_or(|b| branch_of(&u, &person) == Some(b))
            {
                let entry = records.entries.get(&(member.id, day));
                let thresholds = settings.for_entity(person.legal_entity_id)?;
                let evaluated = evaluate_day(&u, &person, day, entry, &records, today, thresholds);
                count_blocking(&mut counts, &evaluated);
            }
            day += Duration::days(1);
        }
    }
    Ok(counts)
}
