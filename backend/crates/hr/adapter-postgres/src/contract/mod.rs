//! G1 contract history: list and record (append-only; a correction is a row
//! that supersedes the wrong one). Recording is idempotent on the request's
//! Idempotency-Key, stored as `command_id` (ontology INTEG-1): a replay
//! returns the stored row, a reused key with other terms is a 409.

use console_hr_domain::contract::{
    ContractKind, ContractRow, ContractTerms, correction_terms, in_force, overlapping,
};
use console_hr_domain::profile::enums::PayUnit;
use console_kernel_core::{AuditAction, AuditEvent, KernelError, TraceContext};
use console_platform_authz::{Feature, Principal};
use console_platform_db::with_audits;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::{Postgres, Row};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use crate::authz::{authorize_hr_person, hr_reach};
use crate::clock::today_kst;
use crate::directory::access_log::lookup_event;
use crate::metrics::record_hr_read;
use crate::own_record::own_record_guard;
use crate::pay_right::may_read_pay;
use crate::profile::date_text;
use crate::{HrError, HrService};
mod refusal;
mod terms;
pub use terms::{ContractRows, contract_standard_hours_in_tx};

const MANAGE: Feature = Feature::EmployeeDirectoryManage;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct RecordContractRequest {
    pub kind: ContractKind,
    pub start_date: String,
    pub end_date: Option<String>,
    /// The pay: both or neither. A record that states none keeps the one recorded before it, so a
    /// client that was not shown the amount cannot erase it.
    #[serde(default)]
    pub wage_won: Option<i64>,
    #[serde(default)]
    pub pay_unit: Option<PayUnit>,
    pub weekly_minutes: Option<i32>,
    /// The working day: recorded all together or not at all. A correction that omits them keeps
    /// the corrected row's.
    pub daily_minutes: Option<i32>,
    pub scheduled_days_per_week: Option<i32>,
    pub weekly_paid_minutes: Option<i32>,
    /// The row this one corrects; omitted for a new contract or a renewal.
    pub supersedes_id: Option<Uuid>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ContractView {
    pub id: Uuid,
    pub kind: ContractKind,
    pub start_date: String,
    pub end_date: Option<String>,
    pub wage_won: Option<i64>,
    pub pay_unit: Option<PayUnit>,
    /// The reader does not hold the payroll right: wage and unit are null.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub pay_withheld: bool,
    pub weekly_minutes: Option<i32>,
    pub daily_minutes: Option<i32>,
    pub scheduled_days_per_week: Option<i32>,
    pub weekly_paid_minutes: Option<i32>,
    pub supersedes_id: Option<Uuid>,
    /// Set when a later row corrected this one; it then leaves the history.
    pub superseded_by: Option<Uuid>,
    /// Covers today (KST) and is not superseded.
    pub in_force: bool,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize)]
pub struct ContractList {
    pub items: Vec<ContractView>,
}

struct Stored {
    row: ContractRow,
    command_id: Uuid,
    created_at: OffsetDateTime,
}

pub(crate) async fn load_rows(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org_id: Uuid,
    employee_id: Uuid,
) -> Result<Vec<ContractRow>, HrError> {
    Ok(load_stored(tx, org_id, employee_id)
        .await?
        .into_iter()
        .map(|s| s.row)
        .collect())
}

