// SPDX-License-Identifier: LicenseRef-Proprietary
//! The first days a company's attendance can be short of anything: before them nothing is missing.
use console_attendance_domain::schedule::DayKind;
use sqlx::{Postgres, Transaction};
use time::Date;

use super::{LayerIndex, ScheduleStoreError, today_kst};

/// `Default`: a company that worked here before a start was kept, where every day counts.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Beginnings {
    started: Option<Date>,
    /// The first day any schedule applies, while the company still sets itself up: until it has one, none is missing.
    /// Once it operates, a day without one holds the close and is marked, whether or not another day has one.
    planned: Option<Date>,
}

impl Beginnings {
    pub(super) async fn load(
        tx: &mut Transaction<'_, Postgres>,
        layers: &LayerIndex,
    ) -> Result<Self, ScheduleStoreError> {
        // A company in set-up starts today at the earliest, unless its sheet holds records already.
        let kept = sqlx::query_as::<_, (Option<Date>, bool)>(
            "SELECT LEAST(CASE WHEN phase = 'SETUP' THEN $1 ELSE (go_live_at AT TIME ZONE 'Asia/Seoul')::date END, ( \
               SELECT e.work_date FROM attendance_entries e \
               JOIN attendance_batches b ON b.org_id = e.org_id AND b.id = e.batch_id AND b.undone_at IS NULL \
               WHERE e.org_id = p.org_id AND e.kind <> 'VOID' AND NOT EXISTS ( \
                 SELECT 1 FROM attendance_entries n \
                 JOIN attendance_batches m ON m.org_id = n.org_id AND m.id = n.batch_id AND m.undone_at IS NULL \
                 WHERE n.org_id = e.org_id AND n.employee_id = e.employee_id AND n.work_date = e.work_date \
                   AND (n.created_at, n.id) > (e.created_at, e.id)) \
               ORDER BY e.work_date LIMIT 1)), phase = 'SETUP' \
             FROM tenant_phase p WHERE phase = 'SETUP' OR go_live_at IS NOT NULL",
        )
        .bind(today_kst())
        .fetch_optional(tx.as_mut())
        .await?;
        let first = || layers.iter().map(|l| l.from).min().unwrap_or(Date::MAX);
        Ok(
            kept.map_or_else(Self::default, |(started, setting_up)| Self {
                started,
                planned: setting_up.then(first),
            }),
        )
    }

    fn before(&self, date: Date) -> bool {
        self.started.is_some_and(|start| date < start)
    }

    /// Whether the company still sets itself up and had not started by `date`.
    pub(crate) fn setting_up(&self, date: Date) -> bool {
        self.planned.is_some() && self.before(date)
    }

    /// Whether a day of `kind` with nothing recorded is short of nothing yet.
    pub(crate) fn not_yet(&self, date: Date, kind: DayKind) -> bool {
        self.before(date)
            || kind == DayKind::NoSchedule && self.planned.is_some_and(|first| date < first)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::date;

    #[test]
    fn nothing_is_missing_before_the_start_nor_in_set_up_a_schedule_before_the_first() {
        let all = [
            date!(2026 - 12 - 13),
            date!(2026 - 12 - 14),
            date!(2026 - 12 - 20),
        ];
        let not_yet = |started, planned, kind| {
            let b = Beginnings { started, planned };
            all.map(|day| b.not_yet(day, kind))
        };
        let (work, none) = (DayKind::Work, DayKind::NoSchedule);
        let (start, plan) = (Some(date!(2026 - 12 - 14)), Some(date!(2026 - 12 - 20)));
        // In set-up.
        assert_eq!(not_yet(start, plan, work), [true, false, false]);
        assert_eq!(not_yet(start, plan, none), [true, true, false]);
        assert_eq!(not_yet(start, Some(Date::MAX), none), [true; 3]);
        // In operation.
        assert_eq!(not_yet(start, None, none), [true, false, false]);
        // It worked here before a start was kept.
        assert_eq!(not_yet(None, None, none), [false; 3]);
        // Only a company in set-up is offered no month before its start.
        let setting_up = |planned| {
            all.map(|day| {
                Beginnings {
                    started: start,
                    planned,
                }
                .setting_up(day)
            })
        };
        assert_eq!(setting_up(plan), [true, false, false]);
        assert_eq!(setting_up(None), [false; 3]);
    }
}
