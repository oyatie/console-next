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
    source_groups: &[Uuid],
) -> Result<Derived, LifecycleError> {
    // The person's line on this run first: nothing of their earlier pay is told for someone it cannot settle.
    let present: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM payroll_draft_lines \
         WHERE run_id = $1 AND employee_id = $2 AND calculation_status <> 'VOID')",
    )
    .bind(run_id)
    .bind(employee_id)
    .fetch_one(tx.as_mut())
    .await?;
    if !present {
        return Err(LifecycleError::Validation(
            "employee is not an active line in this payroll run".into(),
        ));
    }
    // A run calculated for the person in the source month, other than this one, in a pay group the operator may
    // manage (any other reads as no run at all, before the legal-entity split below), and
    // whether the same legal entity employed them there: a line's own legal entity, or
    // its run's pay group's when it was never placed.
    let candidates: Vec<(Uuid, bool)> = sqlx::query_as(
        "WITH employer AS ( \
           SELECT r.id AS run_id, l.employee_id, l.calculation_status, \
                  COALESCE(l.legal_entity_id, g.legal_entity_id) AS legal_entity_id, l.id AS line_id, r.org_id \
           FROM payroll_draft_runs r \
           JOIN payroll_draft_lines l ON l.org_id = r.org_id AND l.run_id = r.id \
           LEFT JOIN pay_groups g ON g.org_id = r.org_id AND g.id = r.pay_group_id \
           WHERE l.employee_id = $2 AND l.calculation_status <> 'VOID') \
         SELECT DISTINCT r.id, s.legal_entity_id IS NOT DISTINCT FROM \
                (SELECT t.legal_entity_id FROM employer t WHERE t.run_id = $1 LIMIT 1) \
         FROM payroll_draft_runs r \
         JOIN employer s ON s.run_id = r.id \
         JOIN payroll_current_line_calculations c ON (c.org_id, c.run_id, c.line_id) = (s.org_id, s.run_id, s.line_id) \
         WHERE r.id <> $1 AND r.status IN ('PAID', 'ISSUED') \
           AND COALESCE(to_char(r.attribution_month, 'YYYY-MM'), to_char(r.period_end, 'YYYY-MM')) = $3 \
           AND ($4::uuid IS NULL OR r.id = $4) \
           AND (r.pay_group_id IS NULL OR r.pay_group_id = ANY($5))",
    )
    .bind(run_id)
    .bind(employee_id)
    .bind(source_period)
    .bind(source_run_id)
    .bind(source_groups)
    .fetch_all(tx.as_mut())
    .await?;
    // The employer who paid the premium settles it: another legal entity's run is refused.
    let same: Vec<Uuid> = candidates
        .iter()
        .filter(|(_, same)| *same)
        .map(|(id, _)| *id)
        .collect();
    if same.is_empty() && !candidates.is_empty() {
        return Err(LifecycleError::Validation(format!(
            "this person's paid run for {source_period} belongs to another legal entity, which settles it"
        )));
    }
    let source = match same.as_slice() {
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
