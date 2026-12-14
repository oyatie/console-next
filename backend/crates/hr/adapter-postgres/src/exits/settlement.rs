//! Settlement maths, certification digest and wage-basis payloads (moved
//! from `app/src/hr.rs`, R2-exits).

use console_hr_domain::contract::{ContractTerms, OrdinaryDay, ordinary_day};
use console_hr_domain::exits::case::ExitCaseContext;
use console_hr_domain::text::parse_yyyy_mm_dd;
use console_payroll_domain::{
    ProfessionalReviewerKind, ProfessionalValidation, SeverancePayInput, build_severance_pay_draft,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

use crate::HrError;
use crate::digest::sha256_hex;
use crate::exits::types::ExitSettlementInput;

pub type SettlementCalculation = (
    &'static str,
    Option<i32>,
    Option<String>,
    Option<String>,
    Option<i32>,
    Option<i64>,
    Option<i64>,
    Option<i64>,
    Vec<String>,
    // Ordinary-wage statutory basis (0093 review HIGH #2), all `None`
    // until the wage source arrives: monthly ordinary wage, derived ordinary
    // daily wage with the working day it came from, and the daily wage that
    // actually governed severance.
    Option<i64>,
    Option<OrdinaryDailyWage>,
    Option<i64>,
);

/// The 40-hour week (8 hours a day, 209 monthly standard hours) a contract with no recorded
/// schedule is assumed to work. The package names it as an assumption, never as the contract.
pub const STANDARD_WEEK: OrdinaryDay = OrdinaryDay {
    daily_minutes: 480,
    monthly_standard_hours: 209,
};

/// An ordinary daily wage and the working day it was derived from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OrdinaryDailyWage {
    pub won: i64,
    /// `CONTRACT` or `STANDARD_WEEK_ASSUMED`.
    pub basis: &'static str,
    pub daily_minutes: i32,
    pub monthly_standard_hours: i64,
}

impl OrdinaryDailyWage {
    /// The record kept in the package's statutory basis.
    #[must_use]
    pub fn basis_json(&self) -> Value {
        json!({
            "basis": self.basis,
            "daily_minutes": self.daily_minutes,
            "monthly_standard_hours": self.monthly_standard_hours,
        })
    }
}

/// Ordinary daily wage: the ordinary hourly wage (monthly ordinary wage ÷ the contract's monthly
/// standard hours) times the contract's daily hours, multiplied before dividing in i128 and floored
/// to the won. Flooring the hourly wage first understated a 209-hour month by up to 7 won a day.
/// A contract that records no schedule is taken to work the standard week, and the result says so.
/// # Errors
/// Refuses a partly recorded or unusable contract schedule, and an overflowing result.
pub fn ordinary_daily_wage(
    monthly_ordinary_wage_won: i64,
    terms: Option<&ContractTerms>,
) -> Result<OrdinaryDailyWage, HrError> {
    let recorded = terms
        .map(ordinary_day)
        .transpose()
        .map_err(HrError::from_kernel)?
        .flatten();
    let (basis, day) = match recorded {
        Some(day) => ("CONTRACT", day),
        None => ("STANDARD_WEEK_ASSUMED", STANDARD_WEEK),
    };
    let won = i128::from(monthly_ordinary_wage_won) * i128::from(day.daily_minutes)
        / (60 * i128::from(day.monthly_standard_hours));
    Ok(OrdinaryDailyWage {
        won: i64::try_from(won).map_err(|_| HrError::validation("ordinary daily wage overflow"))?,
        basis,
        daily_minutes: day.daily_minutes,
        monthly_standard_hours: day.monthly_standard_hours,
    })
}

