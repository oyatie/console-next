// SPDX-License-Identifier: LicenseRef-Proprietary
use console_payroll_adapter_postgres::lifecycle::{IssuanceLine, RunHead};
use serde_json::{Value, json};
use uuid::Uuid;

pub(crate) fn build(run_id: Uuid, run: &RunHead, line: &IssuanceLine) -> Value {
    let mut payload = json!({
        "run_id": run_id,
        "line_id": line.line_id,
        "attribution_month": run.attribution_month,
        "period_start": run.period_start.to_string(),
        "period_end": run.period_end.to_string(),
        "pay_date": run.pay_date.map(|d| d.to_string()),
        "employee_number": line.employee_number,
        "employee_display_name": line.employee_display_name,
        "employee_company": line.employee_company,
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
        // Retroactive pay is its own earnings item (Labor Standards Act §48②), apart from the period's base pay.
        "retro_adjustment_won": line.retro_adjustment_won,
        "taxable_won": line.taxable_won,
        "gross_won": line.gross_won,
        "deductions": line.deductions,
        "total_deductions_won": line.total_deductions_won,
        "net_won": line.net_won,
        "tax_table_version": line.tax_table_version,
        "provisional_rate_codes": line.provisional_rate_codes,
        "calculation_version": line.version,
    });
    if let Some(items) = &line.earning_items {
        payload["earning_items"] = json!(items);
    }
    payload
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use serde_json::json;
    use time::macros::date;

    #[test]
    fn the_payslip_itemizes_retro_pay_so_its_earnings_add_up_to_gross() {
        let run = RunHead {
            id: Uuid::nil(),
            org_id: Uuid::nil(),
            pay_group_id: None,
            attribution_month: Some("2026-11".into()),
            period_start: date!(2026 - 11 - 01),
            period_end: date!(2026 - 11 - 30),
            variable_period_end: None,
            pay_date: Some(date!(2026 - 12 - 10)),
            source_label: "November payroll".into(),
            status: "PAID".into(),
            created_by: None,
            submitted_by: None,
            close_receipt: None,
            legal_basis: json!({}),
        };
        let line = IssuanceLine {
            line_id: Uuid::nil(),
            employee_id: Uuid::nil(),
            employee_number: None,
            employee_display_name: "Kim Synthetic".into(),
            employee_company: "Synthetic Co.".into(),
            org_unit: None,
            position: None,
            recipient_user_id: Uuid::nil(),
            version: 1,
            earning_items: None,
            base_pay_won: Some(3_000_000),
            overtime_pay_won: Some(0),
            meal_allowance_won: Some(200_000),
            retro_adjustment_won: Some(500_000),
            taxable_won: Some(3_500_000),
            gross_won: 3_700_000,
            deductions: json!([]),
            total_deductions_won: 0,
            net_won: 3_700_000,
            tax_table_version: "NTS-2026".into(),
            provisional_rate_codes: Vec::new(),
            work_days: None,
            paid_holiday_days: None,
            regular_hours: None,
            overtime_hours: None,
            night_hours: None,
            holiday_hours: None,
            leave_used: None,
            leave_remaining: None,
            bank_account_registered: true,
        };
        let payload = build(Uuid::nil(), &run, &line);
        let items: i64 = [
            "base_pay_won",
            "overtime_pay_won",
            "meal_allowance_won",
            "retro_adjustment_won",
        ]
        .iter()
        .map(|key| payload[key].as_i64().unwrap())
        .sum();
        assert_eq!(items, payload["gross_won"].as_i64().unwrap());
        assert!(payload.get("earning_items").is_none());
        let mut line = line;
        use console_payroll_domain::earnings::{Bucket, StatementItem};
        line.earning_items = Some(vec![
            StatementItem {
                time_offset_for: None,
                bucket: Bucket::Base,
                codes: vec!["regular".into()],
                amount_won: 3_000_000,
            },
            StatementItem {
                time_offset_for: None,
                bucket: Bucket::Meal,
                codes: vec!["meal".into()],
                amount_won: 200_000,
            },
        ]);
        let payload = build(Uuid::nil(), &run, &line);
        assert_eq!(
            payload["earning_items"],
            json!([
                {"bucket":"BASE","codes":["regular"],"amount_won":3000000},
                {"bucket":"MEAL","codes":["meal"],"amount_won":200000}
            ])
        );
    }

    #[test]
    fn null_offset_cannot_turn_an_adjustment_into_an_earning() {
        use console_payroll_domain::earnings::{Item, StatementItem};
        let row = json!({"bucket":"BASE","code":"time","rate_won":10000,"supplement_won":0,
            "divisor":1,"units_micros":1000000,"factor_bps":10000,"rounding":"EXACT",
            "time_offset_for":null});
        assert!(serde_json::from_value::<Item>(row).is_err());
        let issued =
            json!({"bucket":"BASE","codes":["time"],"amount_won":100,"time_offset_for":null});
        assert!(serde_json::from_value::<StatementItem>(issued).is_err());
    }
}
