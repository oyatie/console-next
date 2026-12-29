// SPDX-License-Identifier: LicenseRef-Proprietary
mod coverage;
use super::LifecycleError;
use console_attendance_application::overtime::{DeclaredHoldRow, OvertimeSourceRow};
use console_kernel_core::KernelError;
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use std::collections::BTreeMap;
use time::{Date, OffsetDateTime};
use uuid::Uuid;

pub(super) const REVIEW_SUMMARY_KO: &str = "연장수당 반영 확인 필요";

pub struct PayrollAttendancePeriod {
    pub org: Uuid,
    pub first: Date,
    pub last: Date,
    pub cutoff: Option<OffsetDateTime>,
    pub employees: Vec<Uuid>,
}
pub async fn attendance_period(
    tx: &mut Transaction<'_, Postgres>,
    run: Uuid,
) -> Result<PayrollAttendancePeriod, LifecycleError> {
    let (org,first,last,cutoff) = sqlx::query_as("SELECT org_id,COALESCE(variable_period_start,period_start),
       COALESCE(variable_period_end,period_end),((attendance_cutoff_date+1)::timestamp AT TIME ZONE 'Asia/Seoul')
       FROM payroll_draft_runs WHERE id=$1").bind(run).fetch_one(tx.as_mut()).await?;
    let employees=sqlx::query_scalar("SELECT DISTINCT employee_id FROM payroll_draft_lines
       WHERE run_id=$1 AND employee_id IS NOT NULL AND calculation_status<>'VOID' ORDER BY employee_id")
        .bind(run).fetch_all(tx.as_mut()).await?;
    Ok(PayrollAttendancePeriod {
        org,
        first,
        last,
        cutoff,
        employees,
    })
}

/// The run's organization and attendance period, with the days its claims and carried holds
/// are on: all the attendance its overtime checks read. An exit settlement reads none.
pub async fn checked_days(
    tx: &mut Transaction<'_, Postgres>,
    run: Uuid,
) -> Result<Option<(Uuid, Date, Date, Vec<Date>)>, LifecycleError> {
    Ok(sqlx::query_as(
        "SELECT r.org_id,COALESCE(r.variable_period_start,r.period_start),COALESCE(r.variable_period_end,r.period_end),
           ARRAY(SELECT o.work_date FROM payroll_overtime_settlements o WHERE o.run_id=r.id UNION
             SELECT (h->>'work_date')::date FROM payroll_run_exceptions e CROSS JOIN LATERAL jsonb_array_elements(
               COALESCE(e.detail->'attendance_holds','[]')||COALESCE(e.detail->'declared_holds','[]')) h
             WHERE e.run_id=r.id AND e.carried_from_run_id IS NOT NULL)
         FROM payroll_draft_runs r WHERE r.id=$1 AND r.kind IS DISTINCT FROM 'EXIT_SETTLEMENT'",
    )
    .bind(run)
    .fetch_optional(tx.as_mut())
    .await?)
}

/// Holds of recorded time carry their windows in `attendance_holds`; holds of typed hours carry
/// minutes in `declared_holds`. An exception with either key is a hold.
pub async fn sync_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run: Uuid,
    rows: &[OvertimeSourceRow],
    declared: &[DeclaredHoldRow],
) -> Result<bool, LifecycleError> {
    let mut employees: BTreeMap<Uuid, (Vec<&OvertimeSourceRow>, Vec<&DeclaredHoldRow>)> =
        BTreeMap::new();
    for row in rows {
        employees.entry(row.employee_id).or_default().0.push(row);
    }
    for row in declared {
        employees.entry(row.employee_id).or_default().1.push(row);
    }
    let active: Vec<Uuid> = employees.keys().copied().collect();
    // Retain the exception and its audit history when the dispute is resolved.
    // A fresh review checks the corrected wage source before it can be approved.
    let mut changed = sqlx::query("UPDATE payroll_run_exceptions SET detail=detail-'attendance_holds'-'declared_holds',
        status='OPEN',resolved_at=NULL,resolved_by=NULL,resolved_reason=NULL,updated_at=now()
        WHERE run_id=$1 AND line_id IS NOT NULL AND detail ?| array['attendance_holds','declared_holds']
          AND NOT(employee_id=ANY($2))")
        .bind(run).bind(active).execute(tx.as_mut()).await?.rows_affected();
    if !rows.is_empty() {
        let included: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM jsonb_to_recordset($2) AS h(employee_id uuid,work_date date,from_minutes int,to_minutes int)
                JOIN payroll_overtime_settlements o ON o.run_id=$1 AND o.employee_id=h.employee_id
                  AND o.work_date BETWEEN h.work_date-2 AND h.work_date+2
                  AND (o.work_date-h.work_date)*1440+o.from_minutes<h.to_minutes
                  AND (o.work_date-h.work_date)*1440+o.to_minutes>h.from_minutes
                  AND o.due_won>0 AND o.revision=(SELECT max(s.revision) FROM payroll_wage_sources s WHERE
                    (s.org_id,s.run_id,s.employee_id)=(o.org_id,o.run_id,o.employee_id)))")
            .bind(run).bind(json!(rows)).fetch_one(tx.as_mut()).await?;
        if included {
            return Err(LifecycleError::InvalidState(
                "unresolved overtime at cutoff must be excluded from the current payment".into(),
            ));
        }
    }
    // A question whose open minutes are null is about nothing and counts nowhere. A hold makes it one again.
    let mut held = Vec::with_capacity(employees.len());
    for (employee, (holds, typed)) in employees {
        let mut detail = serde_json::Map::new();
        if !holds.is_empty() {
            detail.insert("attendance_holds".into(), json!(holds));
        }
        if !typed.is_empty() {
            detail.insert("declared_holds".into(), json!(typed));
        }
        held.push(json!({"employee_id": employee, "detail": detail}));
    }
    changed += sqlx::query("INSERT INTO payroll_run_exceptions AS e
        (org_id,run_id,line_id,employee_id,employee_display_name,kind,severity,summary_ko,detail,linked_refs)
        SELECT l.org_id,l.run_id,l.id,l.employee_id,l.employee_display_name,'OVERTIME_ALLOWANCE','warn',$3,h.detail,
          jsonb_build_array(jsonb_build_object('kind','employee','id',l.employee_id,'code',l.employee_display_name))
        FROM payroll_draft_lines l JOIN jsonb_to_recordset($2) h(employee_id uuid,detail jsonb) ON h.employee_id=l.employee_id
        WHERE l.run_id=$1 AND l.calculation_status<>'VOID'
        ON CONFLICT(org_id,run_id,line_id,kind) WHERE line_id IS NOT NULL DO UPDATE SET
        detail=(e.detail-'attendance_holds'-'declared_holds') || excluded.detail
          || CASE WHEN e.detail->'overtime_open_minutes'='null' THEN '{\"overtime_open_minutes\":0}'::jsonb ELSE '{}' END,
        status='OPEN',resolved_at=NULL,
        resolved_by=NULL,resolved_reason=NULL,updated_at=now()
        WHERE e.detail->'attendance_holds' IS DISTINCT FROM excluded.detail->'attendance_holds'
           OR e.detail->'declared_holds' IS DISTINCT FROM excluded.detail->'declared_holds'
           OR e.detail->'overtime_open_minutes'='null'")
        .bind(run).bind(Value::Array(held)).bind(REVIEW_SUMMARY_KO).execute(tx.as_mut()).await?.rows_affected();
    // shortcut: a few statements for each carried hold that is confirmed already; read their coverage
    // in one pass when a run carries hundreds.
    let previous: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM payroll_run_exceptions WHERE run_id=$1 AND status='CONFIRMED'
         AND carried_from_run_id IS NOT NULL AND detail ?| array['attendance_holds','declared_holds'] ORDER BY id",
    )
    .bind(run)
    .fetch_all(tx.as_mut())
    .await?;
    for exception in previous {
        match verify_resolutions(tx, run, &[exception], "CONFIRM").await {
            Ok(()) => {}
            Err(
                LifecycleError::Validation(_)
                | LifecycleError::Refused(_)
                | LifecycleError::InvalidState(_),
            ) => {
                changed += sqlx::query("UPDATE payroll_run_exceptions SET status='OPEN', resolved_at=NULL,
                    resolved_by=NULL,resolved_reason=NULL,updated_at=now() WHERE run_id=$1 AND id=$2")
                    .bind(run).bind(exception).execute(tx.as_mut()).await?.rows_affected();
            }
            Err(err) => return Err(err),
        }
    }
    Ok(changed > 0)
}

/// Refuses an answer that one of the exceptions cannot take yet.
pub(super) async fn verify_resolutions(
    tx: &mut Transaction<'_, Postgres>,
    run: Uuid,
    exceptions: &[Uuid],
    action: &str,
) -> Result<(), LifecycleError> {
    // A carried question does not ask for items: that was about the register of the run it comes from.
    // Nor for a wage of someone without a line here, who is paid nothing. The run's own question does,
    // line or not: the line may come back with the pay it asks about.
    let overtime: Vec<(Uuid, Value, Option<Value>, bool, bool)> = sqlx::query_as("SELECT e.id,e.detail,s.figures,e.carried_from_run_id IS NOT NULL,
       e.carried_from_run_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM payroll_draft_lines l WHERE l.run_id=e.run_id AND l.employee_id=e.employee_id AND l.calculation_status<>'VOID')
       FROM payroll_run_exceptions e LEFT JOIN LATERAL (SELECT figures FROM payroll_wage_sources
       WHERE org_id=e.org_id AND employee_id=e.employee_id AND run_id=e.run_id ORDER BY revision DESC LIMIT 1) s ON true
       WHERE e.run_id=$1 AND e.id=ANY($2) AND e.kind='OVERTIME_ALLOWANCE' ORDER BY e.id")
       .bind(run).bind(exceptions).fetch_all(tx.as_mut()).await?;
    for (exception, detail, source, carried, unlisted) in overtime {
        let native = source.as_ref();
        let itemized = unlisted || native.and_then(|s| s.get("reconciliation")).is_some();
        let windows = detail.get("attendance_holds").and_then(Value::as_array);
        let typed = detail.get("declared_holds").and_then(Value::as_array);
        if windows.is_some() || typed.is_some() {
            if action == "CONFIRM" && !carried {
                return Err(LifecycleError::InvalidState(
                "resolve the disputed attendance interval or hold it and pay the undisputed wage"
                    .into(),
            ));
            }
            if !itemized {
                return Err(LifecycleError::Refused(
                    KernelError::validation(
                        "verify the undisputed wage and itemize its paid overtime before settlement",
                    )
                    .with_code(if carried {
                        "payroll_carried_overtime_unverified"
                    } else {
                        "payroll_held_overtime_unverified"
                    }),
                ));
            }
            if action == "CONFIRM" {
                let open = |reason| {
                    LifecycleError::Refused(
                        KernelError::conflict(reason)
                            .with_code("payroll_carried_overtime_unverified"),
                    )
                };
                for hold in windows.into_iter().flatten() {
                    if !coverage::covered(tx, run, exception, hold).await? {
                        return Err(open(
                            "a carried overtime interval needs a verified settlement or a confirmed non-work disposition",
                        ));
                    }
                }
                for hold in typed.into_iter().flatten() {
                    if !coverage::declared_covered(tx, run, exception, hold).await? {
                        return Err(open(
                            "carried typed overtime needs an approval of its minutes",
                        ));
                    }
                }
                if typed.is_some_and(|holds| !holds.is_empty())
                    && !unlisted
                    && native.is_some_and(coverage::names_every_won)
                {
                    return Err(LifecycleError::Refused(
                        KernelError::validation(
                            "the approved typed overtime is in none of the source's amounts",
                        )
                        .with_code("payroll_carried_overtime_unpaid"),
                    ));
                }
            }
        } else if (!carried && detail["requires_itemization"] == true
            || native
                .and_then(|s| s["overtime_pay_won"].as_i64())
                .is_some_and(|a| a > 0))
            && !itemized
        {
            return Err(LifecycleError::Refused(
                KernelError::validation(
                    "itemize the imported overtime before resolving the attendance overlap",
                )
                .with_code("payroll_overtime_not_itemized"),
            ));
        }
    }
    Ok(())
}
