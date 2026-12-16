// SPDX-License-Identifier: LicenseRef-Proprietary
//! A mistaken workplace undone (setup, or one nothing ever used), inside the caller's transaction.

use console_entity_application::Actor;
use console_kernel_core::AuditEvent;
use serde_json::json;
use uuid::Uuid;

use crate::org_units::OrgUnitSetupWritePort;
use crate::site_unit::{dissolve_sites, ensure_unused};
use crate::{Admitted, PgEntityError, Tx, audit};

/// Void workplace `id` (setup undo) inside the caller's transaction.
pub(crate) async fn void_workplace_in_tx(
    tx: &mut Tx<'_>,
    actor: &Actor,
    admitted: Admitted,
    id: Uuid,
    reason: &str,
    port: &dyn OrgUnitSetupWritePort,
) -> Result<AuditEvent, PgEntityError> {
    let (entity, _, _) = crate::workplace::lock_workplace(tx, id).await?;
    ensure_unused(tx, "workplace_id", id).await?;
    let today = crate::today_kst(tx).await?;
    dissolve_sites(tx, actor, "workplace_id", id, today, port).await?;
    sqlx::query("UPDATE workplaces SET voided_at = now(), void_reason_code = $2 WHERE id = $1")
        .bind(id)
        .bind(reason)
        .execute(tx.as_mut())
        .await?;
    // Roles pointing at it move to nothing (the rail then asks again).
    sqlx::query(
        "UPDATE legal_entities SET \
           primary_workplace_id = CASE WHEN primary_workplace_id = $2 THEN NULL ELSE primary_workplace_id END, \
           head_office_workplace_id = CASE WHEN head_office_workplace_id = $2 THEN NULL ELSE head_office_workplace_id END \
         WHERE id = $1",
    )
    .bind(entity).bind(id).execute(tx.as_mut()).await?;
    sqlx::query("UPDATE business_registrations SET holder_workplace_id = NULL WHERE holder_workplace_id = $1")
        .bind(id).execute(tx.as_mut()).await?;
    let event = audit(
        actor,
        "workplace.void",
        "workplace",
        id,
        admitted,
        json!({ "reason_code": reason }),
    )?;
    Ok(event)
}
