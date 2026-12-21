// SPDX-License-Identifier: LicenseRef-Proprietary
//! A provisional settlement's amount: the source run's recorded difference for the
//! person, premium by premium, less what earlier settlements of that run already
//! settled. Never a typed figure, and never settled twice.

use std::collections::BTreeMap;

use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::PgPayrollError;
use crate::lifecycle::LifecycleError;
use crate::provisional_settlement::{difference_by_code_in_tx, settled_by_code_in_tx};

pub(super) struct Derived {
    pub source_run_id: Uuid,
    /// Net pay change per premium code; positive refunds the person.
    pub codes: BTreeMap<String, i64>,
    pub total_won: i64,
}

impl Derived {
    pub(super) fn codes_json(&self) -> serde_json::Value {
        serde_json::Value::Object(
            self.codes
                .iter()
                .map(|(code, won)| (code.clone(), serde_json::Value::from(*won)))
                .collect(),
        )
    }
}

fn lifecycle(err: PgPayrollError) -> LifecycleError {
    match err {
        PgPayrollError::Db(err) => LifecycleError::Db(err),
        PgPayrollError::Domain(err) => err.into(),
    }
}

pub(super) async fn derive_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    employee_id: Uuid,
    source_period: &str,
    source_run_id: Option<Uuid>,
) -> Result<Derived, LifecycleError> {
    // A run calculated for the person in the source month, other than this one.
    let candidates: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT r.id FROM payroll_draft_runs r \
         JOIN payroll_draft_lines l ON l.org_id = r.org_id AND l.run_id = r.id \
         JOIN payroll_current_line_calculations c ON (c.org_id, c.run_id, c.line_id) = (l.org_id, l.run_id, l.id) \
         WHERE r.id <> $1 AND r.status IN ('PAID', 'ISSUED') \
           AND l.employee_id = $2 AND l.calculation_status <> 'VOID' \
           AND COALESCE(to_char(r.attribution_month, 'YYYY-MM'), to_char(r.period_end, 'YYYY-MM')) = $3 \
           AND ($4::uuid IS NULL OR r.id = $4)",
    )
    .bind(run_id)
    .bind(employee_id)
    .bind(source_period)
    .bind(source_run_id)
    .fetch_all(tx.as_mut())
    .await?;
    let source = match candidates.as_slice() {
        [only] => *only,
        [] => {
            return Err(LifecycleError::Validation(format!(
                "this person has no paid payroll run for {source_period} to settle"
            )));
        }
        _ => {
            return Err(LifecycleError::Validation(format!(
                "this person has more than one paid run for {source_period}; name source_run_id"
            )));
        }
    };
    // One settlement at a time per person and source run, so two cannot both see it unsettled.
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('payroll-settlement:' || $1::uuid::text || ':' || $2::uuid::text, 0))",
    )
    .bind(source)
    .bind(employee_id)
    .execute(tx.as_mut())
    .await?;
    let difference = difference_by_code_in_tx(tx, source, employee_id)
        .await
        .map_err(lifecycle)?;
    let settled = settled_by_code_in_tx(tx, source, employee_id)
        .await
        .map_err(lifecycle)?;
    let codes: BTreeMap<String, i64> = difference
        .into_iter()
        .map(|(code, won)| {
            let left = won.saturating_sub(settled.get(&code).copied().unwrap_or(0));
            (code, left)
        })
        .filter(|(_, won)| *won != 0)
        .collect();
    let total_won = codes
        .values()
        .fold(0_i64, |sum, won| sum.saturating_add(*won));
    // shortcut: codes that cancel to a zero total settle nothing; record them per code if that case appears.
    if total_won == 0 {
        return Err(LifecycleError::InvalidState(format!(
            "nothing is left to settle for this person from {source_period}"
        )));
    }
    Ok(Derived {
        source_run_id: source,
        codes,
        total_won,
    })
}