async fn load_stored(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org_id: Uuid,
    employee_id: Uuid,
) -> Result<Vec<Stored>, HrError> {
    let rows = sqlx::query(
        "SELECT id, command_id, kind, start_date, end_date, wage_won, pay_unit, weekly_minutes, \
         daily_minutes, scheduled_days_per_week, weekly_paid_minutes, terms_effective_from, \
         supersedes_id, created_at FROM employee_contracts WHERE org_id = $1 AND employee_id = $2 \
         ORDER BY start_date DESC, created_at DESC",
    )
    .bind(org_id)
    .bind(employee_id)
    .fetch_all(tx.as_mut())
    .await?;
    rows.into_iter()
        .map(|row| {
            let kind: String = row.try_get("kind")?;
            let pay_unit: String = row.try_get("pay_unit")?;
            Ok(Stored {
                command_id: row.try_get("command_id")?,
                created_at: row.try_get("created_at")?,
                row: ContractRow {
                    id: row.try_get("id")?,
                    supersedes_id: row.try_get("supersedes_id")?,
                    terms: ContractTerms {
                        kind: ContractKind::parse(&kind)?,
                        start_date: row.try_get("start_date")?,
                        end_date: row.try_get("end_date")?,
                        wage_won: row.try_get("wage_won")?,
                        pay_unit: PayUnit::parse(&pay_unit)?,
                        weekly_minutes: row.try_get("weekly_minutes")?,
                        daily_minutes: row.try_get("daily_minutes")?,
                        scheduled_days_per_week: row.try_get("scheduled_days_per_week")?,
                        weekly_paid_minutes: row.try_get("weekly_paid_minutes")?,
                        terms_effective_from: row.try_get("terms_effective_from")?,
                    },
                },
            })
        })
        .collect()
}

fn view(all: &[Stored], stored: &Stored, today: Date, pay_open: bool) -> ContractView {
    let rows: Vec<ContractRow> = all.iter().map(|s| s.row.clone()).collect();
    let row = &stored.row;
    ContractView {
        id: row.id,
        kind: row.terms.kind,
        start_date: row.terms.start_date.to_string(),
        end_date: date_text(row.terms.end_date),
        wage_won: pay_open.then_some(row.terms.wage_won),
        pay_unit: pay_open.then_some(row.terms.pay_unit),
        pay_withheld: !pay_open,
        weekly_minutes: row.terms.weekly_minutes,
        daily_minutes: row.terms.daily_minutes,
        scheduled_days_per_week: row.terms.scheduled_days_per_week,
        weekly_paid_minutes: row.terms.weekly_paid_minutes,
        supersedes_id: row.supersedes_id,
        superseded_by: rows
            .iter()
            .find(|r| r.supersedes_id == Some(row.id))
            .map(|r| r.id),
        in_force: in_force(&rows, today).is_some_and(|live| live.id == row.id),
        created_at: stored.created_at,
    }
}

pub(crate) async fn require_employee(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org_id: Uuid,
    employee_id: Uuid,
    lock: bool,
) -> Result<(), HrError> {
    // A record locks the head: concurrent records for one person serialize
    // here, so the overlap check sees every committed row (ME-13). Settlement
    // figures take the same lock, so no contract lands while they are computed or filed.
    let sql = if lock {
        "SELECT 1 FROM employees WHERE org_id = $1 AND id = $2 FOR NO KEY UPDATE"
    } else {
        "SELECT 1 FROM employees WHERE org_id = $1 AND id = $2"
    };
    sqlx::query(sql)
        .bind(org_id)
        .bind(employee_id)
        .fetch_optional(tx.as_mut())
        .await?
        .map(|_| ())
        .ok_or_else(|| {
            HrError::from_kernel(KernelError::not_found(
                "employee was not found in this organization",
            ))
        })
}

pub(crate) use terms::insert_row;
use terms::{pay_of, terms_of};

impl HrService {
    /// The manager tier reads the contracts, their pay only with the payroll right
    /// as well; each read leaves an access log row.
    pub async fn employee_contracts(
        &self,
        principal: Principal,
        employee_id: Uuid,
    ) -> Result<ContractList, HrError> {
        hr_reach(&principal, MANAGE)?;
        record_hr_read("employee_contracts");
        let org_uuid = *principal.org_id.as_uuid();
        with_audits::<_, _, HrError>(&self.pool, principal.org_id, move |tx| {
            Box::pin(async move {
                authorize_hr_person(tx, &principal, MANAGE, employee_id).await?;
                require_employee(tx, org_uuid, employee_id, false).await?;
                let all = load_stored(tx, org_uuid, employee_id).await?;
                let today = today_kst();
                let pay_open = may_read_pay(tx, &principal, employee_id).await?;
                let list = ContractList {
                    items: (all.iter())
                        .map(|s| view(&all, s, today, pay_open))
                        .collect(),
                };
                let event = lookup_event(tx, &principal, employee_id, "contracts").await?;
                Ok((list, vec![event]))
            })
        })
        .await
    }

