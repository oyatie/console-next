//! An exit case's settlement deadlines (settlement of money and valuables and
//! severance pay): the windows of `console_hr_domain::exits::settlement_due`
//! over the statutory register, with the citation each deadline rests on.
//! Served on the case read.

use console_compliance_domain::statutory::StatutoryRegister;
use console_hr_domain::cases::clocks::Clock;
use console_hr_domain::exits::settlement_due::settlement_windows;
use console_hr_domain::text::parse_yyyy_mm_dd;

use crate::HrError;
use crate::cases::register::Register;
use crate::clock::today_kst;
use crate::exits::types::ExitSettlementDeadline;

/// The deadlines of an exit whose last working day is `exit_date`.
///
/// # Errors
/// 422 when the stored date is not a date.
pub fn settlement_deadlines(
    exit_date: &str,
    register: &StatutoryRegister,
) -> Result<Vec<ExitSettlementDeadline>, HrError> {
    let exit = parse_yyyy_mm_dd(exit_date)?;
    let today = today_kst();
    Ok(settlement_windows(exit, &Register(register.clone()))
        .into_iter()
        .map(|w| {
            let code = w.due.register_code();
            let citation = register.rule(code, exit).ok().map(|r| r.citation.clone());
            let (due_date, due_in_days, status) = match w.clock {
                Clock::Due { date, held } => (
                    Some(date.to_string()),
                    Some((date - today).whole_days()),
                    if held { "HOLD" } else { "RELEASED" },
                ),
                _ => (None, None, "UNKNOWN"),
            };
            ExitSettlementDeadline {
                regular_pay_date: None,
                planned_pay_date: None,
                can_plan: None,
                payment_timing: None,
                payment_run_id: None,
                can_submit_run: None,
                payment_run_status: None,
                disbursement_status: None,
                paid_attested_at: None,
                kind: w.due.as_str(),
                opens_on: w.opens_on.map(|d| d.to_string()),
                due_date,
                due_in_days,
                deadline_status: status,
                instrument: citation.as_ref().map(|c| c.instrument_ko.clone()),
                // The register keeps the article with its quoted text; the
                // deadline names the article itself.
                article: citation
                    .and_then(|c| c.article_ko.split_whitespace().next().map(str::to_owned)),
            }
        })
        .collect())
}

impl ExitSettlementDeadline {
    /// Compare the company payroll date with this component's released clock.
    /// A held clock can inform review but cannot trigger off-cycle payment.
    pub fn apply_company_schedule(&mut self, date: Option<time::Date>) {
        self.regular_pay_date = date.map(|d| d.to_string());
        self.payment_timing = Some(
            match (&self.regular_pay_date, self.deadline_status, &self.due_date) {
                (None, _, _) => "SCHEDULE_UNAVAILABLE",
                (Some(pay), "RELEASED", Some(due)) if pay > due => "OFF_CYCLE_REQUIRED",
                (Some(_), "RELEASED", Some(_)) => "REGULAR",
                _ => "VERIFY_DEADLINE",
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::date;
    #[test]
    fn released_limits_bound_the_company_date_without_defaulting_to_the_limit() {
        let mut row = ExitSettlementDeadline {
            kind: "FINAL_PAY",
            opens_on: Some("2026-11-01".into()),
            due_date: Some("2026-11-14".into()),
            due_in_days: None,
            deadline_status: "RELEASED",
            article: None,
            instrument: None,
            regular_pay_date: None,
            planned_pay_date: None,
            can_plan: None,
            payment_timing: None,
            payment_run_id: None,
            can_submit_run: None,
            payment_run_status: None,
            disbursement_status: None,
            paid_attested_at: None,
        };
        for (payday, state) in [
            (date!(2026 - 11 - 04), "REGULAR"),
            (date!(2026 - 11 - 14), "REGULAR"),
            (date!(2026 - 11 - 20), "OFF_CYCLE_REQUIRED"),
        ] {
            row.apply_company_schedule(Some(payday));
            assert_eq!(row.payment_timing, Some(state));
            assert_eq!(row.regular_pay_date, Some(payday.to_string()));
        }
        row.deadline_status = "HOLD";
        row.apply_company_schedule(Some(date!(2026 - 11 - 20)));
        assert_eq!(row.payment_timing, Some("VERIFY_DEADLINE"));
        row.apply_company_schedule(None);
        assert_eq!(row.payment_timing, Some("SCHEDULE_UNAVAILABLE"));
        assert!(row.regular_pay_date.is_none());
    }
}
