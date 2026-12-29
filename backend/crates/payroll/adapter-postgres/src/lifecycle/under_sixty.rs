// SPDX-License-Identifier: LicenseRef-Proprietary
//! The answer to a pension taken from somebody without a birth date.

use console_kernel_core::KernelError;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::LifecycleError;

/// Somebody without a birth date is confirmed to be under 60 and in no other way, unless one on file says otherwise by now.
pub(super) async fn verify(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    exceptions: &[Uuid],
    action: &str,
) -> Result<(), LifecycleError> {
    let asked: Vec<(String, bool)> = sqlx::query_as(
        "SELECT q.employee_display_name, \
           COALESCE((e.birth_date + interval '60 years')::date < date_trunc('month', r.period_end)::date, false) \
         FROM payroll_run_exceptions q JOIN payroll_draft_runs r ON r.org_id = q.org_id AND r.id = q.run_id \
         LEFT JOIN person_employees_current e ON e.org_id = q.org_id AND e.id = q.employee_id \
         WHERE q.run_id = $1 AND q.id = ANY($2) AND q.detail->'birth_date_missing' = 'true' \
         ORDER BY q.employee_display_name, q.id",
    )
    .bind(run_id)
    .bind(exceptions)
    .fetch_all(tx.as_mut())
    .await?;
    if !asked.is_empty() && action != "CONFIRM" {
        return Err(LifecycleError::Refused(
            KernelError::validation("say that they are under 60, or enter the birth date")
                .with_code("pension_reason_needed"),
        ));
    }
    let names: Vec<String> = asked
        .into_iter()
        .filter_map(|(name, over_sixty)| over_sixty.then_some(name))
        .collect();
    if names.is_empty() {
        return Ok(());
    }
    Err(LifecycleError::NotUninsured {
        names,
        insured_from_won: None,
        refusal: KernelError::validation("60 or over by the birth date on file: calculate again")
            .with_code("pension_over_60"),
    })
}
