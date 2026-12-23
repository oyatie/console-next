// SPDX-License-Identifier: LicenseRef-Proprietary
//! The months a retro row covers: its first and last source month, both of the run's year.

use console_kernel_core::KernelError;
use console_payroll_domain::retro::validate_source_period;

use super::{CreateRetroAdjustmentInput, RetroAdjustmentKind};
use crate::lifecycle::LifecycleError;

fn refused(code: &'static str, field: &'static str, message: String) -> LifecycleError {
    LifecycleError::Refused(
        KernelError::validation(message)
            .with_code(code)
            .with_field(field),
    )
}

/// The last month a new retro row covers. Retro pay states its months, so withholding can
/// tell one month's difference from several months paid at once; a settlement covers its
/// one source month. Retro pay is income of the year the work was done: a month of another
/// year belongs to that year's wages and year-end settlement, not to this run's.
pub(super) fn covered_end(
    input: &CreateRetroAdjustmentInput,
    source_period: &str,
    run_year: &str,
) -> Result<Option<String>, LifecycleError> {
    if input.adjustment_kind != RetroAdjustmentKind::Retro {
        return Ok(None);
    }
    let Some(raw) = input.source_period_end.as_deref() else {
        return Err(refused(
            "retro_covered_months_required",
            "source_period_end",
            "retroactive pay names the last month it covers (source_period_end)".into(),
        ));
    };
    let end = validate_source_period(raw).map_err(|err| LifecycleError::Validation(err.message))?;
    for (month, field) in [(source_period, "source_period"), (end, "source_period_end")] {
        if !month.starts_with(run_year) {
            return Err(refused(
                "retro_source_period_other_year",
                field,
                format!(
                    "retroactive pay for {month} belongs to that year's wages; this run pays \
                     {run_year} wages. Record it on that year's payroll run before it is submitted"
                ),
            ));
        }
    }
    if end < source_period {
        return Err(refused(
            "retro_covered_months_order",
            "source_period_end",
            "the last month covered comes on or after the first".into(),
        ));
    }
    Ok(Some(end.to_owned()))
}

/// Every month from `start` to `end`, both `YYYY-MM`; empty when either is malformed.
pub(super) fn months(start: &str, end: &str) -> Vec<String> {
    let parse = |month: &str| -> Option<i32> {
        let (year, month) = month.split_once('-')?;
        Some(year.parse::<i32>().ok()? * 12 + month.parse::<i32>().ok()? - 1)
    };
    let (Some(first), Some(last)) = (parse(start), parse(end)) else {
        return Vec::new();
    };
    (first..=last)
        .map(|index| format!("{:04}-{:02}", index / 12, index % 12 + 1))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::months;

    #[test]
    fn months_lists_each_covered_month() {
        assert_eq!(
            months("2026-11", "2027-01"),
            ["2026-11", "2026-12", "2027-01"]
        );
        assert_eq!(months("2026-05", "2026-05"), ["2026-05"]);
        assert!(months("2026-05", "2026-04").is_empty());
    }
}
