// SPDX-License-Identifier: LicenseRef-Proprietary
//! One decision on many person-days: the minutes outside the plan approved together, or taken
//! back. Days that changed since the caller saw them are left out, never decided unseen.

use std::collections::{HashMap, HashSet};

use console_attendance_application::CallerScope;
use console_attendance_application::overtime::{
    DayLeftOut, OvertimeDay, OvertimeDayLeftOut, OvertimeDaysInput, OvertimeDaysReceipt,
};
use console_attendance_application::records::MAX_CELLS;
use console_attendance_domain::records::{EntryKind, IntervalReason, Thresholds};
use console_kernel_core::OrgId;
use console_platform_db::with_audits;
use serde_json::json;
use sqlx::{Postgres, Transaction};
use time::{Date, Duration, OffsetDateTime};
use uuid::Uuid;

use super::day::{Evaluated, evaluate_day};
use super::decisions::DayRecords;
use super::overtime_days_rows::{Decision, InForce, decided_before, newest, write};
use super::roster::{Member, load_members, own_employee};
use super::{BoardAccessFuture, BoardReadAccess, BoardReadTarget, once_per_target};
use crate::PgAttendanceStore;
use crate::schedule::org::load_org;
use crate::schedule::preview::branch_of;
use crate::schedule::universe::Universe;
use crate::schedule::{
    Closes, ScheduleStoreError as Error, audit, claim_key, codes, fingerprint, lock_months,
};

/// What the days are judged by, read once for all of them.
struct Read {
    actor: Uuid,
    undo: bool,
    access: BoardReadAccess,
    members: HashMap<Uuid, Member>,
    universe: Universe,
    records: DayRecords,
    closes: Closes,
    in_force: HashMap<(Uuid, Date), Vec<InForce>>,
    now: OffsetDateTime,
}

impl Read {
    /// The decisions to write for a day, or why it is left out.
    fn judge(&self, seen: &OvertimeDay) -> Result<Result<Vec<Decision>, DayLeftOut>, Error> {
        let (who, date) = (seen.employee_id, seen.work_date);
        if who == self.actor {
            return Ok(Err(DayLeftOut::Own));
        }
        let Some(p) = self.members.get(&who).and_then(|m| m.on(date)) else {
            return Ok(Err(DayLeftOut::NotAllowed));
        };
        let workplace = p.workplace_id;
        if !(self.access)(BoardReadTarget::Person { workplace })? {
            return Ok(Err(DayLeftOut::NotAllowed));
        }
        let branch = branch_of(&self.universe, &p);
        if !self.closes.state(date, &[branch]).takes_writes() {
            return Ok(Err(DayLeftOut::MonthClosed));
        }
        let entry = self.records.entries.get(&(who, date));
        let Some(entry) = entry.filter(|entry| entry.id == seen.entry_id) else {
            return Ok(Err(DayLeftOut::Corrected));
        };
        let day = evaluate_day(
            &self.universe,
            &p,
            date,
            Some(entry),
            &self.records,
            self.now.date(),
            Thresholds::default(),
        );
        Ok(if self.undo {
            self.taken_back(seen, &day).ok_or(DayLeftOut::Changed)
        } else {
            self.approved(seen, entry.kind, &day)
        })
    }

    fn approved(
        &self,
        seen: &OvertimeDay,
        kind: EntryKind,
        day: &Evaluated,
    ) -> Result<Vec<Decision>, DayLeftOut> {
        if day.recognition.excess_open != seen.minutes {
            return Err(DayLeftOut::Changed);
        }
        let decided = self
            .records
            .decisions
            .get(&(seen.employee_id, seen.work_date));
        let refused = decided.map_or(&[][..], |d| &d.rejected);
        let decision = |window, minutes| Decision {
            window,
            minutes,
            cancels: None,
        };
        if kind == EntryKind::Declared {
            // Hours have no clock times to tell the refused ones from the rest by.
            if !refused.is_empty() {
                return Err(DayLeftOut::Refused);
            }
            let minutes = i32::try_from(seen.minutes).map_err(|_| DayLeftOut::Changed)?;
            return Ok(vec![decision(None, minutes)]);
        }
        let open: Vec<_> = windows(
            day,
            &[IntervalReason::OpenOvertime, IntervalReason::HolidayWork],
        )
        .map(|(from, to)| decision(Some((from, to)), to - from))
        .collect();
        if open.iter().filter_map(|d| d.window).any(|(from, to)| {
            refused
                .iter()
                .any(|(_, w, _)| from < i32::from(w.end) && i32::from(w.start) < to)
        }) {
            return Err(DayLeftOut::Refused);
        }
        let minute = (self.now.date() - seen.work_date).whole_minutes()
            + i64::from(self.now.hour()) * 60
            + i64::from(self.now.minute());
        let over = open.last().and_then(|d| d.window);
        if over.is_some_and(|(_, end)| i64::from(end) > minute) {
            return Err(DayLeftOut::NotOver);
        }
        Ok(open)
    }

