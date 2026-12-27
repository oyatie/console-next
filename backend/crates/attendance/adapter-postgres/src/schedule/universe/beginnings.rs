// SPDX-License-Identifier: LicenseRef-Proprietary
//! The first days a company's attendance can be short of anything: before them nothing is missing.
use console_attendance_domain::schedule::DayKind;
use sqlx::{Postgres, Transaction};
use time::Date;

use super::{LayerIndex, ScheduleStoreError, today_kst};

/// Why a day with nothing recorded is short of nothing yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NotYet {
    /// The company had not started: before the day operation began, and before the first day recorded.
    Started,
    /// It had no work schedule: before the first day any applies.
    Planned,
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Beginnings {
    /// `None`: it worked here before a start was kept, so every day counts.
    started: Option<Date>,
    /// `None`: no schedule is assigned at all.
    planned: Option<Date>,
}

impl Beginnings {
    pub(super) async fn load(
        tx: &mut Transaction<'_, Postgres>,
        layers: &LayerIndex,
    ) -> Result<Self, ScheduleStoreError> {
        // A company in set-up starts today at the earliest, unless it records its days already.
        let started = sqlx::query_scalar::<_, Option<Date>>(
            "SELECT LEAST(CASE WHEN phase = 'SETUP' THEN $1 ELSE (go_live_at AT TIME ZONE 'Asia/Seoul')::date END, ( \
               SELECT e.work_date FROM attendance_entries e \
               JOIN attendance_batches b ON b.org_id = e.org_id AND b.id = e.batch_id AND b.undone_at IS NULL \
               WHERE e.org_id = p.org_id AND e.kind <> 'VOID' AND NOT EXISTS ( \
                 SELECT 1 FROM attendance_entries n \
                 JOIN attendance_batches m ON m.org_id = n.org_id AND m.id = n.batch_id AND m.undone_at IS NULL \
                 WHERE n.org_id = e.org_id AND n.employee_id = e.employee_id AND n.work_date = e.work_date \
                   AND (n.created_at, n.id) > (e.created_at, e.id)) \
               ORDER BY e.work_date LIMIT 1)) \
             FROM tenant_phase p WHERE phase = 'SETUP' OR go_live_at IS NOT NULL",
        )
        .bind(today_kst())
        .fetch_optional(tx.as_mut())
        .await?
        .flatten();
        let planned = layers.iter().map(|l| l.from).min();
        Ok(Self { started, planned })
    }

    /// Why a day of `kind` with nothing recorded is short of nothing; `None` where it is.
    pub(crate) fn not_yet(&self, date: Date, kind: DayKind) -> Option<NotYet> {
        if self.started.is_some_and(|start| date < start) {
            Some(NotYet::Started)
        } else if kind == DayKind::NoSchedule && self.planned.is_none_or(|first| date < first) {
            Some(NotYet::Planned)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::date;

    #[test]
    fn nothing_is_missing_before_the_start_nor_a_schedule_before_the_first() {
        let all = [
            date!(2026 - 12 - 13),
            date!(2026 - 12 - 14),
            date!(2026 - 12 - 20),
        ];
        let asked = |started, planned, kind| {
            let b = Beginnings { started, planned };
            all.map(|day| b.not_yet(day, kind))
        };
        let (work, none) = (DayKind::Work, DayKind::NoSchedule);
        let (start, plan) = (Some(date!(2026 - 12 - 14)), Some(date!(2026 - 12 - 20)));
        let (s, p) = (Some(NotYet::Started), Some(NotYet::Planned));
        assert_eq!(asked(start, plan, work), [s, None, None]);
        assert_eq!(asked(start, plan, none), [s, p, None]);
        assert_eq!(asked(start, None, none), [s, p, p]);
        // No start is kept for a company that worked here before: only its first schedule counts.
        assert_eq!(asked(None, plan, work), [None; 3]);
        assert_eq!(asked(None, plan, none), [p, p, None]);
    }
}
