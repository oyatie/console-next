// SPDX-License-Identifier: LicenseRef-Proprietary
use super::LifecycleError;
use console_attendance_application::overtime::{OvertimeEvidenceKind, OvertimeWorkSource};
use serde::{Deserialize, Serialize};
use sqlx::{Postgres, Transaction};
use time::Date;
use uuid::Uuid;

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reconciliation {
    pub imported_gross_won: i64,
    pub items: Vec<OvertimeItem>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OvertimeItem {
    pub work: OvertimeWorkSource,
    pub pay_component: String,
    pub imported_won: i64,
    pub entitlement_won: i64,
}

fn invalid(reason: &str) -> LifecycleError {
    LifecycleError::Validation(reason.to_owned())
}
fn conflict(reason: &str) -> LifecycleError {
    LifecycleError::InvalidState(reason.to_owned())
}

async fn lock_employee(
    tx: &mut Transaction<'_, Postgres>,
    employee: Uuid,
) -> Result<(), LifecycleError> {
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('payroll-overtime:' || $1::uuid::text,0))",
    )
    .bind(employee)
    .execute(tx.as_mut())
    .await?;
    Ok(())
}

impl OvertimeItem {
    async fn prior(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        run: Uuid,
    ) -> Result<(Option<Uuid>, i64), LifecycleError> {
        let w = &self.work;
        // A due amount belongs to its current source revision. Locked runs reserve
        // it until disbursement is confirmed. Overlapping partial imports need itemization.
        let rows: Vec<(Uuid,i64,i32,i32,String)> = sqlx::query_as(
            "SELECT o.id,o.entitlement_won,(o.work_date-$3::date)*1440+o.from_minutes,
             (o.work_date-$3::date)*1440+o.to_minutes,r.status
             FROM payroll_overtime_settlements o JOIN payroll_draft_runs r ON (r.org_id,r.id)=(o.org_id,o.run_id)
             WHERE o.employee_id=$1 AND o.run_id<>$2 AND o.pay_component=$6 AND r.status<>'REJECTED'
             AND o.work_date BETWEEN $3::date-2 AND $3::date+2
             AND (o.work_date-$3::date)*1440+o.from_minutes < $5 AND (o.work_date-$3::date)*1440+o.to_minutes > $4
             AND o.revision=(SELECT max(s.revision) FROM payroll_wage_sources s WHERE
             (s.org_id,s.run_id,s.employee_id)=(o.org_id,o.run_id,o.employee_id))
             ORDER BY o.entitlement_won DESC,r.created_at DESC,o.id DESC"
        ).bind(w.employee_id).bind(run).bind(w.work_date).bind(w.from_minutes).bind(w.to_minutes)
            .bind(&self.pay_component).fetch_all(tx.as_mut()).await?;
        for (_, _, start, end, status) in &rows {
            if (*start, *end) != (w.from_minutes, w.to_minutes) {
                return Err(conflict(
                    "overlapping payroll evidence must identify the same work interval",
                ));
            }
            if !matches!(status.as_str(), "PAID" | "ISSUED") {
                return Err(conflict(
                    "another unpaid run already contains this overtime component",
                ));
            }
        }
        Ok(rows.first().map_or((None, 0), |r| (Some(r.0), r.1)))
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn write(
    tx: &mut Transaction<'_, Postgres>,
    run: Uuid,
    employee: Uuid,
    revision: i32,
    cutoff: Date,
    gross: i64,
    overtime: Option<i64>,
    input: &Reconciliation,
) -> Result<(), LifecycleError> {
    if input.imported_gross_won < 0 || input.items.len() > 1000 {
        return Err(invalid(
            "invalid original payroll gross or overtime item count",
        ));
    }
    lock_employee(tx, employee).await?;
    let mut imported = 0_i128;
    let mut payable = 0_i128;
    let mut ranges = Vec::new();
    for item in &input.items {
        let w = &item.work;
        if w.employee_id != employee
            || w.work_date > cutoff
            || !(0..2880).contains(&w.from_minutes)
            || !(w.from_minutes + 1..=2880).contains(&w.to_minutes)
            || !matches!(
                item.pay_component.as_str(),
                "OVERTIME" | "NIGHT" | "HOLIDAY"
            )
            || item.imported_won < 0
            || item.entitlement_won < 0
        {
            return Err(invalid("invalid work interval or overtime amount"));
        }
        let day = i64::from(w.work_date.to_julian_day()) * 1440;
        let start = day + i64::from(w.from_minutes);
        let end = day + i64::from(w.to_minutes);
        if ranges.iter().any(|&(component, a, b)| {
            component == item.pay_component.as_str() && a < end && start < b
        }) {
            return Err(invalid(
                "duplicate or overlapping overtime component in wage source",
            ));
        }
        ranges.push((item.pay_component.as_str(), start, end));
        let (prior_id, prior_won) = item.prior(tx, run).await?;
        if item.entitlement_won < prior_won {
            return Err(conflict("entitlement is below previously settled pay"));
        }
        imported += i128::from(item.imported_won);
        payable += i128::from(item.entitlement_won - prior_won);
        let kind = match w.evidence_kind {
            OvertimeEvidenceKind::Decision => "DECISION",
            OvertimeEvidenceKind::ExceptionResolution => "EXCEPTION_RESOLUTION",
            OvertimeEvidenceKind::Schedule => "SCHEDULE",
        };
        sqlx::query("INSERT INTO payroll_overtime_settlements (org_id,run_id,employee_id,revision,work_date,
            from_minutes,to_minutes,pay_component,entry_id,evidence_kind,evidence_id,imported_won,entitlement_won,prior_won,prior_id)
            SELECT org_id,id,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14 FROM payroll_draft_runs WHERE id=$1")
            .bind(run).bind(employee).bind(revision).bind(w.work_date).bind(w.from_minutes).bind(w.to_minutes).bind(&item.pay_component)
            .bind(w.entry_id).bind(kind).bind(w.evidence_id).bind(item.imported_won).bind(item.entitlement_won)
            .bind(prior_won).bind(prior_id).execute(tx.as_mut()).await?;
    }
    if imported > i128::from(input.imported_gross_won)
        || overtime.map(i128::from) != Some(payable)
        || i128::from(input.imported_gross_won) - imported + payable != i128::from(gross)
    {
        return Err(invalid(
            "verified gross and overtime must reconcile to itemized amounts and prior settlements",
        ));
    }
    Ok(())
}

pub type VerifyWork = for<'a, 'c> fn(
    &'a mut Transaction<'c, Postgres>,
    Uuid,
    &'a OvertimeWorkSource,
    &'a str,
) -> std::pin::Pin<
    Box<dyn std::future::Future<Output = Result<bool, LifecycleError>> + Send + 'a>,
>;

pub type RefreshHolds = for<'a, 'c> fn(
    &'a mut Transaction<'c, Postgres>,
    Uuid,
) -> std::pin::Pin<
    Box<dyn std::future::Future<Output = Result<bool, LifecycleError>> + Send + 'a>,
>;

pub type LockMonths = for<'a, 'c> fn(
    &'a mut Transaction<'c, Postgres>,
    Uuid,
    &'a [Date],
) -> std::pin::Pin<
    Box<dyn std::future::Future<Output = Result<(), LifecycleError>> + Send + 'a>,
>;

#[derive(Debug, Clone, Copy)]
pub struct OvertimeChecks {
    /// Every attendance month the two checks below read, taken before the run's row.
    pub lock_months: LockMonths,
    pub source: VerifyWork,
    pub refresh_holds: RefreshHolds,
}

pub(super) async fn validate_for_approval(
    tx: &mut Transaction<'_, Postgres>,
    run: Uuid,
    verify: Option<OvertimeChecks>,
) -> Result<(), LifecycleError> {
    let rows: Vec<(Uuid,serde_json::Value,i64,Option<Uuid>)> = sqlx::query_as(
        "SELECT o.org_id,jsonb_build_object('work',jsonb_build_object('employee_id',o.employee_id,'work_date',o.work_date,
            'from_minutes',o.from_minutes,'to_minutes',o.to_minutes,'entry_id',o.entry_id,'evidence_kind',o.evidence_kind,
            'evidence_id',o.evidence_id),'pay_component',o.pay_component,'imported_won',o.imported_won,'entitlement_won',o.entitlement_won),
            o.prior_won,o.prior_id FROM payroll_overtime_settlements o WHERE o.run_id=$1 AND
            o.revision=(SELECT max(s.revision) FROM payroll_wage_sources s WHERE
            (s.org_id,s.run_id,s.employee_id)=(o.org_id,o.run_id,o.employee_id)) ORDER BY o.work_date,o.employee_id,o.from_minutes,o.id"
    ).bind(run).fetch_all(tx.as_mut()).await?;
    let mut claims = Vec::with_capacity(rows.len());
    let mut employees = std::collections::BTreeSet::new();
    for (org, data, prior, prior_id) in rows {
        let item: OvertimeItem = serde_json::from_value(data)
            .map_err(|_| invalid("stored overtime evidence cannot be read"))?;
        employees.insert(item.work.employee_id);
        claims.push((org, item, prior, prior_id));
    }
    for employee in employees {
        lock_employee(tx, employee).await?;
    }
    for (org, item, prior, prior_id) in claims {
        let verifier = verify.ok_or_else(|| {
            conflict("attendance verification unavailable for this overtime settlement")
        })?;
        if !(verifier.source)(tx, org, &item.work, &item.pay_component).await?
            || item.prior(tx, run).await? != (prior_id, prior)
        {
            return Err(conflict(
                "attendance or prior payment changed; revise the wage source before approval",
            ));
        }
    }
    if let Some(checks) = verify
        && (checks.refresh_holds)(tx, run).await?
    {
        return Err(conflict(
            "attendance changed after submission; return the run to payroll review",
        ));
    }
    Ok(())
}

pub async fn receipts_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run: Uuid,
    employee: Uuid,
) -> Result<Vec<serde_json::Value>, LifecycleError> {
    // The source writer bounds each active revision to 1,000 intervals.
    Ok(sqlx::query_scalar("SELECT jsonb_build_object('id',o.id,'work_date',o.work_date,
        'from_minutes',o.from_minutes,'to_minutes',o.to_minutes,'pay_component',o.pay_component,
        'entry_id',o.entry_id,'evidence_kind',o.evidence_kind,'evidence_id',o.evidence_id,
        'imported_won',o.imported_won,'entitlement_won',o.entitlement_won,'prior_won',o.prior_won,
        'due_won',o.due_won,'adjustment_won',o.adjustment_won,'prior_id',o.prior_id,
        'source_ref',s.source_ref,'source_revision',s.revision)
        FROM (SELECT * FROM payroll_wage_sources WHERE run_id=$1 AND employee_id=$2 ORDER BY revision DESC LIMIT 1) s
        JOIN payroll_overtime_settlements o USING(org_id,run_id,employee_id,revision)
        ORDER BY o.work_date,o.from_minutes,o.to_minutes,o.pay_component,o.id")
        .bind(run).bind(employee).fetch_all(tx.as_mut()).await?)
}
