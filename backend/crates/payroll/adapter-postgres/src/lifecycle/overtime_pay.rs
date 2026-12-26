// SPDX-License-Identifier: LicenseRef-Proprietary
//! What the last calculation of a run pays for overtime: beside each question about hours, and the hours
//! that were confirmed and get nothing.
use super::{LifecycleError, PayrollException};
use serde::Serialize;
use sqlx::{Postgres, Transaction};
use std::collections::HashMap;
use uuid::Uuid;

/// Selects the `people` of the run `$run` with confirmed overtime that its last calculation pays nothing for, and
/// their `minutes`. A line that is not calculated yet says nothing either way and is left out, and so are the held
/// hours of an earlier run: those are confirmed only once a pay has them.
/// shortcut: of whole pays, not of hours. Any amount for overtime counts as all hours paid, and an hour that another
/// run has paid counts as unpaid, until the entries of a pay are held against the closed hours of each day. Hours
/// that no reader could read are not in the sum, until an answer states them.
#[macro_export]
macro_rules! overtime_without_pay {
    ($run:literal) => {
        concat!(
            "WITH others AS MATERIALIZED (SELECT l.id, l.employee_id FROM payroll_draft_lines l LEFT JOIN ",
            $crate::calculation_in_force!($run),
            " WHERE l.run_id = ",
            $run,
            " AND l.calculation_status <> 'VOID' AND (c.id IS NULL OR c.overtime_pay_won > 0)) \
             SELECT count(DISTINCT COALESCE(e.employee_id, e.line_id)) AS people, \
                    COALESCE(sum(h.minutes), 0)::bigint AS minutes \
             FROM payroll_run_exceptions e CROSS JOIN LATERAL (SELECT COALESCE( \
               (e.detail->>'overtime_minutes')::bigint, round((e.detail->>'overtime_hours')::numeric * 60)::bigint) AS minutes) h \
             WHERE e.run_id = ",
            $run,
            " AND e.kind = 'OVERTIME_ALLOWANCE' AND e.status = 'CONFIRMED' AND h.minutes > 0 \
               AND NOT e.detail ?| array['attendance_holds', 'declared_holds'] \
               AND NOT EXISTS (SELECT 1 FROM payroll_draft_lines off \
                 WHERE off.id = e.line_id AND off.calculation_status = 'VOID') \
               AND NOT COALESCE(e.line_id IN (SELECT id FROM others) \
                 OR e.employee_id IN (SELECT employee_id FROM others), false)"
        )
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct OvertimeWithoutPay {
    pub people: i64,
    pub minutes: i64,
}

/// See [`overtime_without_pay!`]; `None` when there is none.
pub(crate) async fn without_pay_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
) -> Result<Option<OvertimeWithoutPay>, sqlx::Error> {
    let (people, minutes) = sqlx::query_as(crate::overtime_without_pay!("$1"))
        .bind(run_id)
        .fetch_one(tx.as_mut())
        .await?;
    Ok((people > 0).then_some(OvertimeWithoutPay { people, minutes }))
}

/// Puts beside each question about the hours of a line what its pay names for overtime.
pub(super) async fn attach_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    exceptions: &mut [PayrollException],
) -> Result<(), LifecycleError> {
    let hours = |e: &PayrollException| e.line_id.filter(|_| e.kind == "OVERTIME_ALLOWANCE");
    let lines: Vec<Uuid> = exceptions.iter().filter_map(hours).collect();
    if lines.is_empty() {
        return Ok(());
    }
    let named: HashMap<Uuid, Option<i64>> = sqlx::query_as(concat!(
        "SELECT l.id, c.overtime_pay_won FROM payroll_draft_lines l JOIN ",
        calculation_in_force!("$1"),
        " WHERE l.run_id = $1 AND l.id = ANY($2)",
    ))
    .bind(run_id)
    .bind(lines)
    .fetch_all(tx.as_mut())
    .await?
    .into_iter()
    .collect();
    for exception in exceptions {
        exception.overtime_pay_won = hours(exception).and_then(|line| named.get(&line).copied());
    }
    Ok(())
}