/// Deterministic SHA-256 that binds a settlement package's CERTIFIED state to
/// the exact revision a labor attorney / tax accountant signed off (0093 HIGH:
/// a non-null artifact only proves an artifact exists, not that it certified
/// *these* numbers).
///
/// Covers every certification-relevant field persisted on the row: the
/// severance figure, the statutory basis, the insurance-loss payload, the
/// approval payload, the wage-source-derived inputs (period bounds, calendar
/// days, wage total, average daily wage, service days), AND the
/// ordinary-wage basis (monthly ordinary wage, derived ordinary daily wage,
/// and the statutory daily wage that governed). The ordinary-wage basis is bound
/// DIRECTLY (0093 review HIGH #2): binding it only transitively via
/// `severance_pay_won` was false, because the ordinary wage can change while the
/// average wage still governs, or two ordinary inputs can floor to the same
/// severance.
///
/// This covered-field set MUST stay byte-identical to the certification-covered
/// column set enforced by migration 0094's
/// `enforce_settlement_certification_reset()` BEFORE UPDATE trigger — the two are
/// cross-referenced so any covered write invalidates a stale certification.
///
/// Order-stable: this workspace builds `serde_json` without `preserve_order`, so
/// its object map is a `BTreeMap` that serializes with sorted keys, and embedded
/// JSONB values round-trip through the same `BTreeMap`. Identical inputs
/// therefore always hash identically regardless of column or JSON key order.
/// Recursively re-key every JSON object in sorted key order so a digest over the
/// result is canonical regardless of serde_json's `preserve_order` feature. A
/// transitive dependency (e.g. cedar-policy -> schemars) can enable
/// `serde_json/preserve_order` workspace-wide, flipping `Value` objects from a
/// sorted `BTreeMap` to an insertion-order `IndexMap`; a statutory certification
/// digest must never depend on such a global cargo feature. Sorting at every
/// level yields the same bytes serde_json produced by default (sorted) before any
/// such feature was present, so this does NOT change any already-stored digest.
pub fn canonical_json(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let sorted: BTreeMap<&String, &Value> = map.iter().collect();
            Value::Object(
                sorted
                    .into_iter()
                    .map(|(k, v)| (k.clone(), canonical_json(v)))
                    .collect(),
            )
        }
        Value::Array(items) => Value::Array(items.iter().map(canonical_json).collect()),
        scalar => scalar.clone(),
    }
}

#[allow(clippy::too_many_arguments)]
pub fn compute_certified_package_digest(
    severance_pay_won: Option<i64>,
    statutory_basis: &Value,
    insurance_loss_payload: &Value,
    approval_payload: &Value,
    average_wage_period_start: Option<&str>,
    average_wage_period_end: Option<&str>,
    average_wage_calendar_days: Option<i32>,
    average_wage_total_won: Option<i64>,
    average_daily_wage_milliwon: Option<i64>,
    service_days: Option<i32>,
    monthly_ordinary_wage_won: Option<i64>,
    ordinary_daily_wage_won: Option<i64>,
    statutory_daily_wage_milliwon: Option<i64>,
) -> String {
    let canonical = json!({
        "severance_pay_won": severance_pay_won,
        "statutory_basis": statutory_basis,
        "insurance_loss_payload": insurance_loss_payload,
        "approval_payload": approval_payload,
        "average_wage_period_start": average_wage_period_start,
        "average_wage_period_end": average_wage_period_end,
        "average_wage_calendar_days": average_wage_calendar_days,
        "average_wage_total_won": average_wage_total_won,
        "average_daily_wage_milliwon": average_daily_wage_milliwon,
        "service_days": service_days,
        "monthly_ordinary_wage_won": monthly_ordinary_wage_won,
        "ordinary_daily_wage_won": ordinary_daily_wage_won,
        "statutory_daily_wage_milliwon": statutory_daily_wage_milliwon,
    });
    // `canonical_json` sorts every object key recursively so the digest is
    // independent of serde_json's `preserve_order` feature (a transitive dep can
    // enable it workspace-wide). `Value::to_string()` is serde_json's infallible
    // `Display` serializer (same compact bytes as `serde_json::to_vec`), so the
    // money path carries no panic branch (also avoids the `clippy::expect_used`
    // deny without an allow).
    sha256_hex(canonical_json(&canonical).to_string().as_bytes())
}

