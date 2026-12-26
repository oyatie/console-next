// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a month close checks, read from the month's records, and the checks a close record stored.

use std::collections::BTreeMap;

use console_attendance_application::CloseChecks;
use console_attendance_domain::records::Mark;
use serde_json::Value;
use sqlx::{Postgres, Transaction};
use time::Date;
use uuid::Uuid;

use crate::{AttendanceStoreError, ScheduleStoreError, month_after};

/// The grid reads the same sources the counts of [`close_checks`] do; one it cannot read makes the check unavailable.
pub(crate) fn unavailable(error: ScheduleStoreError) -> AttendanceStoreError {
    match error {
        ScheduleStoreError::Sql(source) => AttendanceStoreError::CloseSourceUnavailable(source),
        other => other.into(),
    }
}

/// The checks of a close before its days are judged; [`judged`] adds the rest. Leave decided while they are is shown
/// as pending, and the days have it: counted afterwards it would be in neither.
pub(crate) async fn close_checks(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    month: Date,
    branch: Option<Uuid>,
) -> Result<CloseChecks, AttendanceStoreError> {
    // An unknown branch would otherwise have zero blocking marks and appear safe to close.
    if let Some(id) = branch {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM branches WHERE org_id = $1 AND id = $2)",
        )
        .bind(org)
        .bind(id)
        .fetch_one(tx.as_mut())
        .await?;
        if !exists {
            return Err(AttendanceStoreError::NotFound);
        }
    }
    let next = month_after(month)?;
    let pending:i64=sqlx::query_scalar("SELECT count(*) FROM leave_requests WHERE status IN ('pending','PENDING') AND start_date < $2 AND end_date >= $1 AND ($3::uuid IS NULL OR branch_id=$3)").bind(month).bind(next).bind(branch).fetch_one(tx.as_mut()).await.map_err(AttendanceStoreError::CloseSourceUnavailable)?;
    let closed: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM attendance_month_closes WHERE month=$1 AND (branch_id IS NULL OR branch_id=$2))",
    )
    .bind(month)
    .bind(branch)
    .fetch_one(tx.as_mut())
    .await?;
    Ok(CloseChecks {
        open_exceptions: 0,
        pending_leave: pending,
        already_closed: closed,
        blocking_marks: None,
    })
}

/// Adds the marks the days were judged to have, and the open exceptions: one raised while they were judged holds the
/// close. None is resolved meanwhile, that asks for the month's lock.
pub(crate) async fn judged(
    tx: &mut Transaction<'_, Postgres>,
    month: Date,
    branch: Option<Uuid>,
    checks: CloseChecks,
    marks: BTreeMap<Mark, i64>,
) -> Result<CloseChecks, AttendanceStoreError> {
    let next = month_after(month)?;
    let open_exceptions: i64 = sqlx::query_scalar("SELECT count(*) FROM attendance_exceptions WHERE status='OPEN' AND work_date >= $1 AND work_date < $2 AND ($3::uuid IS NULL OR branch_id=$3)").bind(month).bind(next).bind(branch).fetch_one(tx.as_mut()).await.map_err(AttendanceStoreError::CloseSourceUnavailable)?;
    Ok(CloseChecks {
        open_exceptions,
        blocking_marks: Some(marks),
        ..checks
    })
}
pub(crate) fn decode_close_checks(value: &Value) -> Result<CloseChecks, AttendanceStoreError> {
    let open_exceptions = value
        .get("open_exceptions")
        .and_then(Value::as_i64)
        .ok_or(AttendanceStoreError::Conflict)?;
    let pending_leave = value
        .get("pending_leave")
        .and_then(Value::as_i64)
        .ok_or(AttendanceStoreError::Conflict)?;
    let already_closed = value
        .get("already_closed")
        .and_then(Value::as_bool)
        .ok_or(AttendanceStoreError::Conflict)?;
    // Closes recorded before blocking marks were checked carry no such key.
    let blocking_marks: Option<BTreeMap<Mark, i64>> = match value.get("blocking_marks") {
        None => None,
        Some(marks) => Some(
            serde_json::from_value(marks.clone()).map_err(|_| AttendanceStoreError::Conflict)?,
        ),
    };
    if open_exceptions < 0
        || pending_leave < 0
        || blocking_marks.iter().flatten().any(|(_, count)| *count < 0)
    {
        return Err(AttendanceStoreError::Conflict);
    }
    Ok(CloseChecks {
        open_exceptions,
        pending_leave,
        already_closed,
        blocking_marks,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn close_checks_decoder_rejects_missing_wrong_and_negative_values() {
        assert!(
            decode_close_checks(
                &json!({"open_exceptions": 0, "pending_leave": 0, "already_closed": false})
            )
            .is_ok()
        );
        assert!(decode_close_checks(&json!({"open_exceptions": 0, "pending_leave": 0})).is_err());
        let marks = |value: Value| {
            decode_close_checks(&json!({"open_exceptions": 0, "pending_leave": 0, "already_closed": false, "blocking_marks": value}))
                .map(|c| c.blocking_marks)
        };
        assert_eq!(marks(json!({})).unwrap(), Some(BTreeMap::new()));
        assert_eq!(
            marks(json!({"NO_RECORD": 2})).unwrap(),
            Some([(Mark::NoRecord, 2)].into())
        );
        assert!(marks(json!({"NOT_A_MARK": 1})).is_err());
        assert!(marks(json!({"NO_RECORD": -1})).is_err());
        assert!(marks(json!([])).is_err());
        assert!(
            decode_close_checks(
                &json!({"open_exceptions": "0", "pending_leave": 0, "already_closed": false})
            )
            .is_err()
        );
        assert!(
            decode_close_checks(
                &json!({"open_exceptions": -1, "pending_leave": 0, "already_closed": false})
            )
            .is_err()
        );
    }
}
