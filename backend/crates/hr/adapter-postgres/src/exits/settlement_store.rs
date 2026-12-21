//! The settlement package upsert (moved from `app/src/hr.rs`, R2-exits).

use console_hr_application::contract::employee_terms_on;
use console_hr_domain::exits::case::ExitCaseContext;
use console_hr_domain::text::parse_yyyy_mm_dd;
use console_kernel_core::{AuditAction, AuditEvent, KernelError, OrgId, TraceContext};
use console_payroll_domain::severance_window::completes_service_years;
use serde_json::json;
use sqlx::Postgres;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::HrError;
use crate::contract::ContractRows;
use crate::digest::sha256_hex;
use crate::exits::payloads::{build_insurance_loss_payload, exit_statutory_basis};
use crate::exits::settlement::{canonical_json, with_ordinary_wage_basis};
use crate::exits::store::load_exit_case_context;
use crate::exits::types::ExitSettlementInput;
use crate::exits::weekly_hours::{build_settlement_with_weekly_hours, evaluate_exit_weekly_hours};

pub async fn upsert_exit_settlement_package(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org_uuid: Uuid,
    case_id: Uuid,
    settlement_input: Option<ExitSettlementInput>,
) -> Result<Uuid, HrError> {
    // Locks the person (the contract writer's lock), then the case: the terms and the fingerprint below read
    // the same contract, and the service dates are read under the lock.
    let context = load_exit_case_context(tx, org_uuid, case_id, true).await?;
    let exit = parse_yyyy_mm_dd(&context.effective_exit_date)?;
    let rule = crate::legal_rules::rule(
        tx.as_mut(),
        console_compliance_domain::statutory::codes::SEVERANCE_MIN_SERVICE_YEARS,
        exit,
    )
    .await?;
    let years = rule
        .whole("YEARS")
        .filter(|years| *years > 0)
        .and_then(|years| i32::try_from(years).ok());
    if years.is_none() {
        return Err(HrError::from_kernel(
            console_kernel_core::KernelError::conflict(
                "No usable severance service rule covers the exit date. Request a statutory register review.",
            )
            .with_code("severance_statutory_basis_unavailable")
            .with_field("effective_exit_date"),
        ));
    }
    let under_service = match (context.service_start_date.as_deref(), years) {
        (Some(hire), Some(years)) => {
            !completes_service_years(parse_yyyy_mm_dd(hire)?, exit, years)?
        }
        _ => false,
    };
    // Only wage sources make a daily wage to derive from the contract in force on the exit date.
    let terms = if settlement_input.is_some() {
        employee_terms_on(&ContractRows, tx, org_uuid, context.employee_id, exit)
            .await?
            .map(|row| row.terms)
    } else {
        None
    };
    let weekly_hours_check = evaluate_exit_weekly_hours(tx, org_uuid, &context, exit).await?;
    let under_weekly_hours = !under_service && weekly_hours_check.is_ineligible(exit, years)?;
    let (
        package_status,
        service_days,
        period_start,
        period_end,
        calendar_days,
        total_won,
        daily_milliwon,
        severance_pay_won,
        missing_source_fields,
        monthly_ordinary_wage_won,
        ordinary_daily_wage,
        statutory_daily_wage_milliwon,
    ) = build_settlement_with_weekly_hours(
        &context,
        settlement_input.as_ref(),
        years,
        &weekly_hours_check,
        under_weekly_hours,
        terms.as_ref(),
    )?;
    let ordinary_daily_wage_won = ordinary_daily_wage.map(|ordinary| ordinary.won);
    let mut statutory_basis = exit_statutory_basis();
    if let Some(ordinary) = ordinary_daily_wage {
        statutory_basis["ordinary_daily_wage"] = ordinary.basis_json();
    }
    let mut calc_rules = vec![json!({
        "code": rule.code, "effective_from": rule.effective_from,
        "citation": {"instrument_ko": rule.instrument, "article_ko": rule.article},
    })];
    if let Some(weekly_ref) = weekly_hours_check.rule_reference() {
        calc_rules.push(weekly_ref);
    }
    statutory_basis["calculation_references"] = json!({"rules": calc_rules});
    if let Some(exclusion) = weekly_hours_check.exclusion_record() {
        statutory_basis["weekly_hours_exclusion"] = exclusion;
    }
    let ineligibility_payload = if under_service {
        Some(json!({
            "outcome": "NOT_ELIGIBLE", "reason": "UNDER_SERVICE_YEARS",
            "threshold": {"num": years, "den": 1}, "rule": rule,
            "as_of": exit.to_string(), "review_required": true,
        }))
    } else if under_weekly_hours {
        weekly_hours_check.ineligibility_payload(exit)
    } else {
        None
    };
    if let Some(payload) = ineligibility_payload {
        statutory_basis["severance_eligibility"] = payload;
        let event = AuditEvent::new(
            None,
            AuditAction::new("employee.exit.severance_eligibility")?,
            "employee_exit_case",
            case_id.to_string(),
            TraceContext::generate(),
            OffsetDateTime::now_utc(),
        )
        .with_org(OrgId::from_uuid(org_uuid))
        .with_snapshots(None, Some(statutory_basis["severance_eligibility"].clone()));
        console_platform_db::insert_audit_event(tx, &event).await?;
    }

    let insurance_loss_payload = with_ordinary_wage_basis(
        build_insurance_loss_payload(&context),
        monthly_ordinary_wage_won,
        ordinary_daily_wage_won,
        statutory_daily_wage_milliwon,
        statutory_basis.get("ordinary_daily_wage"),
    );

    let package_id: Uuid = sqlx::query_scalar(
        r#"
        INSERT INTO employee_exit_settlement_packages (
            org_id, exit_case_id, employee_id, status, service_days,
            average_wage_period_start, average_wage_period_end,
            average_wage_calendar_days, average_wage_total_won,
            average_daily_wage_milliwon, severance_pay_won,
            missing_source_fields, statutory_basis, insurance_loss_payload,
            monthly_ordinary_wage_won, ordinary_daily_wage_won,
            statutory_daily_wage_milliwon,
            generated_at
        )
        VALUES (
            $1, $2, $3, $4, $5,
            $6::DATE, $7::DATE,
            $8, $9,
            $10, $11,
            $12, $13, $14,
            $15, $16,
            $17,
            now()
        )
        ON CONFLICT (org_id, exit_case_id)
        DO UPDATE SET
            status = EXCLUDED.status,
            service_days = EXCLUDED.service_days,
            average_wage_period_start = EXCLUDED.average_wage_period_start,
            average_wage_period_end = EXCLUDED.average_wage_period_end,
            average_wage_calendar_days = EXCLUDED.average_wage_calendar_days,
            average_wage_total_won = EXCLUDED.average_wage_total_won,
            average_daily_wage_milliwon = EXCLUDED.average_daily_wage_milliwon,
            severance_pay_won = EXCLUDED.severance_pay_won,
            missing_source_fields = EXCLUDED.missing_source_fields,
            statutory_basis = EXCLUDED.statutory_basis,
            insurance_loss_payload = EXCLUDED.insurance_loss_payload,
            monthly_ordinary_wage_won = EXCLUDED.monthly_ordinary_wage_won,
            ordinary_daily_wage_won = EXCLUDED.ordinary_daily_wage_won,
            statutory_daily_wage_milliwon = EXCLUDED.statutory_daily_wage_milliwon,
            certification_status = 'UNCERTIFIED_DRAFT',
            certification_artifact = NULL,
            certified_package_digest = NULL,
            generated_at = now(),
            updated_at = now()
        RETURNING id
        "#,
    )
    .bind(org_uuid)
    .bind(case_id)
    .bind(context.employee_id)
    .bind(package_status)
    .bind(service_days)
    .bind(period_start.as_deref())
    .bind(period_end.as_deref())
    .bind(calendar_days)
    .bind(total_won)
    .bind(daily_milliwon)
    .bind(severance_pay_won)
    .bind(missing_source_fields)
    .bind(statutory_basis)
    .bind(insurance_loss_payload)
    .bind(monthly_ordinary_wage_won)
    .bind(ordinary_daily_wage_won)
    .bind(statutory_daily_wage_milliwon)
    .fetch_one(tx.as_mut())
    .await?;
    // Read back from the stored package, as submit reads it.
    let fingerprint = inputs_fingerprint(tx, org_uuid, &context, package_id).await?;
    sqlx::query(
        "UPDATE employee_exit_settlement_packages \
         SET statutory_basis = jsonb_set(statutory_basis, '{inputs_fingerprint}', to_jsonb($3::TEXT)) \
         WHERE org_id = $1 AND id = $2",
    )
    .bind(org_uuid)
    .bind(package_id)
    .bind(fingerprint)
    .execute(tx.as_mut())
    .await?;

    if package_status == "READY_FOR_APPROVAL" {
        sqlx::query(
            r#"
            UPDATE employee_exit_cases
            SET status = CASE
                    WHEN status = 'HQ_CONFIRMED' THEN 'SETTLEMENT_READY'
                    ELSE status
                END,
                updated_at = now()
            WHERE org_id = $1 AND id = $2
            "#,
        )
        .bind(org_uuid)
        .bind(case_id)
        .execute(tx.as_mut())
        .await?;
    }

    Ok(package_id)
}

