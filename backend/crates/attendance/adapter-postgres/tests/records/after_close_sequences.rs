// SPDX-License-Identifier: LicenseRef-Proprietary
//! Clock events, saves, closes and decisions in any order: a minute that was clocked past the
//! record after a close is either named to HR or was left out by somebody.
use std::collections::BTreeMap;

use console_attendance_application::records::{
    CellInput, CorrectInput, KeepDay, KeepInput, VoidInput,
};
use console_attendance_application::records_read::DayRead;
use console_attendance_domain::records::EntryKind;
use sqlx::PgPool;
use time::Duration;

use super::after_close::{at, later};
use super::own_month::{linked, record, unlink_hr};
use super::own_uncounted::clocks_stored;
use super::save::{cell, paper};
use super::support::{TestReads, World, key, seed};

/// Values typed for a day, and the minute until which each holds it: a clock-in alone holds nothing.
const VALUES: [(&str, Option<i64>); 5] = [
    ("=", Some(1080)),
    ("x", Some(0)),
    ("9-20", Some(1200)),
    ("9-23", Some(1380)),
    ("9-", None),
];

/// A person and one of the last three days of September.
type Day = (usize, i64);

/// The numbers of a fixed sequence.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: u64) -> i64 {
        let next = self.0.wrapping_mul(6_364_136_223_846_793_005);
        self.0 = next.wrapping_add(1_442_695_040_888_963_407);
        i64::try_from((self.0 >> 33) % sides).unwrap()
    }
}

/// What a day has been through, kept apart from what the store says about it.
#[derive(Default)]
struct Told {
    /// Until when it was last clocked, and when that was stored, in minutes.
    clocked: Option<(i64, i64)>,
    value: Option<(&'static str, Option<i64>)>,
    /// When the clock event was stored that somebody left out of the record there is now.
    decided: Option<i64>,
}

struct Run {
    w: World,
    /// The minute it is, counted from midnight of the first day.
    now: i64,
    closed: Option<i64>,
    told: BTreeMap<Day, Told>,
}

impl Run {
    async fn read(&self, (who, day): Day) -> DayRead {
        let (hr, person) = (self.w.hr(), self.w.people[who]);
        let month = self.w.store.person_month(&hr, person, "2026-09".into());
        let mut days = month.await.unwrap().days.into_iter();
        days.find(|d| d.date == later(day)).unwrap()
    }

    /// Clocks in a minute after the last clock-out, and out an hour or more later.
    async fn press(&mut self, (who, day): Day, dice: &mut Dice) {
        let told = self.told.entry((who, day)).or_default();
        let came = told.clocked.map_or(540, |(last, _)| last + 1);
        let left = came + 60 + dice.roll(300);
        if left < 1440 {
            told.clocked = Some((left, self.now));
            for event in [("CLOCK_IN", came), ("CLOCK_OUT", left)] {
                let after = self.now - day * 1440 - event.1;
                clocks_stored(&self.w, who, later(day), &[event], after).await;
            }
        }
    }

    /// A payroll lock leaves the attendance month open, so records are still typed after it.
    async fn close(&mut self) {
        let lock = format!(
            "INSERT INTO period_locks (org_id, domain, period_start, period_end, reason, locked_by, locked_at) \
             VALUES ('{}', 'payroll', '2026-09-01', '2026-09-30', 'payroll', '{}', '{}')",
            self.w.org,
            self.w.admin,
            at(later(0), self.now)
        );
        seed(&self.w.owner, lock).await;
        self.closed.get_or_insert(self.now);
    }

