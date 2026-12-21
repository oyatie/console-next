// SPDX-License-Identifier: LicenseRef-Proprietary
use console_payroll_adapter_postgres::lifecycle::{IssuanceLine, RunHead};
use serde_json::{Value, json};
use uuid::Uuid;

pub(crate) fn build(run_id: Uuid, run: &RunHead, line: &IssuanceLine) -> Value {
    json!({
        "run_id": run_id,
        "line_id": line.line_id,
        "attribution_month": run.attribution_month,
        "period_start": run.period_start.to_string(),
        "period_end": run.period_end.to_string(),
        "pay_date": run.pay_date.map(|d| d.to_string()),
        "employee_number": line.employee_number,
        "employee_display_name": line.employee_display_name,
        // The roster writes this placeholder for a legal entity with no confirmed registration:
        // its name is not evidenced, so the payslip leaves the company out.
        "employee_company": Some(line.employee_company.as_str()).filter(|c| *c != "UNKNOWN_COMPANY"),
        "org_unit": line.org_unit,
        "position": line.position,
        "work_days": line.work_days,
        "paid_holiday_days": line.paid_holiday_days,
        "regular_hours": line.regular_hours,
        "overtime_hours": line.overtime_hours,
        "night_hours": line.night_hours,
        "holiday_hours": line.holiday_hours,
        "leave_used": line.leave_used,
        "leave_remaining": line.leave_remaining,
        "bank_account_registered": line.bank_account_registered,
        "base_pay_won": line.base_pay_won,
        "overtime_pay_won": line.overtime_pay_won,
        "meal_allowance_won": line.meal_allowance_won,
        "taxable_won": line.taxable_won,
        "gross_won": line.gross_won,
        "deductions": line.deductions,
        "total_deductions_won": line.total_deductions_won,
        "net_won": line.net_won,
        "tax_table_version": line.tax_table_version,
        "provisional_rate_codes": line.provisional_rate_codes,
        "calculation_version": line.version,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use time::{Date, Month};

    fn line(company: &str) -> IssuanceLine {
        IssuanceLine {
            line_id: Uuid::nil(),
            employee_id: Uuid::nil(),
            employee_number: None,
            employee_display_name: "Employee".into(),
            employee_company: company.into(),
            org_unit: None,
            position: None,
            recipient_user_id: Uuid::nil(),
            version: 1,
            base_pay_won: None,
            overtime_pay_won: None,
            meal_allowance_won: None,
            taxable_won: None,
            gross_won: 0,
            deductions: json!([]),
            total_deductions_won: 0,
            net_won: 0,
            tax_table_version: String::new(),
            provisional_rate_codes: Vec::new(),
            work_days: None,
            paid_holiday_days: None,
            regular_hours: None,
            overtime_hours: None,
            night_hours: None,
            holiday_hours: None,
            leave_used: None,
            leave_remaining: None,
            bank_account_registered: false,
        }
    }

    /// A legal entity without a confirmed registration has no evidenced name: the payslip
    /// leaves the company out rather than print the placeholder.
    #[test]
    fn a_payslip_never_prints_the_unknown_company_placeholder() {
        let day = Date::from_calendar_date(2026, Month::October, 1).unwrap();
        let run = RunHead {
            id: Uuid::nil(),
            org_id: Uuid::nil(),
            pay_group_id: None,
            attribution_month: None,
            period_start: day,
            period_end: day,
            variable_period_end: None,
            pay_date: None,
            source_label: String::new(),
            status: String::new(),
            created_by: None,
            submitted_by: None,
            close_receipt: None,
            legal_basis: json!({}),
        };
        let unknown = build(Uuid::nil(), &run, &line("UNKNOWN_COMPANY"));
        assert_eq!(unknown["employee_company"], Value::Null);
        let named = build(Uuid::nil(), &run, &line("Synthetic Co."));
        assert_eq!(named["employee_company"], "Synthetic Co.");
    }
}
