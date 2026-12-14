// SPDX-License-Identifier: LicenseRef-Proprietary
use std::collections::HashMap;

use console_attendance_application::CallerScope;
use console_attendance_application::overtime::{
    DeclaredOvertimeDecisionInput, OvertimeAction, OvertimeDecision, OvertimeDecisionInput,
};
use console_attendance_domain::records::{EntryKind, IntervalCategory, IntervalReason, Thresholds};
use console_kernel_core::{AuditEvent, OrgId};
use console_platform_db::{with_audits, with_org_snapshot};
use serde_json::json;
use sqlx::{Postgres, Row, Transaction};
use time::{Date, Duration, OffsetDateTime};
use uuid::Uuid;

use super::day::evaluate_day;
use super::decisions::DayRecords;
use super::roster::{Member, load_members, own_employee};
use super::{BoardAccessFuture, BoardReadAccess, BoardReadTarget};
use crate::PgAttendanceStore;
use crate::schedule::org::{Person, load_org};
use crate::schedule::universe::Universe;
use crate::schedule::{
    ScheduleStoreError as Error, audit, claim_key, codes, fingerprint, lock_months,
};

pub(crate) async fn person(
    tx: &mut Transaction<'_, Postgres>,
    employee: Uuid,
    date: Date,
    access: &BoardReadAccess,
) -> Result<Person, Error> {
    let p = load_members(tx, date, date, Some(&[employee]))
        .await?
        .pop()
        .and_then(|m| m.on(date))
        .ok_or(Error::NotFound(codes::SCOPE_NOT_FOUND))?;
    if !access(BoardReadTarget::Person {
        workplace: p.workplace_id,
    })? {
        return Err(Error::Forbidden);
    }
    Ok(p)
}

async fn history(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    employee: Uuid,
    date: Date,
) -> Result<Vec<OvertimeDecision>, Error> {
    let rows = sqlx::query("SELECT a.id,a.employee_id,a.work_date,a.from_minutes,a.to_minutes,
            CASE WHEN a.cancels_id IS NULL THEN a.decision_kind ELSE 'CANCEL' END AS action,
            a.decision_reason,a.recorded_by,COALESCE(u.display_name,'') AS name,a.recorded_at,a.cancels_id,a.non_work,
            EXISTS(SELECT 1 FROM attendance_overtime_approvals c WHERE c.org_id=a.org_id AND c.cancels_id=a.id) AS cancelled
         FROM attendance_overtime_approvals a
         LEFT JOIN person_accounts_current u ON (u.org_id,u.id)=(a.org_id,a.recorded_by)
         WHERE a.org_id=$1 AND a.employee_id=$2 AND a.work_date=$3 ORDER BY a.recorded_at DESC,a.id DESC")
        .bind(org).bind(employee).bind(date).fetch_all(tx.as_mut()).await?;
    rows.iter()
        .map(|r| {
            Ok(OvertimeDecision {
                id: r.try_get("id")?,
                employee_id: r.try_get("employee_id")?,
                work_date: r.try_get("work_date")?,
                from_minutes: r.try_get("from_minutes")?,
                to_minutes: r.try_get("to_minutes")?,
                action: r.try_get("action")?,
                reason: r.try_get("decision_reason")?,
                recorded_by: r.try_get("recorded_by")?,
                recorded_by_name: r.try_get("name")?,
                recorded_at: r.try_get("recorded_at")?,
                cancels_id: r.try_get("cancels_id")?,
                non_work: r
                    .try_get::<Option<sqlx::types::Json<_>>, _>("non_work")?
                    .map(|value| value.0),
                cancelled: r.try_get("cancelled")?,
            })
        })
        .collect()
}

pub(crate) async fn kind(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    p: &Person,
    cmd: &OvertimeDecisionInput,
) -> Result<String, Error> {
    let rows = history(tx, org, p.id, cmd.work_date).await?;
    if cmd.action == OvertimeAction::Cancel {
        return rows
            .iter()
            .find(|r| {
                Some(r.id) == cmd.cancels_id
                    && r.cancels_id.is_none()
                    && !r.cancelled
                    && r.from_minutes == cmd.from_minutes
                    && r.to_minutes == cmd.to_minutes
            })
            .map(|r| r.action.clone())
            .ok_or(Error::Conflict("overtime_decision_not_active"));
    }
    let now = OffsetDateTime::now_utc() + Duration::hours(9);
    let minute = (now.date() - cmd.work_date).whole_days() * 1440
        + i64::from(now.hour()) * 60
        + i64::from(now.minute());
    if !matches!(
        cmd.action,
        OvertimeAction::PostApproved | OvertimeAction::NotWork
    ) {
        if minute >= i64::from(cmd.from_minutes) {
            return Err(Error::Invalid("overtime_prior_window_started"));
        }
        if rows.iter().any(|r| {
            !r.cancelled
                && r.cancels_id.is_none()
                && r.from_minutes < cmd.to_minutes
                && cmd.from_minutes < r.to_minutes
        }) {
            return Err(Error::Conflict("overtime_decision_overlap"));
        }
    } else {
        if minute < i64::from(cmd.to_minutes) {
            return Err(Error::Invalid("overtime_window_not_finished"));
        }
        let date = cmd.work_date;
        let org_model = load_org(tx).await?;
        let u = Universe::load(tx, org_model, (date.year(), date.year())).await?;
        let records = DayRecords::load(tx, org, date, date, &[p.id]).await?;
        if let Some(proof) = &cmd.non_work
            && records.entries.get(&(p.id, date)).map(|e| e.id) != Some(proof.entry_id)
        {
            return Err(Error::Conflict("overtime_window_not_open_work"));
        }
        let day = evaluate_day(
            &u,
            p,
            date,
            records.entries.get(&(p.id, date)),
            &records,
            now.date(),
            Thresholds::default(),
        );
        let open: i32 = day
            .intervals
            .iter()
            .filter(|i| {
                matches!(
                    i.category,
                    IntervalCategory::Overtime | IntervalCategory::Holiday
                ) && matches!(
                    i.reason_code,
                    IntervalReason::OpenOvertime | IntervalReason::HolidayWork
                )
            })
            .map(|i| {
                (i32::from(i.end).min(cmd.to_minutes) - i32::from(i.start).max(cmd.from_minutes))
                    .max(0)
            })
            .sum();
        if open != cmd.to_minutes - cmd.from_minutes {
            return Err(Error::Conflict("overtime_window_not_open_work"));
        }
    }
    Ok(cmd.action.code().to_owned())
}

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
) -> Result<Option<(Uuid, AuditEvent)>, Error> {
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
    Ok(Some((id, event)))
}

