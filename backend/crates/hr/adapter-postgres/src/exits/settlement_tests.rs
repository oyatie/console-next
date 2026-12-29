// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used)]

use console_hr_domain::contract::{
    CONVENTION_209, ContractKind, ContractTerms, MonthlyStandardHours,
};
use console_hr_domain::exits::case::ExitCaseContext;
use console_hr_domain::profile::enums::PayUnit;
use console_payroll_domain::WonRatio;
use time::macros::date;
use uuid::Uuid;

use super::{build_settlement_calculation, ordinary_daily_wage};

#[test]
fn missing_hire_date_returns_needs_source_without_fabricating_severance() {
    let context = ExitCaseContext {
        id: Uuid::new_v4(),
        employee_id: Uuid::new_v4(),
        employee_name: "Test Worker".into(),
        employee_number: Some("E-100".into()),
        company: "SAE".into(),
        org_unit: Some("Ops".into()),
        position: None,
        worksite_name: None,
        hire_date: None,
        service_start_date: None,
        branch_id: Some(Uuid::new_v4()),
        branch_name: Some("HQ".into()),
        status: "HR_CONFIRMED".into(),
        hr_confirmed_by: Some(Uuid::new_v4()),
        hr_confirmed_at: None,
        effective_exit_date: "2026-10-31".into(),
        site_manager_note: String::new(),
    };

    let (status, service_days, _, _, _, _, _, severance_pay, missing, _, _, _) =
        build_settlement_calculation(&context, None, Some(1), None).unwrap();

    assert_eq!(status, "NEEDS_SOURCE");
    assert_eq!(service_days, None);
    assert_eq!(severance_pay, None);
    assert!(missing.iter().any(|field| field == "hire_date"));
}

fn schedule(weekly: i32, daily: i32, days: i32, paid: i32) -> ContractTerms {
    ContractTerms {
        kind: ContractKind::OpenEnded,
        start_date: date!(2024 - 01 - 01),
        end_date: None,
        wage_won: 3_000_000,
        pay_unit: PayUnit::Monthly,
        weekly_minutes: Some(weekly),
        daily_minutes: Some(daily),
        scheduled_days_per_week: Some(days),
        weekly_paid_minutes: Some(paid),
        terms_effective_from: None,
    }
}

fn hours(minutes: i64) -> MonthlyStandardHours {
    MonthlyStandardHours {
        numerator: minutes * 365,
        denominator: 5040,
    }
}

#[test]
fn a_five_day_eight_hour_contract_keeps_the_standard_daily_wage() {
    // The 40-hour week takes the published 209 hours: 3,000,100 × 480 / (60 × 209) =
    // 114,836.36…, kept exact; shown floored as 114,836.
    let wage = ordinary_daily_wage(3_000_100, Some(&schedule(2400, 480, 5, 480))).unwrap();
    assert_eq!((wage.won, wage.basis), (114_836, "CONTRACT"));
    assert_eq!(
        wage.exact,
        WonRatio {
            num: 3_000_100 * 480,
            den: 60 * 209
        }
    );
    assert_eq!(
        (wage.daily_minutes, wage.monthly_standard_hours),
        (480, CONVENTION_209)
    );
}

#[test]
fn a_four_day_contract_divides_by_its_own_monthly_hours() {
    // Four 8-hour days with an 8-hour paid weekly holiday: 173.809… monthly hours, so
    // 3,000,000 × 8 / 173.809… = 138,082.19…, never rounded to 174 hours first.
    let wage = ordinary_daily_wage(3_000_000, Some(&schedule(1920, 480, 4, 480))).unwrap();
    assert_eq!((wage.won, wage.basis), (138_082, "CONTRACT"));
    assert_eq!(wage.monthly_standard_hours, hours(2400));
}

#[test]
fn a_six_hour_part_time_day_is_six_hours_of_its_hourly_wage() {
    // Five 6-hour days with a 6-hour paid weekly holiday: 156.428… monthly hours, so
    // 1,800,000 × 6 / 156.428… = 69,041.09….
    let wage = ordinary_daily_wage(1_800_000, Some(&schedule(1800, 360, 5, 360))).unwrap();
    assert_eq!((wage.won, wage.basis), (69_041, "CONTRACT"));
    assert_eq!(
        (wage.daily_minutes, wage.monthly_standard_hours),
        (360, hours(2160))
    );
}

