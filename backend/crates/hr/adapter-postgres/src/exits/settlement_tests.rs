// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used)]

use console_hr_domain::exits::case::ExitCaseContext;
use uuid::Uuid;

use super::build_settlement_calculation;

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
        build_settlement_calculation(&context, None, Some(1)).unwrap();

    assert_eq!(status, "NEEDS_SOURCE");
    assert_eq!(service_days, None);
    assert_eq!(severance_pay, None);
    assert!(missing.iter().any(|field| field == "hire_date"));
}
