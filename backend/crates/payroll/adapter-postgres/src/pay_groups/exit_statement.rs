// SPDX-License-Identifier: LicenseRef-Proprietary
use console_kernel_core::{KernelError, OrgId, UserId};
use console_platform_authz::cedar_pbac::visible::load_facts;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use time::Date;
use uuid::Uuid;

use crate::PgPayrollError;

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ExitPaymentComponent {
    FinalPay,
    SeverancePay,
}
impl ExitPaymentComponent {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::FinalPay => "FINAL_PAY",
            Self::SeverancePay => "SEVERANCE_PAY",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExitPaymentStatement {
    pub kind: ExitPaymentComponent,
    pub planned_pay_date: String,
    pub gross_entitlement_won: i64,
    pub prior_gross_won: i64,
    pub prior_net_won: i64,
    pub deductions_won: i64,
    pub net_won: i64,
    pub statutory_ref: String,
    pub statement_evidence_id: Uuid,
    pub destination_evidence_id: Uuid,
}

impl ExitPaymentStatement {
    fn remaining_gross(&self) -> Result<i64, KernelError> {
        let gross = self.gross_entitlement_won;
        let remaining = gross.checked_sub(self.prior_gross_won);
        if gross <= 0
            || !(0..gross).contains(&self.prior_gross_won)
            || !(0..=self.prior_gross_won).contains(&self.prior_net_won)
            || self.net_won <= 0
            || self.deductions_won < 0
            || remaining.and_then(|n| n.checked_sub(self.deductions_won)) != Some(self.net_won)
            || !(1..=200).contains(&self.statutory_ref.trim().chars().count())
        {
            return Err(KernelError::validation(
                "settlement entitlement, prior payments, deductions, remaining net and statutory reference must reconcile",
            ));
        }
        Ok(gross - self.prior_gross_won)
    }
}

pub struct ExitRunSubject {
    pub case: Uuid,
    pub employee: Uuid,
    pub last_day: Date,
    pub pay_date: Date,
    pub package_digest: Option<String>,
}

/// Waits for the closes that may hold the leaver of `case`, and holds later ones off until the
/// settlement is committed, so each sees the other. A close locks its people's rows after this
/// lock: the caller takes it before it locks the employee's.
pub async fn lock_closes_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    case: Uuid,
) -> Result<(), PgPayrollError> {
    let leaver: Option<(Uuid, Date)> = sqlx::query_as(
        "SELECT employee_id, effective_exit_date FROM employee_exit_cases WHERE org_id = $1 AND id = $2",
    )
    .bind(org.as_uuid())
    .bind(case)
    .fetch_optional(tx.as_mut())
    .await?;
    if let Some((employee, last_day)) = leaver
        && let Some((group, _)) =
            super::exit_payday::employee_cycle(tx, org, employee, last_day).await?
    {
        crate::roster::lock_entity_months_around_in_tx(tx, group, last_day).await?;
    }
    Ok(())
}

