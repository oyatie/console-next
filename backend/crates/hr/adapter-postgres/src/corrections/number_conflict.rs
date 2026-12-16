// SPDX-License-Identifier: LicenseRef-Proprietary
//! The employee-number conflict listing a correction can settle.

use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::HrError;

/// MR-28: once no legacy-flagged holder of `number` is left, the BW-10
/// listing (0274 `employee_number_conflicts`) records the group resolved by
/// the person whose correction settled it. A voided holder stays hidden: a
/// void needs no cleanup.
pub(super) async fn resolve(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    number: &str,
    by: Uuid,
) -> Result<(), HrError> {
    sqlx::query(
        "UPDATE employee_number_conflicts SET resolved_at = now(), resolved_by = $3 \
         WHERE org_id = $1 AND employee_number = $2 AND resolved_at IS NULL \
           AND NOT EXISTS (SELECT 1 FROM employees WHERE org_id = $1 AND employee_number = $2 \
                           AND employee_number_legacy_duplicate)",
    )
    .bind(org)
    .bind(number)
    .bind(by)
    .execute(tx.as_mut())
    .await?;
    Ok(())
}
