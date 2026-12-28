// SPDX-License-Identifier: LicenseRef-Proprietary
use console_attendance_application::CallerScope;
use console_attendance_application::overtime::{
    OvertimeAction, OvertimeDecision, OvertimeDecisionInput, written,
};
use console_attendance_domain::records::{IntervalCategory, IntervalReason, Thresholds};
use console_kernel_core::OrgId;
use console_platform_db::{with_audits, with_org_snapshot};
use serde_json::json;
use sqlx::{Postgres, Row, Transaction};
use time::{Date, Duration, OffsetDateTime};
use uuid::Uuid;

use super::day::evaluate_day;
use super::decisions::DayRecords;
use super::roster::{load_members, own_employee};
use super::{BoardAccessFuture, BoardReadAccess, BoardReadTarget};
use crate::PgAttendanceStore;
use crate::schedule::org::{Person, load_org};
use crate::schedule::universe::Universe;
use crate::schedule::{
    Closes, ScheduleStoreError as Error, audit, claim_key, codes, fingerprint, lock_months,
};

/// The branch of the person's workplace, whose close decides over their day.
async fn branch(tx: &mut Transaction<'_, Postgres>, p: &Person) -> Result<Option<Uuid>, Error> {
    let org = load_org(tx).await?;
    Ok(p.workplace_id
        .and_then(|w| org.workplaces.get(&w))
        .and_then(|w| w.branch_id))
}

/// A closed month is frozen: a decision into it waits until the month is reopened.
pub(crate) async fn refuse_closed_month(
    tx: &mut Transaction<'_, Postgres>,
    p: &Person,
    date: Date,
) -> Result<(), Error> {
    let branch = branch(tx, p).await?;
    if Closes::load(tx)
        .await?
        .state(date, &[branch])
        .takes_writes()
    {
        return Ok(());
    }
    Err(Error::Conflict(codes::MONTH_CLOSED))
}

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
    if !super::covers(access, &p)? {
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
                reason: r
                    .try_get::<Option<_>, _>("decision_reason")?
                    .and_then(written),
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
                let mut decisions = history(tx, org, employee, date).await?;
                // As with who typed a day: the range is over the person's time, not over who decided.
                if !access(BoardReadTarget::Person { workplace: None })? {
                    for decision in &mut decisions {
                        decision.recorded_by_name.clear();
                    }
                }
                let sources = super::overtime_register::sources(tx, org, &p, date).await?;
                let minutes_approvals =
                    super::overtime_minutes::minutes_approvals(tx, org, employee, date).await?;
                let branch = branch(tx, &p).await?;
                let may_lock = access(BoardReadTarget::PeriodLocks)?;
                let closes = Closes::shown(tx, date, may_lock).await?;
                Ok(console_attendance_application::overtime::OvertimeRegister {
                    decisions,
                    sources,
                    minutes_approvals,
                    month_state: closes.state(date, &[branch]),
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
            let evidence = proof
                .evidence_ref
                .as_deref()
                .map_or("", str::trim)
                .to_owned();
            let noticed = cmd.work_date..=crate::schedule::universe::today_kst();
            if !matches!(
                proof.reason_code.as_deref(),
                Some("PERSONAL_PRESENCE" | "SHIFT_WAIT_NO_WORK" | "OTHER")
            ) || !(1..=500).contains(&evidence.chars().count())
                || !proof
                    .written_notice_on
                    .is_some_and(|on| noticed.contains(&on))
            {
                return Err(Error::Invalid("overtime_decision_invalid"));
            }
            proof.evidence_ref = Some(evidence);
        }
        let (caller, key) = (caller.clone(), key.to_owned());
        let print = fingerprint(&json!([caller.user_id, employee, cmd]));
        with_audits(&self.pool,OrgId::from_uuid(caller.org_id),move |tx| Box::pin(async move {
            let key = claim_key(tx,&caller,&key).await?;
            lock_months(tx,caller.org_id,[cmd.work_date]).await?;
            let access = load_access(tx).await?;
            let p = person(tx,employee,cmd.work_date,&access).await?;
            refuse_closed_month(tx,&p,cmd.work_date).await?;
            let actor = own_employee(tx,caller.user_id).await?.ok_or(Error::Invalid("overtime_approver_employee_required"))?;
            if actor == employee { return Err(Error::Forbidden); }
            if let Some((id,stored)) = sqlx::query_as::<_,(Uuid,String)>("SELECT id,request_fingerprint FROM attendance_overtime_approvals WHERE org_id=$1 AND idempotency_key=$2")
                .bind(caller.org_id).bind(&key).fetch_optional(tx.as_mut()).await? {
                if stored != print {return Err(Error::Conflict(codes::IDEMPOTENCY_KEY_REUSED));}
                return Ok(((id,false),vec![]));
            }
            let decision = kind(tx,caller.org_id,&p,&cmd).await?;
            let not_work = decision == OvertimeAction::NotWork.code();
            let id:Uuid = sqlx::query_scalar("INSERT INTO attendance_overtime_approvals
                (org_id,employee_id,work_date,from_minutes,to_minutes,approver_employee_id,method_code,evidence,recorded_by,cancels_id,decision_kind,decision_reason,idempotency_key,request_fingerprint,non_work)
                VALUES ($1,$2,$3,$4,$5,$6,'IN_APP',jsonb_build_array(jsonb_build_object('kind','SUPERVISOR_CONFIRM','note',$8::text,'confirmer_employee_id',$6::uuid)),$7,$9,$10,$8,$11,$12,$13) RETURNING id")
                .bind(caller.org_id).bind(employee).bind(cmd.work_date).bind(cmd.from_minutes).bind(cmd.to_minutes).bind(actor).bind(caller.user_id)
                .bind(&cmd.reason).bind(cmd.cancels_id).bind(decision).bind(key).bind(print).bind(cmd.non_work.as_ref().map(sqlx::types::Json)).fetch_one(tx.as_mut()).await?;
            // An approval changes no worked time; time found not worked, or that finding cancelled, does.
            if not_work { super::next_month::retire_next_month(tx,&[(employee,cmd.work_date)]).await?; }
            let event = audit(&caller,"attendance.overtime.decide","attendance_overtime_approval",id,
                json!({"employee_id":employee,"work_date":cmd.work_date.to_string(),"action":cmd.action,"cancels_id":cmd.cancels_id}))?;
            Ok(((id,true),vec![event]))
        })).await
    }
}