/// Stamps the EFFECTIVE `certification_status` onto a generated payload
/// (insurance-loss or approval) so any surface that renders or exports the
/// payload directly can still derive the "calculation draft — not yet verified
/// by a labor attorney" marker (pre-mortem #4: the label must never be hand-placed
/// per surface, only derived from this single computed value). No-op if the
/// payload isn't a JSON object.
pub fn with_certification_status_marker(mut payload: Value, certification_status: &str) -> Value {
    if let Value::Object(map) = &mut payload {
        map.insert(
            "certification_status".to_owned(),
            Value::String(certification_status.to_owned()),
        );
    }
    payload
}

/// Embeds the ordinary-wage statutory basis into a generated payload
/// (insurance-loss or approval) so the filed MOEL/NHIS document itself records
/// which ordinary-wage input was compared against the average wage (0093 review
/// HIGH #2 — the money trail must be auditable in the document, not just on the
/// row). No-op unless the payload is a JSON object AND all three basis figures
/// are present (i.e. the package reached READY_FOR_APPROVAL). `daily_wage`, the
/// working day the daily wage came from, rides along so the document never
/// presents an assumed standard week as the contract's own.
pub fn with_ordinary_wage_basis(
    mut payload: Value,
    monthly_ordinary_wage_won: Option<i64>,
    ordinary_daily_wage_won: Option<i64>,
    statutory_daily_wage_milliwon: Option<i64>,
    daily_wage: Option<&Value>,
) -> Value {
    if let (Value::Object(map), Some(monthly), Some(daily), Some(statutory_daily)) = (
        &mut payload,
        monthly_ordinary_wage_won,
        ordinary_daily_wage_won,
        statutory_daily_wage_milliwon,
    ) {
        let mut basis = json!({
            "monthly_ordinary_wage_won": monthly,
            "ordinary_daily_wage_won": daily,
            "statutory_daily_wage_milliwon": statutory_daily,
        });
        if let Some(day) = daily_wage {
            basis["daily_wage"] = day.clone();
        }
        map.insert("ordinary_wage_basis".to_owned(), basis);
    }
    payload
}

/// Serialize a `ProfessionalValidation` into the exact 4-key JSON artifact that
/// migration 0093's `..._cert_artifact_shape_chk` CHECK requires, emitting
/// `reviewer_kind` as exactly `LABOR_ATTORNEY` / `TAX_ACCOUNTANT`.
///
/// This is the write-side shape a future labor attorney certification-recording endpoint
/// persists. v1 ships no such endpoint, so `CERTIFIED` is unreachable-by-design
/// in production (safe — nothing gates on it yet, and the atomic reset in every
/// settlement UPDATE plus the digest-match honoring below hold the invariant the
/// moment a recording path is added). It is exercised by the certification tests.
// The certification tests that exercise it are `#[cfg(feature =
// "test-postgres")]`, so it is unused in a plain `cfg(test)` build too.
#[allow(dead_code)]
pub fn certification_artifact_json(validation: &ProfessionalValidation) -> Value {
    let reviewer_kind = match validation.reviewer_kind {
        ProfessionalReviewerKind::LaborAttorney => "LABOR_ATTORNEY",
        ProfessionalReviewerKind::TaxAccountant => "TAX_ACCOUNTANT",
    };
    json!({
        "reviewer_kind": reviewer_kind,
        "reviewed_on": validation.reviewed_on.to_string(),
        "artifact_sha256": validation.artifact_sha256,
        "reviewer_reference": validation.reviewer_reference,
    })
}