/// Refuses figures computed from inputs that have since changed (or before their inputs were kept for
/// this check), so they are computed again before anyone files or pays them.
/// # Errors
/// A failed read, or a conflict when the inputs changed or were never kept.
pub async fn require_current_inputs(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org_uuid: Uuid,
    context: &ExitCaseContext,
    package_id: Uuid,
    computed_from: Option<&str>,
) -> Result<(), HrError> {
    let now = inputs_fingerprint(tx, org_uuid, context, package_id).await?;
    if computed_from == Some(now.as_str()) {
        Ok(())
    } else {
        Err(stale_inputs(computed_from))
    }
}

/// The refusal for figures whose inputs changed (`settlement_inputs_changed`) or were never kept
/// (`settlement_inputs_unverified`).
#[must_use]
pub fn stale_inputs(computed_from: Option<&str>) -> HrError {
    HrError::from_kernel(if computed_from.is_none() {
        KernelError::conflict(
            "the settlement was computed before its inputs were kept for this check; compute it again, then submit",
        )
        .with_code("settlement_inputs_unverified")
    } else {
        KernelError::conflict(
            "the contract or wage figures changed after the settlement was computed; compute it again, then submit",
        )
        .with_code("settlement_inputs_changed")
    })
}

/// What a package's figures were computed from, besides the statutory register: the service dates, the
/// wage figures the package keeps, and the contract in force on the exit date when those figures make a
/// daily wage from it. Read alike when the figures are computed and when they are filed, so a change to any
/// of them in between is seen. Contract rows are append-only, so the row in force names its terms.
/// # Errors
/// A failed read, or a contract history that names no single contract on the exit date.
pub async fn inputs_fingerprint(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org_uuid: Uuid,
    context: &ExitCaseContext,
    package_id: Uuid,
) -> Result<String, HrError> {
    let wages: serde_json::Value = sqlx::query_scalar(
        "SELECT jsonb_build_object('start', average_wage_period_start, 'end', average_wage_period_end, \
         'days', average_wage_calendar_days, 'total', average_wage_total_won, \
         'ordinary', monthly_ordinary_wage_won) \
         FROM employee_exit_settlement_packages WHERE org_id = $1 AND id = $2",
    )
    .bind(org_uuid)
    .bind(package_id)
    .fetch_one(tx.as_mut())
    .await?;
    // Only an ordinary wage makes a daily wage from the contract's working day.
    let contract = if wages["ordinary"].is_null() {
        None
    } else {
        let exit = parse_yyyy_mm_dd(&context.effective_exit_date)?;
        employee_terms_on(&ContractRows, tx, org_uuid, context.employee_id, exit)
            .await?
            .map(|row| row.id)
    };
    let inputs = json!({
        "hire_date": context.hire_date,
        "service_start_date": context.service_start_date,
        "exit_date": context.effective_exit_date,
        "contract_id": contract,
        "wages": wages,
    });
    Ok(sha256_hex(canonical_json(&inputs).to_string().as_bytes()))
}
