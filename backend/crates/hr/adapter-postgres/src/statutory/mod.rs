//! The MVP statutory panel: worker register and manual insurance filing records.
mod filing_age;
mod filing_boundary;
mod filing_deadline;
mod filing_due;
mod filing_hire;
mod filing_placement;
mod filing_query;
mod filing_read;
mod filing_request;
mod filing_validation;
mod filing_write;
pub(crate) use filing_due::{AcquisitionDue, acquisitions_due};
pub(crate) use filing_query::{answers, inbox_id, non_employee_types};
pub use filing_request::{RequestFiling, RequestKind};
mod filings;
mod register;
mod register_export;
mod types;
mod workplaces;
pub use filing_validation::RecordFiling;
pub use register::{RegisterPage, RegisterQuery};
pub use register_export::RegisterExport;
pub use types::{FilingPage, FilingQuery, FilingTask};
pub use workplaces::RegisterWorkplace;

use crate::HrError;
use console_payroll_domain::provisional_settlement::provisional_deduction_codes;
use http::StatusCode;
use time::Date;

/// The refusal code for a filing whose amounts rest on provisional statutory rates.
pub const PROVISIONAL_RATES_UNCONFIRMED: &str = "provisional_rates_unconfirmed";

pub(super) fn refusal(status: StatusCode, code: &'static str, message: &str) -> HrError {
    HrError {
        errors: None,
        status,
        code,
        message: message.to_owned(),
        refusals: None,
    }
}

/// Refuses a filing of `kind` while a payroll line for the work month ending
/// `assessment_date` would carry a provisional mark. Payroll rates employment
/// insurance on the pay date, so the month is also rated as paid on the first
/// of the following month. Only the monthly remuneration filing carries
/// rate-derived insurance amounts; acquisition, loss, work-confirmation and
/// separation filings report facts the rates do not change.
pub(super) fn ensure_rates_confirmed_for_filing(
    kind: &str,
    assessment_date: Date,
) -> Result<(), HrError> {
    if kind != RequestKind::MonthlyRemuneration.as_str() {
        return Ok(());
    }
    // shortcut: a pay date two or more months after the work month is not rated; read the
    // person's stored payroll marks if such pay dates appear.
    let paid_next_month = assessment_date
        .replace_day(1)
        .ok()
        .and_then(|first| first.checked_add(time::Duration::days(31)))
        .and_then(|next| next.replace_day(1).ok())
        .unwrap_or(assessment_date);
    let mut codes = Vec::new();
    for pay_date in [assessment_date, paid_next_month] {
        let marked = provisional_deduction_codes(pay_date, assessment_date).map_err(|err| {
            refusal(
                StatusCode::UNPROCESSABLE_ENTITY,
                "filing_request_invalid",
                &format!(
                    "no statutory rates are recorded for {assessment_date}: {}",
                    err.message
                ),
            )
        })?;
        for code in marked {
            if !codes.contains(&code) {
                codes.push(code);
            }
        }
    }
    if codes.is_empty() {
        return Ok(());
    }
    Err(refusal(
        StatusCode::CONFLICT,
        PROVISIONAL_RATES_UNCONFIRMED,
        &format!(
            "statutory rates for {assessment_date} remain provisional pending promulgation: {}",
            codes.join(", ")
        ),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::date;

    #[test]
    fn only_the_monthly_remuneration_filing_waits_for_provisional_rates() {
        let january = date!(2027 - 01 - 31);
        for kind in [
            RequestKind::AcquireRequested,
            RequestKind::WorkConfirmation,
            RequestKind::SeparationCertificate,
        ] {
            assert!(ensure_rates_confirmed_for_filing(kind.as_str(), january).is_ok());
        }
        let monthly = RequestKind::MonthlyRemuneration.as_str();
        let refused = ensure_rates_confirmed_for_filing(monthly, january).err();
        assert_eq!(
            refused.map(|e| (e.status, e.code)),
            Some((StatusCode::CONFLICT, PROVISIONAL_RATES_UNCONFIRMED))
        );
        assert!(ensure_rates_confirmed_for_filing(monthly, date!(2026 - 09 - 30)).is_ok());
    }

    #[test]
    fn a_december_paid_in_january_waits_for_the_provisional_rate() {
        let monthly = RequestKind::MonthlyRemuneration.as_str();
        let december = ensure_rates_confirmed_for_filing(monthly, date!(2026 - 12 - 31)).err();
        assert_eq!(
            december.map(|e| (e.status, e.code)),
            Some((StatusCode::CONFLICT, PROVISIONAL_RATES_UNCONFIRMED))
        );
    }

    #[test]
    fn a_work_month_outside_the_rate_tables_is_refused_as_invalid() {
        let monthly = RequestKind::MonthlyRemuneration.as_str();
        let typo = ensure_rates_confirmed_for_filing(monthly, date!(2082 - 01 - 31)).err();
        assert_eq!(
            typo.map(|e| (e.status, e.code)),
            Some((StatusCode::UNPROCESSABLE_ENTITY, "filing_request_invalid"))
        );
    }
}
