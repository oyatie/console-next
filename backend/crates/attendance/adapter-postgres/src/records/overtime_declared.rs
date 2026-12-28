// SPDX-License-Identifier: LicenseRef-Proprietary
//! Overtime on days recorded as hours: approved in minutes, by hand or as typed by an
//! approver of the person, and cancelled by a later record.

use std::collections::{BTreeMap, HashMap};

use console_attendance_application::CallerScope;
use console_attendance_application::overtime::{DeclaredOvertimeDecisionInput, NO_NOTE};
use console_attendance_domain::records::{EntryKind, Thresholds};
use console_kernel_core::{AuditEvent, OrgId};
use console_platform_db::with_audits;
use serde_json::json;
use sqlx::{Postgres, Transaction};
use time::Date;
use uuid::Uuid;

use super::day::evaluate_day;
use super::decisions::{DayRecords, refused_days};
use super::overtime::person;
use super::roster::{Member, load_members, own_employee};
use super::{BoardAccessFuture, BoardReadTarget};
use crate::PgAttendanceStore;
use crate::schedule::org::{Person, load_org};
use crate::schedule::universe::Universe;
use crate::schedule::{
    ScheduleStoreError as Error, audit, claim_key, codes, fingerprint, lock_months,
};

/// A minutes approval to record: who approves, which declared entry, and why.
pub(crate) struct MinutesApproval<'a> {
    pub approver: Uuid,
    pub entry: Uuid,
    pub reason: &'a str,
    pub key: &'a str,
    pub print: &'a str,
}

/// Approves, in minutes, the overtime still open on a declared day, for the entry named;
/// the one writer of minutes approvals. `None` when the entry is no longer the day's
/// declared record or nothing on it is open.
pub(crate) async fn approve_declared(
    tx: &mut Transaction<'_, Postgres>,
    caller: &CallerScope,
    (u, records): (&Universe, &DayRecords),
    p: &Person,
    date: Date,
    a: &MinutesApproval<'_>,
) -> Result<Option<(Uuid, u32, AuditEvent)>, Error> {
    let entry = records.entries.get(&(p.id, date));
    if entry.is_none_or(|e| e.id != a.entry || e.kind != EntryKind::Declared) {
        return Ok(None);
    }
    let today = crate::schedule::universe::today_kst();
    let open = evaluate_day(u, p, date, entry, records, today, Thresholds::default())
        .recognition
        .excess_open;
    if open == 0 {
        return Ok(None);
    }
    let minutes = i32::try_from(open).map_err(|_| Error::Corrupt("open minutes"))?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO attendance_declared_overtime_approvals
            (org_id,employee_id,work_date,entry_id,minutes,approver_employee_id,reason,recorded_by,idempotency_key,request_fingerprint)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10) RETURNING id",
    )
    .bind(caller.org_id)
    .bind(p.id)
    .bind(date)
    .bind(a.entry)
    .bind(minutes)
    .bind(a.approver)
    .bind(a.reason)
    .bind(caller.user_id)
    .bind(a.key)
    .bind(a.print)
    .fetch_one(tx.as_mut())
    .await?;
    let event = audit(
        caller,
        "attendance.overtime.decide",
        "attendance_declared_overtime_approval",
        id,
        json!({"employee_id": p.id, "work_date": date.to_string(), "action": "POST_APPROVED",
               "entry_id": a.entry, "minutes": minutes, "approver_employee_id": a.approver}),
    )?;
    Ok(Some((id, open, event)))
}

