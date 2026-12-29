// SPDX-License-Identifier: LicenseRef-Proprietary
//! Authoritative HR `employee_contracts` terms reader for payroll calculation.
//!
//! When `payroll_wage_sources` has no explicit override for a run line and the
//! `payroll-contract-fallback` release toggle is enabled, active non-superseded
//! HR contract terms supply authoritative base pay without ever fabricating
//! missing statutory tax rows.

use serde_json::Value;
use sqlx::{Postgres, Row, Transaction};
use std::collections::HashMap;
use time::Date;
use uuid::Uuid;

use crate::lifecycle::LifecycleError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveContractTerms {
    pub contract_id: Uuid,
    pub pay_unit: String,
    pub wage_won: i64,
    pub weekly_minutes: Option<i32>,
    pub monthly_base_won: Option<i64>,
    pub covers_full_period: bool,
}

pub type ContractTermsFallback = ActiveContractTerms;

/// Converts contractual pay terms into the monthly base in whole won: `MONTHLY`
/// directly, `ANNUAL` as ⌊A / 12⌋ (the remainder is paid once a contract year, see
/// [`annual_remainder_won`]). Other units need hours or days the contract alone
/// does not give.
#[must_use]
pub fn monthly_base_from_contract(pay_unit: &str, wage_won: i64) -> Option<i64> {
    if wage_won <= 0 {
        return None;
    }
    match pay_unit {
        "MONTHLY" => Some(wage_won),
        "ANNUAL" => Some(wage_won / 12),
        _ => None,
    }
}

/// The won an annual salary leaves over its twelve ⌊A / 12⌋ payments (A mod 12), paid
/// in the period holding the last day of a contract year, so each year totals A
/// exactly; 0 in any other period.
#[must_use]
pub fn annual_remainder_won(
    annual_won: i64,
    contract_start: Date,
    period_start: Date,
    period_end: Date,
) -> i64 {
    let year_end = |years: i32| {
        let year = contract_start.year().checked_add(years)?;
        // A contract started on 29 February runs to 28 February in other years.
        contract_start
            .replace_year(year)
            .or_else(|_| Date::from_calendar_date(year, time::Month::March, 1))
            .ok()?
            .previous_day()
    };
    let closes = (1..=period_end
        .year()
        .saturating_sub(contract_start.year())
        .saturating_add(1))
        .filter_map(year_end)
        .any(|end| period_start <= end && end <= period_end);
    if closes && annual_won > 0 {
        annual_won % 12
    } else {
        0
    }
}

/// Whether the person of contract `k` was employed, and on no leave of absence, on every day of
/// `[$2, $3]`: assignments cover the whole period, no exit's last
/// day falls inside it before its end, and no leave of absence of the current
/// employment is in effect in it. A contract
/// never ends at an exit, so without this a leaver would be paid a full month.
macro_rules! employed_whole_period {
    () => {
        r#"COALESCE((
                 SELECT range_agg(daterange(a.valid_from, a.valid_to))
                 FROM employment_assignments a
                 WHERE a.employee_id = k.employee_id AND a.superseded_at IS NULL
               ) @> daterange($2, $3, '[]'), false)
           AND NOT EXISTS (
                 -- An exit inside the period; an earlier employment's exit is the
                 -- assignments' business, so a rehire is not blocked by it.
                 SELECT 1 FROM employee_exit_cases c
                 WHERE c.employee_id = k.employee_id AND c.status NOT IN ('CANCELLED', 'REJECTED')
                   AND c.effective_exit_date >= $2 AND c.effective_exit_date < $3)
           AND NOT EXISTS (
                 -- A leave in effect from its start until the first return or termination
                 -- after it, or the day after an exit confirmed by HQ that ended that
                 -- employment, so an earlier employment's leave never holds a rehire. A
                 -- reported exit ends nothing; an unreadable date counts as in effect.
                 SELECT 1 FROM employee_lifecycle_events l
                 WHERE l.employee_id = k.employee_id AND l.event_type = 'LEAVE_OF_ABSENCE' AND l.state = 'APPLIED'
                   AND NOT EXISTS (SELECT 1 FROM employee_lifecycle_events v
                                   WHERE v.org_id = l.org_id AND v.voids_event_id = l.id AND v.state = 'APPLIED')
                   AND COALESCE(entity_try_iso_date(l.effective_date), '-infinity'::date) <= $3
                   AND LEAST(COALESCE((
                         SELECT min(entity_try_iso_date(r.effective_date))
                         FROM employee_lifecycle_events r
                         WHERE r.org_id = l.org_id AND r.employee_id = l.employee_id
                           AND r.event_type IN ('RETURN_FROM_LEAVE', 'TERMINATE') AND r.state = 'APPLIED'
                           AND NOT EXISTS (SELECT 1 FROM employee_lifecycle_events v
                                           WHERE v.org_id = r.org_id AND v.voids_event_id = r.id AND v.state = 'APPLIED')
                           AND NOT EXISTS (SELECT 1 FROM employee_exit_cases x
                                           WHERE x.org_id = r.org_id AND x.exit_lifecycle_event_id = r.id
                                             AND x.status IN ('CANCELLED', 'REJECTED'))
                           AND entity_try_iso_date(r.effective_date) > entity_try_iso_date(l.effective_date)
                       ), 'infinity'::date), COALESCE((
                         SELECT min(c.effective_exit_date) + 1 FROM employee_exit_cases c
                         WHERE c.employee_id = l.employee_id
                           AND c.status IN ('HQ_CONFIRMED', 'SETTLEMENT_READY', 'APPROVAL_DRAFTED', 'SUBMITTED')
                           AND c.effective_exit_date >= entity_try_iso_date(l.effective_date)
                       ), 'infinity'::date)) > $2)"#
    };
}

