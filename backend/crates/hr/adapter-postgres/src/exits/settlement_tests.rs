// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used)]

use console_hr_domain::contract::{ContractKind, ContractTerms};
use console_hr_domain::exits::case::ExitCaseContext;
use console_hr_domain::profile::enums::PayUnit;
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

#[test]
fn a_five_day_eight_hour_contract_keeps_the_standard_daily_wage() {
    // 3,000,100 × 8 / 209 = 114,836.36: multiplied before dividing, floored to the won.
    let wage = ordinary_daily_wage(3_000_100, Some(&schedule(2400, 480, 5, 480))).unwrap();
    assert_eq!((wage.won, wage.basis), (114_836, "CONTRACT"));
    assert_eq!(
        (wage.daily_minutes, wage.monthly_standard_hours),
        (480, 209)
    );
}

#[test]
fn a_four_day_contract_divides_by_its_own_monthly_hours() {
    // Four 8-hour days with an 8-hour paid weekly holiday: 174 monthly hours, so
    // 3,000,000 × 8 / 174 = 137,931. The 40-hour week (÷ 209) gave 114,832, 16.7% less.
    let wage = ordinary_daily_wage(3_000_000, Some(&schedule(1920, 480, 4, 480))).unwrap();
    assert_eq!((wage.won, wage.basis), (137_931, "CONTRACT"));
    assert_eq!(wage.monthly_standard_hours, 174);
}

#[test]
fn a_six_hour_part_time_day_is_six_hours_of_its_hourly_wage() {
    // Five 6-hour days with a 6-hour paid weekly holiday: 156 monthly hours, so
    // 1,800,000 × 6 / 156 = 69,230.77.
    let wage = ordinary_daily_wage(1_800_000, Some(&schedule(1800, 360, 5, 360))).unwrap();
    assert_eq!((wage.won, wage.basis), (69_230, "CONTRACT"));
    assert_eq!(
        (wage.daily_minutes, wage.monthly_standard_hours),
        (360, 156)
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
            (480, 209)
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
