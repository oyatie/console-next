// SPDX-License-Identifier: LicenseRef-Proprietary
//! The figures a preview shows for the days it would write, under the weekly limit.

use std::collections::{BTreeMap, HashMap};

use sqlx::{Postgres, Transaction};
use time::Date;
use uuid::Uuid;

use super::cells::Judged;
use super::day::day_read;
use super::decisions::DayRecords;
use super::roster::Member;
use super::thresholds::RecordSettings;
use super::weekly_limit::{FirstRuleMonths, PartTime, lead, person_days};
use crate::schedule::ScheduleStoreError;
use crate::schedule::universe::{Universe, today_kst};

/// Shows each day as every reader will once the whole batch is saved: an earlier day of the
/// batch fills the week before a later one. `records` holds the days from [`lead`] of the
/// batch's first day on.
pub(super) async fn show_weekly(
    tx: &mut Transaction<'_, Postgres>,
    u: &Universe,
    members: &HashMap<Uuid, Member>,
    mut records: DayRecords,
    settings: &RecordSettings,
    judged: &mut [Judged],
) -> Result<(), ScheduleStoreError> {
    let mut shown: BTreeMap<Uuid, BTreeMap<Date, usize>> = BTreeMap::new();
    for (i, j) in judged.iter().enumerate() {
        if let Some(entry) = j.preview.after.as_ref().and_then(|a| a.entry.clone()) {
            let (person, date) = (j.cell.employee_id, j.cell.work_date);
            records.entries.insert((person, date), entry);
            shown.entry(person).or_default().insert(date, i);
        }
    }
    let people: Vec<Uuid> = shown.keys().copied().collect();
    let dates = || shown.values().flat_map(BTreeMap::keys).copied();
    let (Some(first), Some(last)) = (dates().min(), dates().max()) else {
        return Ok(());
    };
    let rules = FirstRuleMonths::load(tx).await?;
    let part_time = PartTime::load(tx, &people, lead(first), last).await?;
    let today = today_kst();
    for (person, days) in &shown {
        let (Some(m), Some((first, _)), Some((last, _))) = (
            members.get(person),
            days.first_key_value(),
            days.last_key_value(),
        ) else {
            continue;
        };
        for (date, _, e, entry) in person_days(
            u,
            m,
            lead(*first),
            *last,
            &mut records,
            settings,
            today,
            &part_time,
            |d| rules.weekly(d),
        )? {
            if let Some(i) = days.get(&date) {
                judged[*i].preview.after = Some(day_read(date, e, entry));
            }
        }
    }
    Ok(())
}