    /// Types a value in the grid, which shows no clock events, or in the form of the day.
    async fn save(&mut self, day: Day, dice: &mut Dice, form: bool) {
        let shown = self.read(day).await;
        let value = VALUES[usize::try_from(dice.roll(5)).unwrap()];
        if self.told.get(&day).and_then(|told| told.value) == Some(value) {
            return;
        }
        let late = shown.after_close.map(|late| late.clocked_at);
        let kept = shown.kept.map(|kept| kept.clocked_at);
        let clocked_at = late.or(kept).filter(|_| form);
        let base = shown.entry.as_ref();
        if let Some(entry) = base.filter(|e| form && e.kind != EntryKind::Void) {
            let input = CorrectInput {
                value: value.0.into(),
                long_span_confirmed: true,
                reason: "checked".into(),
                evidence: paper(),
                hours: None,
                approves_minutes: 0,
                clocked_at,
            };
            let (hr, key) = (self.w.hr(), key());
            let saved = self.w.store.correct_entry(&hr, &key, entry.id, input);
            saved.await.unwrap();
        } else {
            let typed = CellInput {
                base_entry_id: base.map(|e| e.id),
                long_span_confirmed: true,
                clocked_at,
                ..cell(&self.w, day.0, later(day.1), value.0)
            };
            record(&self.w, vec![typed]).await;
        }
        let told = self.told.entry(day).or_default();
        told.value = Some(value);
        let decided = told
            .clocked
            .filter(|_| clocked_at.is_some() && value.1.is_some());
        told.decided = decided.map(|(_, stored)| stored);
    }

    async fn void(&mut self, day: Day) {
        let entry = self.read(day).await.entry;
        if let Some(entry) = entry.filter(|e| e.kind != EntryKind::Void) {
            let input = VoidInput {
                reason: "wrong person".into(),
                evidence: paper(),
            };
            let (hr, key) = (self.w.hr(), key());
            let voided = self.w.store.void_entry(&hr, &key, entry.id, input);
            voided.await.unwrap();
            let told = self.told.get_mut(&day).unwrap();
            (told.value, told.decided) = (None, None);
        }
    }

    /// Keeps the record of a day that waits, or has one that was kept asked about again.
    async fn keep(&mut self, day: Day, keep: bool) {
        let shown = self.read(day).await;
        let late = shown.after_close.filter(|late| late.entry_id.is_some());
        let asked = if keep {
            late.map(|late| late.clocked_at)
        } else {
            shown.kept.map(|kept| kept.clocked_at)
        };
        if let Some((clocked_at, entry)) = asked.zip(shown.entry) {
            let days = vec![KeepDay {
                entry_id: entry.id,
                clocked_at,
            }];
            let hr = self.w.hr();
            let done = self.w.store.keep_records(&hr, KeepInput { days, keep });
            assert_eq!(done.await.unwrap(), 1);
            let told = self.told.get_mut(&day).unwrap();
            told.decided = told.clocked.map(|c| c.1).filter(|_| keep);
        }
    }

    /// Every day is as its own story says.
    async fn check(&self, after: &str) {
        for (day, told) in &self.told {
            let Some((last, stored)) = told.clocked else {
                continue;
            };
            let shown = self.read(*day).await;
            let held = told.value.and_then(|(_, until)| until);
            let closed = self.closed.is_some_and(|at| at <= stored);
            let left = closed && held.is_none_or(|until| last > until);
            let decided = told.decided == Some(stored);
            assert_eq!(
                (shown.after_close.is_some(), shown.kept.is_some()),
                (left && !decided, left && decided),
                "{day:?} clocked until {last}, recorded {:?}, after {after}",
                told.value
            );
        }
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn every_minute_past_a_record_is_named_or_was_left_out_by_somebody(owner: PgPool) {
    let (w, _) = linked(owner).await;
    unlink_hr(&w).await;
    let mut run = Run {
        w,
        // Weeks after the month, so that every event has happened by the time it is stored.
        now: Duration::days(30).whole_minutes(),
        closed: None,
        told: BTreeMap::new(),
    };
    let mut dice = Dice(20_260_928);
    let mut done = [0; 12];
    for step in 0..200 {
        run.now += 1;
        let day = (usize::try_from(dice.roll(2)).unwrap(), dice.roll(3));
        let what = usize::try_from(dice.roll(12)).unwrap();
        done[what] += 1;
        match what {
            0..=2 => run.press(day, &mut dice).await,
            3 | 4 => run.save(day, &mut dice, false).await,
            5..=7 => run.save(day, &mut dice, true).await,
            8 => run.keep(day, true).await,
            9 => run.keep(day, false).await,
            10 => run.void(day).await,
            _ => run.close().await,
        }
        if step % 4 == 3 {
            run.check(&format!("step {step}, {what} on {day:?}")).await;
        }
    }
    assert!(done.iter().all(|n| *n > 5), "{done:?}");
}
