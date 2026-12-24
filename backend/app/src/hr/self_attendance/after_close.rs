// SPDX-License-Identifier: LicenseRef-Proprietary
//! A clock event of a closed or locked day is kept, and its answer says so.
use super::*;

/// The answer to a clock event.
#[derive(Debug, Serialize)]
pub(in crate::hr) struct ClockedResponse {
    #[serde(flatten)]
    pub(super) record: EmployeeAttendanceRecordResponse,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(super) after_close: bool,
}

/// The payroll lock in force over `day`, and whether the day is closed to the person by it or by
/// their workplace's month close. Either way the clock event is kept: the person was there.
pub(super) async fn closed(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org: Uuid,
    employee: Uuid,
    day: &str,
) -> Result<(Option<Uuid>, bool), HrError> {
    let day = Date::parse(day, &time::format_description::well_known::Iso8601::DATE)
        .map_err(|e| HrError::internal(format!("attendance work_date unparseable: {e}")))?;
    let locks = console_platform_db::payroll_locks_by_day(tx, org, &[employee], &[day]).await?;
    let lock = locks.iter().find(|l| l.in_force).map(|l| l.lock);
    #[cfg(feature = "attendance")]
    if lock.is_none() {
        let closed =
            console_attendance_adapter_postgres::closed_to_clocks(tx, org, employee, day).await?;
        return Ok((None, closed));
    }
    Ok((lock, lock.is_some()))
}
