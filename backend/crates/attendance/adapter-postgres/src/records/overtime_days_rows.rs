// SPDX-License-Identifier: LicenseRef-Proprietary
//! The rows behind one decision on many person-days: the approvals in force, and one statement a
//! table for everything a press decides.

use std::collections::{HashMap, HashSet};

use console_attendance_application::CallerScope;
use console_attendance_application::overtime::{NO_NOTE, OvertimeDay};
use sqlx::{Postgres, Transaction};
use time::Date;
use uuid::Uuid;

use crate::schedule::{ScheduleStoreError as Error, codes};

/// A decision to write: a window of clock times, or the minutes of a day entered as hours.
#[derive(Clone, Copy)]
pub(super) struct Decision {
    pub(super) window: Option<(i32, i32)>,
    pub(super) minutes: i32,
    pub(super) cancels: Option<Uuid>,
}

/// An approval in force, as [`newest`] lists them.
#[derive(sqlx::FromRow)]
pub(super) struct InForce {
    pub(super) id: Uuid,
    employee_id: Uuid,
    work_date: Date,
    pub(super) from_minutes: Option<i32>,
    pub(super) to_minutes: Option<i32>,
    pub(super) entry_id: Option<Uuid>,
    pub(super) minutes: i32,
}

/// The after-work approvals in force for the people in the period, newest first.
pub(super) async fn newest(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    people: &[Uuid],
    (first, last): (Date, Date),
) -> Result<HashMap<(Uuid, Date), Vec<InForce>>, sqlx::Error> {
    let rows: Vec<InForce> = sqlx::query_as(
        "SELECT id, employee_id, work_date, from_minutes, to_minutes, entry_id, minutes FROM ( \
           SELECT id, employee_id, work_date, from_minutes, to_minutes, NULL::uuid AS entry_id, \
                  to_minutes - from_minutes AS minutes, recorded_at, org_id \
           FROM attendance_overtime_approvals a \
           WHERE decision_kind = 'POST_APPROVED' AND cancels_id IS NULL \
             AND NOT EXISTS (SELECT 1 FROM attendance_overtime_approvals c \
                             WHERE c.org_id = a.org_id AND c.cancels_id = a.id) \
           UNION ALL \
           SELECT id, employee_id, work_date, NULL, NULL, entry_id, minutes, recorded_at, org_id \
           FROM attendance_declared_overtime_approvals a \
           WHERE cancels_id IS NULL \
             AND NOT EXISTS (SELECT 1 FROM attendance_declared_overtime_approvals c \
                             WHERE c.org_id = a.org_id AND c.cancels_id = a.id)) d \
         WHERE org_id = $1 AND employee_id = ANY($2) AND work_date BETWEEN $3 AND $4 \
         ORDER BY recorded_at DESC, id",
    )
    .bind(org)
    .bind(people)
    .bind(first)
    .bind(last)
    .fetch_all(tx.as_mut())
    .await?;
    let mut by_day = HashMap::<_, Vec<_>>::new();
    for row in rows {
        by_day
            .entry((row.employee_id, row.work_date))
            .or_default()
            .push(row);
    }
    Ok(by_day)
}

/// The person-days that a press already decided, when it is sent again. Each of its rows is
/// keyed by the press and a number; the first is looked up by its index before the rest is read.
pub(super) async fn decided_before(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    press: &str,
    print: &str,
) -> Result<HashSet<(Uuid, Date)>, Error> {
    let rows: Vec<(Uuid, Date, String)> = sqlx::query_as(
        "SELECT employee_id, work_date, request_fingerprint FROM attendance_overtime_approvals \
         WHERE org_id = $1 AND idempotency_key LIKE $2 || ':%' \
           AND EXISTS (SELECT 1 FROM attendance_overtime_approvals \
                       WHERE org_id = $1 AND idempotency_key = $2 || ':1') \
         UNION ALL \
         SELECT employee_id, work_date, request_fingerprint FROM attendance_declared_overtime_approvals \
         WHERE org_id = $1 AND idempotency_key LIKE $2 || ':%' \
           AND EXISTS (SELECT 1 FROM attendance_declared_overtime_approvals \
                       WHERE org_id = $1 AND idempotency_key = $2 || ':1')",
    )
    .bind(org)
    .bind(press)
    .fetch_all(tx.as_mut())
    .await?;
    if rows.iter().any(|(_, _, stored)| stored != print) {
        return Err(Error::Conflict(codes::IDEMPOTENCY_KEY_REUSED));
    }
    Ok(rows.into_iter().map(|(who, day, _)| (who, day)).collect())
}