#[test]
fn no_recorded_schedule_assumes_the_standard_week_and_says_so() {
    let mut unrecorded = schedule(2400, 480, 5, 480);
    unrecorded.daily_minutes = None;
    unrecorded.scheduled_days_per_week = None;
    unrecorded.weekly_paid_minutes = None;
    for terms in [None, Some(&unrecorded)] {
        let wage = ordinary_daily_wage(3_000_100, terms).unwrap();
        assert_eq!((wage.won, wage.basis), (114_836, "STANDARD_WEEK_ASSUMED"));
        assert_eq!(
            (wage.daily_minutes, wage.monthly_standard_hours),
            (480, CONVENTION_209)
        );
    }
}

#[test]
fn a_partly_recorded_schedule_is_refused_rather_than_assumed() {
    let mut partial = schedule(1920, 480, 4, 480);
    partial.weekly_paid_minutes = None;
    let error = ordinary_daily_wage(3_000_000, Some(&partial)).unwrap_err();
    assert_eq!(error.code, "contract_schedule_incomplete");
    assert_eq!(error.status, http::StatusCode::CONFLICT);
}

/// 3,000,000 a month on a 40-hour week (209 hours): the daily wage is 114,832.5358…, never
/// rounded before it is multiplied. Ten years of service (3,650 days) pay
/// ⌈114,832.5358… × 30 × 3,650 / 365⌉ = 34,449,761; flooring the daily wage to the won
/// first paid 34,449,600.
#[test]
fn severance_multiplies_the_exact_ordinary_daily_wage_and_rounds_up_once() {
    let context = ExitCaseContext {
        id: Uuid::new_v4(),
        employee_id: Uuid::new_v4(),
        employee_name: "Test Worker".into(),
        employee_number: None,
        company: "SAE".into(),
        org_unit: None,
        position: None,
        worksite_name: None,
        hire_date: Some("2016-11-03".into()),
        service_start_date: Some("2016-11-03".into()),
        branch_id: None,
        branch_name: None,
        status: "HR_CONFIRMED".into(),
        hr_confirmed_by: None,
        hr_confirmed_at: None,
        effective_exit_date: "2026-10-31".into(),
        site_manager_note: String::new(),
    };
    let input: super::ExitSettlementInput = serde_json::from_value(serde_json::json!({
        "average_wage_period_start": "2026-08-01",
        "average_wage_period_end": "2026-10-31",
        "average_wage_calendar_days": 92,
        "average_wage_total_won": 9_000_000,
        "monthly_ordinary_wage_won": 3_000_000
    }))
    .unwrap();
    let terms = schedule(2400, 480, 5, 480);
    let (_, days, _, _, _, _, _, severance, _, _, ordinary, statutory_daily) =
        build_settlement_calculation(&context, Some(&input), Some(1), Some(&terms)).unwrap();
    assert_eq!(days, Some(3650));
    assert_eq!(severance, Some(34_449_761));
    // The daily figures are shown floored (won, and 0.001 won), never used in the amount.
    assert_eq!(ordinary.map(|wage| wage.won), Some(114_832));
    assert_eq!(statutory_daily, Some(114_832_535));
}

/// Notice pay is 30 days of the exact daily wage, rounded up once: 114,832.5358… × 30 =
/// 3,444,976.07… pays 3,444,977. Flooring the daily wage first paid 114,832 × 30 = 3,444,960.
#[test]
fn notice_pay_multiplies_the_exact_daily_wage_and_rounds_up_once() {
    let wage = ordinary_daily_wage(3_000_000, Some(&schedule(2400, 480, 5, 480))).unwrap();
    assert_eq!(wage.exact.times_ceil(30), Some(3_444_977));
    let stored = super::super::daily_wage::recorded_daily_wage(&wage.basis_json(), Some(wage.won));
    assert_eq!(stored, Some(wage.exact));
    // A package written before the ratio was kept still pays from its floored won figure.
    let legacy = serde_json::json!({"basis": "CONTRACT", "monthly_standard_hours": 209});
    let old = super::super::daily_wage::recorded_daily_wage(&legacy, Some(114_832));
    assert_eq!(old.and_then(|w| w.times_ceil(30)), Some(3_444_960));
}
