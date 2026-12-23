// SPDX-License-Identifier: LicenseRef-Proprietary
use console_kernel_core::{OrgId, UserId};
use console_platform_authz::{Feature, cedar_pbac::visible::load_facts};
use console_platform_db::with_org_conn;
use sqlx::{Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use super::RlsPayGroupFacts;
use crate::{PgPayrollError, PgPayrollStore, lifecycle::LifecycleError};

#[derive(sqlx::FromRow)]
pub struct ExitPaymentReceipt {
    pub component: String,
    pub run_id: Uuid,
    pub status: String,
    pub disbursement_status: Option<String>,
    pub attested_at: Option<OffsetDateTime>,
}

impl PgPayrollStore {
    pub async fn exit_receipts(
        &self,
        org: OrgId,
        actor: UserId,
        case: Uuid,
        employee: Uuid,
        last_day: time::Date,
    ) -> Result<(Vec<ExitPaymentReceipt>, bool), PgPayrollError> {
        with_org_conn(&self.pool,org,move |tx|Box::pin(async move {
            let facts=load_facts(tx,org,*actor.as_uuid()).await?;
            let group=super::exit_payday::employee_cycle(tx,org,employee,last_day).await?;
            let manage=super::manageable_pay_groups_in_tx(tx,&facts,org).await?.is_some_and(|managed|group.is_some_and(|(id,_)|managed.contains(&id)));
            let visible=facts.visible_pay_groups(tx,Feature::PayrollRunRead,&RlsPayGroupFacts).await?;
            let rows=sqlx::query_as::<_,ExitPaymentReceipt>(
                "SELECT s.component,r.id AS run_id,r.status,d.status AS disbursement_status,CASE WHEN d.status='PAID' THEN d.attested_at END AS attested_at
                 FROM payroll_exit_payment_statements s JOIN payroll_draft_runs r ON r.org_id=s.org_id AND r.id=s.run_id
                 LEFT JOIN payroll_disbursements d ON d.org_id=r.org_id AND d.run_id=r.id
                 WHERE s.org_id=$1 AND s.case_id=$2 AND s.superseded_at IS NULL AND r.pay_group_id=ANY($3)"
            ).bind(org.as_uuid()).bind(case).bind(visible).fetch_all(tx.as_mut()).await?;
            Ok((rows,manage))
        })).await
    }
}

/// Ordinary payroll has no exit statement. A linked settlement cannot advance
/// on a withdrawn exit, a changed severance amount, or a different payday.
/// Severance is checked by its figure only: the package digest the statement
/// stored is computed by the HR adapter and is not recomputed here.
pub async fn validate_release(
    tx: &mut Transaction<'_, Postgres>,
    run: Uuid,
    scheduled: Option<OffsetDateTime>,
) -> Result<bool, LifecycleError> {
    // Lock the exit first, as every writer of its severance package does before the package: the
    // check below then reads the package after any recompute or rejection committed.
    sqlx::query("SELECT 1 FROM employee_exit_cases c JOIN payroll_exit_payment_statements s \
         ON s.org_id=c.org_id AND s.case_id=c.id WHERE s.run_id=$1 AND s.superseded_at IS NULL FOR SHARE OF c")
        .bind(run)
        .execute(tx.as_mut())
        .await?;
    let release:Option<(bool,bool)> = sqlx::query_as(
        "SELECT c.status IN ('HQ_CONFIRMED','SETTLEMENT_READY','APPROVAL_DRAFTED','SUBMITTED') AND s.superseded_at IS NULL
            AND (s.component='FINAL_PAY' OR EXISTS (SELECT 1 FROM employee_exit_settlement_packages p
              WHERE p.org_id=s.org_id AND p.exit_case_id=c.id
              AND p.severance_pay_won=(s.statement->>'gross_entitlement_won')::bigint))
            AND EXISTS(SELECT 1 FROM lifecycle_cases lc JOIN lifecycle_case_items i ON i.org_id=lc.org_id AND i.case_id=lc.id
              WHERE lc.org_id=c.org_id AND lc.id=c.id AND lc.state='OPEN' AND i.item_key=CASE WHEN s.component='FINAL_PAY' THEN 'X6' ELSE 'X7' END
              AND i.status='OPEN' AND (i.due_disposition<>'RELEASED' OR i.due_date IS NULL OR r.pay_date<=i.due_date))
            AND NOT EXISTS(SELECT 1 FROM docs_evidence_objects e WHERE e.org_id=s.org_id AND e.id IN (s.statement_evidence_id,s.destination_evidence_id)
                    AND (e.disposed_at IS NOT NULL OR e.admissibility_status<>'ADMISSIBLE')),
         $2::timestamptz IS NULL OR ($2::timestamptz AT TIME ZONE COALESCE(w.time_zone,e.time_zone,'Asia/Seoul'))::date=r.pay_date
         FROM payroll_exit_payment_statements s JOIN employee_exit_cases c ON c.org_id=s.org_id AND c.id=s.case_id
         JOIN payroll_draft_runs r ON r.org_id=s.org_id AND r.id=s.run_id JOIN pay_groups g ON g.org_id=r.org_id AND g.id=r.pay_group_id
         JOIN legal_entities e ON e.org_id=g.org_id AND e.id=g.legal_entity_id LEFT JOIN workplaces w ON w.org_id=e.org_id AND w.id=e.primary_workplace_id
         WHERE s.run_id=$1 FOR SHARE OF c,s"
    ).bind(run).bind(scheduled).fetch_optional(tx.as_mut()).await?;
    match release {
        Some((false, _)) => Err(LifecycleError::InvalidState(
            "exit component or verified statement changed".into(),
        )),
        Some((_, false)) => Err(LifecycleError::Validation(
            "use the approved settlement payment date".into(),
        )),
        Some((true, true)) => Ok(true),
        None => Ok(false),
    }
}

/// Record the native payment receipt on its open lifecycle item, for a person the submitted
/// file paid; one it left out stays owed. The receipt remains on the disbursement even when
/// an exit was cancelled after bank submission.
pub async fn observe_paid(
    tx: &mut Transaction<'_, Postgres>,
    run: Uuid,
    receipt: Uuid,
    actor: Uuid,
) -> Result<(), LifecycleError> {
    sqlx::query("WITH finished AS (
        UPDATE lifecycle_case_items i SET status='DONE_OBSERVED',status_code=NULL,
            observed_ref=jsonb_build_object('table','payroll_disbursements','id',$2::uuid),done_at=now(),done_by=$3,version=i.version+1
        FROM payroll_exit_payment_statements s,lifecycle_cases c WHERE s.run_id=$1 AND s.superseded_at IS NULL
            AND i.org_id=s.org_id AND i.case_id=s.case_id AND c.org_id=i.org_id AND c.id=i.case_id AND c.state='OPEN'
            AND i.item_key=CASE WHEN s.component='FINAL_PAY' THEN 'X6' ELSE 'X7' END AND i.status='OPEN'
            -- Paid only where the file submitted to the bank carried the person's line; a file
            -- submitted before the file was recorded is checked against nothing.
            AND EXISTS (SELECT 1 FROM payroll_disbursements d JOIN payroll_draft_lines l ON l.org_id=d.org_id AND l.run_id=d.run_id
                WHERE d.org_id=s.org_id AND d.run_id=s.run_id AND l.employee_id=c.employee_id
                  AND (d.submitted_transfer IS NULL OR d.submitted_transfer @> jsonb_build_array(jsonb_build_object('line_id',l.id))))
        RETURNING i.org_id,i.case_id)
        UPDATE lifecycle_cases c SET version=version+1 FROM finished f WHERE c.org_id=f.org_id AND c.id=f.case_id")
        .bind(run).bind(receipt).bind(actor).execute(tx.as_mut()).await?;
    Ok(())
}
