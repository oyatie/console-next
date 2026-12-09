// SPDX-License-Identifier: LicenseRef-Proprietary
//! Bounded, tenant-scoped attendance evidence for recognition reads and previews.

use std::collections::HashMap;

use console_attendance_application::overtime::OvertimeEvidenceKind;
use console_attendance_application::records_read::EntryRead;
use console_attendance_domain::schedule::Window;
use sqlx::{Postgres, Transaction};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use super::entries;
use super::unified;
use crate::schedule::ScheduleStoreError;

#[derive(Default)]
pub(crate) struct DayDecisions {
    pub prior: Vec<Window>,
    pub rejected: Vec<(Uuid, Window, Option<String>)>,
    pub post: Vec<Window>,
    pub not_work: Vec<Window>,
    pub not_work_sources: Vec<(OvertimeEvidenceKind, Uuid, Window)>,
    pub over_cap: Vec<Window>,
    pub approved_sources: Vec<(OvertimeEvidenceKind, Uuid, Window, bool)>,
}

pub(crate) struct DayRecords {
    pub entries: HashMap<(Uuid, Date), EntryRead>,
    pub self_service_entries: HashMap<(Uuid, Date), EntryRead>,
    pub decisions: HashMap<(Uuid, Date), DayDecisions>,
}

impl DayRecords {
    pub(crate) fn take_effective_entry(
        &mut self,
        employee_id: Uuid,
        date: Date,
    ) -> Option<EntryRead> {
        let key = (employee_id, date);
        let hr = self.entries.remove(&key);
        let self_service = self.self_service_entries.remove(&key);
        hr.or(self_service)
    }

    pub async fn load(
        tx: &mut Transaction<'_, Postgres>,
        org: Uuid,
        first: Date,
        last: Date,
        people: &[Uuid],
    ) -> Result<Self, ScheduleStoreError> {
        Self::load_at(tx, org, first, last, people, None).await
    }

    pub async fn load_at(
        tx: &mut Transaction<'_, Postgres>,
        org: Uuid,
        first: Date,
        last: Date,
        people: &[Uuid],
        as_of: Option<OffsetDateTime>,
    ) -> Result<Self, ScheduleStoreError> {
        let entries = entries::current(tx, first, last, Some(people)).await?;
        let self_service_entries = if as_of.is_none() {
            unified::load_self_service_entries(tx, first, last, people).await?
        } else {
            HashMap::new()
        };
        // A legacy hours total only identifies the exception's interval when it
        // covers that entire window. Its stored precision is hundredths of an hour.
        let rows = sqlx::query_as::<_, (Uuid, Date, i32, i32, String, Uuid, bool, Option<String>, Option<Uuid>)>(
            "SELECT a.employee_id, a.work_date, a.from_minutes, a.to_minutes, a.decision_kind, a.id, true, CASE WHEN a.decision_kind='PRIOR_REJECTED' THEN a.decision_reason END,(a.non_work->>'entry_id')::uuid
             FROM attendance_overtime_approvals a
             WHERE a.org_id = $1 AND a.work_date BETWEEN $2 AND $3 AND a.employee_id = ANY($4)
               AND ($5::timestamptz IS NULL OR a.recorded_at < $5)
               AND a.cancels_id IS NULL AND NOT EXISTS (
                 SELECT 1 FROM attendance_overtime_approvals c
                 WHERE c.org_id = a.org_id AND c.cancels_id = a.id AND ($5 IS NULL OR c.recorded_at < $5))
             UNION ALL
             SELECT e.employee_id, e.work_date, e.from_minutes, e.to_minutes, r.action, r.id, false, NULL::text, NULL::uuid
             FROM attendance_exceptions e
             JOIN attendance_exception_resolutions r ON (r.org_id, r.exception_id) = (e.org_id, e.id)
             WHERE e.org_id = $1 AND e.work_date BETWEEN $2 AND $3 AND e.employee_id = ANY($4)
               AND ($5 IS NULL OR r.resolved_at < $5) AND e.status = 'RESOLVED' AND e.kind IN ('UNAPPROVED_OVERTIME', 'HOLIDAY_WORK')
               AND e.from_minutes IS NOT NULL AND e.to_minutes IS NOT NULL
               AND (r.action IN ('POST_APPROVAL', 'NOT_WORK', 'PAID_OVER_CAP')
                    OR (r.action = 'APPROVE_OVERTIME' AND round(r.ot_hours * 60) = e.to_minutes - e.from_minutes))",
        )
        .bind(org)
        .bind(first)
        .bind(last)
        .bind(people)
        .bind(as_of)
        .fetch_all(tx.as_mut())
        .await?;
        let mut decisions = HashMap::<_, DayDecisions>::new();
        for (employee, date, start, end, action, id, decision, reason, disposition_entry) in rows {
            if disposition_entry.is_some_and(|entry| {
                entries
                    .get(&(employee, date))
                    .is_none_or(|row| row.id != entry)
            }) {
                continue;
            }
            let window = Window {
                start: u16::try_from(start)
                    .map_err(|_| ScheduleStoreError::Corrupt("decision start"))?,
                end: u16::try_from(end).map_err(|_| ScheduleStoreError::Corrupt("decision end"))?,
            };
            let day = decisions.entry((employee, date)).or_default();
            if action == "PRIOR_REJECTED" {
                day.rejected.push((id, window, reason));
                continue;
            }
            let kind = if decision {
                OvertimeEvidenceKind::Decision
            } else {
                OvertimeEvidenceKind::ExceptionResolution
            };
            if action != "NOT_WORK" {
                day.approved_sources
                    .push((kind, id, window, action == "PRIOR_APPROVED"));
            }
            match action.as_str() {
                "PRIOR_APPROVED" => day.prior.push(window),
                "POST_APPROVED" | "POST_APPROVAL" | "APPROVE_OVERTIME" => day.post.push(window),
                "NOT_WORK" => {
                    day.not_work.push(window);
                    day.not_work_sources.push((kind, id, window));
                }
                "PAID_OVER_CAP" => {
                    day.post.push(window);
                    day.over_cap.push(window);
                }
                _ => return Err(ScheduleStoreError::Corrupt("overtime decision")),
            }
        }
        Ok(Self {
            entries,
            self_service_entries,
            decisions,
        })
    }
}
