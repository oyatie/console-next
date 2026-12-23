// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
#[cfg(feature = "payroll")]
use console_hr_adapter_postgres::exits::payment_plan::ExitPaymentPlanRequest;
#[cfg(feature = "payroll")]
use console_payroll_adapter_postgres::pay_groups::exit_statement::{
    ExitPaymentComponent, ExitPaymentStatement,
};

/// `GET /api/v1/hr/exit-cases/{id}`: one case; outside the caller's branch
/// scope it is 404 like an absent one (deny by omission).
pub(super) async fn get_employee_exit_case(
    State(state): State<HrState>,
    Extension(principal): Extension<Principal>,
    Path(case_id): Path<Uuid>,
) -> Result<Json<EmployeeExitCaseResponse>, HrApiError> {
    let store = console_compliance_adapter_postgres::PgComplianceStore::new(state.pool.clone());
    let register = store.statutory_register().await;
    let register = register.map_err(|e| HrError::internal(e.to_string()))?;
    let mut case = state
        .hr
        .exit_case(principal.clone(), case_id, &register)
        .await?;
    #[cfg(not(feature = "payroll"))]
    for deadline in case.settlement_deadlines.iter_mut().flatten() {
        deadline.can_plan = None;
        deadline.can_submit_run = None;
    }
    #[cfg(feature = "payroll")]
    if let Some(deadlines) = &mut case.settlement_deadlines
        && deadlines.iter().any(|d| d.can_plan.is_some())
    {
        let last_day = console_hr_domain::text::parse_yyyy_mm_dd(&case.effective_exit_date)
            .map_err(HrError::from_kernel)?;
        let date = console_payroll_adapter_postgres::PgPayrollStore::new(state.pool.clone())
            .exit_payday(
                principal.org_id,
                principal.user_id,
                case.employee_id,
                last_day,
            )
            .await
            .map_err(|e| HrError::from_kernel(e.into()))?;
        let (receipts, manage_group) =
            console_payroll_adapter_postgres::PgPayrollStore::new(state.pool.clone())
                .exit_receipts(
                    principal.org_id,
                    principal.user_id,
                    case_id,
                    case.employee_id,
                    last_day,
                )
                .await
                .map_err(|e| HrError::from_kernel(e.into()))?;
        for deadline in deadlines.iter_mut().filter(|d| d.can_plan.is_some()) {
            if let Some(receipt) = receipts.iter().find(|r| r.component == deadline.kind) {
                deadline.payment_run_id = Some(receipt.run_id);
                deadline.payment_run_status = Some(receipt.status.clone());
                deadline.disbursement_status = receipt.disbursement_status.clone();
                deadline.paid_attested_at = receipt
                    .attested_at
                    .map(|date| date.format(&time::format_description::well_known::Rfc3339))
                    .transpose()
                    .map_err(|e| HrError::internal(e.to_string()))?;
                if receipt.status != "REJECTED" {
                    deadline.can_plan = Some(false);
                }
            }
            deadline.can_submit_run = Some(
                manage_group
                    && deadline.can_plan == Some(true)
                    && deadline.planned_pay_date.is_some()
                    && (deadline.kind == "FINAL_PAY"
                        || case.settlement_package.as_ref().is_some_and(|p| {
                            p.certification_status == "CERTIFIED"
                                && p.severance_pay_won.is_some_and(|n| n > 0)
                        })),
            );
            deadline.apply_company_schedule(date);
        }
    }
    Ok(Json(case))
}

#[cfg(feature = "payroll")]
pub(super) async fn plan_exit_payment_date(
    State(state): State<HrState>,
    Extension(principal): Extension<Principal>,
    Path(case_id): Path<Uuid>,
    Json(body): Json<ExitPaymentPlanRequest>,
) -> Result<StatusCode, HrApiError> {
    let org = principal.org_id;
    let actor = principal.user_id;
    state
        .hr
        .plan_exit_payment_date(principal, case_id, body, move |tx, employee, last_day| {
            Box::pin(async move {
                console_payroll_adapter_postgres::pay_groups::visible_payday_in_tx(
                    tx, org, actor, employee, last_day,
                )
                .await
                .map_err(|e| HrError::from_kernel(e.into()))
            })
        })
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(feature = "payroll")]
pub(super) async fn submit_exit_payment_run(
    State(state): State<HrState>,
    Extension(principal): Extension<Principal>,
    Path(case): Path<Uuid>,
    Json(body): Json<ExitPaymentStatement>,
) -> Result<Json<Value>, HrApiError> {
    use console_hr_adapter_postgres::exits::{
        audit::exit_case_audit_event,
        payment_plan::PaymentKind,
        payment_run::{authorize_statement_case, authorize_statement_subject, verify_statement},
    };
    use console_payroll_adapter_postgres::pay_groups::exit_statement::{
        ExitRunSubject, lock_closes_in_tx, replay, submit_in_tx,
    };
    let kind = match body.kind {
        ExitPaymentComponent::FinalPay => PaymentKind::FinalPay,
        ExitPaymentComponent::SeverancePay => PaymentKind::SeverancePay,
    };
    let date = console_hr_domain::text::parse_yyyy_mm_dd(&body.planned_pay_date)
        .map_err(HrError::from_kernel)?;
    let org = principal.org_id;
    let run_id=with_audits::<_,_,HrError>(&state.pool,org,move |tx|Box::pin(async move {
        authorize_statement_case(tx,&principal,case).await?;
        lock_closes_in_tx(tx,org,case).await.map_err(|e|HrError::from_kernel(e.into()))?;
        let context=authorize_statement_subject(tx,&principal,case).await?;
        if let Some(run)=replay(tx,org,principal.user_id,case,&body).await.map_err(|e|HrError::from_kernel(e.into()))? {return Ok((run,vec![]));}
        let digest=verify_statement(tx,org,&context,kind,date,body.gross_entitlement_won).await?;
        let subject=ExitRunSubject{case,employee:context.employee_id,last_day:console_hr_domain::text::parse_yyyy_mm_dd(&context.effective_exit_date)?,pay_date:date,package_digest:digest};
        let (run,created)=submit_in_tx(tx,org,principal.user_id,subject,&body).await.map_err(|e|HrError::from_kernel(e.into()))?;
        let events=if created { vec![exit_case_audit_event(principal.user_id,org,"employee.exit.submit_payment",&context,json!({"run_id":run,"component":body.kind,"statement":body.statement_evidence_id}))?] } else { vec![] };
        Ok((run,events))
    })).await?;
    Ok(Json(json!({"run_id":run_id})))
}

/// `GET /api/v1/hr/exit-cases?employee_id=&status=&limit=&offset=`: exit cases
/// inside the caller's branch scope, newest activity first, with the filtered
/// `total`. Same read gate as the absence/exit dashboard.
pub(super) async fn list_employee_exit_cases(
    State(state): State<HrState>,
    Extension(principal): Extension<Principal>,
    Query(query): Query<ExitCaseListQuery>,
) -> Result<Json<EmployeeExitCasePage>, HrApiError> {
    Ok(Json(state.hr.list_exit_cases(principal, query).await?))
}
