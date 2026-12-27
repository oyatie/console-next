// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a month close counts: every person-day in its scope, judged as the grid judges it.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use console_attendance_application::{DaysBeforeStart, NamedPerson};
use console_attendance_domain::records::{EntryKind, Mark, Tone};
use sqlx::{Postgres, Transaction};
use time::{Date, Duration};
use uuid::Uuid;

use super::day::evaluate_day;
use super::decisions::DayRecords;
use super::roster::{Member, load_members};
use super::thresholds::RecordSettings;
use crate::schedule::ScheduleStoreError;
use crate::schedule::org::load_org;
use crate::schedule::preview::branch_of;
use crate::schedule::universe::{Universe, today_kst};

/// What a month close counts of the days in its scope.
pub(crate) struct CloseDays {
    pub marks: BTreeMap<Mark, i64>,
    /// The days before the company started that are without a record or a schedule, the most people first.
    pub before_start: Vec<DaysBeforeStart>,
    /// The whole month was before it.
    pub nothing: bool,
}

/// The days from `first` through `last`; `branch` limits them to the people placed there.
pub(crate) async fn close_days(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    first: Date,
    last: Date,
    branch: Option<Uuid>,
) -> Result<CloseDays, ScheduleStoreError> {
    let today = today_kst();
    let model = load_org(tx).await?;
    let u = Universe::load(tx, model, (first.year(), last.year())).await?;
    let members = load_members(tx, first, last, None).await?;
    let settings =
        RecordSettings::load(tx, org, members.iter().flat_map(|m| m.setting_entities())).await?;
    let ids: Vec<Uuid> = members.iter().map(|m| m.id).collect();
    let records = DayRecords::load(tx, org, first, last, &ids).await?;
    let (mut marks, mut before_start) = (BTreeMap::new(), Vec::new());
    for member in &members {
        let mut early: Option<(Date, Date, i64)> = None;
        let mut day = first;
        while day <= last {
            if let Some(person) = member.on(day)
                && branch.is_none_or(|b| branch_of(&u, &person) == Some(b))
            {
                let entry = records.entries.get(&(member.id, day));
                let thresholds = settings.for_entity(person.legal_entity_id)?;
                let evaluated = evaluate_day(&u, &person, day, entry, &records, today, thresholds);
                if evaluated.not_yet {
                    let (from, _, days) = early.unwrap_or((day, day, 0));
                    early = Some((from, day, days + 1));
                }
                // The sheet shows when somebody still at work came; their hours no close may leave out.
                if day >= today && entry.is_some_and(|e| e.kind == EntryKind::ClockInOnly) {
                    *marks.entry(Mark::MissingOut).or_insert(0) += 1;
                }
                for mark in evaluated.marks {
                    if mark.tone_on(evaluated.declared) == Tone::Blocking {
                        *marks.entry(mark).or_insert(0) += 1;
                    }
                }
            }
            day += Duration::days(1);
        }
        if let Some(span) = early {
            add(&mut before_start, span, member);
        }
    }
    before_start.sort_by_key(|s| Reverse(s.people));
    Ok(CloseDays {
        marks,
        before_start,
        nothing: u.beginnings.before(last),
    })
}

/// People short of the same days are one line, which names the first three of them.
fn add(all: &mut Vec<DaysBeforeStart>, (from, to, days): (Date, Date, i64), member: &Member) {
    let person = NamedPerson {
        employee_id: member.id,
        name: member.name.clone(),
    };
    match all
        .iter_mut()
        .find(|s| (s.from, s.to, s.days) == (from, to, days))
    {
        Some(same) => {
            same.people += 1;
            if same.named.len() < 3 {
                same.named.push(person);
            }
        }
        None => all.push(DaysBeforeStart {
            from,
            to,
            days,
            people: 1,
            named: vec![person],
        }),
    }
}