/// Loads the active non-superseded HR contract each of `employees` has in force over
/// `[period_start, period_end]`, in one statement however many there are. `covers_full_period` is
/// `true` iff exactly one active non-superseded contract of the person overlaps the period and
/// spans the entire `[period_start, period_end]` window, and the person was employed and at work
/// for all of it.
pub async fn active_contract_terms_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    employees: &[Uuid],
    period_start: Date,
    period_end: Date,
) -> Result<HashMap<Uuid, ActiveContractTerms>, LifecycleError> {
    let rows = sqlx::query(concat!(
        "SELECT k.*, k.contracts = 1 AND k.start_date <= $2 AND (k.end_date IS NULL OR k.end_date >= $3) AND ",
        employed_whole_period!(),
        " AS covers_full_period \
         FROM ( \
             SELECT DISTINCT ON (c.employee_id) c.employee_id, c.id, c.pay_unit, c.wage_won, c.weekly_minutes, \
                    c.start_date, c.end_date, count(*) OVER (PARTITION BY c.employee_id) AS contracts \
             FROM employee_contracts c \
             WHERE c.employee_id = ANY($1) AND c.start_date <= $3 AND (c.end_date IS NULL OR c.end_date >= $2) \
               AND NOT EXISTS (SELECT 1 FROM employee_contracts s \
                               WHERE s.org_id = c.org_id AND s.employee_id = c.employee_id AND s.supersedes_id = c.id) \
             ORDER BY c.employee_id, c.start_date DESC, c.created_at DESC \
         ) k",
    ))
    .bind(employees)
    .bind(period_start)
    .bind(period_end)
    .fetch_all(tx.as_mut())
    .await?;
    rows.iter()
        .map(|row| {
            let pay_unit: String = row.try_get("pay_unit")?;
            let wage_won: i64 = row.try_get("wage_won")?;
            let remainder = if pay_unit == "ANNUAL" {
                annual_remainder_won(
                    wage_won,
                    row.try_get("start_date")?,
                    period_start,
                    period_end,
                )
            } else {
                0
            };
            let monthly_base_won = monthly_base_from_contract(&pay_unit, wage_won)
                .and_then(|base| base.checked_add(remainder));
            Ok((
                row.try_get("employee_id")?,
                ActiveContractTerms {
                    contract_id: row.try_get("id")?,
                    pay_unit,
                    wage_won,
                    weekly_minutes: row.try_get("weekly_minutes")?,
                    monthly_base_won,
                    covers_full_period: row.try_get("covers_full_period")?,
                },
            ))
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OptionalWon {
    Absent,
    Valid(i64),
    Malformed,
}

fn parse_optional_won(obj: &serde_json::Map<String, Value>, key: &str) -> OptionalWon {
    match obj.get(key) {
        None | Some(Value::Null) => OptionalWon::Absent,
        Some(value) => match value.as_i64() {
            Some(amount) if amount >= 0 => OptionalWon::Valid(amount),
            _ => OptionalWon::Malformed,
        },
    }
}

/// Enriches canonical import rows with import-base-first precedence and strict
/// contract fallback validation. Never overwrites malformed import figures and
/// never fabricates an NTS tax row.
pub fn apply_contract_terms_to_canonical_rows(
    rows: Vec<Value>,
    contract: Option<&ActiveContractTerms>,
) -> Result<(Vec<Value>, bool), &'static str> {
    let mut used_contract = false;
    let mut updated = Vec::with_capacity(rows.len());
    for mut row in rows {
        if let Some(payroll) = row.get_mut("payroll").and_then(Value::as_object_mut)
            && payroll.get("nts_tax_row").is_some_and(Value::is_object)
        {
            let gross_field = parse_optional_won(payroll, "monthly_gross_pay_won");
            let base_field = parse_optional_won(payroll, "base_pay_won");
            let overtime_field = parse_optional_won(payroll, "overtime_pay_won");
            let meal_field = parse_optional_won(payroll, "meal_allowance_won");
            let taxable_field = parse_optional_won(payroll, "taxable_won");

            if [
                gross_field,
                base_field,
                overtime_field,
                meal_field,
                taxable_field,
            ]
            .contains(&OptionalWon::Malformed)
            {
                return Err("SOURCE_AMOUNTS_INVALID");
            }

            let overtime = match overtime_field {
                OptionalWon::Valid(v) => v,
                OptionalWon::Absent | OptionalWon::Malformed => 0,
            };
            let meal = match meal_field {
                OptionalWon::Valid(v) => v,
                OptionalWon::Absent | OptionalWon::Malformed => 0,
            };
            let explicit_taxable = match taxable_field {
                OptionalWon::Valid(v) => Some(v),
                OptionalWon::Absent | OptionalWon::Malformed => None,
            };

            match (gross_field, base_field) {
                (OptionalWon::Valid(_), OptionalWon::Valid(_)) => {}
                (OptionalWon::Absent, OptionalWon::Valid(imported_base)) => {
                    let derived_gross = imported_base
                        .checked_add(overtime)
                        .and_then(|v| v.checked_add(meal))
                        .ok_or("SOURCE_AMOUNTS_INVALID")?;
                    if explicit_taxable.is_some_and(|taxable| taxable > derived_gross) {
                        return Err("CONTRACT_FALLBACK_GROSS_IRRECONCILABLE");
                    }
                    payroll.insert(
                        "monthly_gross_pay_won".to_owned(),
                        Value::from(derived_gross),
                    );
                }
                (OptionalWon::Absent, OptionalWon::Absent) => {
                    if let Some(terms) = contract
                        && let Some(contract_base) = terms.monthly_base_won
                    {
                        if !terms.covers_full_period {
                            return Err("CONTRACT_TERMS_REQUIRES_PRORATION");
                        }
                        let derived_gross = contract_base
                            .checked_add(overtime)
                            .and_then(|v| v.checked_add(meal))
                            .ok_or("SOURCE_AMOUNTS_INVALID")?;
                        if explicit_taxable.is_some_and(|taxable| taxable > derived_gross) {
                            return Err("CONTRACT_FALLBACK_GROSS_IRRECONCILABLE");
                        }
                        payroll.insert("base_pay_won".to_owned(), Value::from(contract_base));
                        payroll.insert(
                            "monthly_gross_pay_won".to_owned(),
                            Value::from(derived_gross),
                        );
                        used_contract = true;
                    }
                }
                (OptionalWon::Valid(gross), OptionalWon::Absent) => {
                    if let Some(terms) = contract
                        && terms.covers_full_period
                        && let Some(contract_base) = terms.monthly_base_won
                        && contract_base
                            .checked_add(overtime)
                            .and_then(|v| v.checked_add(meal))
                            .is_some_and(|total| total <= gross)
                    {
                        payroll.insert("base_pay_won".to_owned(), Value::from(contract_base));
                        used_contract = true;
                    }
                }
                _ => unreachable!("malformed fields already rejected"),
            }
        }
        updated.push(row);
    }
    Ok((updated, used_contract))
}