/// The typist and the person-days among `days` whose typed overtime a save approves in the
/// typist's name: the typist is an employee, not the person, and may decide overtime for the
/// person on the day, and none of the day was refused in advance. The preview tells this before
/// the save, by the same rule.
pub(crate) async fn approvable<F>(
    tx: &mut Transaction<'_, Postgres>,
    caller: &CallerScope,
    days: &[(Uuid, Date)],
    load_access: F,
) -> Result<Option<(Uuid, Vec<(Uuid, Date, Person)>)>, Error>
where
    F: for<'a> FnOnce(&'a mut Transaction<'_, Postgres>) -> BoardAccessFuture<'a> + Send,
{
    if days.is_empty() {
        return Ok(None);
    }
    let Some(actor) = own_employee(tx, caller.user_id).await? else {
        return Ok(None);
    };
    let access = match load_access(tx).await {
        Err(Error::Forbidden) => return Ok(None),
        access => super::once_per_target(access?),
    };
    // A batch may carry several cells for one day: the day is approved once.
    let mut days: Vec<_> = days.iter().copied().filter(|(e, _)| *e != actor).collect();
    days.sort_unstable();
    days.dedup();
    let (Some(first), Some(last)) = (
        days.iter().map(|d| d.1).min(),
        days.iter().map(|d| d.1).max(),
    ) else {
        return Ok(None);
    };
    // One load for the whole batch: a save may carry thousands of cells.
    let mut people: Vec<Uuid> = days.iter().map(|d| d.0).collect();
    people.sort_unstable();
    people.dedup();
    let members: HashMap<Uuid, Member> = load_members(tx, first, last, Some(&people))
        .await?
        .into_iter()
        .map(|m| (m.id, m))
        .collect();
    let refused = refused_days(tx, caller.org_id, &people, (first, last)).await?;
    let mut out = vec![];
    for (employee, date) in days {
        if refused.contains(&(employee, date)) {
            continue;
        }
        let Some(p) = members.get(&employee).and_then(|m| m.on(date)) else {
            continue;
        };
        if access(BoardReadTarget::Person {
            workplace: p.workplace_id,
        })? {
            out.push((employee, date, p));
        }
    }
    Ok(Some((actor, out)))
}

/// Hours typed by an approver of the person are approved as typed: the overtime still open on
/// each declared day written is approved in the typist's name. The person's own typing, or a
/// typist who may not approve for the person or is no employee, leaves it open for a decision.
/// Returns the audit events and the minutes approved, by person-day.
pub(crate) async fn approve_typed<F>(
    tx: &mut Transaction<'_, Postgres>,
    caller: &CallerScope,
    days: &[(Uuid, Date)],
    load_access: F,
) -> Result<(Vec<AuditEvent>, BTreeMap<(Uuid, Date), u32>), Error>
where
    F: for<'a> FnOnce(&'a mut Transaction<'_, Postgres>) -> BoardAccessFuture<'a> + Send,
{
    let mut out = (vec![], BTreeMap::new());
    let Some((actor, days)) = approvable(tx, caller, days, load_access).await? else {
        return Ok(out);
    };
    let (Some(first), Some(last)) = (
        days.iter().map(|d| d.1).min(),
        days.iter().map(|d| d.1).max(),
    ) else {
        return Ok(out);
    };
    let people: Vec<Uuid> = days.iter().map(|d| d.0).collect();
    let org_model = load_org(tx).await?;
    let u = Universe::load(tx, org_model, (first.year(), last.year())).await?;
    let records = DayRecords::load(tx, caller.org_id, first, last, &people).await?;
    for (employee, date, p) in days {
        let Some(entry) = records.entries.get(&(employee, date)).map(|e| e.id) else {
            continue;
        };
        let key = format!("declared-entry:{entry}");
        let print = fingerprint(&json!([caller.user_id, employee, entry]));
        let approval = MinutesApproval {
            approver: actor,
            entry,
            reason: NO_NOTE,
            key: &key,
            print: &print,
        };
        if let Some((_, minutes, event)) =
            approve_declared(tx, caller, (&u, &records), &p, date, &approval).await?
        {
            out.0.push(event);
            out.1.insert((employee, date), minutes);
        }
    }
    Ok(out)
}

