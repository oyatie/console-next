// SPDX-License-Identifier: LicenseRef-Proprietary
//! A clock event of a closed or locked day. While the release that lets people clock in here is on it
//! is kept, and its answer says when HR takes it over. Until then an event dated in a locked payroll
//! period is refused, as no payroll run asks about such a day yet; the close of a workplace alone
//! refuses none, nor does a lock that a night's clock-out is dated after.
use super::*;

/// The release toggle, which the web app reads too.
const SELF_CLOCK: &str = "attendance-self-clock";

impl HrState {
    #[must_use]
    pub fn with_release_toggles(mut self, released: &[String]) -> Self {
        self.self_clock = released.iter().any(|name| name == SELF_CLOCK);
        self
    }
}

/// The answer to a clock event.
#[derive(Debug, Serialize)]
pub(in crate::hr) struct ClockedResponse {
    #[serde(flatten)]
    pub(super) record: EmployeeAttendanceRecordResponse,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(super) waits_for_hr: bool,
}

impl ClockedResponse {
    /// `waits_for_hr` while HR's marks show the day as one that pay may change by.
    pub(super) async fn of(
        tx: &mut sqlx::Transaction<'_, Postgres>,
        org: Uuid,
        record: EmployeeAttendanceRecordResponse,
    ) -> Result<Self, HrError> {
        #[cfg(feature = "attendance")]
        let waits_for_hr = console_attendance_adapter_postgres::waits_for_hr(
            tx,
            org,
            record.employee_id,
            record.occurred_at,
        )
        .await
        .map_err(read_failed)?;
        #[cfg(not(feature = "attendance"))]
        let waits_for_hr = false;
        Ok(Self {
            record,
            waits_for_hr,
        })
    }
}

/// Refuses a clock event dated in a locked payroll period: the error rolls the event back.
pub(super) async fn refuse_locked(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org: Uuid,
    employee: Uuid,
    work_date: &str,
) -> Result<(), HrError> {
    let day = parse(work_date)?;
    console_platform_db::assert_employee_payroll_period_open(tx, org, employee, day)
        .await
        .map_err(HrError::from_kernel)
}

/// The payroll lock in force over `day` when the event was recorded.
pub(super) async fn lock_over(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org: Uuid,
    record: &EmployeeAttendanceRecordResponse,
    day: &str,
) -> Result<Option<Uuid>, HrError> {
    let day = (record.employee_id, parse(day)?, record.occurred_at);
    let locks = console_platform_db::payroll_locks_by_day(tx, org, &[day]).await?;
    Ok(locks.iter().find(|l| l.in_force).map(|l| l.lock))
}

fn parse(day: &str) -> Result<Date, HrError> {
    Date::parse(day, &time::format_description::well_known::Iso8601::DATE)
        .map_err(|e| HrError::internal(format!("attendance work_date unparseable: {e}")))
}
