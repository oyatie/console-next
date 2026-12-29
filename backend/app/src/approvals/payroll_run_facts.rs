// SPDX-License-Identifier: LicenseRef-Proprietary
//! What the approval of a payroll run states about it, from the row of the list's second phase.
use super::db;
use console_kernel_core::KernelError;
use serde_json::{Value, json};
use sqlx::{Row, postgres::PgRow};
use time::Date;

pub(super) fn facts(row: &PgRow, run_status: &str) -> Result<Vec<Value>, KernelError> {
    let period_start: Date = row.try_get("period_start").map_err(db)?;
    let pay_date: Option<Date> = row.try_get("pay_date").map_err(db)?;
    let period_end: Date = row.try_get("period_end").map_err(db)?;
    let headcount: i64 = row.try_get("headcount").map_err(db)?;
    let gross_sum: Option<i64> = row.try_get("gross_sum").map_err(db)?;
    let deductions_sum: Option<i64> = row.try_get("deductions_sum").map_err(db)?;
    let net_sum: Option<i64> = row.try_get("net_sum").map_err(db)?;
    let provisional_lines: Option<i64> = row.try_get("provisional_lines").map_err(db)?;
    let mut facts = vec![
        json!({ "key": "pay_period", "label": "Pay period", "value": format!("{period_start} ~ {period_end}") }),
        json!({ "key": "headcount", "label": "Headcount", "value": headcount.to_string() }),
    ];
    if let Some(d) = pay_date {
        facts.push(json!({ "key": "pay_date", "label": "Pay date", "value": d.to_string() }));
    }
    if let Some(g) = gross_sum {
        facts.push(json!({ "key": "gross_total", "label": "Gross pay", "value": g.to_string() }));
    }
    if let Some(ded) = deductions_sum {
        facts.push(
            json!({ "key": "deductions_total", "label": "Deductions", "value": ded.to_string() }),
        );
    }
    if let Some(net) = net_sum {
        facts.push(json!({ "key": "net_total", "label": "Net pay", "value": net.to_string() }));
    }
    // Read from the stored calculations: confirming a rate later never clears it.
    if let Some(n) = provisional_lines.filter(|n| *n > 0) {
        facts.push(json!({ "key": "provisional_lines", "label": "Provisional lines", "value": n.to_string() }));
    }
    let people: i64 = row.try_get("overtime_people").map_err(db)?;
    if people > 0 {
        let minutes: i64 = row.try_get("overtime_minutes").map_err(db)?;
        facts.push(json!({ "key": "overtime_without_pay", "label": "Overtime with no extra pay", "value": format!("{people} people, {minutes}m") }));
    }
    facts.push(json!({ "key": "payroll_status", "label": "Payroll status", "value": run_status }));
    Ok(facts)
}
