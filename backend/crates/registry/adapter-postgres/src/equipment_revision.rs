// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

pub(super) async fn lock_observed_revision(
    tx: &mut PgConnection,
    id: EquipmentId,
    observed: OffsetDateTime,
    expected: Option<OffsetDateTime>,
) -> Result<(), PgRegistryError> {
    let current: Option<OffsetDateTime> =
        sqlx::query_scalar("SELECT updated_at FROM registry_equipment WHERE id = $1 FOR UPDATE")
            .bind(*id.as_uuid())
            .fetch_optional(tx)
            .await?;
    let current = current.ok_or_else(|| KernelError::not_found("equipment was not found"))?;
    if current != observed || expected.is_some_and(|at| at != current) {
        return Err(KernelError::conflict("equipment changed since the record was read").into());
    }
    Ok(())
}
/// One equipment row's branch, identity, status, and JSON snapshot for the
/// admin CRUD path (update/delete need the before-image for the audit row).
#[derive(Debug, Clone)]
pub(super) struct EquipmentAdminRow {
    pub(super) updated_at: OffsetDateTime,
    pub(super) branch_id: BranchId,
    pub(super) equipment_no: EquipmentNo,
    pub(super) status: EquipmentStatus,
    pub(super) snapshot: serde_json::Value,
}

/// Fetch one equipment row for an admin mutation, **already narrowed to the
/// caller's branch scope**. A row in another branch of the same org returns
/// `None` — indistinguishable from a missing row, so existence is not revealed.
/// The check lives here, not in each handler, because every by-primary-key
/// equipment mutation (update, rollback, soft delete, and the object-action
/// write-back that routes through update) funnels through this one fetch.
/// Mirrors `update_site`.
pub(super) async fn fetch_equipment_admin_row(
    pool: &PgPool,
    equipment_id: EquipmentId,
    branch_scope: &BranchScope,
) -> Result<Option<EquipmentAdminRow>, PgRegistryError> {
    let org = current_org().map_err(KernelError::from)?;
    let row = with_org_conn::<_, _, PgRegistryError>(pool, org, move |tx| {
        Box::pin(async move {
            Ok(sqlx::query(
                r#"
        SELECT id, updated_at, branch_id, equipment_no, status, management_no, model,
               specification, ton_text, ton_milli, power_label,
               manager_name, placement_location, placement_no, operation_shift,
               maker, vin, vehicle_registration_no, insured, insurer,
               policy_holder, insured_party, asset_owner, rental_fee,
               vehicle_value, residual_value, note
        FROM registry_equipment
        WHERE id = $1
        "#,
            )
            .bind(*equipment_id.as_uuid())
            .fetch_optional(tx.as_mut())
            .await?)
        })
    })
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    if !branch_scope.allows(BranchId::from_uuid(row.try_get("branch_id")?)) {
        return Ok(None);
    }
    let equipment_no = EquipmentNo::parse(row.try_get::<String, _>("equipment_no")?)?;
    let status = EquipmentStatus::parse(&row.try_get::<String, _>("status")?)?;
    let snapshot = json!({
        "id": EquipmentId::from_uuid(row.try_get("id")?),
        "equipment_no": equipment_no.as_str(),
        "status": status,
        "management_no": row.try_get::<Option<String>, _>("management_no")?,
        "model": row.try_get::<Option<String>, _>("model")?,
        "specification": row.try_get::<String, _>("specification")?,
        "ton_text": row.try_get::<String, _>("ton_text")?,
        "ton_milli": row.try_get::<Option<i32>, _>("ton_milli")?,
        "power_label": row.try_get::<Option<String>, _>("power_label")?,
        "manager_name": row.try_get::<Option<String>, _>("manager_name")?,
        "placement_location": row.try_get::<Option<String>, _>("placement_location")?,
        "placement_no": row.try_get::<Option<String>, _>("placement_no")?,
        "operation_shift": row.try_get::<Option<String>, _>("operation_shift")?,
        "maker": row.try_get::<Option<String>, _>("maker")?,
        "vin": row.try_get::<Option<String>, _>("vin")?,
        "vehicle_registration_no": row.try_get::<Option<String>, _>("vehicle_registration_no")?,
        "insured": row.try_get::<Option<bool>, _>("insured")?,
        "insurer": row.try_get::<Option<String>, _>("insurer")?,
        "policy_holder": row.try_get::<Option<String>, _>("policy_holder")?,
        "insured_party": row.try_get::<Option<String>, _>("insured_party")?,
        "asset_owner": row.try_get::<Option<String>, _>("asset_owner")?,
        "rental_fee": row.try_get::<Option<i64>, _>("rental_fee")?,
        "vehicle_value": row.try_get::<Option<i64>, _>("vehicle_value")?,
        "residual_value": row.try_get::<Option<i64>, _>("residual_value")?,
        "note": row.try_get::<Option<String>, _>("note")?,
    });
    Ok(Some(EquipmentAdminRow {
        updated_at: row.try_get("updated_at")?,
        branch_id: BranchId::from_uuid(row.try_get("branch_id")?),
        equipment_no,
        status,
        snapshot,
    }))
}