    /// Cancels the newest approvals whose minutes, as the day counts them, make up what the
    /// caller saw. `None` when no number of them does.
    fn taken_back(&self, seen: &OvertimeDay, day: &Evaluated) -> Option<Vec<Decision>> {
        let mut left = seen.minutes;
        let mut back = Vec::new();
        // Hours typed over a day decided by clock times keep those decisions, counted by their
        // length up to the overtime typed: all that count on the day are taken back together.
        let whole = day.declared && seen.minutes == day.recognition.post_approved;
        for row in self.in_force.get(&(seen.employee_id, seen.work_date))? {
            if left == 0 && !whole {
                break;
            }
            let window = row.from_minutes.zip(row.to_minutes);
            let counted: i32 = match window {
                Some((from, to)) if day.declared => to - from,
                Some((from, to)) => windows(day, &[IntervalReason::PostApprovedOvertime])
                    .map(|(start, end)| (end.min(to) - start.max(from)).max(0))
                    .sum(),
                None if row.entry_id == Some(seen.entry_id) => row.minutes,
                None => 0,
            };
            if counted == 0 {
                continue;
            }
            let counted = u32::try_from(counted).ok()?;
            left = left.checked_sub(counted).or_else(|| whole.then_some(0))?;
            back.push(Decision {
                window,
                minutes: row.minutes,
                cancels: Some(row.id),
            });
        }
        (left == 0).then_some(back)
    }
}

fn windows<'a>(
    day: &'a Evaluated,
    reasons: &'a [IntervalReason],
) -> impl Iterator<Item = (i32, i32)> + 'a {
    day.intervals
        .iter()
        .filter(|i| reasons.contains(&i.reason_code))
        .map(|i| (i32::from(i.start), i32::from(i.end)))
}

impl PgAttendanceStore {
    /// Approves the open minutes of many person-days in one press, or takes such approvals back.
    /// The rest is decided when some days are left out.
    pub async fn decide_overtime_days<F>(
        &self,
        caller: &CallerScope,
        key: &str,
        cmd: OvertimeDaysInput,
        load_access: F,
    ) -> Result<OvertimeDaysReceipt, Error>
    where
        F: for<'a> FnOnce(&'a mut Transaction<'_, Postgres>) -> BoardAccessFuture<'a>
            + Send
            + 'static,
    {
        if cmd.days.iter().any(|day| day.minutes == 0) {
            return Err(Error::Invalid("overtime_decision_invalid"));
        }
        if cmd.days.len() > MAX_CELLS {
            return Err(Error::Invalid(codes::BATCH_TOO_LARGE));
        }
        let dates = cmd.days.iter().map(|day| day.work_date);
        let Some(period) = dates.clone().min().zip(dates.max()) else {
            return Err(Error::Invalid(codes::NOTHING_TO_SAVE));
        };
        let (caller, key) = (caller.clone(), key.to_owned());
        let print = fingerprint(&json!([caller.user_id, cmd]));
        with_audits(&self.pool, OrgId::from_uuid(caller.org_id), move |tx| {
            Box::pin(async move {
                let key = claim_key(tx, &caller, &key).await?;
                let press = fingerprint(&json!(key));
                lock_months(tx, caller.org_id, cmd.days.iter().map(|day| day.work_date)).await?;
                let access = once_per_target(load_access(tx).await?);
                let actor = own_employee(tx, caller.user_id)
                    .await?
                    .ok_or(Error::Invalid("overtime_approver_employee_required"))?;
                let before = decided_before(tx, caller.org_id, &press, &print).await?;
                let mut people: Vec<Uuid> = cmd.days.iter().map(|day| day.employee_id).collect();
                people.sort_unstable();
                people.dedup();
                let (first, last) = period;
                let members = load_members(tx, first, last, Some(&people)).await?;
                let org_model = load_org(tx).await?;
                let read = Read {
                    actor,
                    undo: cmd.undo,
                    access,
                    members: members.into_iter().map(|m| (m.id, m)).collect(),
                    universe: Universe::load(tx, org_model, (first.year(), last.year())).await?,
                    records: DayRecords::load(tx, caller.org_id, first, last, &people).await?,
                    closes: Closes::load(tx).await?,
                    in_force: newest(tx, caller.org_id, &people, period).await?,
                    now: OffsetDateTime::now_utc() + Duration::hours(9),
                };
                let mut receipt = OvertimeDaysReceipt::default();
                let mut decisions = Vec::new();
                let mut met = HashSet::new();
                for day in &cmd.days {
                    let id = (day.employee_id, day.work_date);
                    if !met.insert(id) {
                        continue;
                    }
                    let judged = if before.contains(&id) {
                        Ok(vec![])
                    } else {
                        // A press sent again decides nothing new.
                        let judged = read.judge(day)?;
                        judged.and_then(|rows| {
                            before.is_empty().then_some(rows).ok_or(DayLeftOut::Changed)
                        })
                    };
                    match judged {
                        Ok(rows) => {
                            receipt.days += 1;
                            receipt.minutes += day.minutes;
                            decisions.extend(rows.into_iter().map(|row| (day, row)));
                        }
                        Err(reason) => receipt.left_out.push(OvertimeDayLeftOut {
                            employee_id: day.employee_id,
                            work_date: day.work_date,
                            reason,
                        }),
                    }
                }
                let keys = (press.as_str(), print.as_str());
                let first = write(tx, &caller, actor, keys, &decisions).await?;
                // One event for the press; its rows are found by the press in their keys.
                let event = first.map(|first| {
                    audit(
                        &caller,
                        "attendance.overtime.decide",
                        "attendance_overtime_approval",
                        first,
                        json!({"action": cmd.action, "undo": cmd.undo, "days": receipt.days, "minutes": receipt.minutes, "press": press}),
                    )
                });
                let events = event.transpose()?.into_iter().collect();
                Ok((receipt, events))
            })
        })
        .await
    }
}