/// `terms` is the contract in force on the exit date; only a payable severance reads it.
pub fn build_settlement_calculation(
    context: &ExitCaseContext,
    input: Option<&ExitSettlementInput>,
    minimum_service_years: Option<i32>,
    terms: Option<&ContractTerms>,
) -> Result<SettlementCalculation, HrError> {
    let mut missing = Vec::new();
    let (Some(hire_date_text), Some(service_start_text)) = (
        context.hire_date.as_deref(),
        context.service_start_date.as_deref(),
    ) else {
        missing.push("hire_date".to_owned());
        missing.extend(missing_wage_source_fields());
        return Ok((
            "NEEDS_SOURCE",
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            missing,
            None,
            None,
            None,
        ));
    };
    let hire_date = parse_yyyy_mm_dd(hire_date_text)?;
    let service_start_date = parse_yyyy_mm_dd(service_start_text)?;
    let exit_date = parse_yyyy_mm_dd(&context.effective_exit_date)?;
    let service_days = exit_date
        .to_julian_day()
        .saturating_sub(hire_date.to_julian_day())
        + 1;

    if let Some(years) = minimum_service_years {
        if !console_payroll_domain::severance_window::completes_service_years(
            service_start_date,
            exit_date,
            years,
        )? {
            return Ok((
                "READY_FOR_APPROVAL",
                Some(service_days),
                None,
                None,
                None,
                None,
                None,
                Some(0),
                Vec::new(),
                None,
                None,
                None,
            ));
        }
    } else {
        missing.push("statutory_rules".to_owned());
    }

    let Some(input) = input else {
        missing.extend(missing_wage_source_fields());
        return Ok((
            "NEEDS_SOURCE",
            Some(service_days),
            None,
            None,
            None,
            None,
            None,
            None,
            missing,
            None,
            None,
            None,
        ));
    };

    let Some(years) = minimum_service_years else {
        return Ok((
            "NEEDS_SOURCE",
            Some(service_days),
            None,
            None,
            None,
            None,
            None,
            None,
            missing,
            None,
            None,
            None,
        ));
    };
    let period_start = parse_yyyy_mm_dd(&input.average_wage_period_start)?;
    let period_end = parse_yyyy_mm_dd(&input.average_wage_period_end)?;
    // The ordinary daily wage comes from the contract's own working day (see
    // `ordinary_daily_wage`); the payroll kernel only enforces the
    // max(average, ordinary) floor. Fail loud rather than default so the
    // depressed-window population is never under-calculated by silently
    // skipping the floor.
    if input.monthly_ordinary_wage_won <= 0 {
        return Err(HrError::validation(
            "monthly ordinary wage (월 통상임금) is required and must be positive for the 통상임금 floor",
        ));
    }
    let ordinary = ordinary_daily_wage(input.monthly_ordinary_wage_won, terms)?;
    let draft = build_severance_pay_draft(
        SeverancePayInput {
            hire_date,
            service_start_date,
            exit_date,
            average_wage_period_start: period_start,
            average_wage_period_end: period_end,
            average_wage_calendar_days: input.average_wage_calendar_days,
            average_wage_total_won: input.average_wage_total_won,
            ordinary_daily_wage_won: ordinary.won,
        },
        years,
    )
    .map_err(HrError::from_kernel)?
    .ok_or_else(|| HrError::internal("service eligibility changed during calculation"))?;

    let service_days = i32::try_from(draft.service_days)
        .map_err(|_| HrError::validation("service days overflow"))?;
    let calendar_days = i32::try_from(draft.average_wage_calendar_days)
        .map_err(|_| HrError::validation("average wage calendar days overflow"))?;
    Ok((
        "READY_FOR_APPROVAL",
        Some(service_days),
        Some(draft.average_wage_period_start.to_string()),
        Some(draft.average_wage_period_end.to_string()),
        Some(calendar_days),
        Some(draft.average_wage_total_won),
        Some(draft.average_daily_wage_milliwon),
        Some(draft.severance_pay_won),
        missing,
        // Ordinary-wage basis (0093 review HIGH #2): monthly input, derived daily, and
        // the daily wage that actually governed = max(average, ordinary).
        Some(input.monthly_ordinary_wage_won),
        Some(ordinary),
        Some(draft.statutory_daily_wage_milliwon),
    ))
}

pub fn missing_wage_source_fields() -> Vec<String> {
    vec![
        "average_wage_period_start".to_owned(),
        "average_wage_period_end".to_owned(),
        "average_wage_calendar_days".to_owned(),
        "average_wage_total_won".to_owned(),
        "pre_exit_three_month_wage_sources".to_owned(),
    ]
}

#[cfg(test)]
#[path = "settlement_tests.rs"]
mod tests;
