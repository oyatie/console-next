// SPDX-License-Identifier: LicenseRef-Proprietary
use super::{
    payment_plan::{PaymentKind, active_component, confirmed},
    store::load_exit_case_context,
};
use crate::{
    HrError, authz::authorize_hr_case, cases::register::Register, own_record::own_record_guard,
};
use console_hr_domain::{
    cases::clocks::Clock,
    exits::{
        case::ExitCaseContext,
        settlement_due::{SettlementDue, settlement_windows},
    },
    text::parse_yyyy_mm_dd,
};
use console_kernel_core::{KernelError, OrgId};
use console_platform_authz::{Feature, Principal};
use console_platform_db::statutory_read::load_statutory_register;
use sqlx::{Postgres, Transaction};
use time::Date;
use uuid::Uuid;
pub(super) async fn validate_active_window(
    tx: &mut Transaction<'_, Postgres>,
    context: &ExitCaseContext,
    due: SettlementDue,
    key: &str,
    date: Date,
    org: OrgId,
) -> Result<(), HrError> {
    let case = context.id;
    let component: Option<(String,String)> = sqlx::query_as(
                "SELECT c.state,i.status FROM lifecycle_case_items i JOIN lifecycle_cases c ON c.org_id=i.org_id AND c.id=i.case_id
                 WHERE i.org_id=$1 AND i.case_id=$2 AND i.item_key=$3 FOR UPDATE OF c,i"
            ).bind(org.as_uuid()).bind(case).bind(key).fetch_optional(tx.as_mut()).await?;
    if !confirmed(&context.status) || !component.is_some_and(|(c, i)| active_component(&c, &i)) {
        return Err(KernelError::invalid_transition(
            "payment plans require a confirmed exit with an open payment item",
        )
        .into());
    }
    let last_day = parse_yyyy_mm_dd(&context.effective_exit_date)?;
    let register = Register(load_statutory_register(tx.as_mut()).await?);
    let window = settlement_windows(last_day, &register)
        .into_iter()
        .find(|w| w.due == due)
        .ok_or_else(|| HrError::internal("settlement window unavailable"))?;
    if window.opens_on.is_none_or(|open| date < open)
        || matches!(window.clock, Clock::Due {date: limit, held:false} if date > limit)
    {
        return Err(
            KernelError::validation("payment date is outside the settlement window")
                .with_field("planned_pay_date")
                .into(),
        );
    }
    Ok(())
}

/// At bank submission of a severance run: refuses when the package's inputs (service dates, wage
/// figures, the contract in force on the exit date) changed after its figures were computed.
/// Any other run passes.
/// # Errors
/// A failed read, or the stale-inputs conflict.
pub async fn require_current_severance_inputs(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    run: Uuid,
) -> Result<(), HrError> {
    let case: Option<Uuid> = sqlx::query_scalar(
        "SELECT case_id FROM payroll_exit_payment_statements WHERE org_id=$1 AND run_id=$2 \
         AND component='SEVERANCE_PAY' AND superseded_at IS NULL",
    )
    .bind(org)
    .bind(run)
    .fetch_optional(tx.as_mut())
    .await?;
    let Some(case) = case else {
        return Ok(());
    };
    let context = load_exit_case_context(tx, org, case, false).await?;
    let package = super::queries::load_exit_case_by_id(tx, org, case)
        .await?
        .settlement_package
        .ok_or_else(|| KernelError::conflict("severance requires a current package"))?;
    super::settlement_store::require_current_inputs(
        tx,
        org,
        &context,
        package.id,
        package.statutory_basis["inputs_fingerprint"].as_str(),
    )
    .await
}

/// The refusals of [`authorize_statement_subject`] for a case the caller cannot settle, before
/// they may wait for a payroll close. It locks no row.
pub async fn authorize_statement_case(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    case: Uuid,
) -> Result<(), HrError> {
    authorized_case(tx, principal, case, false).await.map(drop)
}

async fn authorized_case(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    case: Uuid,
    lock: bool,
) -> Result<ExitCaseContext, HrError> {
    let context = load_exit_case_context(tx, *principal.org_id.as_uuid(), case, lock).await?;
    authorize_hr_case(
        tx,
        principal,
        Feature::ExitSettlementManage,
        context.branch_id,
        context.employee_id,
    )
    .await?;
    Ok(context)
}

pub async fn authorize_statement_subject(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    case: Uuid,
) -> Result<ExitCaseContext, HrError> {
    let org = principal.org_id;
    let context = authorized_case(tx, principal, case, true).await?;
    own_record_guard(
        tx,
        org,
        principal.user_id,
        context.employee_id,
        Feature::ExitSettlementManage,
    )
    .await?;
    Ok(context)
}

pub async fn verify_statement(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    context: &ExitCaseContext,
    kind: PaymentKind,
    date: Date,
    gross: i64,
) -> Result<Option<String>, HrError> {
    let case = context.id;
    let (due, key) = kind.component();
    validate_active_window(tx, context, due, key, date, org).await?;
    let plan: Option<Date> = sqlx::query_scalar("SELECT CASE WHEN $3='X6' THEN final_pay_planned_on ELSE severance_planned_on END FROM employee_exit_cases WHERE id=$1 AND org_id=$2")
        .bind(case).bind(org.as_uuid()).bind(key).fetch_one(tx.as_mut()).await?;
    if plan != Some(date) {
        return Err(KernelError::conflict(
            "confirm the current company payment plan before submitting settlement",
        )
        .into());
    }
    // Severance binds the package revision whose figure the statement pays; no outside review is awaited.
    let digest = if due == SettlementDue::SeverancePay {
        sqlx::query("SELECT 1 FROM employee_exit_settlement_packages WHERE org_id=$1 AND exit_case_id=$2 FOR SHARE")
            .bind(org.as_uuid()).bind(case).execute(tx.as_mut()).await?;
        let current = super::queries::load_exit_case_by_id(tx, *org.as_uuid(), case)
            .await?
            .settlement_package
            .filter(|p| p.severance_pay_won == Some(gross))
            .ok_or_else(|| {
                KernelError::conflict(
                    "severance requires a current package with matching gross entitlement",
                )
            })?;
        super::settlement_store::require_current_inputs(
            tx,
            *org.as_uuid(),
            context,
            current.id,
            current.statutory_basis["inputs_fingerprint"].as_str(),
        )
        .await?;
        Some(current.package_digest)
    } else {
        None
    };
    Ok(digest)
}
