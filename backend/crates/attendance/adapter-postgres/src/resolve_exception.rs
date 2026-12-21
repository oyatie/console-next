// SPDX-License-Identifier: LicenseRef-Proprietary
use crate::records::roster::own_employee;
use crate::records::{BoardAccessFuture, BoardReadAccess, overtime};
use crate::schedule::{ScheduleStoreError, lock_months};
use crate::{AttendanceStoreError as Error, PgAttendanceStore, event, exception_by_id};
use console_attendance_application::{
    self as app, AttendanceExceptionRead, CallerScope, ResolveException,
    overtime::{OvertimeAction, OvertimeDecisionInput},
};
use console_attendance_domain::{ExceptionKind, ResolutionAction};
use console_kernel_core::OrgId;
use console_platform_db::with_audits;
use serde_json::json;
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

impl PgAttendanceStore {
    /// Existing callers can resolve unbounded legacy exceptions. Bounded payable
    /// decisions must supply a scoped approval permission from within the write.
    pub async fn resolve_exception(
        &self,
        caller: &CallerScope,
        command: ResolveException,
    ) -> Result<AttendanceExceptionRead, Error> {
        self.resolve_exception_with_access(caller, command, |_| {
            Box::pin(async { Ok(Box::new(|_| Ok(false)) as BoardReadAccess) })
        })
        .await
    }

    pub async fn resolve_exception_with_access<F>(
        &self,
        caller: &CallerScope,
        command: ResolveException,
        load_access: F,
    ) -> Result<AttendanceExceptionRead, Error>
    where
        F: for<'a> FnOnce(&'a mut Transaction<'_, Postgres>) -> BoardAccessFuture<'a>
            + Send
            + 'static,
    {
        let reason = app::validate_text(&command.reason, "reason", 2000)?;
        let caller = caller.clone();
        with_audits(&self.pool,OrgId::from_uuid(caller.org_id),move|tx| Box::pin(async move {
            let row=sqlx::query("SELECT kind,branch_id,status,employee_id,work_date,from_minutes,to_minutes
                FROM attendance_exceptions WHERE org_id=$1 AND id=$2 FOR UPDATE").bind(caller.org_id).bind(command.exception_id)
                .fetch_optional(tx.as_mut()).await?.ok_or(Error::NotFound)?;
            let branch=row.try_get("branch_id")?;
            app::ensure_scope(&caller,branch)?;
            if row.try_get::<String,_>("status")? != "OPEN" {return Err(Error::Conflict);}
            // A closed month is frozen: its exceptions are resolved once it is reopened.
            if let Some(day)=row.try_get::<Option<time::Date>,_>("work_date")? {
                lock_months(tx,caller.org_id,[day]).await?;
                if crate::schedule::closed_months(tx,&[branch]).await?.contains(&(day.year(),u8::from(day.month()))) {
                    return Err(ScheduleStoreError::Conflict(crate::schedule::codes::MONTH_CLOSED).into());
                }
            }
            let kind=ExceptionKind::parse(&row.try_get::<String,_>("kind")?).map_err(app::AttendanceApplicationError::from)?;
            command.action.validate_for(kind,command.linked_work_ref.as_deref(),command.overtime_minutes).map_err(app::AttendanceApplicationError::from)?;
            if command.action==ResolutionAction::ApproveOvertime && let Some(start)=row.try_get::<Option<i32>,_>("from_minutes")? {
                let employee=row.try_get("employee_id")?;
                let date=row.try_get("work_date")?;
                let end=row.try_get::<i32,_>("to_minutes")?;
                let access=load_access(tx).await?;
                let p=overtime::person(tx,employee,date,&access).await?;
                if own_employee(tx,caller.user_id).await? == Some(employee){return Err(ScheduleStoreError::Forbidden.into());}
                if command.overtime_minutes!=Some(end-start){return Err(ScheduleStoreError::Invalid("overtime_decision_invalid").into());}
                lock_months(tx,caller.org_id,[date]).await?;
                overtime::kind(tx,caller.org_id,&p,&OvertimeDecisionInput{work_date:date,from_minutes:start,to_minutes:end,action:OvertimeAction::PostApproved,reason:reason.clone(),non_work:None,cancels_id:None}).await?;
            }
            // Exact minutes; ot_hours stays the previous release's rounded copy, divided as numeric.
            let inserted=sqlx::query("INSERT INTO attendance_exception_resolutions (id,org_id,exception_id,action,reason,linked_work_ref,ot_minutes,ot_hours,actor_user_id)
                VALUES ($1,$2,$3,$4,$5,$6,$7,round($7::numeric/60,2),$8) ON CONFLICT (org_id,exception_id) DO NOTHING").bind(Uuid::new_v4()).bind(caller.org_id).bind(command.exception_id)
                .bind(command.action.as_db()).bind(&reason).bind(&command.linked_work_ref).bind(command.overtime_minutes).bind(caller.user_id).execute(tx.as_mut()).await?;
            if inserted.rows_affected()!=1{return Err(Error::Conflict);}
            sqlx::query("UPDATE attendance_exceptions SET status='RESOLVED' WHERE org_id=$1 AND id=$2 AND status='OPEN'").bind(caller.org_id).bind(command.exception_id).execute(tx.as_mut()).await?;
            let view=exception_by_id(tx,command.exception_id).await?;
            let audit=event(&caller,"attendance.exception.resolve","attendance_exception",command.exception_id,branch,Some(json!({"action":command.action})))?;
            Ok((view,vec![audit]))
        })).await
    }
}
