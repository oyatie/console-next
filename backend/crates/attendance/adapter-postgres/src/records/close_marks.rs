// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a month close counts: every person-day in its scope, judged as the grid judges it.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use console_attendance_application::{DaysBeforeStart, NamedPerson};
use console_attendance_domain::records::{EntryKind, Mark, Tone, at_work};
use sqlx::{Postgres, Transaction};
use time::{Date, Duration};
use uuid::Uuid;

use super::day::{Evaluated, evaluate_day};
use super::decisions::DayRecords;
use super::roster::{load_members, load_unnamed};
use super::thresholds::RecordSettings;
use crate::schedule::ScheduleStoreError;
use crate::schedule::org::load_org;
use crate::schedule::preview::branch_of;
use crate::schedule::universe::{Universe, today_kst};

/// What the days of a close hold, counted one by one: the preflight and the close judge them alike.
#[derive(Clone, Default)]
pub(crate) struct Counted {
    /// The blocking marks, by mark.
    pub marks: BTreeMap<Mark, i64>,
    /// The marks that wait for a decision.
    pub undecided: i64,
    /// Who is still at work, also on a shift that began on an earlier day. The sheet marks nothing.
    pub still_working: i64,
    /// The days before the company started that are without a record or a schedule.
    pub before_start: i64,
}

impl Counted {
    pub(super) fn add(&mut self, entry: Option<EntryKind>, day: &Evaluated) {
        self.before_start += i64::from(day.not_yet);
        self.still_working += i64::from(at_work(entry, &day.marks));
        for mark in &day.marks {
            match mark.tone_on(day.declared) {
                Tone::Blocking => *self.marks.entry(*mark).or_insert(0) += 1,
                Tone::Decision => self.undecided += 1,
                Tone::Info => {}
            }
        }
    }
}

/// What a month close counts of the days in its scope, and whom it names.
pub(crate) struct CloseDays {
    pub counted: Counted,
    /// The days before the company started, the most people first.
    pub before_start: Vec<DaysBeforeStart>,
    /// The company still sets itself up and has nothing in the whole month.
    pub nothing: bool,
}

/// How many groups of people a close names.
const NAMED: usize = 5;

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
    let members = load_unnamed(tx, first, last, None).await?;
    let settings =
        RecordSettings::load(tx, org, members.iter().flat_map(|m| m.setting_entities())).await?;
    let ids: Vec<Uuid> = members.iter().map(|m| m.id).collect();
    let records = DayRecords::load(tx, org, first, last, &ids).await?;
    let (mut counted, mut before_start) = (Counted::default(), Vec::new());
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
                counted.add(entry.map(|e| e.kind), &evaluated);
                if evaluated.not_yet {
                    let (from, _, days) = early.unwrap_or((day, day, 0));
                    early = Some((from, day, days + 1));
                }
            }
            day += Duration::days(1);
        }
        if let Some(span) = early {
            add(&mut before_start, span, member.id);
        }
    }
    before_start.sort_by_key(|s| Reverse(s.people));
    name(tx, (first, last), &mut before_start).await?;
    let nothing = counted.marks.is_empty() && u.beginnings.setting_up(last);
    Ok(CloseDays {
        counted,
        before_start,
        nothing,
    })
}

/// Names the people of the first lines; the rest are counted.
async fn name(
    tx: &mut Transaction<'_, Postgres>,
    (first, last): (Date, Date),
    lines: &mut [DaysBeforeStart],
) -> Result<(), ScheduleStoreError> {
    lines.iter_mut().skip(NAMED).for_each(|s| s.named.clear());
    let ids: Vec<Uuid> = lines
        .iter()
        .flat_map(|s| &s.named)
        .map(|n| n.employee_id)
        .collect();
    if ids.is_empty() {
        return Ok(());
    }
    let members = load_members(tx, first, last, Some(&ids)).await?;
    let mut names: BTreeMap<_, _> = members.into_iter().map(|m| (m.id, m.name)).collect();
    for person in lines.iter_mut().flat_map(|s| &mut s.named) {
        person.name = names.remove(&person.employee_id).unwrap_or_default();
    }
    Ok(())
}

/// People short of the same days are one line, which keeps the first three of them.
fn add(all: &mut Vec<DaysBeforeStart>, (from, to, days): (Date, Date, i64), employee_id: Uuid) {
    let person = NamedPerson {
        employee_id,
        name: String::new(),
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
