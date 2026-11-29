// SPDX-License-Identifier: LicenseRef-Proprietary
use super::{Date, RestError, StatusCode};
use time::Month;

pub(super) fn parse_date(value: &str, field: &str) -> Result<Date, RestError> {
    Date::parse(
        value,
        &time::macros::format_description!("[year]-[month]-[day]"),
    )
    .map_err(|_| {
        RestError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation",
            format!("{field} must be YYYY-MM-DD"),
        )
    })
}

/// `YYYY-MM` → the exact calendar month. Half-open end is derived, never
/// guessed: February and the 31-day months must both be right.
pub(super) fn parse_period(value: &str) -> Result<(Date, Date), RestError> {
    let invalid = || {
        RestError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation",
            "period must be YYYY-MM",
        )
    };
    let (year, month) = value.split_once('-').ok_or_else(invalid)?;
    // Shape first. `"26-07"` otherwise parses as year 26 AD and produces a
    // confusing downstream "missing payroll rate for 0026-07-31" instead of
    // naming the malformed input.
    if year.len() != 4
        || month.len() != 2
        || !year.bytes().all(|b| b.is_ascii_digit())
        || !month.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(invalid());
    }
    let year: i32 = year.parse().map_err(|_| invalid())?;
    let month: u8 = month.parse().map_err(|_| invalid())?;
    let month = Month::try_from(month).map_err(|_| invalid())?;
    let start = Date::from_calendar_date(year, month, 1).map_err(|_| invalid())?;
    let end = start
        .replace_day(start.month().length(start.year()))
        .map_err(|_| invalid())?;
    Ok((start, end))
}
