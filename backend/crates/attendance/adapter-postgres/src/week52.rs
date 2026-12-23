// SPDX-License-Identifier: LicenseRef-Proprietary
//! One register/settings snapshot for both weekly read projections.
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

#[path = "week52_window.rs"]
pub(crate) mod window;

use crate::records::weekly_limit::PartTime;
use crate::{
    AttendanceStoreError, BoardReadTarget, PgAttendanceStore, ScheduleStoreError, records,
    schedule, week52_boundary, week52_hours,
};
use console_attendance_application::CallerScope;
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

pub(super) fn week52_inputs_for_active(
    active_employees: impl IntoIterator<Item = (Uuid, String, Option<String>)>,
    week_start: Date,
    seconds: BTreeMap<Uuid, i64>,
    acknowledgements: BTreeMap<Uuid, OffsetDateTime>,
    limits: impl Fn(Uuid) -> Option<app::Week52Limits>,
) -> Vec<Week52Read> {
    active_employees
        .into_iter()
        .map(|(employee_id, name, team)| {
            let current_seconds = seconds.get(&employee_id).copied().unwrap_or(0);
            Week52Read {
                employee_id,
                name,
                team,
                week_start,
                current_minutes: current_seconds / 60,
                projected_minutes: current_seconds / 60,
                recognized_minutes: None,
                overtime_minutes: None,
                tone: limits(employee_id).map_or(app::Week52Tone::Unknown, |limits| {
                    app::week52_tone(
                        &app::Week52Input {
                            employee_id,
                            week_start,
                            current_seconds,
                            projected_seconds: current_seconds,
                            acknowledged_at: acknowledgements.get(&employee_id).copied(),
                        },
                        limits,
                    )
                }),
                acknowledged_at: acknowledgements.get(&employee_id).copied(),
            }
        })
        .collect()
}

/// Each member's recognised and overtime minutes of the week of `first`, day by day as the
/// board shows them.
async fn load_totals(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    first: Date,
    tenant: Uuid,
    members: Vec<crate::records::roster::Member>,
    org: crate::schedule::org::OrgModel,
    part_time: &PartTime,
) -> Result<BTreeMap<Uuid, Option<(i64, i64)>>, crate::ScheduleStoreError> {
    use crate::{
        records::{
            day::{add, counted},
            decisions::DayRecords,
            thresholds::RecordSettings,
            weekly_limit::{FirstRuleMonths, lead, person_days},
        },
        schedule::universe::{Universe, today_kst},
    };
    use app::records_read::GridTotals;
    use console_attendance_domain::records::EntryKind;

    let (lead, last) = (lead(first), first + Duration::days(6));
    let universe = Universe::load(tx, org, (lead.year(), last.year())).await?;
    let people: Vec<_> = members.iter().map(|m| m.id).collect();
    let mut records = DayRecords::load(tx, tenant, lead, last, &people).await?;
    let settings = RecordSettings::load(
        tx,
        tenant,
        members.iter().flat_map(|m| m.setting_entities()),
    )
    .await?;
    let rules = FirstRuleMonths::load(tx).await?;
    let today = today_kst();
    let mut totals = BTreeMap::new();
    for member in members {
        let mut total = Some(GridTotals::default());
        let mut reported = false;
        for (date, _, day, entry) in person_days(
            &universe,
            &member,
            lead,
            last,
            &mut records,
            &settings,
            today,
            part_time,
            |d| rules.weekly(d),
        )? {
            let Some(entry) = entry.filter(|e| date >= first && e.kind != EntryKind::Void) else {
                continue;
            };
            reported = true;
            if !counted(&day, &entry) {
                total = None;
            }
            if let Some(total) = &mut total {
                add(total, &day);
            }
        }
        // What is left was recorded on a day the person was placed nowhere.
        let unplaced = (0..7).any(|n| {
            let day = (member.id, first + Duration::days(n));
            let entry = records.entries.get(&day);
            entry.is_some_and(|e| e.kind != EntryKind::Void)
        });
        totals.insert(
            member.id,
            total
                .filter(|_| reported && !unplaced)
                .map(|t| (i64::from(t.recognised), i64::from(t.overtime_minutes))),
        );
    }
    Ok(totals)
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
        let week_start_at = week52_boundary(week_start)?;
        let week_end_at = week52_boundary(end)?;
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
            let mut members: BTreeMap<_, _> = records::roster::load_members(tx, records::weekly_limit::lead(week_start), end - Duration::days(1), Some(&ids)).await?.into_iter().map(|m| (m.id, m)).collect();
            let mut visible = Vec::new();
            for employee in active_employees {
                let member = members.get(&employee.0);
                let mut workplaces: BTreeSet<_> = (0..7).filter_map(|offset| member.and_then(|m| m.on(week_start + Duration::days(offset)))).map(|p| p.workplace_id).collect();
                // Loaded for the days before the week too: someone placed on none of its days is nowhere.
                workplaces.insert(member.filter(|_| !workplaces.is_empty()).and_then(|m| m.current_workplace));
                let mut allowed = true;
                for workplace in workplaces {
                    allowed &= access(BoardReadTarget::Person { workplace })?;
                }
                if allowed { visible.push(employee); }
            }
            let active_employees = visible;
            let ids: Vec<_> = active_employees.iter().map(|(id, _, _)| *id).collect();
            let part_time = PartTime::load(tx, &ids, records::weekly_limit::lead(week_start), end - Duration::days(1)).await?;
            // A week takes the contract in force on its first day the person was placed on.
            let weekly: BTreeMap<_, _> = ids.iter().map(|id| {
                let mut days = (0..7).map(|n| week_start + Duration::days(n));
                let first = days.find(|d| members.get(id).is_some_and(|m| m.on(*d).is_some()));
                (*id, part_time.weekly_minutes(*id, first.unwrap_or(week_start)))
            }).collect();
            let totals = load_totals(tx, week_start, *org.as_uuid(), ids.iter().filter_map(|id| members.remove(id)).collect(), org_model, &part_time).await?;
            let events = window::load_week52_events(tx, org, &ids, week_start_at, week_end_at).await?;
            let hours = week52_hours(&events, week_start_at, week_end_at)?;
            let acknowledgements = sqlx::query("SELECT a.employee_id,a.acknowledged_at FROM attendance_week52_acknowledgements a JOIN employees e ON e.id=a.employee_id AND e.org_id=a.org_id WHERE a.week_start=$1 AND e.employment_status='ACTIVE' AND ($2::uuid IS NULL OR e.home_branch_id=$2)")
                .bind(week_start).bind(branch_id).fetch_all(tx.as_mut()).await?.into_iter().map(|row| Ok((row.try_get::<Uuid,_>("employee_id")?, row.try_get::<OffsetDateTime,_>("acknowledged_at")?))).collect::<Result<BTreeMap<_,_>, AttendanceStoreError>>()?;
            let mut rows = week52_inputs_for_active(active_employees, week_start, hours, acknowledgements, |id| {
                limits.map(|l| weekly.get(&id).map_or(l, |minutes| l.for_contract(*minutes)))
            });
            for row in &mut rows {
                let total = totals.get(&row.employee_id).copied().flatten();
                row.recognized_minutes = total.map(|(r, _)| r);
                row.overtime_minutes = total.map(|(_, o)| o);
            }
            Ok(rows)
        })).await
    }
}
