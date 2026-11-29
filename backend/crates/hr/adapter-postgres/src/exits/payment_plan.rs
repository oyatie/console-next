// SPDX-License-Identifier: LicenseRef-Proprietary
use console_hr_domain::{exits::settlement_due::SettlementDue, text::parse_yyyy_mm_dd};
use console_kernel_core::KernelError;
use console_platform_authz::{Feature, Principal};
use console_platform_db::with_audits;
use serde::Deserialize;
use serde_json::json;
use sqlx::{Postgres, Transaction};
use time::Date;
use uuid::Uuid;

use super::{
    audit::exit_case_audit_event, store::load_exit_case_context, types::EmployeeExitCaseResponse,
};
use crate::{
    HrError, HrService,
    authz::authorize_hr_case,
    own_record::{OwnRecord, own_record_decision, own_record_guard},
};

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PaymentKind {
    FinalPay,
    SeverancePay,
}

impl PaymentKind {
    pub fn component(self) -> (SettlementDue, &'static str) {
        match self {
            Self::FinalPay => (SettlementDue::FinalPay, "X6"),
            Self::SeverancePay => (SettlementDue::SeverancePay, "X7"),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExitPaymentPlanRequest {
    pub kind: PaymentKind,
    pub planned_pay_date: String,
    pub expected_pay_date: Option<String>,
}

pub(super) fn confirmed(status: &str) -> bool {
    matches!(
        status,
        "HQ_CONFIRMED" | "SETTLEMENT_READY" | "APPROVAL_DRAFTED" | "SUBMITTED"
    )
}

pub(super) fn active_component(case_state: &str, item_status: &str) -> bool {
    case_state == "OPEN" && item_status == "OPEN"
}

pub(crate) async fn expose_plans(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    case: &mut EmployeeExitCaseResponse,
) -> Result<(), HrError> {
    let feature = Feature::ExitSettlementManage;
    if let Err(e) =
        authorize_hr_case(tx, principal, feature, case.branch_id, case.employee_id).await
    {
        return if e.status.is_client_error() {
            Ok(())
        } else {
            Err(e)
        };
    }
    let can_write = confirmed(&case.status)
        && own_record_decision(
            tx,
            principal.org_id,
            principal.user_id,
            case.employee_id,
            feature,
        )
        .await?
            != OwnRecord::Refused;
    let org = principal.org_id.as_uuid();
    let (final_pay, severance): (Option<Date>,Option<Date>) = sqlx::query_as(
        "SELECT final_pay_planned_on, severance_planned_on FROM employee_exit_cases WHERE org_id=$1 AND id=$2"
    ).bind(org).bind(case.id).fetch_one(tx.as_mut()).await?;
    let rows: Vec<(String,String,String)> = sqlx::query_as(
        "SELECT i.item_key,c.state,i.status FROM lifecycle_case_items i JOIN lifecycle_cases c ON c.org_id=i.org_id AND c.id=i.case_id
         WHERE i.org_id=$1 AND i.case_id=$2 AND i.item_key IN ('X6','X7')"
    ).bind(org).bind(case.id).fetch_all(tx.as_mut()).await?;
    for d in case.settlement_deadlines.iter_mut().flatten() {
        let (key, plan) = if d.kind == "FINAL_PAY" {
            ("X6", final_pay)
        } else {
            ("X7", severance)
        };
        let item = rows.iter().find(|(k, _, _)| k == key);
        let active = item.is_some_and(|(_, c, i)| active_component(c, i));
        if plan.is_none() && !active && (item.is_some() || key == "X7" || !confirmed(&case.status))
        {
            continue;
        }
        d.planned_pay_date = plan.map(|v| v.to_string());
        d.can_plan = Some(can_write && active);
    }
    Ok(())
}

impl HrService {
    pub async fn plan_exit_payment_date<F>(
        &self,
        principal: Principal,
        case: Uuid,
        body: ExitPaymentPlanRequest,
        calendar: F,
    ) -> Result<(), HrError>
    where
        F: for<'a, 'c> FnOnce(
                &'a mut Transaction<'c, Postgres>,
                Uuid,
                Date,
            )
                -> futures::future::BoxFuture<'a, Result<Option<Date>, HrError>>
            + Send
            + 'static,
    {
        let date = parse_yyyy_mm_dd(&body.planned_pay_date)?;
        let expected = body
            .expected_pay_date
            .as_deref()
            .map(parse_yyyy_mm_dd)
            .transpose()?;
        let (due, key) = body.kind.component();
        let org = principal.org_id;
        with_audits::<_,_,HrError>(&self.pool, org, move |tx| Box::pin(async move {
            let context = load_exit_case_context(tx, *org.as_uuid(), case, true).await?;
            let feature = Feature::ExitSettlementManage;
            authorize_hr_case(tx, &principal, feature, context.branch_id, context.employee_id).await?;
            own_record_guard(tx, org, principal.user_id, context.employee_id, feature).await?;
            super::payment_run::validate_active_window(tx, &context, due, key, date, org).await?;
            let last_day=parse_yyyy_mm_dd(&context.effective_exit_date)?;
            if calendar(tx,context.employee_id,last_day).await?.is_some_and(|day|date>day){
                return Err(KernelError::validation("use the regular company payday or an earlier payment date").with_field("planned_pay_date").into());
            }
            let bound: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM payroll_exit_payment_statements s JOIN payroll_draft_runs r ON r.org_id=s.org_id AND r.id=s.run_id WHERE s.org_id=$1 AND s.case_id=$2 AND s.component=$3 AND s.superseded_at IS NULL AND r.status<>'REJECTED')").bind(org.as_uuid()).bind(case).bind(due.as_str()).fetch_one(tx.as_mut()).await?;
            let (wages,severance): (Option<Date>,Option<Date>) = sqlx::query_as("SELECT final_pay_planned_on,severance_planned_on FROM employee_exit_cases WHERE org_id=$1 AND id=$2")
                .bind(org.as_uuid()).bind(case).fetch_one(tx.as_mut()).await?;
            let current = match body.kind {PaymentKind::FinalPay => wages, PaymentKind::SeverancePay => severance};
            if current == Some(date) { return Ok(((),vec![])); }
            if bound { return Err(KernelError::conflict("a submitted settlement run already uses this payment plan").into()); }
            if expected != current { return Err(KernelError::conflict("the recorded payment plan changed").into()); }
            sqlx::query("UPDATE employee_exit_cases SET final_pay_planned_on=CASE WHEN $3='X6' THEN $4 ELSE final_pay_planned_on END,
                        severance_planned_on=CASE WHEN $3='X7' THEN $4 ELSE severance_planned_on END, updated_at=now() WHERE org_id=$1 AND id=$2")
                .bind(org.as_uuid()).bind(case).bind(key).bind(date).execute(tx.as_mut()).await?;
            let event = exit_case_audit_event(principal.user_id, org, "employee.exit.payment_plan", &context,
                json!({"component":due.as_str(),"prior_date":current.map(|v|v.to_string()),"planned_pay_date":date.to_string()}))?;
            Ok(((),vec![event]))
        })).await
    }
}