impl PgAttendanceStore {
    /// Approves the overtime still open on a declared entry, in minutes, or cancels one such
    /// approval. The approver may decide overtime for the person and is not the person.
    pub async fn decide_declared_overtime<F>(
        &self,
        caller: &CallerScope,
        employee: Uuid,
        key: &str,
        mut cmd: DeclaredOvertimeDecisionInput,
        load_access: F,
    ) -> Result<(Uuid, bool), Error>
    where
        F: for<'a> FnOnce(&'a mut Transaction<'_, Postgres>) -> BoardAccessFuture<'a>
            + Send
            + 'static,
    {
        cmd.reason = cmd.reason.trim().to_owned();
        if cmd.reason.is_empty() || cmd.reason.chars().count() > 2000 {
            return Err(Error::Invalid("overtime_decision_invalid"));
        }
        let (caller, key) = (caller.clone(), key.to_owned());
        let print = fingerprint(&json!([caller.user_id, employee, cmd]));
        with_audits(&self.pool, OrgId::from_uuid(caller.org_id), move |tx| {
            Box::pin(async move {
                let key = claim_key(tx, &caller, &key).await?;
                lock_months(tx, caller.org_id, [cmd.work_date]).await?;
                let access = load_access(tx).await?;
                let p = person(tx, employee, cmd.work_date, &access).await?;
                super::overtime::refuse_closed_month(tx, &p, cmd.work_date).await?;
                let actor = own_employee(tx, caller.user_id)
                    .await?
                    .ok_or(Error::Invalid("overtime_approver_employee_required"))?;
                if actor == employee {
                    return Err(Error::Forbidden);
                }
                if let Some((id, stored)) = sqlx::query_as::<_, (Uuid, String)>(
                    "SELECT id,request_fingerprint FROM attendance_declared_overtime_approvals
                     WHERE org_id=$1 AND idempotency_key=$2",
                )
                .bind(caller.org_id)
                .bind(&key)
                .fetch_optional(tx.as_mut())
                .await?
                {
                    if stored != print {
                        return Err(Error::Conflict(codes::IDEMPOTENCY_KEY_REUSED));
                    }
                    return Ok(((id, false), vec![]));
                }
                let Some(cancels) = cmd.cancels_id else {
                    let approval = MinutesApproval {
                        approver: actor,
                        entry: cmd.entry_id,
                        reason: &cmd.reason,
                        key: &key,
                        print: &print,
                    };
                    let d = cmd.work_date;
                    let org_model = load_org(tx).await?;
                    let u = Universe::load(tx, org_model, (d.year(), d.year())).await?;
                    let records = DayRecords::load(tx, caller.org_id, d, d, &[p.id]).await?;
                    let (id, _, event) = approve_declared(tx, &caller, (&u, &records), &p, d, &approval)
                        .await?
                        .ok_or(Error::Conflict("overtime_declared_not_open"))?;
                    return Ok(((id, true), vec![event]));
                };
                let id: Uuid = sqlx::query_scalar(
                    "INSERT INTO attendance_declared_overtime_approvals
                        (org_id,employee_id,work_date,entry_id,minutes,approver_employee_id,reason,recorded_by,cancels_id,idempotency_key,request_fingerprint)
                     SELECT a.org_id,a.employee_id,a.work_date,a.entry_id,a.minutes,$4,$5,$6,a.id,$7,$8
                     FROM attendance_declared_overtime_approvals a
                     WHERE a.org_id=$1 AND a.id=$2 AND a.employee_id=$3 AND a.work_date=$9 AND a.entry_id=$10
                       AND a.cancels_id IS NULL
                       AND NOT EXISTS (SELECT 1 FROM attendance_declared_overtime_approvals c
                                       WHERE c.org_id=a.org_id AND c.cancels_id=a.id)
                     RETURNING id",
                )
                .bind(caller.org_id)
                .bind(cancels)
                .bind(employee)
                .bind(actor)
                .bind(&cmd.reason)
                .bind(caller.user_id)
                .bind(&key)
                .bind(&print)
                .bind(cmd.work_date)
                .bind(cmd.entry_id)
                .fetch_optional(tx.as_mut())
                .await?
                .ok_or(Error::Conflict("overtime_decision_not_active"))?;
                let event = audit(
                    &caller,
                    "attendance.overtime.decide",
                    "attendance_declared_overtime_approval",
                    id,
                    json!({"employee_id": employee, "work_date": cmd.work_date.to_string(),
                           "action": "CANCEL", "cancels_id": cancels, "entry_id": cmd.entry_id}),
                )?;
                Ok(((id, true), vec![event]))
            })
        })
        .await
    }
}