/// Hours typed by an approver of the person are approved as typed: the overtime still open on
/// each declared day written is approved in the typist's name. The person's own typing, or a
/// typist who may not approve for the person or is no employee, leaves it open for a decision.
pub(crate) async fn approve_typed<F>(
    tx: &mut Transaction<'_, Postgres>,
    caller: &CallerScope,
    days: &[(Uuid, Date)],
    load_access: F,
) -> Result<Vec<AuditEvent>, Error>
where
    F: for<'a> FnOnce(&'a mut Transaction<'_, Postgres>) -> BoardAccessFuture<'a> + Send,
{
    if days.is_empty() {
        return Ok(vec![]);
    }
    let Some(actor) = own_employee(tx, caller.user_id).await? else {
        return Ok(vec![]);
    };
    let access = match load_access(tx).await {
        Err(Error::Forbidden) => return Ok(vec![]),
        access => access?,
    };
    let days: Vec<_> = days.iter().copied().filter(|(e, _)| *e != actor).collect();
    let (Some(first), Some(last)) = (
        days.iter().map(|d| d.1).min(),
        days.iter().map(|d| d.1).max(),
    ) else {
        return Ok(vec![]);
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
    let org_model = load_org(tx).await?;
    let u = Universe::load(tx, org_model, (first.year(), last.year())).await?;
    let records = DayRecords::load(tx, caller.org_id, first, last, &people).await?;
    let mut events = vec![];
    for (employee, date) in days {
        let Some(p) = members.get(&employee).and_then(|m| m.on(date)) else {
            continue;
        };
        if !access(BoardReadTarget::Person {
            workplace: p.workplace_id,
        })? {
            continue;
        }
        let Some(entry) = records.entries.get(&(employee, date)).map(|e| e.id) else {
            continue;
        };
        let key = format!("declared-entry:{entry}");
        let print = fingerprint(&json!([caller.user_id, employee, entry]));
        let approval = MinutesApproval {
            approver: actor,
            entry,
            reason: "entered by approver",
            key: &key,
            print: &print,
        };
        events.extend(
            approve_declared(tx, caller, (&u, &records), &p, date, &approval)
                .await?
                .map(|(_, e)| e),
        );
    }
    Ok(events)
}

impl PgAttendanceStore {
    pub async fn overtime_decisions<F>(
        &self,
        caller: &CallerScope,
        employee: Uuid,
        date: Date,
        load_access: F,
    ) -> Result<console_attendance_application::overtime::OvertimeRegister, Error>
    where
        F: for<'a> FnOnce(&'a mut Transaction<'_, Postgres>) -> BoardAccessFuture<'a>
            + Send
            + 'static,
    {
        let org = caller.org_id;
        with_org_snapshot(&self.pool, OrgId::from_uuid(org), move |tx| {
            Box::pin(async move {
                let access = load_access(tx).await?;
                let p = person(tx, employee, date, &access).await?;
                let decisions = history(tx, org, employee, date).await?;
                let sources = super::overtime_register::sources(tx, org, &p, date).await?;
                Ok(console_attendance_application::overtime::OvertimeRegister {
                    decisions,
                    sources,
                })
            })
        })
        .await
    }

    pub async fn decide_overtime<F>(
        &self,
        caller: &CallerScope,
        employee: Uuid,
        key: &str,
        mut cmd: OvertimeDecisionInput,
        load_access: F,
    ) -> Result<(Uuid, bool), Error>
    where
        F: for<'a> FnOnce(&'a mut Transaction<'_, Postgres>) -> BoardAccessFuture<'a>
            + Send
            + 'static,
    {
        cmd.reason = cmd.reason.trim().to_owned();
        if cmd.reason.is_empty()
            || cmd.reason.chars().count() > 2000
            || !(0..2880).contains(&cmd.from_minutes)
            || cmd.to_minutes <= cmd.from_minutes
            || cmd.to_minutes > 2880
            || (cmd.action == OvertimeAction::Cancel) != cmd.cancels_id.is_some()
        {
            return Err(Error::Invalid("overtime_decision_invalid"));
        }
        if (cmd.action == OvertimeAction::NotWork) != cmd.non_work.is_some() {
            return Err(Error::Invalid("overtime_decision_invalid"));
        }
        if let Some(ref mut proof) = cmd.non_work {
            proof.evidence_ref = proof.evidence_ref.trim().to_owned();
            if !matches!(
                proof.reason_code.as_str(),
                "PERSONAL_PRESENCE" | "SHIFT_WAIT_NO_WORK" | "OTHER"
            ) || !(1..=500).contains(&proof.evidence_ref.chars().count())
                || proof.written_notice_on < cmd.work_date
                || proof.written_notice_on > crate::schedule::universe::today_kst()
            {
                return Err(Error::Invalid("overtime_decision_invalid"));
            }
        }
        let (caller, key) = (caller.clone(), key.to_owned());
        let print = fingerprint(&json!([caller.user_id, employee, cmd]));
        with_audits(&self.pool,OrgId::from_uuid(caller.org_id),move |tx| Box::pin(async move {
            let key = claim_key(tx,&caller,&key).await?;
            lock_months(tx,caller.org_id,[cmd.work_date]).await?;
            let access = load_access(tx).await?;
            let p = person(tx,employee,cmd.work_date,&access).await?;
            let actor = own_employee(tx,caller.user_id).await?.ok_or(Error::Invalid("overtime_approver_employee_required"))?;
            if actor == employee { return Err(Error::Forbidden); }
            if let Some((id,stored)) = sqlx::query_as::<_,(Uuid,String)>("SELECT id,request_fingerprint FROM attendance_overtime_approvals WHERE org_id=$1 AND idempotency_key=$2")
                .bind(caller.org_id).bind(&key).fetch_optional(tx.as_mut()).await? {
                if stored != print {return Err(Error::Conflict(codes::IDEMPOTENCY_KEY_REUSED));}
                return Ok(((id,false),vec![]));
            }
            let decision = kind(tx,caller.org_id,&p,&cmd).await?;
            let id:Uuid = sqlx::query_scalar("INSERT INTO attendance_overtime_approvals
                (org_id,employee_id,work_date,from_minutes,to_minutes,approver_employee_id,method_code,evidence,recorded_by,cancels_id,decision_kind,decision_reason,idempotency_key,request_fingerprint,non_work)
                VALUES ($1,$2,$3,$4,$5,$6,'IN_APP',jsonb_build_array(jsonb_build_object('kind','SUPERVISOR_CONFIRM','note',$8::text,'confirmer_employee_id',$6::uuid)),$7,$9,$10,$8,$11,$12,$13) RETURNING id")
                .bind(caller.org_id).bind(employee).bind(cmd.work_date).bind(cmd.from_minutes).bind(cmd.to_minutes).bind(actor).bind(caller.user_id)
                .bind(&cmd.reason).bind(cmd.cancels_id).bind(decision).bind(key).bind(print).bind(cmd.non_work.as_ref().map(sqlx::types::Json)).fetch_one(tx.as_mut()).await?;
            let event = audit(&caller,"attendance.overtime.decide","attendance_overtime_approval",id,
                json!({"employee_id":employee,"work_date":cmd.work_date.to_string(),"action":cmd.action,"cancels_id":cmd.cancels_id}))?;
            Ok(((id,true),vec![event]))
        })).await
    }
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
                    let (id, event) = approve_declared(tx, &caller, (&u, &records), &p, d, &approval)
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
