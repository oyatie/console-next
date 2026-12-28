// SPDX-License-Identifier: LicenseRef-Proprietary
//! The people an undo left as they were, named for everybody who opens the run.
use super::{EmployeeImportRun, HrError, RunActor};
use uuid::Uuid;

/// Reads them from the undo's audit event, which holds the line of whoever asked and whoever decided.
pub(super) async fn name(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    org: Uuid,
    run: &mut EmployeeImportRun,
) -> Result<(), HrError> {
    if run.status != "ROLLED_BACK" {
        return Ok(());
    }
    let left: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT e.id, e.name FROM audit_events a \
           CROSS JOIN LATERAL jsonb_array_elements_text(a.after_snap->'left_own') AS own(id) \
           JOIN person_employees_current e ON e.org_id = a.org_id AND e.id = own.id::uuid \
         WHERE a.org_id = $1 AND a.action = 'data_import.rollback' \
           AND a.target_type = 'data_import_run' AND a.target_id = $2 ORDER BY e.name, e.id",
    )
    .bind(org)
    .bind(run.id.to_string())
    .fetch_all(tx.as_mut())
    .await?;
    run.rollback.left = (left.into_iter())
        .map(|(id, name)| RunActor {
            id,
            name: Some(name),
        })
        .collect();
    Ok(())
}
