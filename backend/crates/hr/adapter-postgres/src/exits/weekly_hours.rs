// SPDX-License-Identifier: LicenseRef-Proprietary
//! Severance minimum weekly contractual hours check (Employee Retirement Benefit
//! Security Act §4① proviso: 4-week average < 15h/week = 900m/week). The
//! proviso takes the short-hours periods out of the continuous service; the
//! rest of the service still counts toward the year and the amount.

use console_hr_domain::exits::case::ExitCaseContext;
use console_hr_domain::text::parse_yyyy_mm_dd;
use console_payroll_domain::severance_window::{
    ServiceWeeklyHours, completes_service_years, evaluate_service_weekly_minutes,
};
use serde_json::{Value, json};
use sqlx::{Postgres, Row};
use time::{Date, Duration};
use uuid::Uuid;

use crate::HrError;
use crate::exits::settlement::{SettlementCalculation, build_settlement_calculation};
use crate::exits::types::ExitSettlementInput;
use crate::legal_rules::LegalRule;

/// Result of checking `SEVERANCE_MIN_WEEKLY_HOURS` against the non-superseded
/// `employee_contracts.weekly_minutes` rows over the whole service.
#[derive(Debug, Clone)]
pub struct WeeklyHoursCheck {
    pub rule: LegalRule,
    pub min_weekly_hours: Option<i64>,
    /// Over the continuous service (`service_start_date..=exit`): the eligibility.
    pub service: Option<ServiceWeeklyHours>,
    /// Over the severance period (`hire_date..=exit`), which an interim
    /// settlement starts later than the service: the amount.
    pub severance: Option<ServiceWeeklyHours>,
}

impl WeeklyHoursCheck {
    /// True when the qualifying service, short-hours blocks taken out, falls
    /// under `years`. The caller checks the whole service first.
    pub fn is_ineligible(&self, exit_date: Date, years: Option<i32>) -> Result<bool, HrError> {
        let (Some(service), Some(years)) = (self.service, years) else {
            return Ok(false);
        };
        if service.excluded_days == 0 {
            return Ok(false);
        }
        if service.qualifying_days < 1 {
            return Ok(true);
        }
        let start = exit_date
            .checked_sub(Duration::days(service.qualifying_days - 1))
            .ok_or_else(|| HrError::validation("qualifying service start is out of range"))?;
        Ok(!completes_service_years(start, exit_date, years)?)
    }

    /// What the proviso took out of the service, recorded beside the package.
    #[must_use]
    pub fn exclusion_record(&self) -> Option<Value> {
        let service = self.service.filter(|s| s.excluded_days > 0)?;
        Some(json!({
            "excluded_days": service.excluded_days,
            "qualifying_days": service.qualifying_days,
            "severance_excluded_days": self.severance.map_or(0, |s| s.excluded_days),
            "min_weekly_minutes": service.min_weekly_minutes,
        }))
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
        let (min_hours, service) = (self.min_weekly_hours?, self.service?);
        Some(json!({
            "outcome": "NOT_ELIGIBLE",
            "reason": "UNDER_WEEKLY_HOURS",
            "threshold": {
                "num": min_hours,
                "den": 1,
                "unit": "HOURS_PER_WEEK",
                "min_weekly_minutes": service.min_weekly_minutes,
            },
            "four_week_total_minutes": service.latest_block_total_minutes,
            "four_week_weeks": service.latest_block_weeks,
            "excluded_days": service.excluded_days,
            "qualifying_days": service.qualifying_days,
            "rule": self.rule,
            "as_of": exit_date.to_string(),
            "review_required": true,
        }))
    }
}

