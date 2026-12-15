// SPDX-License-Identifier: LicenseRef-Proprietary
//! The correction ledger row: what changed, why, on whose evidence and in which mode.
use super::*;

pub(super) struct LedgerRow<'a> {
    pub(super) entity: Uuid,
    pub(super) registration: Option<Uuid>,
    pub(super) field: IdentifierField,
    pub(super) old: Option<&'a str>,
    pub(super) new: Option<&'a str>,
}

pub(super) async fn ledger(
    tx: &mut Tx<'_>,
    actor: &Actor,
    c: &IdentifierCorrection,
    admitted: Admitted,
    exception: Option<Uuid>,
    row: LedgerRow<'_>,
) -> Result<(), PgEntityError> {
    sqlx::query(
        "INSERT INTO entity_identifier_corrections (org_id, legal_entity_id, registration_id, field, old_value, \
           new_value, reason_code, document_id, exception_id, change_mode, actor_id, command_id) \
         VALUES (NULLIF(current_setting('app.current_org', true), '')::uuid, $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, \
           $11::uuid)",
    )
    .bind(row.entity)
    .bind(row.registration)
    .bind(row.field.as_str())
    .bind(row.old)
    .bind(row.new)
    .bind(c.reason.as_str())
    .bind(c.document_id)
    .bind(exception)
    .bind(admitted.mode.as_str())
    .bind(*actor.user.as_uuid())
    .bind(command_id(actor)?)
    .execute(tx.as_mut())
    .await?;
    Ok(())
}
