// SPDX-License-Identifier: LicenseRef-Proprietary
//! The weekly limits, and the week of everyone a manager watches, as each person's own month
//! counts it.
use std::collections::{BTreeMap, BTreeSet};

use console_attendance_application::{
    self as app, Week52Limits, Week52Read, week52::WARN_HOURS_KEY,
};
use console_kernel_core::OrgId;
use console_platform_db::{
    settings_read::resolve_in_tx,
    statutory_read::{StatutoryUnit, codes, load_statutory_register},
};
use sqlx::PgConnection;
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use crate::records::own_days::DaySource;
use crate::records::own_month::week;
use crate::{
    AttendanceStoreError, BoardReadTarget, PgAttendanceStore, ScheduleStoreError, records, schedule,
};
use console_attendance_application::CallerScope;
use console_attendance_domain::records::Mark;
use console_attendance_domain::schedule::Level;
use console_platform_db::with_org_snapshot;
use sqlx::{Postgres, Row, Transaction};
use time::Duration;

pub(crate) async fn load_limits(
    conn: &mut PgConnection,
    org: OrgId,
    on: Date,
) -> Result<Option<Week52Limits>, AttendanceStoreError> {
    let register = load_statutory_register(conn)
        .await
        .map_err(|_| AttendanceStoreError::WeeklyPolicyUnavailable)?;
    let (Ok(standard), Ok(overtime)) = (
        register.rule(codes::WEEKLY_STANDARD_HOURS, on),
        register.rule(codes::WEEKLY_OVERTIME_MAX_HOURS, on),
    ) else {
        return Ok(None);
    };
    let standard = standard
        .whole(StatutoryUnit::HoursPerWeek)
        .map_err(|_| AttendanceStoreError::WeeklyPolicyUnavailable)?;
    let overtime = overtime
        .whole(StatutoryUnit::HoursPerWeek)
        .map_err(|_| AttendanceStoreError::WeeklyPolicyUnavailable)?;
    let settings = resolve_in_tx(
        conn,
        org,
        &[WARN_HOURS_KEY],
        None,
        crate::week52_boundary(on)?,
    )
    .await
    .map_err(|_| AttendanceStoreError::WeeklyPolicyUnavailable)?;
    let warn = settings
        .get(&WARN_HOURS_KEY)
        .and_then(|value| value.as_ref().ok())
        .and_then(|value| value.value.as_int())
        .ok_or(AttendanceStoreError::WeeklyPolicyUnavailable)?;
    let danger = standard
        .checked_add(overtime)
        .ok_or(AttendanceStoreError::WeeklyPolicyUnavailable)?;
    if standard <= 0 {
        return Ok(None);
    }
    Ok(Some(Week52Limits {
        standard_minutes: standard.saturating_mul(60),
        danger_minutes: danger.saturating_mul(60),
        warn_minutes: (warn >= standard && warn < danger).then(|| warn.saturating_mul(60)),
    }))
}

impl PgAttendanceStore {
    pub async fn week52_inputs<F>(
        &self,
        caller: &CallerScope,
        week_start: Date,
        branch_id: Option<Uuid>,
        load_access: F,
    ) -> Result<Vec<Week52Read>, AttendanceStoreError>
    where
        F: for<'a> FnOnce(
                &'a mut Transaction<'_, Postgres>,
            ) -> crate::records::BoardAccessFuture<'a>
            + Send
            + 'static,
    {
        app::validate_week52_start(week_start)?;
        let org = OrgId::from_uuid(caller.org_id);
        let end = week_start + Duration::days(7);
        with_org_snapshot::<_, _, AttendanceStoreError>(&self.pool, org, move |tx| Box::pin(async move {
            let access = crate::records::once_per_target(load_access(tx).await?);
            let limits = load_limits(tx.as_mut(), org, week_start).await?;
            let org_model = schedule::org::load_org(tx).await?;
            if let Some(branch) = branch_id {
                let workplaces: Vec<_> = org_model.workplaces.iter().filter(|(_, w)| w.branch_id == Some(branch)).map(|(id, _)| *id).collect();
                if workplaces.is_empty() && !access(BoardReadTarget::Person { workplace: None })? {
                    return Err(ScheduleStoreError::Forbidden.into());
                }
                for id in workplaces {
                    if !access(BoardReadTarget::Scope(Level::Workplace, id))? {
                        return Err(ScheduleStoreError::Forbidden.into());
                    }
                }
            }
            let active_employees = sqlx::query_as::<_, (Uuid, String, Option<String>)>("SELECT id,name,org_unit FROM person_employees_current WHERE employment_status='ACTIVE' AND ($1::uuid IS NULL OR home_branch_id=$1) ORDER BY id")
                .bind(branch_id).fetch_all(tx.as_mut()).await?;
            let ids: Vec<_> = active_employees.iter().map(|(id, _, _)| *id).collect();
            let last = end - Duration::days(1);
            let (from, to) = records::weekly_limit::weeks(week_start, last);
            let members: BTreeMap<_, _> = records::roster::load_members(tx, from, to, Some(&ids)).await?.into_iter().map(|m| (m.id, m)).collect();
            let mut visible = Vec::new();
            for employee in active_employees {
                let member = members.get(&employee.0);
                let mut workplaces: BTreeSet<_> = (0..7).filter_map(|offset| member.and_then(|m| m.on(week_start + Duration::days(offset)))).map(|p| p.workplace_id).collect();
                // Loaded for the days around the week too: someone placed on none of its days is nowhere.
                workplaces.insert(member.filter(|_| !workplaces.is_empty()).and_then(|m| m.current_workplace));
                let mut allowed = true;
                for workplace in workplaces {
                    allowed &= access(BoardReadTarget::Person { workplace })?;
                }
                if allowed { visible.push(employee); }
            }
            let ids: Vec<_> = visible.iter().map(|(id, _, _)| *id).collect();
            let placed = ids.iter().filter_map(|id| members.get(id));
            let mut source = DaySource::load(tx, *org.as_uuid(), org_model, &ids, placed, (week_start, last)).await?;
            let acknowledgements = sqlx::query("SELECT a.employee_id,a.acknowledged_at FROM attendance_week52_acknowledgements a JOIN employees e ON e.id=a.employee_id AND e.org_id=a.org_id WHERE a.week_start=$1 AND e.employment_status='ACTIVE' AND ($2::uuid IS NULL OR e.home_branch_id=$2)")
                .bind(week_start).bind(branch_id).fetch_all(tx.as_mut()).await?.into_iter().map(|row| Ok((row.try_get::<Uuid,_>("employee_id")?, row.try_get::<OffsetDateTime,_>("acknowledged_at")?))).collect::<Result<BTreeMap<_,_>, AttendanceStoreError>>()?;
            visible.into_iter().map(|(employee_id, name, team)| {
                let days = source.person(employee_id, members.get(&employee_id))?;
                let week = week(&source, employee_id, &days, week_start, limits);
                let named = days.uncounted.into_values();
                let named = named.filter(|d| d.date < source.today || d.mark == Mark::MissingOut);
                Ok(Week52Read {
                    employee_id,
                    name,
                    team,
                    week_start,
                    current_minutes: week.worked_minutes.into(),
                    projected_minutes: week.projected_minutes.into(),
                    recognized_minutes: days.overtime_minutes.map(|_| week.worked_minutes.into()),
                    overtime_minutes: days.overtime_minutes.map(i64::from),
                    clocked_minutes: week.clocked_minutes.into(),
                    uncounted: named.collect(),
                    tone: week.tone,
                    acknowledged_at: acknowledgements.get(&employee_id).copied(),
                })
            }).collect()
        })).await
    }
}