    /// Returns the row and whether it was created now (201) or replayed (200).
    pub async fn record_contract(
        &self,
        principal: Principal,
        employee_id: Uuid,
        command_id: Uuid,
        request: RecordContractRequest,
    ) -> Result<(ContractView, bool), HrError> {
        hr_reach(&principal, MANAGE)?;
        let org = principal.org_id;
        let org_uuid = *org.as_uuid();
        let actor = principal.user_id;
        with_audits::<_, _, HrError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                authorize_hr_person(tx, &principal, MANAGE, employee_id).await?;
                crate::employee_state::require_editable(tx.as_mut(), org_uuid, employee_id).await?;
                require_employee(tx, org_uuid, employee_id, true).await?;
                let manage = Feature::EmployeeDirectoryManage;
                own_record_guard(tx, org, actor, employee_id, manage).await?;
                let all = load_stored(tx, org_uuid, employee_id).await?;
                let today = today_kst();
                let pay = pay_of(tx, &principal, employee_id, command_id, &request, &all).await?;
                let pay_open = may_read_pay(tx, &principal, employee_id).await?;
                let terms = terms_of(&request, pay)?;
                let terms = if let Some(original) =
                    all.iter().find(|s| Some(s.row.id) == request.supersedes_id)
                {
                    correction_terms(&original.row.terms, terms)?
                } else {
                    terms
                };
                if let Some(prior) = all.iter().find(|s| s.command_id == command_id) {
                    if prior.row.terms == terms && prior.row.supersedes_id == request.supersedes_id
                    {
                        return Ok(((view(&all, prior, today, pay_open), false), Vec::new()));
                    }
                    return Err(HrError::from_kernel(KernelError::conflict(
                        "this Idempotency-Key was already used for a different contract",
                    )));
                }
                let rows: Vec<ContractRow> = all.iter().map(|s| s.row.clone()).collect();
                if let Some(target) = request.supersedes_id {
                    let row = rows.iter().find(|r| r.id == target).ok_or_else(|| {
                        HrError::from_kernel(KernelError::not_found(
                            "the contract to correct was not found",
                        ))
                    })?;
                    if rows.iter().any(|r| r.supersedes_id == Some(row.id)) {
                        return Err(HrError::from_kernel(KernelError::conflict(
                            "that contract was already corrected; correct the newer row",
                        )));
                    }
                }
                if let Some(other) = overlapping(&rows, &terms, request.supersedes_id) {
                    return Err(refusal::overlap(other));
                }
                let id = insert_row(
                    tx,
                    org_uuid,
                    employee_id,
                    command_id,
                    &terms,
                    request.supersedes_id,
                    *actor.as_uuid(),
                )
                .await?;
                let all = load_stored(tx, org_uuid, employee_id).await?;
                let created = all
                    .iter()
                    .find(|s| s.row.id == id)
                    .map(|s| view(&all, s, today, pay_open))
                    .ok_or_else(|| HrError::internal("recorded contract was not read back"))?;
                // No wage in the audit row: compensation stays in its table.
                let audit = AuditEvent::new(
                    Some(actor),
                    AuditAction::new("employee.contract.record").map_err(HrError::from_kernel)?,
                    "employee",
                    employee_id.to_string(),
                    TraceContext::generate(),
                    OffsetDateTime::now_utc(),
                )
                .with_org(org)
                .with_snapshots(
                    None,
                    Some(json!({
                        "contract_id": id,
                        "kind": terms.kind.as_str(),
                        "start_date": &created.start_date,
                        "end_date": &created.end_date,
                        "supersedes_id": request.supersedes_id,
                    })),
                );
                Ok(((created, true), vec![audit]))
            })
        })
        .await
    }
}