/// Without a service start (no hire date) nothing is judged: the settlement
/// asks for the hire date instead.
pub async fn evaluate_exit_weekly_hours(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org_uuid: Uuid,
    context: &ExitCaseContext,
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

    let start = |text: Option<&str>| text.map(parse_yyyy_mm_dd).transpose();
    let (service_start, severance_start) = (
        start(context.service_start_date.as_deref())?,
        start(context.hire_date.as_deref())?,
    );
    // Only this employment's contracts are evidence: an earlier employment's (a rehire's
    // lapsed part-time contract, which never got an end date) says nothing about the new
    // service, and the days no current contract covers carry no evidence of short hours.
    let employment_start = service_start.into_iter().chain(severance_start).min();
    let rows = sqlx::query(
        r#"
        SELECT c.start_date, c.end_date, c.weekly_minutes
        FROM employee_contracts c
        WHERE c.org_id = $1
          AND c.employee_id = $2
          AND c.start_date <= $3
          AND ($4::date IS NULL OR c.start_date >= $4)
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
    .bind(context.employee_id)
    .bind(exit_date)
    .bind(employment_start)
    .fetch_all(tx.as_mut())
    .await?;

    let mut contracts = Vec::with_capacity(rows.len());
    for row in &rows {
        let start: Date = row.try_get("start_date")?;
        let end: Option<Date> = row.try_get("end_date")?;
        let weekly_minutes: Option<i32> = row.try_get("weekly_minutes")?;
        contracts.push((start, end, weekly_minutes.map(i64::from)));
    }
    let (Some(service_start), Some(severance_start), true) = (
        service_start,
        severance_start,
        contracts.iter().any(|(_, _, minutes)| minutes.is_some()),
    ) else {
        return Ok(WeeklyHoursCheck {
            rule: weekly_rule,
            min_weekly_hours,
            service: None,
            severance: None,
        });
    };

    let Some(min_hours) = min_weekly_hours else {
        return Err(HrError::from_kernel(
            console_kernel_core::KernelError::conflict(
                "No usable severance weekly-hours rule covers the exit date. Request a statutory register review.",
            )
            .with_code("severance_weekly_hours_basis_unavailable")
            .with_field("effective_exit_date"),
        ));
    };

    let evaluate = |start| {
        evaluate_service_weekly_minutes(&contracts, start, exit_date, min_hours)
            .map_err(HrError::from_kernel)
    };
    Ok(WeeklyHoursCheck {
        rule: weekly_rule,
        min_weekly_hours: Some(min_hours),
        service: Some(evaluate(service_start)?),
        severance: Some(evaluate(severance_start)?),
    })
}

/// Computes the settlement over the qualifying days: the service and severance
/// starts move later by the days the proviso took out, and a period with none
/// left, or a service under `minimum_service_years`, pays nothing.
pub fn build_settlement_with_weekly_hours(
    context: &ExitCaseContext,
    input: Option<&ExitSettlementInput>,
    minimum_service_years: Option<i32>,
    check: &WeeklyHoursCheck,
    under_weekly_hours: bool,
    terms: Option<&console_hr_domain::contract::ContractTerms>,
) -> Result<SettlementCalculation, HrError> {
    let (Some(service), Some(severance)) = (check.service, check.severance) else {
        return build_settlement_calculation(context, input, minimum_service_years, terms);
    };
    if under_weekly_hours || service.qualifying_days == 0 || severance.qualifying_days == 0 {
        let days = i32::try_from(severance.qualifying_days)
            .map_err(|_| HrError::validation("service days overflow"))?;
        return Ok((
            "READY_FOR_APPROVAL",
            Some(days),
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
    let later = |text: &Option<String>, days: i64| -> Result<Option<String>, HrError> {
        text.as_deref()
            .map(|t| {
                parse_yyyy_mm_dd(t)?
                    .checked_add(Duration::days(days))
                    .map(|day| day.to_string())
                    .ok_or_else(|| HrError::validation("qualifying service start is out of range"))
            })
            .transpose()
    };
    let mut qualifying = context.clone();
    qualifying.service_start_date = later(&context.service_start_date, service.excluded_days)?;
    qualifying.hire_date = later(&context.hire_date, severance.excluded_days)?;
    build_settlement_calculation(&qualifying, input, minimum_service_years, terms)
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
            hr_confirmed_at: None,
            effective_exit_date: "2026-10-31".into(),
            site_manager_note: String::new(),
        }
    }

    fn check(minutes: i64) -> WeeklyHoursCheck {
        let eval = evaluate_service_weekly_minutes(
            &[(date!(2024 - 01 - 01), None, Some(minutes))],
            date!(2024 - 01 - 01),
            date!(2026 - 10 - 31),
            15,
        )
        .unwrap();
        WeeklyHoursCheck {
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
            service: Some(eval),
            severance: Some(eval),
        }
    }

    #[test]
    fn under_weekly_hours_yields_zero_severance_ready_for_approval() {
        let check = check(899);
        let exit = date!(2026 - 10 - 31);
        assert!(check.is_ineligible(exit, Some(1)).unwrap());
        let calc = build_settlement_with_weekly_hours(
            &sample_context(),
            None,
            Some(1),
            &check,
            true,
            None,
        )
        .unwrap();
        assert_eq!(calc.0, "READY_FOR_APPROVAL");
        assert_eq!((calc.1, calc.7), (Some(0), Some(0)));
        assert!(calc.8.is_empty());
    }

    #[test]
    fn ineligibility_payload_records_exact_minutes_and_reason() {
        let payload = check(899)
            .ineligibility_payload(date!(2026 - 10 - 31))
            .expect("ineligible payload");
        assert_eq!(payload["outcome"], "NOT_ELIGIBLE");
        assert_eq!(payload["reason"], "UNDER_WEEKLY_HOURS");
        assert_eq!(payload["threshold"]["min_weekly_minutes"], 900);
        assert_eq!(payload["four_week_total_minutes"], 3596);
        assert_eq!(payload["qualifying_days"], 0);
        assert!(
            !check(900)
                .is_ineligible(date!(2026 - 10 - 31), Some(1))
                .unwrap()
        );
        assert!(check(900).exclusion_record().is_none());
    }

    #[test]
    fn one_qualifying_year_after_a_short_final_block_stays_eligible() {
        // 40h/week, cut to 10h/week for the 4 weeks 10/04-10/31 that leave the service.
        let exit = date!(2026 - 10 - 31);
        let at = |start| {
            let contracts = [
                (start, Some(date!(2026 - 10 - 03)), Some(2400)),
                (date!(2026 - 10 - 04), None, Some(600)),
            ];
            let service = evaluate_service_weekly_minutes(&contracts, start, exit, 15).unwrap();
            assert_eq!(service.excluded_days, 28);
            WeeklyHoursCheck {
                service: Some(service),
                ..check(900)
            }
            .is_ineligible(exit, Some(1))
            .unwrap()
        };
        // 2025-10-04..=2026-10-31 less 28 days is 2025-11-01..=2026-10-31: one year.
        assert!(!at(date!(2025 - 10 - 04)));
        assert!(at(date!(2025 - 10 - 05)));
    }
}
