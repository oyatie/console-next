// SPDX-License-Identifier: LicenseRef-Proprietary
//! Severance minimum weekly contractual hours check (Employee Retirement Benefit
//! Security Act §4① proviso: 4-week rolling average < 15h/week = 900m/week).

use console_hr_domain::exits::case::ExitCaseContext;
use console_hr_domain::text::parse_yyyy_mm_dd;
use console_payroll_domain::severance_window::{
    FourWeekHoursEvaluation, evaluate_four_week_weekly_minutes, sample_four_week_contract_minutes,
};
use serde_json::{Value, json};
use sqlx::{Postgres, Row};
use time::Date;
use uuid::Uuid;

use crate::HrError;
use crate::exits::settlement::{SettlementCalculation, build_settlement_calculation};
use crate::exits::types::ExitSettlementInput;
use crate::legal_rules::LegalRule;

/// Result of checking `SEVERANCE_MIN_WEEKLY_HOURS` against non-superseded
/// `employee_contracts.weekly_minutes` rows active across the 4-week window
/// ending on the exit date.
#[derive(Debug, Clone)]
pub struct WeeklyHoursCheck {
    pub rule: LegalRule,
    pub min_weekly_hours: Option<i64>,
    pub evaluation: Option<FourWeekHoursEvaluation>,
}

impl WeeklyHoursCheck {
    #[must_use]
    pub fn is_ineligible(&self) -> bool {
        self.evaluation
            .is_some_and(|eval| !eval.latest_window_eligible)
    }

    #[must_use]
    pub fn rule_reference(&self) -> Option<Value> {
        self.min_weekly_hours.map(|_| {
            json!({
                "code": self.rule.code,
                "effective_from": self.rule.effective_from,
                "citation": {
                    "instrument_ko": self.rule.instrument,
                    "article_ko": self.rule.article,
                },
            })
        })
    }

    #[must_use]
    pub fn ineligibility_payload(&self, exit_date: Date) -> Option<Value> {
        let (min_hours, eval) = (self.min_weekly_hours?, self.evaluation?);
        if eval.latest_window_eligible {
            return None;
        }
        Some(json!({
            "outcome": "NOT_ELIGIBLE",
            "reason": "UNDER_WEEKLY_HOURS",
            "threshold": {
                "num": min_hours,
                "den": 1,
                "unit": "HOURS_PER_WEEK",
                "min_weekly_minutes": eval.min_weekly_minutes,
            },
            "four_week_total_minutes": eval.latest_window_total_minutes,
            "four_week_weeks": eval.latest_window_weeks,
            "rule": self.rule,
            "as_of": exit_date.to_string(),
            "review_required": true,
        }))
    }
}

pub async fn evaluate_exit_weekly_hours(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org_uuid: Uuid,
    employee_id: Uuid,
    exit_date: Date,
) -> Result<WeeklyHoursCheck, HrError> {
    let weekly_rule = crate::legal_rules::rule(
        tx.as_mut(),
        console_compliance_domain::statutory::codes::SEVERANCE_MIN_WEEKLY_HOURS,
        exit_date,
    )
    .await?;
    let min_weekly_hours = weekly_rule
        .whole("HOURS_PER_WEEK")
        .filter(|hours| *hours > 0);

    let rows = sqlx::query(
        r#"
        SELECT c.start_date, c.end_date, c.weekly_minutes
        FROM employee_contracts c
        WHERE c.org_id = $1
          AND c.employee_id = $2
          AND c.start_date <= $3
          AND c.weekly_minutes IS NOT NULL
          AND NOT EXISTS (
              SELECT 1
              FROM employee_contracts s
              WHERE s.org_id = c.org_id
                AND s.employee_id = c.employee_id
                AND s.supersedes_id = c.id
          )
        ORDER BY c.start_date ASC, c.created_at ASC
        "#,
    )
    .bind(org_uuid)
    .bind(employee_id)
    .bind(exit_date)
    .fetch_all(tx.as_mut())
    .await?;

    if rows.is_empty() {
        return Ok(WeeklyHoursCheck {
            rule: weekly_rule,
            min_weekly_hours,
            evaluation: None,
        });
    }

    let Some(min_hours) = min_weekly_hours else {
        return Err(HrError::from_kernel(
            console_kernel_core::KernelError::conflict(
                "No usable severance weekly-hours rule covers the exit date. Request a statutory register review.",
            )
            .with_code("severance_statutory_basis_unavailable")
            .with_field("effective_exit_date"),
        ));
    };

    let mut contracts = Vec::with_capacity(rows.len());
    for row in &rows {
        let start: Date = row.try_get("start_date")?;
        let end: Option<Date> = row.try_get("end_date")?;
        let weekly_minutes: i32 = row.try_get("weekly_minutes")?;
        contracts.push((start, end, i64::from(weekly_minutes)));
    }
    let sampled = sample_four_week_contract_minutes(&contracts, exit_date);
    let evaluation =
        evaluate_four_week_weekly_minutes(&sampled, min_hours).map_err(HrError::from_kernel)?;

    Ok(WeeklyHoursCheck {
        rule: weekly_rule,
        min_weekly_hours: Some(min_hours),
        evaluation: Some(evaluation),
    })
}