/// The HR caller takes [`lock_closes_in_tx`], locks the exit and component, authorizes settlement management
/// and verifies the selected date and severance package in this transaction.
pub async fn submit_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    actor: UserId,
    subject: ExitRunSubject,
    statement: &ExitPaymentStatement,
) -> Result<(Uuid, bool), PgPayrollError> {
    let remaining = statement.remaining_gross()?;
    let (group, snapshot) =
        super::exit_payday::employee_cycle(tx, org, subject.employee, subject.last_day)
            .await?
            .ok_or_else(|| {
                KernelError::conflict(
                    "an unambiguous employee pay group is required for settlement",
                )
            })?;
    // Held already, unless the last day or the pay group changed while the caller waited.
    crate::roster::lock_entity_months_around_in_tx(tx, group, subject.last_day).await?;
    let facts = load_facts(tx, org, *actor.as_uuid()).await?;
    let groups = super::manageable_pay_groups_in_tx(tx, &facts, org).await?;
    if !groups.as_ref().is_some_and(|v| v.contains(&group)) {
        return Err(KernelError::forbidden(
            "settlement payroll requires management of the employee pay group",
        )
        .into());
    }
    if super::exit_payday::cycle_date(tx, org, group, subject.last_day, snapshot)
        .await?
        .is_some_and(|regular| subject.pay_date > regular)
    {
        return Err(KernelError::validation(
            "use the regular company payday or an earlier payment date",
        )
        .into());
    }
    let data = serde_json::to_value(statement).map_err(|e| KernelError::internal(e.to_string()))?;
    let prior: Option<(Uuid,Value,String,Option<String>,Uuid)> = sqlx::query_as(
        "SELECT s.run_id,s.statement,r.status,s.package_digest,r.pay_group_id FROM payroll_exit_payment_statements s
         JOIN payroll_draft_runs r ON r.org_id=s.org_id AND r.id=s.run_id
         WHERE s.org_id=$1 AND s.case_id=$2 AND s.component=$3 AND s.superseded_at IS NULL FOR UPDATE OF s"
    ).bind(org.as_uuid()).bind(subject.case).bind(statement.kind.as_str()).fetch_optional(tx.as_mut()).await?;
    if let Some((id, existing, status, digest, prior_group)) = prior {
        if !groups
            .as_ref()
            .is_some_and(|managed| managed.contains(&prior_group))
        {
            return Err(KernelError::forbidden(
                "settlement payroll requires management of its original pay group",
            )
            .into());
        }
        if existing == data && digest == subject.package_digest {
            return Ok((id, false));
        }
        if status != "REJECTED" {
            return Err(KernelError::conflict(
                "this component already has an active settlement run",
            )
            .into());
        }
        sqlx::query("UPDATE payroll_exit_payment_statements SET superseded_at=now() WHERE org_id=$1 AND run_id=$2")
            .bind(org.as_uuid()).bind(id).execute(tx.as_mut()).await?;
    }
    // The operator references reviewed documents. Raw bank details are never entered here.
    let evidence: Vec<Uuid> = sqlx::query_scalar(
        "SELECT e.id FROM docs_evidence_objects e WHERE e.org_id=$1 AND e.id=ANY($2)
         AND e.disposed_at IS NULL AND e.admissibility_status='ADMISSIBLE'
         AND EXISTS(SELECT 1 FROM docs_evidence_copies c WHERE c.org_id=e.org_id AND c.evidence_object_id=e.id)
         FOR SHARE OF e"
    ).bind(org.as_uuid()).bind([statement.statement_evidence_id,statement.destination_evidence_id].as_slice())
        .fetch_all(tx.as_mut()).await?;
    if ![
        statement.statement_evidence_id,
        statement.destination_evidence_id,
    ]
    .into_iter()
    .all(|id| evidence.contains(&id))
    {
        return Err(KernelError::validation("reviewed statement and receiving destination evidence with recorded copies are required").into());
    }
    let phase: Option<String> =
        sqlx::query_scalar("SELECT phase FROM tenant_phase WHERE org_id=$1 FOR SHARE")
            .bind(org.as_uuid())
            .fetch_optional(tx.as_mut())
            .await?;
    console_kernel_core::tenant_phase::admit_write(
        console_kernel_core::TenantPhase::from_db(phase.as_deref()),
        console_kernel_core::WriteClass::Operational,
    )?;
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO payroll_draft_runs (org_id,id,kind,pay_group_id,attribution_month,pay_date,period_start,period_end,variable_period_start,variable_period_end,source_label,status,created_by,submitted_by,submitted_at)
        VALUES ($1,$2,'EXIT_SETTLEMENT',$3,date_trunc('month',$4::date)::date,$5,$4,$4,$4,$4,$6,'SUBMITTED',$7,$7,now())")
        .bind(org.as_uuid()).bind(id).bind(group).bind(subject.last_day).bind(subject.pay_date).bind(id.to_string()).bind(actor.as_uuid()).execute(tx.as_mut()).await?;
    let line: Uuid = sqlx::query_scalar("INSERT INTO payroll_draft_lines(org_id,run_id,employee_id,employee_source_key,employee_display_name,employee_company,gross_pay_source_present,net_pay_source_present,bank_account_registered,calculation_status)
        SELECT org_id,$2,id,id::text,name,company,true,true,
               EXISTS (SELECT 1 FROM employee_bank_accounts b WHERE b.org_id=$1 AND b.employee_id=$3),'READY_FOR_REVIEW'
        FROM person_employees_current WHERE org_id=$1 AND id=$3 RETURNING id")
        .bind(org.as_uuid()).bind(id).bind(subject.employee).fetch_one(tx.as_mut()).await?;
    // Placed as of the last day, like any run line, so a scoped approver can decide it.
    crate::roster::place_lines_in_tx(tx, *org.as_uuid(), id, None).await?;
    let deductions = if statement.deductions_won == 0 {
        json!([])
    } else {
        json!([{
            "code":"SETTLEMENT_DEDUCTIONS","label_ko":statement.statutory_ref,"amount_won":statement.deductions_won,
            "source_url":format!("/api/v1/evidence/objects/{}",statement.statement_evidence_id)
        }])
    };
    sqlx::query("INSERT INTO payroll_line_calculations(org_id,run_id,line_id,version,gross_won,deductions,total_deductions_won,net_won,tax_table_version) VALUES ($1,$2,$3,1,$4,$5,$6,$7,$8)")
        .bind(org.as_uuid()).bind(id).bind(line).bind(remaining).bind(deductions).bind(statement.deductions_won)
        .bind(statement.net_won).bind(&statement.statutory_ref).execute(tx.as_mut()).await?;
    // A record of the salary account on file when the settlement was verified; it confirms none.
    sqlx::query("INSERT INTO payroll_exit_payment_statements(org_id,case_id,component,run_id,statement_evidence_id,destination_evidence_id,package_digest,statement,verified_by,account_recorded_at,account_last4)
        SELECT $1,$2,$3,$4,$5,$6,$7,$8,$9,b.recorded_at,b.account_last4
          FROM (SELECT 1) one LEFT JOIN employee_bank_accounts b ON b.org_id=$1 AND b.employee_id=$10")
        .bind(org.as_uuid()).bind(subject.case).bind(statement.kind.as_str()).bind(id).bind(statement.statement_evidence_id)
        .bind(statement.destination_evidence_id).bind(subject.package_digest).bind(data).bind(actor.as_uuid())
        .bind(subject.employee).execute(tx.as_mut()).await?;
    crate::approval_steps::seed_steps_for_exit_run_in_tx(
        tx,
        *org.as_uuid(),
        id,
        Some(subject.pay_date),
        *actor.as_uuid(),
    )
    .await?;
    Ok((id, true))
}

pub async fn review_statement(
    tx: &mut Transaction<'_, Postgres>,
    run: Uuid,
) -> Result<Option<Value>, PgPayrollError> {
    Ok(sqlx::query_scalar("SELECT statement || jsonb_build_object('case_id',case_id,'verified_by',verified_by,'package_digest',package_digest) FROM payroll_exit_payment_statements WHERE run_id=$1")
        .bind(run).fetch_optional(tx.as_mut()).await?)
}

/// A client can recover a lost response after approval, payment or a later
/// membership change. The original run's live access still governs the lookup.
pub async fn replay(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    actor: UserId,
    case: Uuid,
    statement: &ExitPaymentStatement,
) -> Result<Option<Uuid>, PgPayrollError> {
    let data = serde_json::to_value(statement).map_err(|e| KernelError::internal(e.to_string()))?;
    let row:Option<(Uuid,Uuid)>=sqlx::query_as("SELECT r.id,r.pay_group_id FROM payroll_exit_payment_statements s
        JOIN payroll_draft_runs r ON r.org_id=s.org_id AND r.id=s.run_id
        WHERE s.org_id=$1 AND s.case_id=$2 AND s.component=$3 AND s.statement=$4 AND s.superseded_at IS NULL")
        .bind(org.as_uuid()).bind(case).bind(statement.kind.as_str()).bind(data).fetch_optional(tx.as_mut()).await?;
    let Some((id, group)) = row else {
        return Ok(None);
    };
    let facts = load_facts(tx, org, *actor.as_uuid()).await?;
    if !super::manageable_pay_groups_in_tx(tx, &facts, org)
        .await?
        .is_some_and(|v| v.contains(&group))
    {
        return Err(KernelError::forbidden(
            "settlement payroll requires access to its original pay group",
        )
        .into());
    }
    Ok(Some(id))
}
