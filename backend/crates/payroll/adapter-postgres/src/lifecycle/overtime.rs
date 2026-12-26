// SPDX-License-Identifier: LicenseRef-Proprietary
use super::LifecycleError;
use console_attendance_application::overtime::OvertimeWorkSource;
use serde::{Deserialize, Serialize};
use sqlx::{Postgres, Transaction};
use std::collections::BTreeSet;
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

/// Takes the people's locks in the order of their ids, so two requests never block each other for good.
async fn lock_employees(
    tx: &mut Transaction<'_, Postgres>,
    employees: BTreeSet<Uuid>,
) -> Result<(), LifecycleError> {
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('payroll-overtime:' || employee::text,0)) \
         FROM UNNEST($1::uuid[]) employee",
    )
    .bind(employees.into_iter().collect::<Vec<_>>())
    .execute(tx.as_mut())
    .await?;
    Ok(())
}

/// What an interval was paid already, and the settlement that says so.
type Prior = (Option<Uuid>, i64);

/// Each item's [`Prior`], in the items' order.
async fn priors(
    tx: &mut Transaction<'_, Postgres>,
    run: Uuid,
    items: &[&OvertimeItem],
) -> Result<Vec<Prior>, LifecycleError> {
    // A due amount belongs to its current source revision. Locked runs reserve
    // it until disbursement is confirmed. Overlapping partial imports need itemization.
    // An item's settlements are looked up by person and day, never read together with the others'.
    let rows: Vec<(i64, Uuid, i64, i32, i32, String)> = sqlx::query_as(
        "SELECT n.at,o.id,o.entitlement_won,o.from_minutes,o.to_minutes,o.status
         FROM UNNEST($2::uuid[],$3::date[],$4::int[],$5::int[],$6::text[]) WITH ORDINALITY
           n(employee_id,work_date,from_minutes,to_minutes,pay_component,at)
         CROSS JOIN LATERAL (
           SELECT o.id,o.entitlement_won,(o.work_date-n.work_date)*1440+o.from_minutes AS from_minutes,
             (o.work_date-n.work_date)*1440+o.to_minutes AS to_minutes,r.status,r.created_at
           FROM payroll_overtime_settlements o JOIN payroll_draft_runs r ON (r.org_id,r.id)=(o.org_id,o.run_id)
           WHERE o.employee_id=n.employee_id AND o.run_id<>$1 AND o.pay_component=n.pay_component AND r.status<>'REJECTED'
             AND o.work_date BETWEEN n.work_date-2 AND n.work_date+2
             AND (o.work_date-n.work_date)*1440+o.from_minutes < n.to_minutes
             AND (o.work_date-n.work_date)*1440+o.to_minutes > n.from_minutes
             AND o.revision=(SELECT max(s.revision) FROM payroll_wage_sources s WHERE
               (s.org_id,s.run_id,s.employee_id)=(o.org_id,o.run_id,o.employee_id)) OFFSET 0) o
         ORDER BY n.at,o.entitlement_won DESC,o.created_at DESC,o.id DESC",
    )
    .bind(run)
    .bind(items.iter().map(|i| i.work.employee_id).collect::<Vec<_>>())
    .bind(items.iter().map(|i| i.work.work_date).collect::<Vec<_>>())
    .bind(items.iter().map(|i| i.work.from_minutes).collect::<Vec<_>>())
    .bind(items.iter().map(|i| i.work.to_minutes).collect::<Vec<_>>())
    .bind(items.iter().map(|i| i.pay_component.as_str()).collect::<Vec<_>>())
    .fetch_all(tx.as_mut())
    .await?;
    let mut found = vec![(None, 0); items.len()];
    for (at, id, entitled, start, end, status) in rows {
        let at = usize::try_from(at - 1).map_err(|_| invalid("invalid overtime item"))?;
        let work = &items[at].work;
        if (start, end) != (work.from_minutes, work.to_minutes) {
            return Err(conflict(
                "overlapping payroll evidence must identify the same work interval",
            ));
        }
        if !matches!(status.as_str(), "PAID" | "ISSUED") {
            return Err(conflict(
                "another unpaid run already contains this overtime component",
            ));
        }
        if found[at].0.is_none() {
            found[at] = (Some(id), entitled);
        }
    }
    Ok(found)
}

/// One person's itemized overtime, with the source it was stored with.
pub(super) struct Itemized<'a> {
    pub employee: Uuid,
    pub revision: i32,
    pub gross: i64,
    pub overtime: Option<i64>,
    pub input: &'a Reconciliation,
}