/// Computes settlement while honoring weekly-hours ineligibility (`<15h/wk`).
pub fn build_settlement_with_weekly_hours(
    context: &ExitCaseContext,
    input: Option<&ExitSettlementInput>,
    minimum_service_years: Option<i32>,
    under_weekly_hours: bool,
) -> Result<SettlementCalculation, HrError> {
    if under_weekly_hours
        && let Some(hire_text) = context.hire_date.as_deref()
        && context.service_start_date.is_some()
    {
        let hire_date = parse_yyyy_mm_dd(hire_text)?;
        let exit_date = parse_yyyy_mm_dd(&context.effective_exit_date)?;
        let service_days = exit_date
            .to_julian_day()
            .saturating_sub(hire_date.to_julian_day())
            + 1;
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
    build_settlement_calculation(context, input, minimum_service_years)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use time::macros::date;

    fn sample_context() -> ExitCaseContext {
        ExitCaseContext {
            id: Uuid::nil(),
            employee_id: Uuid::nil(),
            employee_name: "Kim".into(),
            employee_number: Some("E-100".into()),
            company: "Acme".into(),
            org_unit: Some("Ops".into()),
            position: Some("Staff".into()),
            worksite_name: Some("HQ".into()),
            hire_date: Some("2024-01-01".into()),
            service_start_date: Some("2024-01-01".into()),
            branch_id: None,
            branch_name: None,
            status: "HQ_CONFIRMED".into(),
            hr_confirmed_by: None,
            effective_exit_date: "2026-10-31".into(),
            site_manager_note: String::new(),
        }
    }

    #[test]
    fn under_weekly_hours_yields_zero_severance_ready_for_approval() {
        let calc =
            build_settlement_with_weekly_hours(&sample_context(), None, Some(1), true).unwrap();
        assert_eq!(calc.0, "READY_FOR_APPROVAL");
        assert_eq!(calc.7, Some(0));
        assert!(calc.8.is_empty());
    }

    #[test]
    fn ineligibility_payload_records_exact_minutes_and_reason() {
        let eval = evaluate_four_week_weekly_minutes(&[899, 899, 899, 899], 15).unwrap();
        let check = WeeklyHoursCheck {
            rule: LegalRule {
                code: "SEVERANCE_MIN_WEEKLY_HOURS".into(),
                effective_from: Some("2026-07-01".into()),
                value: Some(15),
                unit: "HOURS_PER_WEEK".into(),
                instrument: Some("ERBSA".into()),
                article: Some("Article 4(1)".into()),
                source_url: None,
                retrieved_on: None,
                provenance: None,
                release_disposition: "REVIEWED".into(),
                exception_grounds: Vec::new(),
            },
            min_weekly_hours: Some(15),
            evaluation: Some(eval),
        };
        assert!(check.is_ineligible());
        let payload = check
            .ineligibility_payload(date!(2026 - 10 - 31))
            .expect("ineligible payload");
        assert_eq!(payload["outcome"], "NOT_ELIGIBLE");
        assert_eq!(payload["reason"], "UNDER_WEEKLY_HOURS");
        assert_eq!(payload["threshold"]["min_weekly_minutes"], 900);
        assert_eq!(payload["four_week_total_minutes"], 3596);
    }
}