/// Writes the decisions in one statement a table and gives the id of one of them.
pub(super) async fn write(
    tx: &mut Transaction<'_, Postgres>,
    caller: &CallerScope,
    actor: Uuid,
    (press, print): (&str, &str),
    decisions: &[(&OvertimeDay, Decision)],
) -> Result<Option<Uuid>, sqlx::Error> {
    let (clock, typed): (Vec<_>, Vec<_>) = decisions.iter().partition(|(_, d)| d.window.is_some());
    let mut ids: Vec<Uuid> = Vec::with_capacity(decisions.len());
    if !clock.is_empty() {
        let column = |of: fn((i32, i32)) -> i32| -> Vec<Option<i32>> {
            clock.iter().map(|(_, d)| d.window.map(of)).collect()
        };
        let rows: Vec<Uuid> = sqlx::query_scalar(
            "INSERT INTO attendance_overtime_approvals \
             (org_id, employee_id, work_date, from_minutes, to_minutes, approver_employee_id, method_code, evidence, \
              recorded_by, cancels_id, decision_kind, decision_reason, idempotency_key, request_fingerprint) \
             SELECT $1, d.employee_id, d.work_date, d.from_minutes, d.to_minutes, $2, 'IN_APP', \
                    jsonb_build_array(jsonb_build_object('kind', 'SUPERVISOR_CONFIRM', 'note', $3::text, 'confirmer_employee_id', $2::uuid)), \
                    $4, d.cancels_id, 'POST_APPROVED', $3, $5 || ':' || d.n, $6 \
             FROM unnest($7::uuid[], $8::date[], $9::int[], $10::int[], $11::uuid[]) WITH ORDINALITY \
               AS d(employee_id, work_date, from_minutes, to_minutes, cancels_id, n) \
             RETURNING id",
        )
        .bind(caller.org_id)
        .bind(actor)
        .bind(NO_NOTE)
        .bind(caller.user_id)
        .bind(press)
        .bind(print)
        .bind(clock.iter().map(|(day, _)| day.employee_id).collect::<Vec<_>>())
        .bind(clock.iter().map(|(day, _)| day.work_date).collect::<Vec<_>>())
        .bind(column(|(from, _)| from))
        .bind(column(|(_, to)| to))
        .bind(clock.iter().map(|(_, d)| d.cancels).collect::<Vec<_>>())
        .fetch_all(tx.as_mut())
        .await?;
        ids.extend(rows);
    }
    if !typed.is_empty() {
        let rows: Vec<Uuid> = sqlx::query_scalar(
            "INSERT INTO attendance_declared_overtime_approvals \
             (org_id, employee_id, work_date, entry_id, minutes, approver_employee_id, reason, recorded_by, cancels_id, \
              idempotency_key, request_fingerprint) \
             SELECT $1, d.employee_id, d.work_date, d.entry_id, d.minutes, $2, $3, $4, d.cancels_id, $5 || ':' || d.n, $6 \
             FROM unnest($7::uuid[], $8::date[], $9::uuid[], $10::int[], $11::uuid[]) WITH ORDINALITY \
               AS d(employee_id, work_date, entry_id, minutes, cancels_id, n) \
             RETURNING id",
        )
        .bind(caller.org_id)
        .bind(actor)
        .bind(NO_NOTE)
        .bind(caller.user_id)
        .bind(press)
        .bind(print)
        .bind(typed.iter().map(|(day, _)| day.employee_id).collect::<Vec<_>>())
        .bind(typed.iter().map(|(day, _)| day.work_date).collect::<Vec<_>>())
        .bind(typed.iter().map(|(day, _)| day.entry_id).collect::<Vec<_>>())
        .bind(typed.iter().map(|(_, d)| d.minutes).collect::<Vec<_>>())
        .bind(typed.iter().map(|(_, d)| d.cancels).collect::<Vec<_>>())
        .fetch_all(tx.as_mut())
        .await?;
        ids.extend(rows);
    }
    Ok(ids.first().copied())
}
