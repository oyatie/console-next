// SPDX-License-Identifier: LicenseRef-Proprietary
//! The company text stored beside each person, kept to the legal entity they are placed at.

use console_kernel_core::OrgId;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

/// Whose first placement was taken back works for no legal entity again: their company reads `undecided`.
///
/// # Errors
/// Returns the driver error verbatim.
pub async fn undecide_company(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    employee: Uuid,
    undecided: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE employees SET company = $3 WHERE org_id = $1 AND id = $2")
        .bind(org)
        .bind(employee)
        .bind(undecided)
        .execute(tx.as_mut())
        .await
        .map(drop)
}

/// A person whose company still reads `undecided`, or who works for one legal entity under the name of another or an
/// earlier one, gets the name of the one they are placed at. A text that is no legal entity's name is somebody's own and
/// stays, as does the name of their time for someone who left. Returns whose was put right.
///
/// # Errors
/// Returns the driver error verbatim.
pub async fn name_companies_as_placed(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    undecided: &str,
) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar(
        "UPDATE employees e SET company = named.name \
           FROM employment_resolved_assignments a \
           CROSS JOIN LATERAL (SELECT x.name FROM legal_entity_revisions x \
                  WHERE x.org_id = a.org_id AND x.legal_entity_id = a.legal_entity_id \
                  ORDER BY x.effective_from > entity_today(), abs(x.effective_from - entity_today()), x.version DESC \
                  LIMIT 1) named \
          WHERE a.org_id = $1 AND e.org_id = $1 AND e.id = a.employee_id AND e.company <> named.name \
            AND (e.company = $2 OR (a.employment_status <> 'EXITED' AND e.company IN ( \
                  SELECT r.name FROM legal_entity_revisions r WHERE r.org_id = $1))) \
         RETURNING e.id",
    )
    .bind(*org.as_uuid())
    .bind(undecided)
    .fetch_all(tx.as_mut())
    .await
}