/// Checks each person's intervals alone and then stores them all at once.
pub(super) async fn write(
    tx: &mut Transaction<'_, Postgres>,
    run: Uuid,
    cutoff: Date,
    people: &[Itemized<'_>],
) -> Result<(), LifecycleError> {
    if people.is_empty() {
        return Ok(());
    }
    for person in people {
        check_intervals(person, cutoff)?;
    }
    lock_employees(tx, people.iter().map(|person| person.employee).collect()).await?;
    let items: Vec<_> = people
        .iter()
        .flat_map(|person| &person.input.items)
        .collect();
    let found = priors(tx, run, &items).await?;
    let mut priors = found.iter();
    let mut rows = Vec::with_capacity(items.len());
    for person in people {
        let mut imported = 0_i128;
        let mut payable = 0_i128;
        for (item, &(prior_id, prior_won)) in person.input.items.iter().zip(priors.by_ref()) {
            if item.entitlement_won < prior_won {
                return Err(conflict("entitlement is below previously settled pay"));
            }
            imported += i128::from(item.imported_won);
            payable += i128::from(item.entitlement_won - prior_won);
            let mut row =
                serde_json::to_value(&item.work).map_err(|_| invalid("invalid work interval"))?;
            row["revision"] = person.revision.into();
            row["pay_component"] = item.pay_component.as_str().into();
            row["imported_won"] = item.imported_won.into();
            row["entitlement_won"] = item.entitlement_won.into();
            row["prior_won"] = prior_won.into();
            row["prior_id"] = serde_json::json!(prior_id);
            rows.push(row);
        }
        let gross = i128::from(person.input.imported_gross_won);
        if imported > gross
            || person.overtime.map(i128::from) != Some(payable)
            || gross - imported + payable != i128::from(person.gross)
        {
            return Err(invalid(
                "verified gross and overtime must reconcile to itemized amounts and prior settlements",
            ));
        }
    }
    sqlx::query(
        "INSERT INTO payroll_overtime_settlements (org_id,run_id,employee_id,revision,work_date,
           from_minutes,to_minutes,pay_component,entry_id,evidence_kind,evidence_id,imported_won,entitlement_won,prior_won,prior_id)
         SELECT r.org_id,r.id,n.employee_id,n.revision,n.work_date,n.from_minutes,n.to_minutes,n.pay_component,n.entry_id,
           n.evidence_kind,n.evidence_id,n.imported_won,n.entitlement_won,n.prior_won,n.prior_id
         FROM payroll_draft_runs r CROSS JOIN jsonb_to_recordset($2) n(employee_id uuid,revision int,work_date date,from_minutes int,
           to_minutes int,pay_component text,entry_id uuid,evidence_kind text,evidence_id uuid,imported_won bigint,
           entitlement_won bigint,prior_won bigint,prior_id uuid)
         WHERE r.id=$1",
    )
    .bind(run)
    .bind(serde_json::Value::Array(rows))
    .execute(tx.as_mut())
    .await?;
    Ok(())
}

fn check_intervals(person: &Itemized<'_>, cutoff: Date) -> Result<(), LifecycleError> {
    let input = person.input;
    if input.imported_gross_won < 0 || input.items.len() > 1000 {
        return Err(invalid(
            "invalid original payroll gross or overtime item count",
        ));
    }
    let mut ranges = Vec::new();
    for item in &input.items {
        let w = &item.work;
        if w.employee_id != person.employee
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
    }
    Ok(())
}

/// Whether attendance still holds every claim with its pay component.
pub type VerifyWork = for<'a, 'c> fn(
    &'a mut Transaction<'c, Postgres>,
    Uuid,
    &'a [(&'a OvertimeWorkSource, &'a str)],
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
    let mut items = Vec::with_capacity(rows.len());
    let mut paid = Vec::with_capacity(rows.len());
    let mut org = None;
    for (of, data, prior, prior_id) in rows {
        let item: OvertimeItem = serde_json::from_value(data)
            .map_err(|_| invalid("stored overtime evidence cannot be read"))?;
        org = Some(of);
        items.push(item);
        paid.push((prior_id, prior));
    }
    if let Some(org) = org {
        lock_employees(tx, items.iter().map(|item| item.work.employee_id).collect()).await?;
        let verifier = verify.ok_or_else(|| {
            conflict("attendance verification unavailable for this overtime settlement")
        })?;
        let claims: Vec<_> = (items.iter())
            .map(|item| (&item.work, item.pay_component.as_str()))
            .collect();
        if !(verifier.source)(tx, org, &claims).await?
            || priors(tx, run, &items.iter().collect::<Vec<_>>()).await? != paid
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
